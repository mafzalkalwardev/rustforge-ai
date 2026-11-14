//! Typed queries for conversation memory, scheduled posts and code embeddings.

use serde::Serialize;
use serde_json::Value;
use sqlx::{Row, SqlitePool};

use crate::error::AppResult;

/// A conversation header for the chat list.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct SessionRow {
    pub id: String,
    pub title: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub message_count: i64,
}

/// A stored chat completion.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct RequestLogRow {
    pub id: i64,
    pub session_id: Option<String>,
    pub model: Option<String>,
    pub tier: Option<String>,
    pub route_reason: Option<String>,
    pub stream: i64,
    pub status: String,
    pub error: Option<String>,
    pub duration_ms: Option<i64>,
    pub prompt_chars: Option<i64>,
    pub completion_chars: Option<i64>,
    pub created_at: i64,
}

/// A stored tool call, trimmed for the log view.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct ToolLogRow {
    pub id: i64,
    pub tool_name: String,
    pub error: Option<String>,
    pub duration_ms: Option<i64>,
    pub created_at: i64,
}

/// A stored conversation message.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct MessageRow {
    pub id: i64,
    pub session_id: String,
    pub role: String,
    pub content: String,
    pub model: Option<String>,
    pub created_at: i64,
}

/// A scheduled social post waiting to be published.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct ScheduledPost {
    pub id: i64,
    pub platform: String,
    pub content: String,
    pub scheduled_for: i64,
    pub status: String,
    pub error: Option<String>,
}

/// Create or refresh a session row.
pub async fn upsert_session(pool: &SqlitePool, id: &str, title: Option<&str>) -> AppResult<()> {
    let now = now_ms();
    sqlx::query(
        "INSERT INTO sessions (id, title, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?3)
         ON CONFLICT (id) DO UPDATE SET updated_at = ?3, title = COALESCE(sessions.title, ?2)",
    )
    .bind(id)
    .bind(title)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// Append a message to a session, creating the session when necessary.
pub async fn append_message(
    pool: &SqlitePool,
    session_id: &str,
    role: &str,
    content: &str,
    model: Option<&str>,
) -> AppResult<i64> {
    let title = if role == "user" {
        let trimmed = content.trim();
        let short: String = trimmed.chars().take(72).collect();
        if short.is_empty() {
            None
        } else {
            Some(short)
        }
    } else {
        None
    };
    upsert_session(pool, session_id, title.as_deref()).await?;
    let result = sqlx::query(
        "INSERT INTO messages (session_id, role, content, model, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )
    .bind(session_id)
    .bind(role)
    .bind(content)
    .bind(model)
    .bind(now_ms())
    .execute(pool)
    .await?;
    Ok(result.last_insert_rowid())
}

/// Load the most recent messages of a session, oldest first.
pub async fn list_messages(
    pool: &SqlitePool,
    session_id: &str,
    limit: i64,
) -> AppResult<Vec<MessageRow>> {
    let rows = sqlx::query_as::<_, MessageRow>(
        "SELECT id, session_id, role, content, model, created_at
         FROM (
             SELECT id, session_id, role, content, model, created_at
             FROM messages
             WHERE session_id = ?1
             ORDER BY id DESC
             LIMIT ?2
         )
         ORDER BY id ASC",
    )
    .bind(session_id)
    .bind(limit.max(1))
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Recent conversations, newest first.
pub async fn list_sessions(pool: &SqlitePool, limit: i64) -> AppResult<Vec<SessionRow>> {
    let rows = sqlx::query_as::<_, SessionRow>(
        "SELECT id, title, created_at, updated_at,
                (SELECT COUNT(*) FROM messages WHERE messages.session_id = sessions.id) AS message_count
         FROM sessions
         ORDER BY updated_at DESC
         LIMIT ?1",
    )
    .bind(limit.max(1))
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Delete a conversation and its messages.
pub async fn delete_session(pool: &SqlitePool, session_id: &str) -> AppResult<()> {
    sqlx::query("DELETE FROM messages WHERE session_id = ?1")
        .bind(session_id)
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM request_logs WHERE session_id = ?1")
        .bind(session_id)
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM sessions WHERE id = ?1")
        .bind(session_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Rename a conversation. Returns false when the id does not exist.
pub async fn rename_session(pool: &SqlitePool, session_id: &str, title: &str) -> AppResult<bool> {
    let result = sqlx::query("UPDATE sessions SET title = ?2, updated_at = ?3 WHERE id = ?1")
        .bind(session_id)
        .bind(title)
        .bind(now_ms())
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

/// Fields written for one chat completion.
pub struct NewRequestLog<'a> {
    pub session_id: &'a str,
    pub model: &'a str,
    pub tier: &'a str,
    pub route_reason: &'a str,
    pub stream: bool,
    pub status: &'a str,
    pub error: Option<&'a str>,
    pub duration_ms: i64,
    pub prompt_chars: i64,
    pub completion_chars: i64,
}

/// Record one chat completion.
pub async fn insert_request_log(pool: &SqlitePool, log: &NewRequestLog<'_>) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO request_logs (
            session_id, model, tier, route_reason, stream, status, error,
            duration_ms, prompt_chars, completion_chars, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
    )
    .bind(log.session_id)
    .bind(log.model)
    .bind(log.tier)
    .bind(log.route_reason)
    .bind(if log.stream { 1 } else { 0 })
    .bind(log.status)
    .bind(log.error)
    .bind(log.duration_ms)
    .bind(log.prompt_chars)
    .bind(log.completion_chars)
    .bind(now_ms())
    .execute(pool)
    .await?;
    Ok(())
}

/// Recent chat logs, optionally limited to one conversation.
pub async fn list_request_logs(
    pool: &SqlitePool,
    session_id: Option<&str>,
    limit: i64,
) -> AppResult<Vec<RequestLogRow>> {
    let rows = match session_id {
        Some(session_id) => {
            sqlx::query_as::<_, RequestLogRow>(
                "SELECT id, session_id, model, tier, route_reason, stream, status, error,
                        duration_ms, prompt_chars, completion_chars, created_at
                 FROM request_logs
                 WHERE session_id = ?1
                 ORDER BY id DESC
                 LIMIT ?2",
            )
            .bind(session_id)
            .bind(limit.max(1))
            .fetch_all(pool)
            .await?
        }
        None => {
            sqlx::query_as::<_, RequestLogRow>(
                "SELECT id, session_id, model, tier, route_reason, stream, status, error,
                        duration_ms, prompt_chars, completion_chars, created_at
                 FROM request_logs
                 ORDER BY id DESC
                 LIMIT ?1",
            )
            .bind(limit.max(1))
            .fetch_all(pool)
            .await?
        }
    };
    Ok(rows)
}

/// Recent tool calls.
pub async fn list_tool_logs(pool: &SqlitePool, limit: i64) -> AppResult<Vec<ToolLogRow>> {
    let rows = sqlx::query_as::<_, ToolLogRow>(
        "SELECT id, tool_name, error, duration_ms, created_at
         FROM tool_invocations
         ORDER BY id DESC
         LIMIT ?1",
    )
    .bind(limit.max(1))
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Search saved messages and stored notes for a phrase.
pub async fn search_memory(pool: &SqlitePool, pattern: &str, limit: i64) -> AppResult<Vec<Value>> {
    let limit = limit.clamp(1, 20);
    let mut hits = Vec::new();

    let messages = sqlx::query(
        "SELECT session_id, role, content, created_at
         FROM messages
         WHERE content LIKE ?1 ESCAPE '\\'
         ORDER BY id DESC
         LIMIT ?2",
    )
    .bind(pattern)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    for row in messages {
        hits.push(serde_json::json!({
            "kind": "message",
            "session_id": row.try_get::<String, _>("session_id").unwrap_or_default(),
            "role": row.try_get::<String, _>("role").unwrap_or_default(),
            "snippet": snippet(&row.try_get::<String, _>("content").unwrap_or_default()),
            "created_at": row.try_get::<i64, _>("created_at").unwrap_or_default(),
        }));
    }

    let notes = sqlx::query(
        "SELECT path, symbol, content, created_at
         FROM code_embeddings
         WHERE content LIKE ?1 ESCAPE '\\' OR path LIKE ?1 ESCAPE '\\' OR IFNULL(symbol, '') LIKE ?1 ESCAPE '\\'
         ORDER BY id DESC
         LIMIT ?2",
    )
    .bind(pattern)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    for row in notes {
        hits.push(serde_json::json!({
            "kind": "note",
            "path": row.try_get::<String, _>("path").unwrap_or_default(),
            "symbol": row.try_get::<Option<String>, _>("symbol").unwrap_or_default(),
            "snippet": snippet(&row.try_get::<String, _>("content").unwrap_or_default()),
            "created_at": row.try_get::<i64, _>("created_at").unwrap_or_default(),
        }));
    }

    Ok(hits)
}

fn snippet(text: &str) -> String {
    let compact = text.split_whitespace().collect::<Vec<_>>().join(" ");
    compact.chars().take(240).collect()
}

/// Count the messages stored for a session.
pub async fn count_messages(pool: &SqlitePool, session_id: &str) -> AppResult<i64> {
    let row = sqlx::query("SELECT COUNT(*) AS total FROM messages WHERE session_id = ?1")
        .bind(session_id)
        .fetch_one(pool)
        .await?;
    Ok(row.try_get::<i64, _>("total").unwrap_or_default())
}

/// Queue a social post for later publication.
pub async fn create_scheduled_post(
    pool: &SqlitePool,
    platform: &str,
    content: &str,
    scheduled_for: i64,
) -> AppResult<i64> {
    let now = now_ms();
    let result = sqlx::query(
        "INSERT INTO scheduled_posts (platform, content, scheduled_for, status, created_at, updated_at)
         VALUES (?1, ?2, ?3, 'pending', ?4, ?4)",
    )
    .bind(platform)
    .bind(content)
    .bind(scheduled_for)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(result.last_insert_rowid())
}

/// Fetch all posts that are due at or before `now`.
pub async fn due_posts(pool: &SqlitePool, now: i64) -> AppResult<Vec<ScheduledPost>> {
    let rows = sqlx::query_as::<_, ScheduledPost>(
        "SELECT id, platform, content, scheduled_for, status, error
         FROM scheduled_posts
         WHERE status = 'pending' AND scheduled_for <= ?1
         ORDER BY scheduled_for ASC",
    )
    .bind(now)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Mark a scheduled post as published.
pub async fn mark_post_published(pool: &SqlitePool, id: i64) -> AppResult<()> {
    sqlx::query("UPDATE scheduled_posts SET status = 'published', error = NULL, updated_at = ?2 WHERE id = ?1")
        .bind(id)
        .bind(now_ms())
        .execute(pool)
        .await?;
    Ok(())
}

/// Mark a scheduled post as failed, keeping the error message for diagnostics.
pub async fn mark_post_failed(pool: &SqlitePool, id: i64, error: &str) -> AppResult<()> {
    sqlx::query(
        "UPDATE scheduled_posts SET status = 'failed', error = ?2, updated_at = ?3 WHERE id = ?1",
    )
    .bind(id)
    .bind(error)
    .bind(now_ms())
    .execute(pool)
    .await?;
    Ok(())
}

/// List pending posts, useful for the CLI and for diagnostics.
pub async fn list_scheduled_posts(pool: &SqlitePool, limit: i64) -> AppResult<Vec<ScheduledPost>> {
    let rows = sqlx::query_as::<_, ScheduledPost>(
        "SELECT id, platform, content, scheduled_for, status, error
         FROM scheduled_posts
         ORDER BY scheduled_for DESC
         LIMIT ?1",
    )
    .bind(limit.max(1))
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Store a code chunk that was extracted by the tree-sitter slicer.
pub async fn record_embedding(
    pool: &SqlitePool,
    session_id: Option<&str>,
    repo: Option<&str>,
    path: &str,
    symbol: Option<&str>,
    content: &str,
    checksum: Option<&str>,
) -> AppResult<i64> {
    let result = sqlx::query(
        "INSERT INTO code_embeddings (session_id, repo, path, symbol, content, checksum, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )
    .bind(session_id)
    .bind(repo)
    .bind(path)
    .bind(symbol)
    .bind(content)
    .bind(checksum)
    .bind(now_ms())
    .execute(pool)
    .await?;
    Ok(result.last_insert_rowid())
}

/// Log a tool invocation for auditing.
pub async fn record_tool_invocation(
    pool: &SqlitePool,
    tool_name: &str,
    arguments: &Value,
    result: Option<&Value>,
    error: Option<&str>,
    duration_ms: i64,
) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO tool_invocations (tool_name, arguments, result, error, duration_ms, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )
    .bind(tool_name)
    .bind(arguments.to_string())
    .bind(result.map(|value| value.to_string()))
    .bind(error)
    .bind(duration_ms)
    .bind(now_ms())
    .execute(pool)
    .await?;
    Ok(())
}

/// A row of the system memory table.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct SystemMemoryRow {
    pub key: String,
    pub value: String,
    pub category: String,
    pub updated_at: i64,
}

/// Insert or refresh a system memory entry.
pub async fn upsert_system_memory(
    pool: &SqlitePool,
    key: &str,
    value: &str,
    category: &str,
) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO system_memory (key, value, category, updated_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (key) DO UPDATE SET
             value = excluded.value,
             category = excluded.category,
             updated_at = excluded.updated_at",
    )
    .bind(key)
    .bind(value)
    .bind(category)
    .bind(now_ms())
    .execute(pool)
    .await?;
    Ok(())
}

/// Read a single system memory value.
pub async fn get_system_memory(pool: &SqlitePool, key: &str) -> AppResult<Option<String>> {
    let row: Option<(String,)> = sqlx::query_as("SELECT value FROM system_memory WHERE key = ?1")
        .bind(key)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|value| value.0))
}

/// List the system memory entries, optionally filtered by category.
pub async fn list_system_memory(
    pool: &SqlitePool,
    category: Option<&str>,
) -> AppResult<Vec<SystemMemoryRow>> {
    let rows = match category {
        Some(category) => {
            sqlx::query_as::<_, SystemMemoryRow>(
                "SELECT key, value, category, updated_at FROM system_memory
                 WHERE category = ?1 ORDER BY key ASC",
            )
            .bind(category)
            .fetch_all(pool)
            .await?
        }
        None => {
            sqlx::query_as::<_, SystemMemoryRow>(
                "SELECT key, value, category, updated_at FROM system_memory ORDER BY key ASC",
            )
            .fetch_all(pool)
            .await?
        }
    };
    Ok(rows)
}

/// Current unix timestamp in milliseconds.
pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
