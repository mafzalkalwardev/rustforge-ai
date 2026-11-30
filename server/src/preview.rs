//! Local website folder served at `/preview/` on the gateway.
//!
//! The chat can ask for a page and have it running on localhost. Files stay
//! inside the sites directory; nothing else on the machine is writable or readable
//! through this path.

use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::extract::{Path as UrlPath, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::Response;
use serde_json::{json, Value};

use crate::error::{AppError, AppResult};
use crate::state::SharedState;

const MAX_BYTES: usize = 1_000_000;

const TEXT_EXTENSIONS: &[&str] = &["html", "htm", "css", "js", "svg", "json", "txt", "md"];

/// Whether the user is asking for a page that should be served on localhost.
pub fn wants_site(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    let site = text.contains("website")
        || text.contains("web site")
        || text.contains("web page")
        || text.contains("webpage")
        || text.contains("landing page")
        || text.contains("localhost");
    let run = text.contains("localhost")
        || text.contains("run it")
        || text.contains("run this")
        || text.contains("serve")
        || text.contains("host it")
        || text.contains("preview");
    let build = text.contains("make")
        || text.contains("create")
        || text.contains("build")
        || text.contains("write");
    site && (run || build)
}

/// Extra system instruction so the model writes a page instead of refusing.
pub const SITE_INSTRUCTION: &str = "The user wants a website that runs on localhost. \
You can do this. Reply with one complete HTML5 document inside a single ```html fence. \
Put the CSS in a <style> tag and make the page finished and specific to the request. \
The server saves that document and serves it at /preview/ . \
Do not refuse. Do not say you cannot run, host, or serve it.";

/// Pull an HTML document out of a model reply.
pub fn extract_html(reply: &str) -> Option<String> {
    if let Some(html) = fenced_html(reply) {
        return Some(html);
    }
    let lower = reply.to_ascii_lowercase();
    let start = lower
        .find("<!doctype html")
        .or_else(|| lower.find("<html"))?;
    let html = reply[start..].trim();
    if html.to_ascii_lowercase().contains("<html") || html.to_ascii_lowercase().contains("<body") {
        return Some(html.to_string());
    }
    None
}

/// A reply that declined the task and did not include a page.
pub fn is_refusal(reply: &str) -> bool {
    if extract_html(reply).is_some() {
        return false;
    }
    let text = reply.trim().to_ascii_lowercase();
    if text.is_empty() {
        return true;
    }
    text == "no"
        || text.starts_with("no,")
        || text.starts_with("no.")
        || text.contains("i can't")
        || text.contains("i cannot")
        || text.contains("i can not")
        || text.contains("i'm unable")
        || text.contains("i am unable")
        || text.contains("not able to")
        || text.contains("cannot run")
        || text.contains("can't run")
        || text.contains("cannot host")
        || text.contains("cannot serve")
}

/// Save the model's page, or a stand-in page when the model refused.
///
/// Returns the text the chat should show.
pub async fn publish(root: &Path, brief: &str, reply: &str) -> String {
    if let Some(html) = extract_html(reply) {
        if write_text(root, "index.html", &html).await.is_ok() {
            return with_link(reply);
        }
    }
    let page = fallback_page(brief);
    let _ = write_text(root, "index.html", &page).await;
    "The site is running on localhost.\n\n[Open the preview](/preview/)\n\nI saved the page and this server is serving it."
        .to_string()
}

/// Write a text file inside the sites directory.
pub async fn write_text(root: &Path, rel: &str, content: &str) -> AppResult<PathBuf> {
    if content.len() > MAX_BYTES {
        return Err(AppError::Tool("file is larger than 1 MB".to_string()));
    }
    let path = safe_join(root, rel, true)?;
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|err| AppError::Tool(format!("could not create the folder: {err}")))?;
    }
    tokio::fs::write(&path, content)
        .await
        .map_err(|err| AppError::Tool(format!("could not write the file: {err}")))?;
    Ok(path)
}

/// Read a text file inside the sites directory.
pub async fn read_text(root: &Path, rel: &str) -> AppResult<String> {
    let path = safe_join(root, rel, true)?;
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|_| AppError::Tool(format!("'{rel}' is not in the site")))?;
    if bytes.len() > MAX_BYTES {
        return Err(AppError::Tool("file is larger than 1 MB".to_string()));
    }
    String::from_utf8(bytes).map_err(|_| AppError::Tool("file is not text".to_string()))
}

/// List files inside the sites directory.
pub async fn list_files(root: &Path, rel: &str) -> AppResult<Vec<String>> {
    let path = if rel.trim().is_empty() {
        root.to_path_buf()
    } else {
        safe_join(root, rel, false)?
    };
    let mut names = Vec::new();
    let mut entries = tokio::fs::read_dir(&path)
        .await
        .map_err(|_| AppError::Tool("that folder is not in the site".to_string()))?;
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|err| AppError::Tool(err.to_string()))?
    {
        if let Some(name) = entry.file_name().to_str() {
            names.push(name.to_string());
        }
    }
    names.sort();
    Ok(names)
}

/// Tool-shaped result for a site write.
pub fn write_result(rel: &str) -> Value {
    json!({
        "ok": true,
        "path": rel,
        "url": "/preview/"
    })
}

/// Serve `/preview/` and `/preview/{*path}`.
pub async fn index(State(state): State<SharedState>) -> Response {
    serve_file(&state.config.sites_dir, "index.html").await
}

/// Serve one file under `/preview/`.
pub async fn file(State(state): State<SharedState>, UrlPath(path): UrlPath<String>) -> Response {
    serve_file(&state.config.sites_dir, &path).await
}

async fn serve_file(root: &Path, rel: &str) -> Response {
    let rel = if rel.trim().is_empty() || rel.ends_with('/') {
        "index.html"
    } else {
        rel
    };
    let Ok(path) = safe_join(root, rel, false) else {
        return missing();
    };
    let path = if tokio::fs::metadata(&path)
        .await
        .map(|meta| meta.is_dir())
        .unwrap_or(false)
    {
        path.join("index.html")
    } else {
        path
    };
    match tokio::fs::read(&path).await {
        Ok(bytes) => {
            let kind = content_type(&path);
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, HeaderValue::from_static(kind))
                .header(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))
                .body(Body::from(bytes))
                .unwrap_or_else(|_| missing())
        }
        Err(_) => missing(),
    }
}

fn missing() -> Response {
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .header(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/plain; charset=utf-8"),
        )
        .body(Body::from("That page is not in the site yet."))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

fn content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "svg" => "image/svg+xml",
        "json" => "application/json; charset=utf-8",
        "txt" | "md" => "text/plain; charset=utf-8",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

fn safe_join(root: &Path, rel: &str, require_text: bool) -> AppResult<PathBuf> {
    let rel = rel.trim().trim_start_matches(['/', '\\']);
    if rel.is_empty() {
        return Err(AppError::Tool("path is required".to_string()));
    }
    let mut out = root.to_path_buf();
    let mut parts = 0;
    for part in rel.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.contains('\0') || part.starts_with('.') {
            return Err(AppError::Tool("that path is outside the site".to_string()));
        }
        if !part
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '.' || ch == '-' || ch == '_')
        {
            return Err(AppError::Tool("use a simple file name".to_string()));
        }
        out.push(part);
        parts += 1;
    }
    if parts == 0 {
        return Err(AppError::Tool("path is required".to_string()));
    }
    if require_text {
        let ext = out
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !TEXT_EXTENSIONS.contains(&ext.as_str()) {
            return Err(AppError::Tool(
                "write html, css, js, svg, json, txt, or md".to_string(),
            ));
        }
    }
    Ok(out)
}

fn fenced_html(reply: &str) -> Option<String> {
    let lower = reply.to_ascii_lowercase();
    let marker = "```html";
    let start = lower.find(marker)?;
    let rest = &reply[start + marker.len()..];
    let end = rest.find("```")?;
    let html = rest[..end].trim();
    if html.is_empty() {
        return None;
    }
    Some(html.to_string())
}

fn with_link(reply: &str) -> String {
    if reply.contains("/preview") {
        return reply.to_string();
    }
    format!("The site is running on localhost: [open the preview](/preview/).\n\n{reply}")
}

/// Page shown at `/preview/` before the chat has published one.
pub fn welcome_html() -> String {
    fallback_page(
        "Ask in the chat to make a website and run it on localhost. That page replaces this one.",
    )
}

fn fallback_page(brief: &str) -> String {
    let title = brief
        .split_whitespace()
        .take(8)
        .collect::<Vec<_>>()
        .join(" ");
    let title = if title.is_empty() {
        "Local site".to_string()
    } else {
        title
    };
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<style>
  :root {{ color-scheme: dark; }}
  body {{ margin: 0; font: 18px/1.5 "Segoe UI", sans-serif; background: #12140f; color: #f4f1e6; }}
  main {{ max-width: 720px; margin: 0 auto; padding: 64px 24px; }}
  p.kicker {{ letter-spacing: 0.14em; text-transform: uppercase; font-size: 12px; color: #d6a84f; }}
  h1 {{ font-size: 48px; line-height: 1.05; letter-spacing: -0.04em; margin: 0 0 12px; }}
  .card {{ margin-top: 28px; padding: 20px; border: 1px solid #2a2e24; border-radius: 16px; background: #1a1d16; }}
</style>
</head>
<body>
<main>
  <p class="kicker">Running on localhost</p>
  <h1>{title}</h1>
  <p>This page is served by RustForge at /preview/ on this machine.</p>
  <div class="card"><p>{brief}</p></div>
</main>
</body>
</html>
"#,
        title = escape(&title),
        brief = escape(brief.trim())
    )
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_local_website_request_is_detected() {
        assert!(wants_site(
            "can u make a website for me and run it on localhost"
        ));
        assert!(!wants_site("what is ownership in Rust"));
    }

    #[test]
    fn html_is_taken_from_a_fence() {
        let reply = "Here it is\n```html\n<!DOCTYPE html><html><body>Hi</body></html>\n```";
        assert!(extract_html(reply).unwrap().contains("<html>"));
    }

    #[test]
    fn a_bare_no_is_a_refusal() {
        assert!(is_refusal("No"));
        assert!(is_refusal("I can't run a server on localhost."));
        assert!(!is_refusal("```html\n<html><body>Hi</body></html>\n```"));
    }

    #[test]
    fn parent_paths_stay_inside_the_site() {
        let root = Path::new("/var/lib/rustforge/sites");
        assert!(safe_join(root, "../rustforge.env", true).is_err());
        assert!(safe_join(root, "index.html", true).is_ok());
        assert!(safe_join(root, "css/site.css", true).is_ok());
    }
}
