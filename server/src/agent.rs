//! Server-side tool loop.
//!
//! Cursor and other clients that bring their own tools are left alone: the
//! gateway forwards those calls so the client can execute them. The loop runs
//! when a request is tagged `agent`/`tools`, or when every supplied tool is
//! one of the built-in tools. In that case the gateway calls the tool and
//! feeds the result back to the model.

use std::time::Instant;

use axum::response::sse::{Event, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::stream;
use serde_json::{json, Value};

use crate::db::memory;
use crate::error::{AppError, AppResult};
use crate::models::{ChatCompletionRequest, ChatCompletionResponse, ChatMessage};
use crate::state::AppState;

/// Whether this request should be executed by the built-in tool loop.
pub fn should_execute(state: &AppState, request: &ChatCompletionRequest) -> bool {
    if !state.config.agent_loop {
        return false;
    }
    if request.tags.iter().any(|tag| {
        let tag = tag.trim().to_ascii_lowercase();
        tag == "agent" || tag == "tools"
    }) {
        return true;
    }
    if request.tools.is_empty() {
        return false;
    }
    request
        .tools
        .iter()
        .all(|tool| state.tools.get(&tool.function.name).is_some())
}

/// Run the model, execute any tool calls, and repeat until it answers.
pub async fn run_loop(
    state: &AppState,
    mut request: ChatCompletionRequest,
) -> AppResult<ChatCompletionResponse> {
    if request.tools.is_empty() {
        request.tools = state
            .tools
            .openai_definitions()
            .into_iter()
            .filter(|tool| {
                state
                    .tools
                    .get(&tool.function.name)
                    .is_some_and(|registered| registered.is_configured())
            })
            .collect();
    }

    request.stream = false;
    let rounds = state.config.agent_max_rounds.max(1);

    for round in 0..=rounds {
        let mut completion = state.llama.chat(&request).await?;
        if let Some(model) = &request.model {
            completion.model.clone_from(model);
        }

        let calls = completion
            .choices
            .first()
            .and_then(|choice| choice.message.tool_calls.clone())
            .unwrap_or_default();
        if calls.is_empty() || round == rounds {
            return Ok(completion);
        }

        let assistant = completion
            .choices
            .first()
            .map(|choice| choice.message.clone())
            .ok_or_else(|| AppError::Upstream("upstream returned no choices".to_string()))?;
        request.messages.push(assistant);

        for call in calls {
            let started = Instant::now();
            let arguments = parse_tool_arguments(&call.function.arguments);
            let outcome = match state.tools.get(&call.function.name) {
                Some(tool) => tool.invoke(arguments.clone()).await,
                None => Err(AppError::Tool(format!(
                    "unknown tool '{}'",
                    call.function.name
                ))),
            };
            let duration_ms = started.elapsed().as_millis() as i64;
            let rendered = match &outcome {
                Ok(value) => truncate_value(value, 8_000),
                Err(err) => json!({ "error": err.to_string() }),
            };
            record_invocation(
                state,
                &call.function.name,
                &arguments,
                &outcome,
                &rendered,
                duration_ms,
            )
            .await;

            tracing::info!(
                tool = %call.function.name,
                round,
                ok = outcome.is_ok(),
                duration_ms,
                "agent tool call"
            );

            request.messages.push(ChatMessage {
                role: "tool".to_string(),
                content: Some(Value::String(rendered.to_string())),
                name: Some(call.function.name),
                tool_calls: None,
                tool_call_id: Some(call.id),
            });
        }
    }

    Err(AppError::Internal(
        "agent loop exited without a completion".to_string(),
    ))
}

/// Render a finished completion as a one-shot SSE stream.
///
/// Clients that asked for `stream: true` still receive OpenAI chunks after
/// the tool loop has produced the final answer.
pub fn sse_response(completion: &ChatCompletionResponse) -> Response {
    let text = completion
        .choices
        .first()
        .map(|choice| choice.message.content_text())
        .unwrap_or_default();
    let chunk = json!({
        "id": completion.id,
        "object": "chat.completion.chunk",
        "created": completion.created,
        "model": completion.model,
        "choices": [{
            "index": 0,
            "delta": { "role": "assistant", "content": text },
            "finish_reason": "stop"
        }]
    });
    let events = vec![
        Ok::<Event, std::convert::Infallible>(Event::default().data(chunk.to_string())),
        Ok(Event::default().data("[DONE]")),
    ];
    Sse::new(stream::iter(events)).into_response()
}

/// Parse the JSON string a model puts in `function.arguments`.
fn parse_tool_arguments(raw: &str) -> Value {
    let raw = raw.trim();
    if raw.is_empty() {
        return json!({});
    }
    serde_json::from_str(raw).unwrap_or_else(|_| json!({ "input": raw }))
}

fn truncate_value(value: &Value, max_chars: usize) -> Value {
    let rendered = value.to_string();
    if rendered.chars().count() <= max_chars {
        return value.clone();
    }
    json!({
        "truncated": true,
        "preview": rendered.chars().take(max_chars).collect::<String>(),
    })
}

async fn record_invocation(
    state: &AppState,
    name: &str,
    arguments: &Value,
    outcome: &Result<Value, AppError>,
    rendered: &Value,
    duration_ms: i64,
) {
    let recorded = match outcome {
        Ok(_) => {
            memory::record_tool_invocation(
                &state.pool,
                name,
                arguments,
                Some(rendered),
                None,
                duration_ms,
            )
            .await
        }
        Err(err) => {
            memory::record_tool_invocation(
                &state.pool,
                name,
                arguments,
                None,
                Some(&err.to_string()),
                duration_ms,
            )
            .await
        }
    };
    if let Err(err) = recorded {
        tracing::warn!(error = %err, "failed to record tool invocation");
    }
}

#[cfg(test)]
mod tests {
    use super::parse_tool_arguments;
    use serde_json::json;

    #[test]
    fn empty_arguments_become_an_object() {
        assert_eq!(parse_tool_arguments("  "), json!({}));
    }

    #[test]
    fn json_arguments_are_parsed() {
        assert_eq!(
            parse_tool_arguments(r#"{"query":"rust"}"#),
            json!({"query":"rust"})
        );
    }

    #[test]
    fn plain_text_arguments_are_wrapped() {
        assert_eq!(
            parse_tool_arguments("not json"),
            json!({"input":"not json"})
        );
    }
}
