//! Typed queries for conversation memory, scheduled posts and code embeddings.

use serde::Serialize;
use serde_json::Value;
use sqlx::{Row, SqlitePool};

use crate::error::AppResult;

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
         ON CONFLICT (id) DO UPDATE SET updated_at = ?3, title = COALESCE(?2, sessions.title)",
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
    upsert_session(pool, session_id, None).await?;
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
