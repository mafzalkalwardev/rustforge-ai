//! `site` tool: write the page that `/preview/` is already serving.

use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::error::AppError;
use crate::preview;
use crate::tools::Tool;

/// Writes and reads the localhost site.
pub struct SiteTool {
    root: Arc<PathBuf>,
}

impl SiteTool {
    /// Create the tool for the sites directory.
    pub fn new(root: PathBuf) -> Self {
        Self {
            root: Arc::new(root),
        }
    }
}

#[async_trait]
impl Tool for SiteTool {
    fn name(&self) -> &'static str {
        "site"
    }

    fn description(&self) -> &'static str {
        "Create the website served on localhost at /preview/. Use action write with path index.html and the full HTML in content. Also read or list files already in the site."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["write", "read", "list"],
                    "description": "write saves a file and publishes it. read returns a file. list shows the folder."
                },
                "path": {
                    "type": "string",
                    "description": "File path inside the site, such as index.html or css/site.css."
                },
                "content": {
                    "type": "string",
                    "description": "Full file contents when action is write."
                }
            },
            "required": ["action"]
        })
    }

    async fn invoke(&self, arguments: Value) -> Result<Value, AppError> {
        let action = arguments
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("write");
        let path = arguments
            .get("path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(if action == "list" { "" } else { "index.html" });
        match action {
            "list" => {
                let files = preview::list_files(&self.root, path).await?;
                Ok(json!({ "files": files, "url": "/preview/" }))
            }
            "read" => {
                let content = preview::read_text(&self.root, path).await?;
                Ok(json!({ "path": path, "content": content }))
            }
            _ => {
                let content = arguments
                    .get("content")
                    .and_then(Value::as_str)
                    .ok_or_else(|| AppError::Tool("site write requires 'content'".to_string()))?;
                preview::write_text(&self.root, path, content).await?;
                Ok(preview::write_result(path))
            }
        }
    }
}
