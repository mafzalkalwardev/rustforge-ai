//! `memory_search` tool: recall saved chats and notes, or store a note.

use async_trait::async_trait;
use serde_json::{json, Value};
use sqlx::SqlitePool;

use crate::db::memory;
use crate::error::AppError;
use crate::tools::Tool;

/// Searches conversation history and saved notes, and can store a new note.
pub struct MemorySearchTool {
    pool: SqlitePool,
}

impl MemorySearchTool {
    /// Create the tool for the server database.
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl Tool for MemorySearchTool {
    fn name(&self) -> &'static str {
        "memory_search"
    }

    fn description(&self) -> &'static str {
        "Search saved conversations and notes, or store a note for later. Use action 'search' with a query, or action 'save' with content."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["search", "save"],
                    "description": "search recalls text. save stores a note."
                },
                "query": {
                    "type": "string",
                    "description": "Text to look for when action is search."
                },
                "content": {
                    "type": "string",
                    "description": "Note body when action is save."
                },
                "path": {
                    "type": "string",
                    "description": "Optional label for a saved note."
                }
            },
            "required": ["action"]
        })
    }

    async fn invoke(&self, arguments: Value) -> Result<Value, AppError> {
        let action = arguments
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("search");

        match action {
            "save" => {
                let content = arguments
                    .get("content")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| {
                        AppError::Tool("memory_search save requires 'content'".to_string())
                    })?;
                let path = arguments
                    .get("path")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .unwrap_or("notes/memory");
                let id = memory::record_embedding(
                    &self.pool,
                    None,
                    None,
                    path,
                    None,
                    content,
                    None,
                )
                .await?;
                Ok(json!({ "saved": true, "id": id, "path": path }))
            }
            _ => {
                let query = arguments
                    .get("query")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| {
                        AppError::Tool("memory_search requires a non-empty 'query'".to_string())
                    })?;
                let pattern = like_pattern(query);
                let hits = memory::search_memory(&self.pool, &pattern, 8).await?;
                Ok(json!({
                    "query": query,
                    "count": hits.len(),
                    "hits": hits,
                }))
            }
        }
    }
}

fn like_pattern(query: &str) -> String {
    let escaped = query
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}
