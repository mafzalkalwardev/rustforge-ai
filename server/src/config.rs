//! Environment driven configuration for the RustForge server.

use std::env;
use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

/// Errors produced while loading configuration.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("missing required environment variable {0}")]
    Missing(&'static str),
    #[error("invalid value for {key}: {value}")]
    Invalid { key: &'static str, value: String },
    #[error("refusing to bind {addr}: address is neither loopback nor a Tailscale (100.x.y.z) address; set RF_ALLOW_PUBLIC_BIND=true to override")]
    UnsafeBind { addr: SocketAddr },
}

/// Telegram bot credentials for the `social_post` tool.
#[derive(Debug, Clone)]
pub struct TelegramConfig {
    pub bot_token: String,
    pub chat_id: String,
}

/// LinkedIn credentials for the `social_post` tool.
#[derive(Debug, Clone)]
pub struct LinkedInConfig {
    pub access_token: String,
    pub author_urn: String,
}

/// Full server configuration.
#[derive(Debug, Clone)]
pub struct Config {
    /// Socket address the Axum gateway binds to (Tailscale interface only).
    pub bind_addr: SocketAddr,
    /// Bearer token required on every `/v1/*` route.
    pub api_token: String,
    /// SQLite database file path.
    pub database_path: PathBuf,
    /// Base URL of the llama.cpp (or any OpenAI compatible) upstream.
    pub llama_base_url: String,
    /// Model id used for short inline completions.
    pub model_fast: String,
    /// Model id used for complex coding / agentic work.
    pub model_deep: String,
    /// Prompt size (estimated tokens) above which the deep model is used.
    pub fast_max_prompt_tokens: usize,
    /// Timeout for upstream inference calls.
    pub upstream_timeout: Duration,
    /// Maximum accepted request body size in bytes.
    pub max_body_bytes: usize,
    /// Base URL of the self-hosted SearXNG instance.
    pub searxng_url: Option<String>,
    /// Telegram credentials.
    pub telegram: Option<TelegramConfig>,
    /// X (Twitter) OAuth 2.0 bearer token.
    pub x_bearer_token: Option<String>,
    /// LinkedIn credentials.
    pub linkedin: Option<LinkedInConfig>,
    /// GitHub personal access token used by the `github_ops` tool.
    pub github_token: Option<String>,
    /// Default `owner/repo` used by the `github_ops` tool.
    pub github_default_repo: Option<String>,
    /// Free image generation endpoint (no CPU rendering on the VPS).
    pub image_endpoint: String,
    /// Directory where generated images are stored.
    pub image_dir: PathBuf,
    /// Directory served at `/preview/` for pages the chat builds.
    pub sites_dir: PathBuf,
    /// Allow binding a non Tailscale address (development only).
    pub allow_public_bind: bool,
    /// Retention window for conversation history, in hours.
    pub session_ttl_hours: i64,
    /// Cron expression driving the scheduled-post publisher.
    pub scheduler_cron: String,
    /// Whether the cron scheduler should run at all.
    pub scheduler_enabled: bool,
    /// Base URL of the fast model. Falls back to `llama_base_url`.
    pub llama_fast_url: String,
    /// Base URL of the deep model. Falls back to `llama_base_url`.
    pub llama_deep_url: String,
    /// Execute built-in tools when a request asks for the agent loop.
    pub agent_loop: bool,
    /// Maximum tool-call rounds inside one chat completion.
    pub agent_max_rounds: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            bind_addr: SocketAddr::from(([127, 0, 0, 1], 11434)),
            api_token: String::new(),
            database_path: PathBuf::from("data/rustforge.db"),
            llama_base_url: "http://127.0.0.1:11435".to_string(),
            model_fast: "qwen2.5-coder-3b-instruct-q4_k_m".to_string(),
            model_deep: "qwen2.5-coder-14b-instruct-q4_k_m".to_string(),
            fast_max_prompt_tokens: 512,
            upstream_timeout: Duration::from_secs(600),
            max_body_bytes: 8 * 1024 * 1024,
            searxng_url: None,
            telegram: None,
            x_bearer_token: None,
            linkedin: None,
            github_token: None,
            github_default_repo: None,
            image_endpoint: "https://image.pollinations.ai/prompt".to_string(),
            image_dir: PathBuf::from("data/images"),
            sites_dir: PathBuf::from("data/sites"),
            allow_public_bind: false,
            session_ttl_hours: 72,
            scheduler_cron: "15 * * * * *".to_string(),
            scheduler_enabled: true,
            llama_fast_url: "http://127.0.0.1:11435".to_string(),
            llama_deep_url: "http://127.0.0.1:11435".to_string(),
            agent_loop: true,
            agent_max_rounds: 4,
        }
    }
}

impl Config {
    /// Load configuration from the process environment.
    pub fn from_env() -> Result<Self, ConfigError> {
        let defaults = Config::default();

        let bind_addr = parse_env("RF_BIND_ADDR", defaults.bind_addr)?;
        let api_token = match env_opt("RF_API_TOKEN") {
            Some(token) if token.len() >= 16 => token,
            Some(_) => {
                return Err(ConfigError::Invalid {
                    key: "RF_API_TOKEN",
                    value: "must be at least 16 characters".to_string(),
                })
            }
            None => return Err(ConfigError::Missing("RF_API_TOKEN")),
        };

        let database_path = PathBuf::from(env_or(
            "RF_DATABASE_PATH",
            &defaults.database_path.to_string_lossy(),
        ));
        let sites_dir = match env_opt("RF_SITES_DIR") {
            Some(path) => PathBuf::from(path),
            None => database_path
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join("sites"),
        };

        let config = Config {
            bind_addr,
            api_token,
            database_path,
            llama_base_url: env_or("RF_LLAMA_BASE_URL", &defaults.llama_base_url),
            model_fast: env_or("RF_MODEL_FAST", &defaults.model_fast),
            model_deep: env_or("RF_MODEL_DEEP", &defaults.model_deep),
            fast_max_prompt_tokens: parse_env(
                "RF_FAST_MAX_PROMPT_TOKENS",
                defaults.fast_max_prompt_tokens,
            )?,
            upstream_timeout: Duration::from_secs(parse_env(
                "RF_UPSTREAM_TIMEOUT_SECS",
                defaults.upstream_timeout.as_secs(),
            )?),
            max_body_bytes: parse_env("RF_MAX_BODY_BYTES", defaults.max_body_bytes)?,
            searxng_url: env_opt("RF_SEARXNG_URL"),
            telegram: match (
                env_opt("RF_TELEGRAM_BOT_TOKEN"),
                env_opt("RF_TELEGRAM_CHAT_ID"),
            ) {
                (Some(bot_token), Some(chat_id)) => Some(TelegramConfig { bot_token, chat_id }),
                _ => None,
            },
            x_bearer_token: env_opt("RF_X_BEARER_TOKEN"),
            linkedin: match (
                env_opt("RF_LINKEDIN_ACCESS_TOKEN"),
                env_opt("RF_LINKEDIN_AUTHOR_URN"),
            ) {
                (Some(access_token), Some(author_urn)) => Some(LinkedInConfig {
                    access_token,
                    author_urn,
                }),
                _ => None,
            },
            github_token: env_opt("RF_GITHUB_TOKEN"),
            github_default_repo: env_opt("RF_GITHUB_DEFAULT_REPO"),
            image_endpoint: env_or("RF_IMAGE_ENDPOINT", &defaults.image_endpoint),
            image_dir: PathBuf::from(env_or(
                "RF_IMAGE_DIR",
                &defaults.image_dir.to_string_lossy(),
            )),
            sites_dir,
            allow_public_bind: parse_env("RF_ALLOW_PUBLIC_BIND", defaults.allow_public_bind)?,
            session_ttl_hours: parse_env("RF_SESSION_TTL_HOURS", defaults.session_ttl_hours)?,
            scheduler_cron: env_or("RF_SCHEDULER_CRON", &defaults.scheduler_cron),
            scheduler_enabled: parse_env("RF_SCHEDULER_ENABLED", defaults.scheduler_enabled)?,
            llama_fast_url: env_or(
                "RF_LLAMA_FAST_URL",
                &env_or("RF_LLAMA_BASE_URL", &defaults.llama_base_url),
            ),
            llama_deep_url: env_or(
                "RF_LLAMA_DEEP_URL",
                &env_or("RF_LLAMA_BASE_URL", &defaults.llama_base_url),
            ),
            agent_loop: parse_env("RF_AGENT_LOOP", defaults.agent_loop)?,
            agent_max_rounds: parse_env("RF_AGENT_MAX_ROUNDS", defaults.agent_max_rounds)?,
        };

        config.validate_bind()?;
        Ok(config)
    }

    /// Reject binds to publicly routable addresses unless explicitly overridden.
    pub fn validate_bind(&self) -> Result<(), ConfigError> {
        if self.allow_public_bind {
            return Ok(());
        }
        let ip = self.bind_addr.ip();
        if ip.is_loopback() || is_tailscale_ip(&ip) {
            return Ok(());
        }
        Err(ConfigError::UnsafeBind {
            addr: self.bind_addr,
        })
    }

    /// Human readable description of the bind target, used in logs.
    pub fn bind_description(&self) -> String {
        if is_tailscale_ip(&self.bind_addr.ip()) {
            format!("{} (Tailscale interface)", self.bind_addr)
        } else if self.bind_addr.ip().is_loopback() {
            format!("{} (loopback only)", self.bind_addr)
        } else {
            format!("{} (public - RF_ALLOW_PUBLIC_BIND=true)", self.bind_addr)
        }
    }
}

/// Returns `true` for addresses inside the Tailscale CGNAT range `100.64.0.0/10`
/// or the Tailscale IPv6 ULA range `fd7a:115c:a1e0::/48`.
pub fn is_tailscale_ip(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let octets = v4.octets();
            octets[0] == 100 && (octets[1] & 0b1100_0000) == 0b0100_0000
        }
        IpAddr::V6(v6) => {
            let segments = v6.segments();
            segments[0] == 0xfd7a && segments[1] == 0x115c
        }
    }
}

/// Read an optional, trimmed environment variable.
pub fn env_opt(key: &str) -> Option<String> {
    env::var(key)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Read an environment variable, falling back to `default`.
pub fn env_or(key: &str, default: &str) -> String {
    env_opt(key).unwrap_or_else(|| default.to_string())
}

/// Read and parse an environment variable, falling back to `default`.
pub fn parse_env<T>(key: &'static str, default: T) -> Result<T, ConfigError>
where
    T: FromStr,
    T::Err: fmt::Display,
{
    match env_opt(key) {
        Some(raw) => raw.parse::<T>().map_err(|err| ConfigError::Invalid {
            key,
            value: format!("{raw} ({err})"),
        }),
        None => Ok(default),
    }
}
