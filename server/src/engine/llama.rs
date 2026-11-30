//! Client for a llama.cpp (or any OpenAI compatible) upstream server.

use std::time::Duration;

use crate::error::{AppError, AppResult};
use crate::models::{ChatCompletionRequest, ChatCompletionResponse, ModelList};

/// Thin HTTP client for the local inference server.
#[derive(Debug, Clone)]
pub struct LlamaClient {
    http: reqwest::Client,
    base_url: String,
    fast_url: String,
    deep_url: String,
    model_fast: String,
    model_deep: String,
}

impl LlamaClient {
    /// Create a client that can fan out to a fast and a deep upstream.
    ///
    /// `fast_url` and `deep_url` may be the same as `base_url` when one
    /// llama.cpp router serves both GGUF files.
    pub fn new(
        base_url: impl Into<String>,
        fast_url: impl Into<String>,
        deep_url: impl Into<String>,
        model_fast: impl Into<String>,
        model_deep: impl Into<String>,
        timeout: Duration,
    ) -> Self {
        let trim = |value: String| value.trim_end_matches('/').to_string();
        let http = reqwest::Client::builder()
            .timeout(timeout)
            .connect_timeout(Duration::from_secs(15))
            .pool_idle_timeout(Duration::from_secs(90))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            http,
            base_url: trim(base_url.into()),
            fast_url: trim(fast_url.into()),
            deep_url: trim(deep_url.into()),
            model_fast: model_fast.into(),
            model_deep: model_deep.into(),
        }
    }

    /// Base URL of the upstream server.
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Upstream that should serve this concrete model id.
    fn base_for(&self, model: Option<&str>) -> &str {
        match model.map(str::trim) {
            Some(model) if !model.is_empty() && model == self.model_fast => &self.fast_url,
            Some(model) if !model.is_empty() && model == self.model_deep => &self.deep_url,
            _ => &self.base_url,
        }
    }

    /// Perform a non-streaming chat completion.
    pub async fn chat(&self, request: &ChatCompletionRequest) -> AppResult<ChatCompletionResponse> {
        let url = format!(
            "{}/v1/chat/completions",
            self.base_for(request.model.as_deref())
        );
        let response = self.http.post(&url).json(request).send().await?;

        let status = response.status();
        let body = response.text().await?;
        if !status.is_success() {
            return Err(AppError::Upstream(format!(
                "upstream returned {status}: {}",
                truncate(&body, 400)
            )));
        }

        serde_json::from_str::<ChatCompletionResponse>(&body)
            .map_err(|err| AppError::Upstream(format!("invalid upstream response: {err}")))
    }

    /// Start a streaming chat completion.
    ///
    /// The raw response is returned so that the caller can re-frame the SSE
    /// frames; the upstream already speaks the OpenAI wire format.
    pub async fn chat_stream(
        &self,
        request: &ChatCompletionRequest,
    ) -> AppResult<reqwest::Response> {
        let url = format!(
            "{}/v1/chat/completions",
            self.base_for(request.model.as_deref())
        );
        let response = self.http.post(&url).json(request).send().await?;

        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(AppError::Upstream(format!(
                "upstream returned {status}: {}",
                truncate(&body, 400)
            )));
        }

        Ok(response)
    }

    /// Fetch the model list exposed by the upstream server.
    pub async fn models(&self) -> AppResult<ModelList> {
        let url = format!("{}/v1/models", self.base_url);
        let response = self.http.get(&url).send().await?;
        if !response.status().is_success() {
            return Err(AppError::Upstream(format!(
                "upstream model list failed: {}",
                response.status()
            )));
        }
        let body = response.text().await?;
        serde_json::from_str::<ModelList>(&body)
            .map_err(|err| AppError::Upstream(format!("invalid model list: {err}")))
    }

    /// Cheap health probe of every distinct upstream.
    pub async fn health(&self) -> bool {
        let mut urls = vec![
            self.base_url.as_str(),
            self.fast_url.as_str(),
            self.deep_url.as_str(),
        ];
        urls.sort_unstable();
        urls.dedup();
        for url in urls {
            if !self.probe(url).await {
                return false;
            }
        }
        true
    }

    async fn probe(&self, base_url: &str) -> bool {
        let url = format!("{base_url}/health");
        match self.http.get(&url).send().await {
            Ok(response) => response.status().is_success(),
            Err(_) => false,
        }
    }
}

/// Truncate a string for safe inclusion in error messages.
fn truncate(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut end = max;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &text[..end])
}
