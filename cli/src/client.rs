//! OpenAI compatible HTTP client for the RustForge gateway.

use anyhow::{anyhow, Context, Result};
use futures_util::StreamExt;
use serde_json::{json, Value};

use crate::config::ClientConfig;

/// Client for the RustForge inference gateway.
#[derive(Debug, Clone)]
pub struct RustForgeClient {
    http: reqwest::Client,
    base_url: String,
    api_token: Option<String>,
}

impl RustForgeClient {
    /// Create a client from the given configuration.
    pub fn new(config: &ClientConfig) -> Result<Self> {
        let http = reqwest::Client::builder()
            .timeout(config.timeout)
            .user_agent(concat!("rf-cli/", env!("CARGO_PKG_VERSION")))
            .build()
            .context("failed to build the HTTP client")?;

        Ok(Self {
            http,
            base_url: config.normalised_base_url(),
            api_token: config.api_token.clone(),
        })
    }

    /// Attach the bearer token to a request builder.
    fn authorize(&self, builder: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match &self.api_token {
            Some(token) => builder.bearer_auth(token),
            None => builder,
        }
    }

    /// Fetch the model catalogue.
    pub async fn list_models(&self) -> Result<Value> {
        let url = format!("{}/v1/models", self.base_url);
        let response = self
            .authorize(self.http.get(&url))
            .send()
            .await
            .context("failed to reach the RustForge server")?;
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(anyhow!("server returned {status}: {body}"));
        }
        serde_json::from_str(&body).context("the server returned an invalid model list")
    }

    /// Fetch the health report.
    pub async fn health(&self) -> Result<Value> {
        let url = format!("{}/healthz", self.base_url);
        let response = self
            .authorize(self.http.get(&url))
            .send()
            .await
            .context("failed to reach the RustForge server")?;
        let body = response.text().await.unwrap_or_default();
        serde_json::from_str(&body).context("the server returned an invalid health report")
    }

    /// Fetch the identity document exposed by `GET /v1/about`.
    pub async fn about(&self) -> Result<Value> {
        let url = format!("{}/v1/about", self.base_url);
        let response = self
            .authorize(self.http.get(&url))
            .send()
            .await
            .context("failed to reach the RustForge server")?;
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(anyhow!("server returned {status}: {body}"));
        }
        serde_json::from_str(&body).context("the server returned an invalid identity document")
    }

    /// Run a chat completion and return the assistant message.
    pub async fn chat(
        &self,
        messages: &[Value],
        model: Option<&str>,
        stream: bool,
    ) -> Result<String> {
        self.chat_with_tags(messages, model, stream, &[]).await
    }

    /// Run a chat completion, optionally tagging it so the gateway runs tools.
    pub async fn chat_with_tags(
        &self,
        messages: &[Value],
        model: Option<&str>,
        stream: bool,
        tags: &[String],
    ) -> Result<String> {
        let mut payload = json!({
            "messages": messages,
            "stream": stream,
        });
        if let Some(model) = model {
            payload["model"] = Value::String(model.to_string());
        }
        if !tags.is_empty() {
            payload["tags"] = json!(tags);
        }

        let url = format!("{}/v1/chat/completions", self.base_url);
        let response = self
            .authorize(self.http.post(&url))
            .json(&payload)
            .send()
            .await
            .context("failed to reach the RustForge server")?;

        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(anyhow!("server returned {status}: {body}"));
        }

        if stream {
            return self.collect_stream(response).await;
        }

        let body = response.text().await.unwrap_or_default();
        let value: Value =
            serde_json::from_str(&body).context("the server returned an invalid completion")?;
        extract_message(&value)
    }

    /// Consume a Server-Sent Events response and return the concatenated text.
    async fn collect_stream(&self, response: reqwest::Response) -> Result<String> {
        let mut stream = response.bytes_stream();
        let mut buffer = String::new();
        let mut output = String::new();

        while let Some(chunk) = stream.next().await {
            let chunk = chunk.context("the stream failed")?;
            buffer.push_str(&String::from_utf8_lossy(&chunk));

            while let Some(index) = buffer.find('\n') {
                let line: String = buffer.drain(..=index).collect();
                let line = line.trim();
                let Some(payload) = line.strip_prefix("data:") else {
                    continue;
                };
                let payload = payload.trim();
                if payload == "[DONE]" {
                    return Ok(output);
                }
                let Ok(value) = serde_json::from_str::<Value>(payload) else {
                    continue;
                };
                if let Some(delta) = value
                    .get("choices")
                    .and_then(Value::as_array)
                    .and_then(|choices| choices.first())
                    .and_then(|choice| choice.get("delta"))
                    .and_then(|delta| delta.get("content"))
                    .and_then(Value::as_str)
                {
                    output.push_str(delta);
                }
            }
        }

        Ok(output)
    }
}

/// Extract the assistant message from a chat completion payload.
pub fn extract_message(value: &Value) -> Result<String> {
    value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(|choice| choice.get("message"))
        .and_then(|message| message.get("content"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| anyhow!("the completion did not contain a message"))
}
