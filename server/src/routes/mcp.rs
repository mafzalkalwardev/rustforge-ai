//! `POST /mcp` - a small MCP endpoint for the built-in tools.

use axum::extract::{Json, State};
use serde_json::{json, Value};

use crate::state::SharedState;

/// Handle one MCP JSON-RPC request.
pub async fn handle(State(state): State<SharedState>, Json(request): Json<Value>) -> Json<Value> {
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let method = request.get("method").and_then(Value::as_str).unwrap_or("");

    let result = match method {
        "initialize" => json!({
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {} },
            "serverInfo": {
                "name": "rustforge",
                "version": env!("CARGO_PKG_VERSION")
            }
        }),
        "notifications/initialized" | "ping" => json!({}),
        "tools/list" => {
            let tools = state
                .tools
                .list()
                .into_iter()
                .map(|tool| {
                    json!({
                        "name": tool.name(),
                        "description": tool.description(),
                        "inputSchema": tool.parameters(),
                    })
                })
                .collect::<Vec<_>>();
            json!({ "tools": tools })
        }
        "tools/call" => {
            let params = request.get("params").cloned().unwrap_or(Value::Null);
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
            match state.tools.get(&name) {
                Some(tool) => match tool.invoke(arguments).await {
                    Ok(value) => json!({
                        "content": [{ "type": "text", "text": value.to_string() }],
                        "isError": false
                    }),
                    Err(err) => json!({
                        "content": [{ "type": "text", "text": err.to_string() }],
                        "isError": true
                    }),
                },
                None => {
                    return Json(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": { "code": -32602, "message": format!("unknown tool '{name}'") }
                    }));
                }
            }
        }
        _ => {
            return Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("method '{method}' is not supported") }
            }));
        }
    };

    Json(json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    }))
}
