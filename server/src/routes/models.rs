//! `GET /v1/models` - the model catalogue exposed to clients.

use axum::extract::State;
use axum::Json;

use crate::models::{ModelCard, ModelList};
use crate::state::SharedState;

/// List the models hosted by this node.
pub async fn list_models(State(state): State<SharedState>) -> Json<ModelList> {
    let mut cards = vec![
        ModelCard::local(
            state.config.model_fast.clone(),
            "fast",
            "Fast inline completions and autocomplete",
            32_768,
        ),
        ModelCard::local(
            state.config.model_deep.clone(),
            "deep",
            "Deep code reasoning and agentic tasks",
            32_768,
        ),
    ];

    // Merge whatever the upstream engine reports so that clients see the full
    // picture. A failure here is not fatal: the local cards stay available.
    if let Ok(upstream) = state.llama.models().await {
        for card in upstream.data {
            if !cards.iter().any(|existing| existing.id == card.id) {
                cards.push(card);
            }
        }
    }

    Json(ModelList {
        object: "list".to_string(),
        data: cards,
    })
}
