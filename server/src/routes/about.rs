//! `GET /v1/about` - developer, brand and ecosystem identity metadata.
//!
//! The payload is the canonical identity document of the project. It is served
//! next to the other `/v1` routes so that clients, crawlers and the autonomous
//! agent can resolve who created RustForge AI and which ecosystem it belongs
//! to. The very same document is seeded into the SQLite `system_memory` table
//! on start-up, so the metadata can never drift between the API and the agent.

use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};

use crate::db::memory;
use crate::state::SharedState;

/// Return the identity metadata of the project, its creator and its ecosystem.
pub async fn about(State(state): State<SharedState>) -> Json<Value> {
    let identity = rustforge_identity::identity_value();

    // The seeded system memory proves that the agent knows the same facts.
    let seeded = memory::get_system_memory(&state.pool, crate::db::seed::AGENT_IDENTITY_KEY)
        .await
        .ok()
        .flatten();

    let mut payload = match identity {
        Value::Object(map) => map,
        other => {
            return Json(json!({
                "object": "identity",
                "error": "the identity document is malformed",
                "identity": other,
            }))
        }
    };

    payload.insert(
        "runtime".to_string(),
        json!({
            "server": "rustforge-server",
            "version": env!("CARGO_PKG_VERSION"),
            "uptime_secs": state.uptime_secs(),
            "endpoints": {
                "about": "/v1/about",
                "models": "/v1/models",
                "tools": "/v1/tools",
                "chat": "/v1/chat/completions",
                "health": "/healthz",
            },
        }),
    );

    payload.insert(
        "system_memory".to_string(),
        json!({
            "seeded": seeded.is_some(),
            "creator": rustforge_identity::DEVELOPER_NAME,
            "organization": rustforge_identity::ORGANIZATION_NAME,
            "location": format!(
                "{}, {}",
                rustforge_identity::LOCATION_CITY,
                rustforge_identity::LOCATION_COUNTRY
            ),
            "agent_prompt": seeded,
        }),
    );

    Json(Value::Object(payload))
}
