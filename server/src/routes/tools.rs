//! Tool discovery and invocation endpoints.

use std::time::Instant;

use axum::extract::{Json, Path, State};
use axum::Json as JsonResponse;
use serde_json::{json, Value};

use crate::db::memory;
use crate::error::AppError;
use crate::state::SharedState;

/// List every tool the gateway exposes.
pub async fn list_tools(State(state): State<SharedState>) -> JsonResponse<Value> {
    JsonResponse(json!({
        "object": "list",
        "data": state.tools.descriptors(),
    }))
}

/// Invoke a tool by name.
pub async fn invoke_tool(
    State(state): State<SharedState>,
    Path(name): Path<String>,
    Json(arguments): Json<Value>,
) -> Result<JsonResponse<Value>, AppError> {
    let tool = state
        .tools
        .get(&name)
        .ok_or_else(|| AppError::NotFound(format!("unknown tool '{name}'")))?;

    let started = Instant::now();
    let outcome = tool.invoke(arguments.clone()).await;
    let duration_ms = started.elapsed().as_millis() as i64;

    let payload = match &outcome {
        Ok(value) => {
            if let Err(err) = memory::record_tool_invocation(
                &state.pool,
                tool.name(),
                &arguments,
                Some(value),
                None,
                duration_ms,
            )
            .await
            {
                tracing::warn!(error = %err, "failed to record tool invocation");
            }
            json!({ "tool": tool.name(), "ok": true, "result": value, "duration_ms": duration_ms })
        }
        Err(err) => {
            if let Err(log_err) = memory::record_tool_invocation(
                &state.pool,
                tool.name(),
                &arguments,
                None,
                Some(&err.to_string()),
                duration_ms,
            )
            .await
            {
                tracing::warn!(error = %log_err, "failed to record tool invocation");
            }
            json!({ "tool": tool.name(), "ok": false, "error": err.to_string(), "duration_ms": duration_ms })
        }
    };

    Ok(JsonResponse(payload))
}

/// List scheduled social posts.
pub async fn list_scheduled_posts(
    State(state): State<SharedState>,
) -> Result<JsonResponse<Value>, AppError> {
    let posts = memory::list_scheduled_posts(&state.pool, 100).await?;
    Ok(JsonResponse(json!({
        "count": posts.len(),
        "posts": posts,
    })))
}
