//! RustForge on this PC. Chat stays beside the project folder.

mod agent;
mod connectors;
mod store;
mod workspace;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use agent::Event;
use axum::extract::{Json, Path, Query, State};
use axum::response::sse::{Event as SseEvent, Sse};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::Router;
use futures_util::stream;
use serde::Deserialize;
use serde_json::{json, Value};
use store::{connector_flags, Store};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, Mutex, Notify};

#[derive(Clone)]
struct App {
    store: Store,
    http: reqwest::Client,
    stop_flag: Arc<Mutex<Arc<AtomicBool>>>,
    stop_wake: Arc<Mutex<Arc<Notify>>>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let data = data_dir();
    tokio::fs::create_dir_all(&data).await?;
    let store = Store::open(&data.join("app.db")).await?;
    ensure_workspace(&store).await?;
    if store.get("gateway").await?.is_none() {
        store.set("gateway", "http://127.0.0.1:11434").await?;
    }
    if store.get("model").await?.is_none() {
        store.set("model", "fast").await?;
    }

    let app = App {
        store,
        http: reqwest::Client::builder()
            .user_agent("rustforge-app/0.1")
            .build()?,
        stop_flag: Arc::new(Mutex::new(Arc::new(AtomicBool::new(false)))),
        stop_wake: Arc::new(Mutex::new(Arc::new(Notify::new()))),
    };
    let router = Router::new()
        .route("/", get(index))
        .route("/api/bootstrap", get(bootstrap))
        .route("/api/settings", post(save_settings))
        .route("/api/folder/pick", post(pick_folder))
        .route("/api/tree", get(file_tree))
        .route("/api/file", get(read_file).put(write_file))
        .route("/api/notes", get(notes).post(add_note))
        .route("/api/notes/{id}", axum::routing::delete(delete_note))
        .route("/api/connectors", get(connector_view).put(save_connectors))
        .route("/api/connectors/test", post(test_connector))
        .route("/api/messages", axum::routing::delete(clear_messages))
        .route("/api/chats", post(new_chat))
        .route("/api/chats/{id}/open", post(open_chat))
        .route("/api/chats/{id}", axum::routing::delete(remove_chat))
        .route("/api/stop", post(stop_chat))
        .route("/api/undo", post(undo_change))
        .route("/api/run", post(run_in_folder))
        .route("/api/chat", post(chat))
        .with_state(app);

    let listener = TcpListener::bind("127.0.0.1:8787").await?;
    println!("RustForge app  http://127.0.0.1:8787");
    axum::serve(listener, router).await?;
    Ok(())
}

async fn index() -> Html<&'static str> {
    Html(include_str!("index.html"))
}

async fn bootstrap(State(app): State<App>) -> Json<Value> {
    let workspace = workspace_of(&app.store).await;
    let tree = workspace::tree(&workspace).await.unwrap_or_default();
    let token = app
        .store
        .get("token")
        .await
        .ok()
        .flatten()
        .unwrap_or_default();
    let connectors = app.store.connectors().await.unwrap_or_default();
    let chat_id = app.store.active_chat().await.unwrap_or(0);
    Json(json!({
        "gateway": app.store.get("gateway").await.ok().flatten().unwrap_or_else(|| "http://127.0.0.1:11434".into()),
        "token_set": !token.is_empty(),
        "model": app.store.get("model").await.ok().flatten().unwrap_or_else(|| "fast".into()),
        "workspace": workspace.display().to_string(),
        "tree": tree,
        "notes": app.store.notes().await.unwrap_or_default(),
        "messages": app.store.messages_for(chat_id).await.unwrap_or_default(),
        "chats": app.store.chats().await.unwrap_or_default(),
        "chat_id": chat_id,
        "checkpoint": app.store.latest_checkpoint(chat_id).await.ok().flatten(),
        "connectors": connector_flags(&connectors),
    }))
}

#[derive(Deserialize)]
struct SettingsBody {
    gateway: Option<String>,
    token: Option<String>,
    model: Option<String>,
    workspace: Option<String>,
}

async fn save_settings(State(app): State<App>, Json(body): Json<SettingsBody>) -> Json<Value> {
    if let Some(value) = clean(body.gateway) {
        let _ = app.store.set("gateway", &value).await;
    }
    if let Some(value) = clean(body.token) {
        let _ = app.store.set("token", &value).await;
    }
    if let Some(value) = clean(body.model) {
        let _ = app.store.set("model", &value).await;
    }
    if let Some(value) = clean(body.workspace) {
        let _ = app.store.set("workspace", &value).await;
        let _ = tokio::fs::create_dir_all(&value).await;
    }
    bootstrap(State(app)).await
}

async fn pick_folder(State(app): State<App>) -> Json<Value> {
    let picked = tokio::task::spawn_blocking(|| {
        rfd::FileDialog::new()
            .set_title("Open the project folder")
            .pick_folder()
    })
    .await
    .ok()
    .flatten();
    if let Some(path) = picked {
        let _ = app
            .store
            .set("workspace", &path.display().to_string())
            .await;
    }
    bootstrap(State(app)).await
}

async fn file_tree(State(app): State<App>) -> Json<Value> {
    let workspace = workspace_of(&app.store).await;
    let tree = workspace::tree(&workspace).await.unwrap_or_default();
    Json(json!({ "workspace": workspace.display().to_string(), "tree": tree }))
}

#[derive(Deserialize)]
struct FileQuery {
    path: String,
}

async fn read_file(State(app): State<App>, Query(query): Query<FileQuery>) -> Json<Value> {
    let workspace = workspace_of(&app.store).await;
    match workspace::read_file(&workspace, &query.path).await {
        Ok(content) => Json(json!({ "path": query.path, "content": content })),
        Err(err) => Json(json!({ "error": err.to_string() })),
    }
}

#[derive(Deserialize)]
struct FileBody {
    path: String,
    content: String,
}

async fn write_file(State(app): State<App>, Json(body): Json<FileBody>) -> Json<Value> {
    let workspace = workspace_of(&app.store).await;
    match workspace::write_file(&workspace, &body.path, &body.content).await {
        Ok(path) => Json(json!({ "ok": true, "path": path })),
        Err(err) => Json(json!({ "error": err.to_string() })),
    }
}

async fn notes(State(app): State<App>) -> Json<Value> {
    Json(json!({ "notes": app.store.notes().await.unwrap_or_default() }))
}

#[derive(Deserialize)]
struct NoteBody {
    title: Option<String>,
    body: String,
}

async fn add_note(State(app): State<App>, Json(body): Json<NoteBody>) -> Json<Value> {
    let title = body.title.unwrap_or_else(|| "Note".into());
    let _ = app.store.add_note(title.trim(), body.body.trim()).await;
    notes(State(app)).await
}

async fn delete_note(State(app): State<App>, Path(id): Path<i64>) -> Json<Value> {
    let _ = app.store.delete_note(id).await;
    notes(State(app)).await
}

async fn connector_view(State(app): State<App>) -> Json<Value> {
    let connectors = app.store.connectors().await.unwrap_or_default();
    Json(connector_flags(&connectors))
}

async fn save_connectors(State(app): State<App>, Json(body): Json<Value>) -> Json<Value> {
    let connectors = app.store.merge_connectors(&body).await.unwrap_or_default();
    Json(connector_flags(&connectors))
}

#[derive(Deserialize)]
struct TestBody {
    platform: String,
}

async fn test_connector(State(app): State<App>, Json(body): Json<TestBody>) -> Json<Value> {
    let connectors = app.store.connectors().await.unwrap_or_default();
    match connectors::test(&app.http, &connectors, &body.platform).await {
        Ok(message) => Json(json!({ "ok": true, "message": message })),
        Err(err) => Json(json!({ "ok": false, "message": err.to_string() })),
    }
}

async fn clear_messages(State(app): State<App>) -> Json<Value> {
    let _ = app.store.clear_messages().await;
    Json(json!({ "ok": true }))
}

#[derive(Deserialize)]
struct ChatBody {
    message: String,
    model: Option<String>,
    open_path: Option<String>,
}

async fn chat(State(app): State<App>, Json(body): Json<ChatBody>) -> impl IntoResponse {
    let message = body.message.trim().to_string();
    if message.is_empty() {
        return Sse::new(stream::iter(vec![Ok::<_, std::convert::Infallible>(
            SseEvent::default().data(r#"{"type":"error","text":"Write a message first."}"#),
        )]))
        .into_response();
    }
    let chat_id = match app.store.active_chat().await {
        Ok(id) => id,
        Err(err) => {
            return Sse::new(stream::iter(vec![Ok::<_, std::convert::Infallible>(
                SseEvent::default().data(format!(
                    r#"{{"type":"error","text":"{}"}}"#,
                    err.to_string().replace('"', "'")
                )),
            )]))
            .into_response();
        }
    };
    let _ = app.store.add_message(chat_id, "user", &message).await;
    let token = app
        .store
        .get("token")
        .await
        .ok()
        .flatten()
        .unwrap_or_default();
    if token.is_empty() {
        return Sse::new(stream::iter(vec![Ok::<_, std::convert::Infallible>(
            SseEvent::default()
                .data(r#"{"type":"error","text":"Add the gateway API key in the chat settings."}"#),
        )]))
        .into_response();
    }
    let preference = body
        .model
        .filter(|value| matches!(value.as_str(), "fast" | "deep" | "auto"))
        .or(app.store.get("model").await.ok().flatten())
        .filter(|value| matches!(value.as_str(), "fast" | "deep" | "auto"))
        .unwrap_or_else(|| "fast".into());
    let _ = app.store.set("model", &preference).await;
    let model = match preference.as_str() {
        "deep" => "deep".to_string(),
        "auto" if message.len() > 700 => "deep".to_string(),
        _ => "fast".to_string(),
    };
    let (tx, rx) = mpsc::unbounded_channel();
    let (stop, wake) = arm_stop(&app).await;
    let turn = agent::Turn {
        store: app.store.clone(),
        http: app.http.clone(),
        gateway: app
            .store
            .get("gateway")
            .await
            .ok()
            .flatten()
            .unwrap_or_else(|| "http://127.0.0.1:11434".into()),
        token,
        model,
        workspace: workspace_of(&app.store).await,
        open_path: body.open_path.unwrap_or_default(),
        user_text: message,
        chat_id,
        stop,
        wake,
    };
    tokio::spawn(agent::run(turn, tx));
    let store = app.store.clone();
    let stream = stream::unfold(
        (rx, String::new(), false),
        move |(mut rx, mut acc, done)| {
            let store = store.clone();
            async move {
                if done {
                    return None;
                }
                let event = rx.recv().await?;
                let (payload, finished) = match event {
                    Event::Status(text) => (json!({"type":"status","text":text}), false),
                    Event::Activity {
                        action,
                        path,
                        detail,
                    } => (
                        json!({"type":"activity","action":action,"path":path,"detail":detail}),
                        false,
                    ),
                    Event::File {
                        path,
                        checkpoint,
                        diff,
                    } => (
                        json!({"type":"file","path":path,"checkpoint":checkpoint,"diff":diff}),
                        false,
                    ),
                    Event::Delta(text) => {
                        acc.push_str(&text);
                        (json!({"type":"delta","text":text}), false)
                    }
                    Event::Replace(text) => {
                        acc = text.clone();
                        (json!({"type":"replace","text":text}), false)
                    }
                    Event::Done => {
                        if !acc.trim().is_empty() {
                            let _ = store.add_message(chat_id, "assistant", &acc).await;
                        }
                        (json!({"type":"done"}), true)
                    }
                };
                Some((
                    Ok::<SseEvent, std::convert::Infallible>(
                        SseEvent::default().data(payload.to_string()),
                    ),
                    (rx, acc, finished),
                ))
            }
        },
    );
    Sse::new(stream).into_response()
}

#[derive(Deserialize)]
struct TitleBody {
    title: Option<String>,
}

async fn new_chat(State(app): State<App>, Json(body): Json<TitleBody>) -> Json<Value> {
    let _ = app
        .store
        .create_chat(body.title.as_deref().unwrap_or("New chat"))
        .await;
    bootstrap(State(app)).await
}

async fn open_chat(State(app): State<App>, Path(id): Path<i64>) -> Json<Value> {
    let _ = app.store.open_chat(id).await;
    bootstrap(State(app)).await
}

async fn remove_chat(State(app): State<App>, Path(id): Path<i64>) -> Json<Value> {
    let _ = app.store.delete_chat(id).await;
    bootstrap(State(app)).await
}

async fn stop_chat(State(app): State<App>) -> Json<Value> {
    app.stop_flag.lock().await.store(true, Ordering::SeqCst);
    app.stop_wake.lock().await.notify_waiters();
    Json(json!({ "ok": true }))
}

#[derive(Deserialize)]
struct UndoBody {
    id: i64,
}

async fn undo_change(State(app): State<App>, Json(body): Json<UndoBody>) -> Json<Value> {
    let Some((path, before)) = app.store.undo_checkpoint(body.id).await.ok().flatten() else {
        return Json(json!({ "ok": false, "error": "Nothing to undo." }));
    };
    let workspace = workspace_of(&app.store).await;
    let restored = if before.is_empty() {
        workspace::remove_file(&workspace, &path)
            .await
            .map(|()| path.clone())
    } else {
        workspace::write_file(&workspace, &path, &before).await
    };
    match restored {
        Ok(path) => Json(json!({ "ok": true, "path": path, "content": before })),
        Err(err) => Json(json!({ "ok": false, "error": err.to_string() })),
    }
}

#[derive(Deserialize)]
struct RunBody {
    command: String,
}

async fn run_in_folder(State(app): State<App>, Json(body): Json<RunBody>) -> Json<Value> {
    let workspace = workspace_of(&app.store).await;
    match workspace::run_command(&workspace, body.command.trim()).await {
        Ok(output) => Json(json!({ "ok": true, "output": output })),
        Err(err) => Json(json!({ "ok": false, "output": err.to_string() })),
    }
}

async fn arm_stop(app: &App) -> (Arc<AtomicBool>, Arc<Notify>) {
    let previous = app.stop_flag.lock().await.clone();
    previous.store(true, Ordering::SeqCst);
    app.stop_wake.lock().await.notify_waiters();
    let flag = Arc::new(AtomicBool::new(false));
    let wake = Arc::new(Notify::new());
    *app.stop_flag.lock().await = flag.clone();
    *app.stop_wake.lock().await = wake.clone();
    (flag, wake)
}

async fn workspace_of(store: &Store) -> PathBuf {
    store
        .get("workspace")
        .await
        .ok()
        .flatten()
        .map(PathBuf::from)
        .unwrap_or_else(default_workspace)
}

async fn ensure_workspace(store: &Store) -> anyhow::Result<()> {
    let path = match store.get("workspace").await? {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => {
            let path = default_workspace();
            store.set("workspace", &path.display().to_string()).await?;
            path
        }
    };
    tokio::fs::create_dir_all(&path).await?;
    let readme = path.join("README.md");
    if !readme.exists() {
        tokio::fs::write(
            &readme,
            "# RustForge workspace\n\nThis folder is on your PC. Ask the chat to build here and the files open beside the conversation.\n",
        )
        .await?;
    }
    Ok(())
}

fn default_workspace() -> PathBuf {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join("Documents").join("RustForge")
}

fn data_dir() -> PathBuf {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".rustforge")
}

fn clean(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}
