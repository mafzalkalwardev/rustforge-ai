//! The browser chat.

use axum::response::Html;

/// Serve the chat application.
pub async fn index() -> Html<&'static str> {
    Html(include_str!("../chat.html"))
}
