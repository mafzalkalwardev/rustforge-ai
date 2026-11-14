//! Health and diagnostics endpoints.

use axum::extract::State;
use axum::Json;
use serde_json::json;

use crate::db;
use crate::state::SharedState;

/// Report the health of the gateway, the database and the upstream engine.
pub async fn healthz(State(state): State<SharedState>) -> Json<serde_json::Value> {
    let database_ok = db::ping(&state.pool).await;
    let upstream_ok = state.llama.health().await;

    let status = if database_ok { "ok" } else { "degraded" };

    Json(json!({
        "status": status,
        "uptime_secs": state.uptime_secs(),
        "database": {
            "ok": database_ok,
            "path": state.config.database_path.to_string_lossy(),
        },
        "engine": {
            "ok": upstream_ok,
            "base_url": state.config.llama_base_url,
            "fast_url": state.config.llama_fast_url,
            "deep_url": state.config.llama_deep_url,
            "fast_model": state.config.model_fast,
            "deep_model": state.config.model_deep,
        },
        "tools": {
            "count": state.tools.len(),
            "names": state.tools.list().iter().map(|tool| tool.name().to_string()).collect::<Vec<_>>(),
        },
        "bind": state.config.bind_description(),
    }))
}
