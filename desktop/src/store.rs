//! Local memory, chat, and settings. Nothing here is sent to the VPS except
//! the chat text the user chooses to send.

use std::path::Path;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{sqlite::SqlitePoolOptions, Row, SqlitePool};

#[derive(Clone)]
pub struct Store {
    pool: SqlitePool,
}

#[derive(Debug, Serialize)]
pub struct Note {
    pub id: i64,
    pub title: String,
    pub body: String,
    pub created_at: i64,
}

#[derive(Debug, Serialize)]
pub struct ChatLine {
    pub id: i64,
    pub role: String,
    pub content: String,
    pub created_at: i64,
}

#[derive(Debug, Serialize)]
pub struct Chat {
    pub id: i64,
    pub title: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Connectors {
    #[serde(default)]
    pub github_token: String,
    #[serde(default)]
    pub github_repo: String,
    #[serde(default)]
    pub x_token: String,
    #[serde(default)]
    pub linkedin_token: String,
    #[serde(default)]
    pub linkedin_author: String,
    #[serde(default)]
    pub hashnode_token: String,
    #[serde(default)]
    pub hashnode_publication: String,
    #[serde(default)]
    pub devto_key: String,
    #[serde(default)]
    pub reddit_client_id: String,
    #[serde(default)]
    pub reddit_client_secret: String,
    #[serde(default)]
    pub reddit_username: String,
    #[serde(default)]
    pub reddit_password: String,
    #[serde(default)]
    pub telegram_token: String,
    #[serde(default)]
    pub telegram_chat: String,
    #[serde(default)]
    pub discord_webhook: String,
    #[serde(default)]
    pub mastodon_instance: String,
    #[serde(default)]
    pub mastodon_token: String,
}

impl Store {
    pub async fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let rendered = path.to_string_lossy().replace('\\', "/");
        let url = format!("sqlite:///{rendered}?mode=rwc");
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect(&url)
            .await?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            )",
        )
        .execute(&pool)
        .await?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS notes (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                body TEXT NOT NULL,
                created_at INTEGER NOT NULL
            )",
        )
        .execute(&pool)
        .await?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS messages (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                role TEXT NOT NULL,
                content TEXT NOT NULL,
                created_at INTEGER NOT NULL
            )",
        )
        .execute(&pool)
        .await?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS chats (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                created_at INTEGER NOT NULL
            )",
        )
        .execute(&pool)
        .await?;
        let has_chat = sqlx::query("PRAGMA table_info(messages)")
            .fetch_all(&pool)
            .await?
            .into_iter()
            .any(|row| row.get::<String, _>("name") == "chat_id");
        if !has_chat {
            sqlx::query("ALTER TABLE messages ADD COLUMN chat_id INTEGER NOT NULL DEFAULT 0")
                .execute(&pool)
                .await?;
        }
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS checkpoints (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                chat_id INTEGER NOT NULL,
                path TEXT NOT NULL,
                before TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                undone INTEGER NOT NULL DEFAULT 0
            )",
        )
        .execute(&pool)
        .await?;
        let store = Self { pool };
        store.ensure_chat().await?;
        Ok(store)
    }

    pub async fn get(&self, key: &str) -> Result<Option<String>> {
        let row = sqlx::query("SELECT value FROM settings WHERE key = ?1")
            .bind(key)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|row| row.get("value")))
    }

    pub async fn set(&self, key: &str, value: &str) -> Result<()> {
        sqlx::query(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )
        .bind(key)
        .bind(value)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn connectors(&self) -> Result<Connectors> {
        let raw = self.get("connectors").await?.unwrap_or_else(|| "{}".into());
        Ok(serde_json::from_str(&raw).unwrap_or_default())
    }

    pub async fn save_connectors(&self, value: &Connectors) -> Result<()> {
        self.set("connectors", &serde_json::to_string(value)?).await
    }

    /// Merge a partial update. Blank strings leave the stored secret alone.
    pub async fn merge_connectors(&self, patch: &Value) -> Result<Connectors> {
        let mut current = self.connectors().await?;
        let mut raw = serde_json::to_value(&current)?;
        if let Some(object) = patch.as_object() {
            if let Some(target) = raw.as_object_mut() {
                for (key, value) in object {
                    let text = value.as_str().unwrap_or("").trim();
                    if text.is_empty() {
                        continue;
                    }
                    target.insert(key.clone(), Value::String(text.to_string()));
                }
            }
        }
        current = serde_json::from_value(raw).unwrap_or_default();
        self.save_connectors(&current).await?;
        Ok(current)
    }

    pub async fn notes(&self) -> Result<Vec<Note>> {
        let rows =
            sqlx::query("SELECT id, title, body, created_at FROM notes ORDER BY id DESC LIMIT 100")
                .fetch_all(&self.pool)
                .await?;
        Ok(rows
            .into_iter()
            .map(|row| Note {
                id: row.get("id"),
                title: row.get("title"),
                body: row.get("body"),
                created_at: row.get("created_at"),
            })
            .collect())
    }

    pub async fn add_note(&self, title: &str, body: &str) -> Result<i64> {
        let now = chrono_ms();
        let result = sqlx::query("INSERT INTO notes (title, body, created_at) VALUES (?1, ?2, ?3)")
            .bind(title)
            .bind(body)
            .bind(now)
            .execute(&self.pool)
            .await?;
        Ok(result.last_insert_rowid())
    }

    pub async fn delete_note(&self, id: i64) -> Result<()> {
        sqlx::query("DELETE FROM notes WHERE id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn search_notes(&self, query: &str) -> Result<Vec<Note>> {
        let like = format!("%{}%", query.replace('%', ""));
        let rows = sqlx::query(
            "SELECT id, title, body, created_at FROM notes
             WHERE title LIKE ?1 OR body LIKE ?1
             ORDER BY id DESC LIMIT 20",
        )
        .bind(like)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| Note {
                id: row.get("id"),
                title: row.get("title"),
                body: row.get("body"),
                created_at: row.get("created_at"),
            })
            .collect())
    }

    pub async fn ensure_chat(&self) -> Result<i64> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM chats")
            .fetch_one(&self.pool)
            .await?;
        if count == 0 {
            let id = self.create_chat("Chat").await?;
            sqlx::query("UPDATE messages SET chat_id = ?1 WHERE chat_id = 0")
                .bind(id)
                .execute(&self.pool)
                .await?;
            if let Some(row) = sqlx::query(
                "SELECT content FROM messages WHERE chat_id = ?1 AND role = 'user' ORDER BY id ASC LIMIT 1",
            )
            .bind(id)
            .fetch_optional(&self.pool)
            .await?
            {
                let content: String = row.get("content");
                let title: String = content.chars().filter(|ch| *ch != '\n').take(48).collect();
                if !title.trim().is_empty() {
                    sqlx::query("UPDATE chats SET title = ?1 WHERE id = ?2")
                        .bind(title.trim())
                        .bind(id)
                        .execute(&self.pool)
                        .await?;
                }
            }
            return Ok(id);
        }
        self.active_chat().await
    }

    pub async fn chats(&self) -> Result<Vec<Chat>> {
        let rows = sqlx::query("SELECT id, title, created_at FROM chats ORDER BY id DESC LIMIT 40")
            .fetch_all(&self.pool)
            .await?;
        Ok(rows
            .into_iter()
            .map(|row| Chat {
                id: row.get("id"),
                title: row.get("title"),
                created_at: row.get("created_at"),
            })
            .collect())
    }

    pub async fn active_chat(&self) -> Result<i64> {
        if let Some(raw) = self.get("chat_id").await? {
            if let Ok(id) = raw.parse::<i64>() {
                let found = sqlx::query("SELECT id FROM chats WHERE id = ?1")
                    .bind(id)
                    .fetch_optional(&self.pool)
                    .await?;
                if found.is_some() {
                    return Ok(id);
                }
            }
        }
        if let Some(row) = sqlx::query("SELECT id FROM chats ORDER BY id DESC LIMIT 1")
            .fetch_optional(&self.pool)
            .await?
        {
            let id: i64 = row.get("id");
            self.set("chat_id", &id.to_string()).await?;
            return Ok(id);
        }
        self.create_chat("Chat").await
    }

    pub async fn create_chat(&self, title: &str) -> Result<i64> {
        let title = title.trim();
        let title: String = if title.is_empty() {
            "New chat".into()
        } else {
            title.chars().take(48).collect()
        };
        let result = sqlx::query("INSERT INTO chats (title, created_at) VALUES (?1, ?2)")
            .bind(&title)
            .bind(chrono_ms())
            .execute(&self.pool)
            .await?;
        let id = result.last_insert_rowid();
        self.set("chat_id", &id.to_string()).await?;
        Ok(id)
    }

    pub async fn open_chat(&self, id: i64) -> Result<()> {
        self.set("chat_id", &id.to_string()).await
    }

    pub async fn delete_chat(&self, id: i64) -> Result<i64> {
        sqlx::query("DELETE FROM messages WHERE chat_id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        sqlx::query("DELETE FROM checkpoints WHERE chat_id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        sqlx::query("DELETE FROM chats WHERE id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        self.ensure_chat().await
    }

    pub async fn messages_for(&self, chat_id: i64) -> Result<Vec<ChatLine>> {
        let rows = sqlx::query(
            "SELECT id, role, content, created_at FROM messages
             WHERE chat_id = ?1 ORDER BY id ASC LIMIT 200",
        )
        .bind(chat_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| ChatLine {
                id: row.get("id"),
                role: row.get("role"),
                content: row.get("content"),
                created_at: row.get("created_at"),
            })
            .collect())
    }

    pub async fn add_message(&self, chat_id: i64, role: &str, content: &str) -> Result<()> {
        sqlx::query(
            "INSERT INTO messages (role, content, created_at, chat_id) VALUES (?1, ?2, ?3, ?4)",
        )
        .bind(role)
        .bind(content)
        .bind(chrono_ms())
        .bind(chat_id)
        .execute(&self.pool)
        .await?;
        if role == "user" {
            let count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM messages WHERE chat_id = ?1 AND role = 'user'",
            )
            .bind(chat_id)
            .fetch_one(&self.pool)
            .await?;
            if count == 1 {
                let title: String = content.chars().filter(|ch| *ch != '\n').take(48).collect();
                sqlx::query(
                    "UPDATE chats SET title = ?1 WHERE id = ?2 AND title IN ('Chat', 'New chat')",
                )
                .bind(title.trim())
                .bind(chat_id)
                .execute(&self.pool)
                .await?;
            }
        }
        Ok(())
    }

    pub async fn clear_messages(&self) -> Result<()> {
        let chat_id = self.active_chat().await?;
        sqlx::query("DELETE FROM messages WHERE chat_id = ?1")
            .bind(chat_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn add_checkpoint(&self, chat_id: i64, path: &str, before: &str) -> Result<i64> {
        let before: String = before.chars().take(200_000).collect();
        let result = sqlx::query(
            "INSERT INTO checkpoints (chat_id, path, before, created_at, undone)
             VALUES (?1, ?2, ?3, ?4, 0)",
        )
        .bind(chat_id)
        .bind(path)
        .bind(before)
        .bind(chrono_ms())
        .execute(&self.pool)
        .await?;
        Ok(result.last_insert_rowid())
    }

    pub async fn latest_checkpoint(&self, chat_id: i64) -> Result<Option<i64>> {
        let row = sqlx::query(
            "SELECT id FROM checkpoints WHERE chat_id = ?1 AND undone = 0 ORDER BY id DESC LIMIT 1",
        )
        .bind(chat_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|row| row.get("id")))
    }

    pub async fn undo_checkpoint(&self, id: i64) -> Result<Option<(String, String)>> {
        let row = sqlx::query("SELECT path, before, undone FROM checkpoints WHERE id = ?1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let undone: i64 = row.get("undone");
        if undone == 1 {
            return Ok(None);
        }
        sqlx::query("UPDATE checkpoints SET undone = 1 WHERE id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(Some((row.get("path"), row.get("before"))))
    }
}

pub fn connector_flags(value: &Connectors) -> Value {
    json!({
        "github": !value.github_token.is_empty(),
        "github_repo": value.github_repo,
        "x": !value.x_token.is_empty(),
        "linkedin": !value.linkedin_token.is_empty() && !value.linkedin_author.is_empty(),
        "linkedin_author": value.linkedin_author,
        "hashnode": !value.hashnode_token.is_empty(),
        "hashnode_publication": value.hashnode_publication,
        "devto": !value.devto_key.is_empty(),
        "reddit": !value.reddit_client_id.is_empty() && !value.reddit_username.is_empty(),
        "reddit_username": value.reddit_username,
        "telegram": !value.telegram_token.is_empty() && !value.telegram_chat.is_empty(),
        "telegram_chat": value.telegram_chat,
        "discord": !value.discord_webhook.is_empty(),
        "mastodon": !value.mastodon_token.is_empty() && !value.mastodon_instance.is_empty(),
        "mastodon_instance": value.mastodon_instance,
    })
}

fn chrono_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}
