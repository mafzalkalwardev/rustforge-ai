//! `generate_image` tool: offload image generation to a free external endpoint.

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::error::AppError;
use crate::tools::Tool;

/// Generates images remotely and stores them on the VPS.
pub struct GenerateImageTool {
    http: reqwest::Client,
    endpoint: String,
    output_dir: PathBuf,
}

impl GenerateImageTool {
    /// Create the tool for a given endpoint and output directory.
    pub fn new(
        http: reqwest::Client,
        endpoint: impl Into<String>,
        output_dir: impl Into<PathBuf>,
    ) -> Self {
        Self {
            http,
            endpoint: endpoint.into().trim_end_matches('/').to_string(),
            output_dir: output_dir.into(),
        }
    }

    /// Build the fully qualified request URL for a prompt.
    fn request_url(&self, prompt: &str, width: u32, height: u32) -> Result<reqwest::Url, AppError> {
        let mut url = reqwest::Url::parse(&self.endpoint).map_err(|err| {
            AppError::Tool(format!("invalid image endpoint '{}': {err}", self.endpoint))
        })?;

        url.path_segments_mut()
            .map_err(|_| AppError::Tool("image endpoint cannot be used as a base URL".to_string()))?
            .pop_if_empty()
            .push(prompt);

        url.query_pairs_mut()
            .append_pair("width", &width.to_string());
        url.query_pairs_mut()
            .append_pair("height", &height.to_string());
        url.query_pairs_mut().append_pair("nologo", "true");
        Ok(url)
    }
}

#[async_trait]
impl Tool for GenerateImageTool {
    fn name(&self) -> &'static str {
        "generate_image"
    }

    fn description(&self) -> &'static str {
        "Generate an image from a text prompt using a free external inference endpoint and download it to the server."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "prompt": {
                    "type": "string",
                    "description": "Description of the requested image."
                },
                "width": {
                    "type": "integer",
                    "description": "Image width in pixels.",
                    "default": 768
                },
                "height": {
                    "type": "integer",
                    "description": "Image height in pixels.",
                    "default": 768
                }
            },
            "required": ["prompt"]
        })
    }

    fn is_configured(&self) -> bool {
        !self.endpoint.is_empty()
    }

    async fn invoke(&self, arguments: Value) -> Result<Value, AppError> {
        let prompt = arguments
            .get("prompt")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                AppError::Tool("generate_image requires a non-empty 'prompt' argument".to_string())
            })?;

        let width = arguments
            .get("width")
            .and_then(Value::as_u64)
            .unwrap_or(768)
            .clamp(64, 2048) as u32;
        let height = arguments
            .get("height")
            .and_then(Value::as_u64)
            .unwrap_or(768)
            .clamp(64, 2048) as u32;

        let url = self.request_url(prompt, width, height)?;

        let response = self
            .http
            .get(url.clone())
            .timeout(std::time::Duration::from_secs(120))
            .send()
            .await
            .map_err(|err| AppError::Tool(format!("image request failed: {err}")))?;

        let status = response.status();
        if !status.is_success() {
            return Err(AppError::Tool(format!("image endpoint returned {status}")));
        }

        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("image/png")
            .to_string();

        let bytes = response
            .bytes()
            .await
            .map_err(|err| AppError::Tool(format!("failed to download image: {err}")))?;

        let extension = extension_for(&content_type);
        let filename = format!("{}.{extension}", uuid::Uuid::new_v4().simple());
        let path = self.output_dir.join(&filename);
        store_bytes(&path, &bytes).await?;

        Ok(json!({
            "prompt": prompt,
            "path": path.to_string_lossy(),
            "bytes": bytes.len(),
            "content_type": content_type,
            "source_url": url.to_string(),
        }))
    }
}

/// Write the downloaded image to disk, creating the output directory if needed.
async fn store_bytes(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(path, bytes).await?;
    Ok(())
}

/// Guess a file extension from the response content type.
fn extension_for(content_type: &str) -> &'static str {
    match content_type.to_ascii_lowercase().as_str() {
        value if value.contains("jpeg") || value.contains("jpg") => "jpg",
        value if value.contains("webp") => "webp",
        value if value.contains("gif") => "gif",
        _ => "png",
    }
}
