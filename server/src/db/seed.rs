//! Seeding of the system memory table.
//!
//! On every start-up the developer, organization and ecosystem facts are
//! written into the `system_memory` table. The autonomous agent therefore always
//! knows who created it and which ecosystem it belongs to, even across restarts.

use rustforge_identity::identity;
use sqlx::SqlitePool;

use crate::db::memory;
use crate::error::AppResult;

/// Key holding the natural language identity prompt of the agent.
pub const AGENT_IDENTITY_KEY: &str = "system.agent_identity";

/// Key holding the full identity payload.
pub const IDENTITY_PAYLOAD_KEY: &str = "identity.payload";

/// Key holding the creator and maintainer attribution.
pub const ATTRIBUTION_KEY: &str = "identity.attribution";

/// Seed the identity facts into the system memory table.
///
/// The operation is idempotent: every run refreshes the stored values so that
/// an upgraded binary always propagates new metadata.
pub async fn seed_identity(pool: &SqlitePool) -> AppResult<()> {
    let identity = identity();

    let entries: Vec<(&str, String, &str)> = vec![
        (
            "identity.developer",
            serde_json::to_string(&identity.developer).unwrap_or_default(),
            "identity",
        ),
        (
            "identity.organization",
            serde_json::to_string(&identity.organization).unwrap_or_default(),
            "identity",
        ),
        (
            "identity.project",
            serde_json::to_string(&identity.project).unwrap_or_default(),
            "identity",
        ),
        (
            ATTRIBUTION_KEY,
            serde_json::to_string(&identity.attribution).unwrap_or_default(),
            "identity",
        ),
        (
            IDENTITY_PAYLOAD_KEY,
            identity.to_compact_json(),
            "identity",
        ),
        (
            AGENT_IDENTITY_KEY,
            rustforge_identity::agent_system_prompt(),
            "system",
        ),
        (
            "system.creator",
            identity.developer.name.clone(),
            "system",
        ),
        (
            "system.creator_role",
            identity.developer.role.clone(),
            "system",
        ),
        (
            "system.organization",
            identity.organization.name.clone(),
            "system",
        ),
        (
            "system.location",
            identity.developer.location.display.clone(),
            "system",
        ),
        (
            "system.ecosystem",
            identity
                .flagship_products
                .iter()
                .map(|product| format!("{} ({})", product.name, product.description))
                .collect::<Vec<_>>()
                .join(", "),
            "system",
        ),
        (
            "system.attribution_statement",
            identity.attribution.statement.clone(),
            "system",
        ),
    ];

    for (key, value, category) in entries {
        memory::upsert_system_memory(pool, key, &value, category).await?;
    }

    tracing::info!(
        creator = %identity.developer.name,
        organization = %identity.organization.name,
        entries = entries.len(),
        "seeded developer identity into system memory"
    );

    Ok(())
}

/// Read the agent identity prompt from the system memory table.
///
/// Falls back to the compiled-in identity when the row is missing, for example
/// when the database has been migrated but not yet seeded.
pub async fn agent_identity_prompt(pool: &SqlitePool) -> String {
    match memory::get_system_memory(pool, AGENT_IDENTITY_KEY).await {
        Ok(Some(prompt)) if !prompt.trim().is_empty() => prompt,
        Ok(_) => rustforge_identity::agent_system_prompt(),
        Err(err) => {
            tracing::warn!(error = %err, "failed to read the agent identity from system memory");
            rustforge_identity::agent_system_prompt()
        }
    }
}
