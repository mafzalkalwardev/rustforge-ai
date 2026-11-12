//! Model Context Protocol (MCP) support.
//!
//! RustForge implements the MCP client side of the protocol so that any
//! standards compliant MCP server (stdio or streamable HTTP) can be attached
//! to the gateway and its tools exposed to the model.

pub mod client;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::AppError;

pub use client::{HttpMcpClient, StdioMcpClient};

/// Protocol revision implemented by this client.
pub const PROTOCOL_VERSION: &str = "2024-11-05";

/// A tool advertised by an MCP server.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpToolInfo {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "empty_schema", rename = "inputSchema")]
    pub input_schema: Value,
}

fn empty_schema() -> Value {
    serde_json::json!({ "type": "object", "properties": {} })
}

/// A JSON-RPC 2.0 request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    pub id: u64,
    pub method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

/// A JSON-RPC 2.0 response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    #[serde(default)]
    pub id: Option<u64>,
    #[serde(default)]
    pub result: Option<Value>,
    #[serde(default)]
    pub error: Option<JsonRpcError>,
}

/// A JSON-RPC 2.0 error object.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcError {
    pub code: i64,
    pub message: String,
    #[serde(default)]
    pub data: Option<Value>,
}

/// Transport abstraction for MCP servers.
#[async_trait]
pub trait McpTransport: Send + Sync {
    /// Perform the MCP `initialize` handshake.
    async fn initialize(&self) -> Result<Value, AppError>;

    /// List the tools advertised by the server.
    async fn list_tools(&self) -> Result<Vec<McpToolInfo>, AppError>;

    /// Call a tool on the server.
    async fn call_tool(&self, name: &str, arguments: Value) -> Result<Value, AppError>;

    /// Human readable description used in logs.
    fn describe(&self) -> String;
}

/// Build the `initialize` payload used by every transport.
pub fn initialize_params() -> Value {
    serde_json::json!({
        "protocolVersion": PROTOCOL_VERSION,
        "capabilities": { "tools": {} },
        "clientInfo": { "name": "rustforge-ai", "version": env!("CARGO_PKG_VERSION") }
    })
}
