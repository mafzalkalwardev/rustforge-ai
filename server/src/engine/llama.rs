//! Client for a llama.cpp (or any OpenAI compatible) upstream server.

use std::time::Duration;

use crate::error::{AppError, AppResult};
use crate::models::{ChatCompletionRequest, ChatCompletionResponse, ModelList};

/// Thin HTTP client for the local inference server.
#[derive(Debug, Clone)]
pub struct LlamaClient {
    http: reqwest::Client,
    base_url: String,
}

impl LlamaClient {
    /// Create a client pointing at `base_url` (for example `http://127.0.0.1:11435`).
    pub fn new(base_url: impl Into<String>, timeout: Duration) -> Self {
        let base_url = base_url.into().trim_end_matches('/').to_string();
        let http = reqwest::Client::builder()
            .timeout(timeout)
            .connect_timeout(Duration::from_secs(15))
            .pool_idle_timeout(Duration::from_secs(90))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self { http, base_url }
    }

    /// Base URL of the upstream server.
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Perform a non-streaming chat completion.
    pub async fn chat(&self, request: &ChatCompletionRequest) -> AppResult<ChatCompletionResponse> {
        let url = format!("{}/v1/chat/completions", self.base_url);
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
        let url = format!("{}/v1/chat/completions", self.base_url);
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

    /// Cheap health probe of the upstream server.
    pub async fn health(&self) -> bool {
        let url = format!("{}/health", self.base_url);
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
