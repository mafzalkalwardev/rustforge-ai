//! RustForge AI server library.
//!
//! A self-hosted, OpenAI-compatible inference gateway with a built-in MCP-style
//! tool engine, persistent SQLite memory and a cron scheduler.
//!
//! Layout:
//! * [`config`]   - environment driven configuration and bind-address safety checks.
//! * [`error`]    - unified application error type and HTTP rendering.
//! * [`models`]   - OpenAI compatible request/response DTOs.
//! * [`routing`]  - smart model routing (fast 3B vs. deep 14B).
//! * [`engine`]   - llama.cpp / OpenAI compatible upstream client.
//! * [`tools`]    - built-in tool implementations (web search, social, image, GitHub).
//! * [`mcp`]      - Model Context Protocol JSON-RPC client transport.
//! * [`db`]       - SQLite (WAL) pool, migrations and memory/scheduling queries.
//! * [`routes`]   - Axum router and HTTP handlers.
//! * [`scheduler`]- cron jobs for scheduled social publishing.

pub mod agent;
pub mod auth;
pub mod config;
pub mod db;
pub mod engine;
pub mod error;
pub mod mcp;
pub mod models;
pub mod preview;
pub mod routes;
pub mod routing;
pub mod scheduler;
pub mod state;
pub mod tools;

pub use config::{Config, ConfigError};
pub use error::{AppError, AppResult};
pub use state::{AppState, SharedState};
