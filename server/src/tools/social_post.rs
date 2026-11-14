//! `social_post` tool: publish to X, LinkedIn and Telegram, or schedule a post.

use async_trait::async_trait;
use serde_json::{json, Value};
use sqlx::SqlitePool;

use crate::config::{LinkedInConfig, TelegramConfig};
use crate::db::memory;
use crate::error::AppError;
use crate::tools::Tool;

/// Platforms supported by the tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    /// X (Twitter).
    X,
    /// LinkedIn.
    LinkedIn,
    /// Telegram.
    Telegram,
}

impl Platform {
    /// Parse a platform identifier.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "x" | "twitter" => Some(Platform::X),
            "linkedin" => Some(Platform::LinkedIn),
            "telegram" | "tg" => Some(Platform::Telegram),
            _ => None,
        }
    }

    /// Canonical platform name.
    pub fn as_str(self) -> &'static str {
        match self {
            Platform::X => "x",
            Platform::LinkedIn => "linkedin",
            Platform::Telegram => "telegram",
        }
    }
}

/// Publishes social updates immediately or schedules them for later.
pub struct SocialPostTool {
    http: reqwest::Client,
    pool: SqlitePool,
    telegram: Option<TelegramConfig>,
    x_bearer_token: Option<String>,
    linkedin: Option<LinkedInConfig>,
}

impl SocialPostTool {
    /// Build the tool from the server configuration.
    pub fn new(
        http: reqwest::Client,
        pool: SqlitePool,
        telegram: Option<TelegramConfig>,
        x_bearer_token: Option<String>,
        linkedin: Option<LinkedInConfig>,
    ) -> Self {
        Self {
            http,
            pool,
            telegram,
            x_bearer_token,
            linkedin,
        }
    }

    /// Whether the given platform has credentials configured.
    pub fn platform_configured(&self, platform: Platform) -> bool {
        match platform {
            Platform::X => self.x_bearer_token.is_some(),
            Platform::LinkedIn => self.linkedin.is_some(),
            Platform::Telegram => self.telegram.is_some(),
        }
    }

    /// Publish a post right away.
    pub async fn publish(&self, platform: Platform, content: &str) -> Result<Value, AppError> {
        match platform {
            Platform::Telegram => self.publish_telegram(content).await,
            Platform::X => self.publish_x(content).await,
            Platform::LinkedIn => self.publish_linkedin(content).await,
        }
    }

    async fn publish_telegram(&self, content: &str) -> Result<Value, AppError> {
        let config = self
            .telegram
            .as_ref()
            .ok_or_else(|| AppError::Tool("telegram credentials are not configured".to_string()))?;

        let url = format!(
            "https://api.telegram.org/bot{}/sendMessage",
            config.bot_token
        );
        let payload = json!({ "chat_id": config.chat_id, "text": content });
        let response = self
            .http
            .post(&url)
            .json(&payload)
            .send()
            .await
            .map_err(|err| AppError::Tool(format!("telegram request failed: {err}")))?;

        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(AppError::Tool(format!(
                "telegram returned {status}: {body}"
            )));
        }

        Ok(json!({ "platform": "telegram", "ok": true, "response": body }))
    }

    async fn publish_x(&self, content: &str) -> Result<Value, AppError> {
        let token = self
            .x_bearer_token
            .as_ref()
            .ok_or_else(|| AppError::Tool("x credentials are not configured".to_string()))?;

        let payload = json!({ "text": content });
        let response = self
            .http
            .post("https://api.x.com/2/tweets")
            .bearer_auth(token)
            .json(&payload)
            .send()
            .await
            .map_err(|err| AppError::Tool(format!("x request failed: {err}")))?;

        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        if !status.is_success() {
            let hint = if status.as_u16() == 401 || status.as_u16() == 403 {
                " Posting needs a user access token with tweet.write, not an app-only bearer token."
            } else {
                ""
            };
            return Err(AppError::Tool(format!("x returned {status}: {body}{hint}")));
        }

        Ok(json!({ "platform": "x", "ok": true, "response": body }))
    }

    async fn publish_linkedin(&self, content: &str) -> Result<Value, AppError> {
        let config = self
            .linkedin
            .as_ref()
            .ok_or_else(|| AppError::Tool("linkedin credentials are not configured".to_string()))?;

        let payload = json!({
            "author": config.author_urn,
            "lifecycleState": "PUBLISHED",
            "specificContent": {
                "com.linkedin.ugc.ShareContent": {
                    "shareCommentary": { "text": content },
                    "shareMediaCategory": "NONE"
                }
            },
            "visibility": {
                "com.linkedin.ugc.MemberNetworkVisibility": "PUBLIC"
            }
        });

        let response = self
            .http
            .post("https://api.linkedin.com/v2/ugcPosts")
            .bearer_auth(&config.access_token)
            .header("X-Restli-Protocol-Version", "2.0.0")
            .json(&payload)
            .send()
            .await
            .map_err(|err| AppError::Tool(format!("linkedin request failed: {err}")))?;

        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(AppError::Tool(format!(
                "linkedin returned {status}: {body}"
            )));
        }

        Ok(json!({ "platform": "linkedin", "ok": true, "response": body }))
    }
}

#[async_trait]
impl Tool for SocialPostTool {
    fn name(&self) -> &'static str {
        "social_post"
    }

    fn description(&self) -> &'static str {
        "Publish an update to X, LinkedIn or Telegram. Provide 'schedule_at' (RFC3339 timestamp or unix epoch milliseconds) to publish later instead of immediately."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "platform": {
                    "type": "string",
                    "enum": ["x", "linkedin", "telegram"],
                    "description": "Target platform."
                },
                "content": {
                    "type": "string",
                    "description": "The post body."
                },
                "schedule_at": {
                    "type": "string",
                    "description": "Optional RFC3339 timestamp for delayed publication. Unix epoch milliseconds are accepted as a number as well."
                }
            },
            "required": ["platform", "content"]
        })
    }

    fn is_configured(&self) -> bool {
        self.x_bearer_token.is_some() || self.linkedin.is_some() || self.telegram.is_some()
    }

    async fn invoke(&self, arguments: Value) -> Result<Value, AppError> {
        let platform = arguments
            .get("platform")
            .and_then(Value::as_str)
            .and_then(Platform::parse)
            .ok_or_else(|| {
                AppError::Tool(
                    "social_post requires a 'platform' of x, linkedin or telegram".to_string(),
                )
            })?;

        let content = arguments
            .get("content")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                AppError::Tool("social_post requires a non-empty 'content' argument".to_string())
            })?;

        if let Some(raw) = schedule_argument(&arguments) {
            let scheduled_for = parse_schedule_time(&raw)?;
            let id = memory::create_scheduled_post(
                &self.pool,
                platform.as_str(),
                content,
                scheduled_for,
            )
            .await?;
            return Ok(json!({
                "platform": platform.as_str(),
                "scheduled": true,
                "id": id,
                "scheduled_for": scheduled_for,
            }));
        }

        let result = self.publish(platform, content).await?;
        Ok(json!({
            "platform": platform.as_str(),
            "scheduled": false,
            "result": result,
        }))
    }
}

/// Extract the `schedule_at` argument.
///
/// The timestamp may be given either as a string (RFC3339 or epoch
/// milliseconds) or as a plain JSON number of epoch milliseconds, because
/// models emit both shapes.
fn schedule_argument(arguments: &Value) -> Option<String> {
    match arguments.get("schedule_at") {
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        Some(Value::Number(number)) => Some(number.to_string()),
        _ => None,
    }
}

/// Parse an RFC3339 timestamp or an epoch millisecond value into epoch millis.
fn parse_schedule_time(raw: &str) -> Result<i64, AppError> {
    let raw = raw.trim();
    if let Ok(millis) = raw.parse::<i64>() {
        return Ok(millis);
    }
    chrono::DateTime::parse_from_rfc3339(raw)
        .map(|value| value.timestamp_millis())
        .map_err(|_| {
            AppError::Tool(format!(
                "invalid schedule_at '{raw}', expected RFC3339 or epoch milliseconds"
            ))
        })
}
