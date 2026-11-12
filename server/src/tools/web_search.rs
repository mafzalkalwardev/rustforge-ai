//! `web_search` tool backed by a self-hosted SearXNG instance.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::error::AppError;
use crate::tools::Tool;

/// Live web search through the local SearXNG deployment.
pub struct WebSearchTool {
    http: reqwest::Client,
    base_url: String,
}

impl WebSearchTool {
    /// Create the tool for a SearXNG base URL.
    pub fn new(http: reqwest::Client, base_url: impl Into<String>) -> Self {
        Self {
            http,
            base_url: base_url.into().trim_end_matches('/').to_string(),
        }
    }
}

#[async_trait]
impl Tool for WebSearchTool {
    fn name(&self) -> &'static str {
        "web_search"
    }

    fn description(&self) -> &'static str {
        "Search the live web through the self-hosted SearXNG instance. Returns ranked titles, URLs and snippets."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "The search query."
                },
                "max_results": {
                    "type": "integer",
                    "description": "Maximum number of results to return.",
                    "default": 5,
                    "minimum": 1,
                    "maximum": 25
                }
            },
            "required": ["query"]
        })
    }

    fn is_configured(&self) -> bool {
        !self.base_url.is_empty()
    }

    async fn invoke(&self, arguments: Value) -> Result<Value, AppError> {
        if self.base_url.is_empty() {
            return Err(AppError::Tool(
                "web_search is not configured (set RF_SEARXNG_URL)".to_string(),
            ));
        }

        let query = arguments
            .get("query")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                AppError::Tool("web_search requires a non-empty 'query' argument".to_string())
            })?;

        let max_results = arguments
            .get("max_results")
            .and_then(Value::as_u64)
            .unwrap_or(5)
            .clamp(1, 25) as usize;

        let url = format!("{}/search", self.base_url);
        let response = self
            .http
            .get(&url)
            .query(&[
                ("q", query),
                ("format", "json"),
                ("safesearch", "1"),
                ("language", "en"),
            ])
            .send()
            .await
            .map_err(|err| AppError::Tool(format!("searxng request failed: {err}")))?;

        if !response.status().is_success() {
            return Err(AppError::Tool(format!(
                "searxng returned {}",
                response.status()
            )));
        }

        let body: Value = response
            .json()
            .await
            .map_err(|err| AppError::Tool(format!("invalid searxng response: {err}")))?;

        let results = body
            .get("results")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .take(max_results)
                    .map(|item| {
                        json!({
                            "title": item.get("title").and_then(Value::as_str).unwrap_or_default(),
                            "url": item.get("url").and_then(Value::as_str).unwrap_or_default(),
                            "snippet": item.get("content").and_then(Value::as_str).unwrap_or_default(),
                            "engine": item.get("engine").and_then(Value::as_str).unwrap_or_default(),
                            "score": item.get("score").cloned().unwrap_or(Value::Null),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        Ok(json!({
            "query": query,
            "count": results.len(),
            "results": results,
        }))
    }
}
