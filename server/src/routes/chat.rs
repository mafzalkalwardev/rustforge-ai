//! `POST /v1/chat/completions` - the OpenAI compatible entry point.

use std::convert::Infallible;
use std::pin::Pin;

use axum::extract::{Json, Path, State};
use axum::http::header::CONTENT_TYPE;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use futures_util::stream::Stream;
use futures_util::StreamExt;

use crate::db::memory;
use crate::db::seed;
use crate::error::AppError;
use crate::models::ChatCompletionRequest;
use crate::routing;
use crate::state::SharedState;

/// Boxed SSE stream type used by the chat handler.
type SseStream = Pin<Box<dyn Stream<Item = Result<Event, Infallible>> + Send>>;

/// Handle an OpenAI compatible chat completion request.
pub async fn chat_completions(
    State(state): State<SharedState>,
    mut request: Json<ChatCompletionRequest>,
) -> Result<Response, AppError> {
    if request.messages.is_empty() {
        return Err(AppError::BadRequest(
            "'messages' must contain at least one message".to_string(),
        ));
    }

    let decision = routing::decide(&request, &state.config);
    request.model = Some(decision.model.clone());

    // Teach the agent who created it and which ecosystem it belongs to.
    // The prompt is read from the seeded system memory table; requests that
    // already carry a system message are left untouched.
    if !request
        .messages
        .iter()
        .any(|message| message.role == "system")
    {
        let identity = seed::agent_identity_prompt(&state.pool).await;
        if !identity.trim().is_empty() {
            request
                .messages
                .insert(0, crate::models::ChatMessage::text("system", identity));
        }
    }

    let session_id = request
        .session_id
        .clone()
        .unwrap_or_else(|| format!("sess-{}", uuid::Uuid::new_v4().simple()));

    if let Some(last_user_message) = request
        .messages
        .iter()
        .rev()
        .find(|message| message.role == "user")
    {
        if let Err(err) = memory::append_message(
            &state.pool,
            &session_id,
            "user",
            &last_user_message.content_text(),
            None,
        )
        .await
        {
            tracing::warn!(error = %err, "failed to persist user message");
        }
    }

    tracing::info!(
        model = %decision.model,
        tier = decision.tier.as_str(),
        estimated_tokens = decision.estimated_tokens,
        stream = request.stream,
        reason = %decision.reason,
        "routing chat completion"
    );

    if request.stream {
        let upstream = state.llama.chat_stream(&request).await?;
        return Ok(sse_from_upstream(upstream).into_response());
    }

    let mut completion = state.llama.chat(&request).await?;
    completion.model = decision.model.clone();

    if let Some(choice) = completion.choices.first() {
        if let Err(err) = memory::append_message(
            &state.pool,
            &session_id,
            "assistant",
            &choice.message.content_text(),
            Some(&decision.model),
        )
        .await
        {
            tracing::warn!(error = %err, "failed to persist assistant message");
        }
    }

    Ok(Json(completion).into_response())
}

/// List the stored messages of a session.
pub async fn session_messages(
    State(state): State<SharedState>,
    Path(session_id): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    let messages = memory::list_messages(&state.pool, &session_id, 200).await?;
    let total = memory::count_messages(&state.pool, &session_id).await?;

    Ok(Json(serde_json::json!({
        "session_id": session_id,
        "total": total,
        "messages": messages,
    })))
}

/// Re-frame the upstream response as a Server-Sent Events stream.
///
/// The upstream already speaks the OpenAI wire format, so the frames are
/// forwarded verbatim; only the framing is rebuilt to guarantee that every
/// event carries exactly one complete JSON payload.
fn sse_from_upstream(
    response: reqwest::Response,
) -> Sse<impl Stream<Item = Result<Event, Infallible>> + Send> {
    let is_event_stream = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.contains("text/event-stream"))
        .unwrap_or(false);

    if !is_event_stream {
        let fallback = async move {
            let event = match response.bytes().await {
                Ok(bytes) => Event::default().data(String::from_utf8_lossy(&bytes)),
                Err(err) => {
                    Event::default().data(format!("{{\"error\":\"upstream read failed: {err}\"}}"))
                }
            };
            Ok::<Event, Infallible>(event)
        };
        let stream: SseStream = Box::pin(futures_util::stream::once(fallback));
        return Sse::new(stream).keep_alive(KeepAlive::default());
    }

    let upstream: Pin<Box<dyn Stream<Item = reqwest::Result<Bytes>> + Send>> =
        Box::pin(response.bytes_stream());

    let stream = futures_util::stream::unfold(
        (Vec::<u8>::new(), upstream, false),
        |(mut buffer, mut upstream, finished)| async move {
            if finished {
                return None;
            }
            loop {
                while let Some(index) = buffer.iter().position(|byte| *byte == b'\n') {
                    let mut line: Vec<u8> = buffer.drain(..=index).collect();
                    line.pop();
                    if line.last() == Some(&b'\r') {
                        line.pop();
                    }
                    if line.is_empty() {
                        continue;
                    }
                    let text = String::from_utf8_lossy(&line).to_string();
                    let Some(payload) = text.strip_prefix("data:") else {
                        continue;
                    };
                    let payload = payload.trim_start().to_string();
                    if payload == "[DONE]" {
                        return Some((
                            Ok(Event::default().data("[DONE]")),
                            (buffer, upstream, true),
                        ));
                    }
                    return Some((
                        Ok(Event::default().data(payload)),
                        (buffer, upstream, false),
                    ));
                }

                match upstream.next().await {
                    Some(Ok(chunk)) => buffer.extend_from_slice(&chunk),
                    Some(Err(err)) => {
                        let message = format!("{{\"error\":\"upstream stream error: {err}\"}}");
                        return Some((
                            Ok(Event::default().data(message)),
                            (buffer, upstream, true),
                        ));
                    }
                    None => {
                        if !buffer.is_empty() {
                            let text = String::from_utf8_lossy(&buffer).to_string();
                            buffer.clear();
                            return Some((
                                Ok(Event::default().data(text)),
                                (buffer, upstream, true),
                            ));
                        }
                        return Some((
                            Ok(Event::default().data("[DONE]")),
                            (buffer, upstream, true),
                        ));
                    }
                }
            }
        },
    );

    let stream: SseStream = Box::pin(stream);
    Sse::new(stream).keep_alive(KeepAlive::default())
}
