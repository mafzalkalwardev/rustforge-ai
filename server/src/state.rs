//! Shared application state.

use std::sync::Arc;
use std::time::Instant;

use sqlx::SqlitePool;

use crate::config::Config;
use crate::engine::LlamaClient;
use crate::tools::ToolRegistry;

/// Application state shared by every handler.
#[derive(Clone)]
pub struct AppState {
    /// Immutable configuration snapshot.
    pub config: Config,
    /// SQLite connection pool (WAL mode).
    pub pool: SqlitePool,
    /// Registry of callable tools.
    pub tools: ToolRegistry,
    /// Upstream inference client.
    pub llama: LlamaClient,
    /// Shared HTTP client used by the tool implementations.
    pub http: reqwest::Client,
    /// Process start timestamp, used by the health endpoint.
    pub started_at: Instant,
}

/// Convenience alias for the shared state handle used in handlers.
pub type SharedState = Arc<AppState>;

impl AppState {
    /// Build the shared state.
    pub fn new(
        config: Config,
        pool: SqlitePool,
        tools: ToolRegistry,
        llama: LlamaClient,
        http: reqwest::Client,
    ) -> Self {
        Self {
            config,
            pool,
            tools,
            llama,
            http,
            started_at: Instant::now(),
        }
    }

    /// Uptime of the server in seconds.
    pub fn uptime_secs(&self) -> u64 {
        self.started_at.elapsed().as_secs()
    }
}
