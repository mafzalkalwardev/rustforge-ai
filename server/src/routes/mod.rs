//! HTTP handlers.

pub mod about;
pub mod chat;
pub mod health;
pub mod models;
pub mod tools;

use axum::middleware;
use axum::routing::{get, post};
use axum::Router;

use crate::auth;
use crate::state::SharedState;

/// Assemble the Axum router.
///
/// The `/v1` surface is protected by bearer token authentication, the health
/// endpoint is intentionally left open so that monitoring can reach it.
pub fn build_router(state: SharedState) -> Router {
    let protected = Router::new()
        .route("/v1/about", get(about::about))
        .route("/v1/chat/completions", post(chat::chat_completions))
        .route("/v1/models", get(models::list_models))
        .route("/v1/tools", get(tools::list_tools))
        .route("/v1/tools/{name}", post(tools::invoke_tool))
        .route("/v1/sessions/{id}/messages", get(chat::session_messages))
        .route("/v1/scheduled-posts", get(tools::list_scheduled_posts))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth::require_auth,
        ));

    Router::new()
        .route("/healthz", get(health::healthz))
        .route("/v1/health", get(health::healthz))
        .merge(protected)
        .layer(axum::extract::DefaultBodyLimit::max(
            state.config.max_body_bytes,
        ))
        .with_state(state)
}
