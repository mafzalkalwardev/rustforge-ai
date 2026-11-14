//! Built-in tool implementations exposed to the model.
//!
//! Every tool implements [`Tool`] and is registered in a [`ToolRegistry`].
//! The registry is also exposed over HTTP (`GET /v1/tools`,
//! `POST /v1/tools/{name}`) so that MCP clients can discover and call them.

pub mod generate_image;
pub mod github_ops;
pub mod memory_search;
pub mod site;
pub mod social_post;
pub mod web_search;

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::error::AppError;
use crate::models::ToolDefinition;

/// A callable capability exposed to the model.
#[async_trait]
pub trait Tool: Send + Sync {
    /// Stable tool name, used in tool calls and HTTP routes.
    fn name(&self) -> &'static str;

    /// Human readable description injected into the prompt.
    fn description(&self) -> &'static str;

    /// JSON schema describing the accepted arguments.
    fn parameters(&self) -> Value;

    /// Execute the tool.
    async fn invoke(&self, arguments: Value) -> Result<Value, AppError>;

    /// Whether the tool has all credentials it needs to run.
    fn is_configured(&self) -> bool {
        true
    }
}

/// Registry of all available tools.
#[derive(Clone, Default)]
pub struct ToolRegistry {
    tools: Arc<HashMap<String, Arc<dyn Tool>>>,
}

impl ToolRegistry {
    /// Create an empty registry.
    pub fn new() -> Self {
        Self {
            tools: Arc::new(HashMap::new()),
        }
    }

    /// Add a tool to the registry.
    pub fn register(&mut self, tool: Arc<dyn Tool>) {
        let name = tool.name().to_string();
        tracing::debug!(tool = %name, "registered tool");
        Arc::make_mut(&mut self.tools).insert(name, tool);
    }

    /// Look up a tool by name.
    pub fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools.get(name).cloned()
    }

    /// All registered tools.
    pub fn list(&self) -> Vec<Arc<dyn Tool>> {
        let mut tools: Vec<Arc<dyn Tool>> = self.tools.values().cloned().collect();
        tools.sort_by(|a, b| a.name().cmp(b.name()));
        tools
    }

    /// Number of registered tools.
    pub fn len(&self) -> usize {
        self.tools.len()
    }

    /// Whether the registry is empty.
    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }

    /// OpenAI compatible tool definitions for every registered tool.
    pub fn openai_definitions(&self) -> Vec<ToolDefinition> {
        self.list()
            .into_iter()
            .map(|tool| ToolDefinition {
                kind: "function".to_string(),
                function: crate::models::ToolFunction {
                    name: tool.name().to_string(),
                    description: tool.description().to_string(),
                    parameters: tool.parameters(),
                },
            })
            .collect()
    }

    /// Tool descriptors for the `/v1/tools` endpoint.
    pub fn descriptors(&self) -> Vec<Value> {
        self.list()
            .into_iter()
            .map(|tool| {
                json!({
                    "name": tool.name(),
                    "description": tool.description(),
                    "parameters": tool.parameters(),
                    "configured": tool.is_configured(),
                })
            })
            .collect()
    }
}
