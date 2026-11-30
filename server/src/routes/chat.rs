//! `POST /v1/chat/completions` - the OpenAI compatible entry point.

use std::convert::Infallible;
use std::pin::Pin;
use std::time::Instant;

use axum::extract::{Json, Path, Query, State};
use axum::http::header::CONTENT_TYPE;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use futures_util::stream::Stream;
use futures_util::StreamExt;

use crate::agent;
use crate::db::memory;
use crate::error::AppError;
use crate::models::{ChatCompletionRequest, ChatCompletionResponse};
use crate::preview;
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

    recall_history(&state, &mut request).await;

    let decision = routing::decide(&request, &state.config);
    request.model = Some(decision.model.clone());

    // A short system prompt keeps ordinary replies fast. Clients that already
    // sent a system message are left untouched.
    if !request
        .messages
        .iter()
        .any(|message| message.role == "system")
    {
        request.messages.insert(
            0,
            crate::models::ChatMessage::text("system", rustforge_identity::chat_system_prompt()),
        );
    }

    let desktop_client = request
        .tags
        .iter()
        .any(|tag| tag.eq_ignore_ascii_case("desktop"));
    let site_brief = if desktop_client {
        None
    } else {
        request
            .messages
            .iter()
            .rev()
            .find(|message| message.role == "user")
            .map(|message| message.content_text())
            .filter(|text| preview::wants_site(text))
    };
    if site_brief.is_some() {
        instruct_site(&mut request);
    }

    let started = Instant::now();
    let prompt_chars = request
        .messages
        .iter()
        .map(|message| message.content_text().chars().count() as i64)
        .sum();
    let session_id = request
        .session_id
        .clone()
        .unwrap_or_else(|| format!("sess-{}", uuid::Uuid::new_v4().simple()));
    let log = LogContext {
        session_id: session_id.clone(),
        model: decision.model.clone(),
        tier: decision.tier.as_str().to_string(),
        reason: decision.reason.clone(),
        prompt_chars,
        started,
    };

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

    if agent::should_execute(&state, &request) {
        let stream = request.stream;
        let completion = match agent::run_loop(&state, request.0.clone()).await {
            Ok(completion) => completion,
            Err(err) => {
                let message = err.to_string();
                write_chat_log(&state, log.entry(stream, "error", Some(message), 0)).await;
                return Err(err);
            }
        };
        let mut completion = completion;
        if let Some(brief) = &site_brief {
            publish_site(&state.config.sites_dir, brief, &mut completion).await;
        }
        let completion_chars = completion
            .choices
            .first()
            .map(|choice| choice.message.content_text().chars().count() as i64)
            .unwrap_or(0);
        write_chat_log(&state, log.entry(stream, "ok", None, completion_chars)).await;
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
        if stream {
            return Ok(agent::sse_response(&completion));
        }
        return Ok(Json(completion).into_response());
    }

    if site_brief.is_some() {
        let brief = site_brief.clone().unwrap_or_default();
        let mut completion = match state.llama.chat(&request).await {
            Ok(completion) => completion,
            Err(err) => {
                let message = err.to_string();
                write_chat_log(&state, log.entry(request.stream, "error", Some(message), 0)).await;
                return Err(err);
            }
        };
        completion.model = decision.model.clone();
        publish_site(&state.config.sites_dir, &brief, &mut completion).await;
        let completion_chars = completion
            .choices
            .first()
            .map(|choice| choice.message.content_text().chars().count() as i64)
            .unwrap_or(0);
        write_chat_log(
            &state,
            log.entry(request.stream, "ok", None, completion_chars),
        )
        .await;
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
        if request.stream {
            return Ok(agent::sse_response(&completion));
        }
        return Ok(Json(completion).into_response());
    }

    if request.stream {
        let upstream = match state.llama.chat_stream(&request).await {
            Ok(upstream) => upstream,
            Err(err) => {
                let message = err.to_string();
                write_chat_log(&state, log.entry(true, "error", Some(message), 0)).await;
                return Err(err);
            }
        };
        return Ok(sse_from_upstream(upstream, state, log).into_response());
    }

    let mut completion = match state.llama.chat(&request).await {
        Ok(completion) => completion,
        Err(err) => {
            let message = err.to_string();
            write_chat_log(&state, log.entry(false, "error", Some(message), 0)).await;
            return Err(err);
        }
    };
    completion.model = decision.model.clone();
    let completion_chars = completion
        .choices
        .first()
        .map(|choice| choice.message.content_text().chars().count() as i64)
        .unwrap_or(0);
    write_chat_log(&state, log.entry(false, "ok", None, completion_chars)).await;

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

fn instruct_site(request: &mut ChatCompletionRequest) {
    if let Some(message) = request
        .messages
        .iter_mut()
        .find(|message| message.role == "system")
    {
        let current = message.content_text();
        message.content = Some(serde_json::Value::String(format!(
            "{current}\n\n{}",
            preview::SITE_INSTRUCTION
        )));
        return;
    }
    request.messages.insert(
        0,
        crate::models::ChatMessage::text("system", preview::SITE_INSTRUCTION),
    );
}

async fn publish_site(
    root: &std::path::Path,
    brief: &str,
    completion: &mut ChatCompletionResponse,
) {
    let reply = completion
        .choices
        .first()
        .map(|choice| choice.message.content_text())
        .unwrap_or_default();
    let published = preview::publish(root, brief, &reply).await;
    if let Some(choice) = completion.choices.first_mut() {
        choice.message.content = Some(serde_json::Value::String(published));
    }
}

/// List recent conversations.
pub async fn list_sessions(
    State(state): State<SharedState>,
) -> Result<Json<serde_json::Value>, AppError> {
    let sessions = memory::list_sessions(&state.pool, 50).await?;
    Ok(Json(serde_json::json!({
        "count": sessions.len(),
        "sessions": sessions,
    })))
}

/// Rename a conversation.
pub async fn rename_session(
    State(state): State<SharedState>,
    Path(session_id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, AppError> {
    let title = body
        .get("title")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .ok_or_else(|| AppError::BadRequest("title is required".to_string()))?;
    let updated = memory::rename_session(&state.pool, &session_id, title).await?;
    if !updated {
        return Err(AppError::NotFound(format!("session '{session_id}'")));
    }
    Ok(Json(serde_json::json!({
        "id": session_id,
        "title": title,
    })))
}

/// Recent chat and tool logs.
pub async fn list_logs(
    State(state): State<SharedState>,
    Query(query): Query<LogQuery>,
) -> Result<Json<serde_json::Value>, AppError> {
    let limit = query.limit.unwrap_or(40).clamp(1, 200);
    let session_id = query
        .session_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let requests = memory::list_request_logs(&state.pool, session_id, limit).await?;
    let tools = memory::list_tool_logs(&state.pool, limit).await?;
    Ok(Json(serde_json::json!({
        "requests": requests,
        "tools": tools,
    })))
}

/// Query string for `GET /v1/logs`.
#[derive(Debug, serde::Deserialize)]
pub struct LogQuery {
    pub session_id: Option<String>,
    pub limit: Option<i64>,
}

/// Delete a conversation.
pub async fn delete_session(
    State(state): State<SharedState>,
    Path(session_id): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    memory::delete_session(&state.pool, &session_id).await?;
    Ok(Json(serde_json::json!({ "deleted": session_id })))
}

/// When the client sends only the new user turn, prepend the saved thread.
async fn recall_history(state: &SharedState, request: &mut Json<ChatCompletionRequest>) {
    let turns = request
        .messages
        .iter()
        .filter(|message| message.role == "user" || message.role == "assistant")
        .count();
    if turns != 1 {
        return;
    }
    let Some(session_id) = request.session_id.clone() else {
        return;
    };
    let Ok(prior) = memory::list_messages(&state.pool, &session_id, 20).await else {
        return;
    };
    if prior.is_empty() {
        return;
    }

    let current = request
        .messages
        .iter()
        .rev()
        .find(|message| message.role == "user")
        .map(|message| message.content_text())
        .unwrap_or_default();

    let mut older = prior;
    if older
        .last()
        .is_some_and(|row| row.role == "user" && row.content == current)
    {
        older.pop();
    }
    if older.is_empty() {
        return;
    }

    let mut budget = 12_000usize;
    let mut recalled = Vec::new();
    for row in older.into_iter().rev() {
        let len = row.content.chars().count();
        if len > budget {
            break;
        }
        budget -= len;
        recalled.push(crate::models::ChatMessage::text(row.role, row.content));
    }
    recalled.reverse();

    let insert_at = request
        .messages
        .iter()
        .position(|message| message.role != "system")
        .unwrap_or(request.messages.len());
    for (offset, message) in recalled.into_iter().enumerate() {
        request.messages.insert(insert_at + offset, message);
    }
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
    state: SharedState,
    log: LogContext,
) -> Sse<impl Stream<Item = Result<Event, Infallible>> + Send> {
    let LogContext {
        session_id,
        model,
        tier,
        reason,
        prompt_chars,
        started,
    } = log;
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
        (
            Vec::<u8>::new(),
            upstream,
            false,
            String::new(),
            state,
            session_id,
            model,
            tier,
            reason,
            prompt_chars,
            started,
            false,
        ),
        |(
            mut buffer,
            mut upstream,
            finished,
            mut collected,
            state,
            session_id,
            model,
            tier,
            reason,
            prompt_chars,
            started,
            saved,
        )| async move {
            if finished {
                return None;
            }
            let finish = |buffer,
                          upstream,
                          collected: String,
                          state: SharedState,
                          session_id: String,
                          model: String,
                          tier: String,
                          reason: String,
                          prompt_chars: i64,
                          started: Instant,
                          saved: bool,
                          status: &'static str,
                          error: Option<String>| {
                if !saved {
                    persist_reply(&state, &session_id, &model, &collected);
                    let completion_chars = collected.chars().count() as i64;
                    let state_for_log = state.clone();
                    let entry = ChatLog {
                        session_id: session_id.clone(),
                        model: model.clone(),
                        tier: tier.clone(),
                        reason: reason.clone(),
                        stream: true,
                        status: status.to_string(),
                        error,
                        started,
                        prompt_chars,
                        completion_chars,
                    };
                    tokio::spawn(async move {
                        write_chat_log(&state_for_log, entry).await;
                    });
                }
                (
                    buffer,
                    upstream,
                    true,
                    collected,
                    state,
                    session_id,
                    model,
                    tier,
                    reason,
                    prompt_chars,
                    started,
                    true,
                )
            };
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
                        let next = finish(
                            buffer,
                            upstream,
                            collected,
                            state,
                            session_id,
                            model,
                            tier,
                            reason,
                            prompt_chars,
                            started,
                            saved,
                            "ok",
                            None,
                        );
                        return Some((Ok(Event::default().data("[DONE]")), next));
                    }
                    capture_delta(&payload, &mut collected);
                    return Some((
                        Ok(Event::default().data(payload)),
                        (
                            buffer,
                            upstream,
                            false,
                            collected,
                            state,
                            session_id,
                            model,
                            tier,
                            reason,
                            prompt_chars,
                            started,
                            saved,
                        ),
                    ));
                }

                match upstream.next().await {
                    Some(Ok(chunk)) => buffer.extend_from_slice(&chunk),
                    Some(Err(err)) => {
                        let detail = err.to_string();
                        let message = format!("{{\"error\":\"upstream stream error: {detail}\"}}");
                        let next = finish(
                            buffer,
                            upstream,
                            collected,
                            state,
                            session_id,
                            model,
                            tier,
                            reason,
                            prompt_chars,
                            started,
                            saved,
                            "error",
                            Some(detail),
                        );
                        return Some((Ok(Event::default().data(message)), next));
                    }
                    None => {
                        if !buffer.is_empty() {
                            let text = String::from_utf8_lossy(&buffer).to_string();
                            buffer.clear();
                            capture_delta(&text, &mut collected);
                            let next = finish(
                                buffer,
                                upstream,
                                collected,
                                state,
                                session_id,
                                model,
                                tier,
                                reason,
                                prompt_chars,
                                started,
                                saved,
                                "ok",
                                None,
                            );
                            return Some((Ok(Event::default().data(text)), next));
                        }
                        let next = finish(
                            buffer,
                            upstream,
                            collected,
                            state,
                            session_id,
                            model,
                            tier,
                            reason,
                            prompt_chars,
                            started,
                            saved,
                            "ok",
                            None,
                        );
                        return Some((Ok(Event::default().data("[DONE]")), next));
                    }
                }
            }
        },
    );

    let stream: SseStream = Box::pin(stream);
    Sse::new(stream).keep_alive(KeepAlive::default())
}

fn capture_delta(payload: &str, collected: &mut String) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(payload) else {
        return;
    };
    let Some(choice) = value
        .get("choices")
        .and_then(serde_json::Value::as_array)
        .and_then(|choices| choices.first())
    else {
        return;
    };
    if let Some(text) = choice
        .pointer("/delta/content")
        .and_then(serde_json::Value::as_str)
    {
        collected.push_str(text);
    } else if let Some(text) = choice
        .pointer("/message/content")
        .and_then(serde_json::Value::as_str)
    {
        collected.push_str(text);
    }
}

struct LogContext {
    session_id: String,
    model: String,
    tier: String,
    reason: String,
    prompt_chars: i64,
    started: Instant,
}

struct ChatLog {
    session_id: String,
    model: String,
    tier: String,
    reason: String,
    stream: bool,
    status: String,
    error: Option<String>,
    started: Instant,
    prompt_chars: i64,
    completion_chars: i64,
}

impl LogContext {
    fn entry(
        &self,
        stream: bool,
        status: &str,
        error: Option<String>,
        completion_chars: i64,
    ) -> ChatLog {
        ChatLog {
            session_id: self.session_id.clone(),
            model: self.model.clone(),
            tier: self.tier.clone(),
            reason: self.reason.clone(),
            stream,
            status: status.to_string(),
            error,
            started: self.started,
            prompt_chars: self.prompt_chars,
            completion_chars,
        }
    }
}

async fn write_chat_log(state: &SharedState, entry: ChatLog) {
    let saved = memory::insert_request_log(
        &state.pool,
        &memory::NewRequestLog {
            session_id: &entry.session_id,
            model: &entry.model,
            tier: &entry.tier,
            route_reason: &entry.reason,
            stream: entry.stream,
            status: &entry.status,
            error: entry.error.as_deref(),
            duration_ms: entry.started.elapsed().as_millis() as i64,
            prompt_chars: entry.prompt_chars,
            completion_chars: entry.completion_chars,
        },
    )
    .await;
    if let Err(err) = saved {
        tracing::warn!(error = %err, "failed to write the request log");
    }
}

fn persist_reply(state: &SharedState, session_id: &str, model: &str, text: &str) {
    if text.trim().is_empty() {
        return;
    }
    let pool = state.pool.clone();
    let session_id = session_id.to_string();
    let model = model.to_string();
    let text = text.to_string();
    tokio::spawn(async move {
        if let Err(err) =
            memory::append_message(&pool, &session_id, "assistant", &text, Some(&model)).await
        {
            tracing::warn!(error = %err, "failed to persist streamed reply");
        }
    });
}
