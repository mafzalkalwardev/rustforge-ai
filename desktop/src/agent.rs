//! Local tool loop. The model runs on the gateway. Files, memory, and
//! connectors run on this PC, and each step is reported to the chat.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use futures_util::StreamExt;
use serde_json::{json, Value};
use tokio::sync::{mpsc::UnboundedSender, Notify};

use crate::connectors;
use crate::store::Store;
use crate::workspace;

pub enum Event {
    Status(String),
    Activity {
        action: String,
        path: String,
        detail: String,
    },
    File {
        path: String,
        checkpoint: i64,
        diff: String,
    },
    Delta(String),
    Replace(String),
    Done,
}

pub struct Turn {
    pub store: Store,
    pub http: reqwest::Client,
    pub gateway: String,
    pub token: String,
    pub model: String,
    pub workspace: PathBuf,
    pub open_path: String,
    pub user_text: String,
    pub chat_id: i64,
    pub stop: Arc<AtomicBool>,
    pub wake: Arc<Notify>,
}

pub async fn run(turn: Turn, tx: UnboundedSender<Event>) {
    if let Err(err) = run_inner(turn, &tx).await {
        let _ = tx.send(Event::Delta(format!("\n\n{}", friendly(&err))));
    }
    let _ = tx.send(Event::Done);
}

fn friendly(err: &anyhow::Error) -> String {
    let text = err.to_string();
    let lower = text.to_ascii_lowercase();
    if lower.contains("error sending request")
        || lower.contains("connection refused")
        || lower.contains("timed out")
    {
        "The model is offline. Connect the gateway tunnel, then try again.".into()
    } else {
        text.chars().take(300).collect()
    }
}

async fn run_inner(turn: Turn, tx: &UnboundedSender<Event>) -> Result<()> {
    let _ = tx.send(Event::Status(format!(
        "{} model is reading the open file…",
        if turn.model == "deep" { "Deep" } else { "Fast" }
    )));
    let context = project_context(&turn).await;
    let mut history = turn
        .store
        .messages_for(turn.chat_id)
        .await
        .unwrap_or_default();
    if history
        .last()
        .is_some_and(|line| line.role == "user" && line.content == turn.user_text)
    {
        history.pop();
    }
    let mut messages = vec![json!({
        "role": "system",
        "content": format!("{STYLE}\n\n{context}")
    })];
    let start = history.len().saturating_sub(4);
    for line in &history[start..] {
        let content = if line.role == "assistant" && line.content.contains("Updated ") {
            "A previous file edit was saved.".to_string()
        } else {
            line.content.chars().take(280).collect()
        };
        messages.push(json!({ "role": line.role, "content": content }));
    }
    messages.push(json!({ "role": "user", "content": turn.user_text }));

    let mut written = Vec::new();
    let (mut text, streamed, stopped) = stream_reply(&turn, &messages, tx).await?;
    if stopped {
        let note = if streamed { "\n\nStopped." } else { "Stopped." };
        let _ = tx.send(Event::Delta(note.into()));
        return Ok(());
    }
    let mut streamed_reply = streamed;
    let mut looked = false;
    let step = apply_reply(&turn, tx, &text, &mut written, true).await?;
    if step.stopped {
        return Ok(());
    }
    if written.is_empty() && !step.notes.is_empty() {
        looked = true;
        let _ = tx.send(Event::Status("Using what it found…".into()));
        messages.push(json!({
            "role": "assistant",
            "content": text.chars().take(160).collect::<String>()
        }));
        messages.push(json!({
            "role": "user",
            "content": lookup_prompt(&step.notes, wants_file_change(&turn.user_text))
        }));
        let (retry, streamed_next, stopped) = stream_reply(&turn, &messages, tx).await?;
        if stopped {
            let _ = tx.send(Event::Delta("\n\nStopped.".into()));
            return Ok(());
        }
        text = retry;
        streamed_reply = streamed_next;
        let step = apply_reply(
            &turn,
            tx,
            &text,
            &mut written,
            wants_file_change(&turn.user_text),
        )
        .await?;
        if step.stopped {
            return Ok(());
        }
    }
    if written.is_empty() && wants_file_change(&turn.user_text) {
        let _ = tx.send(Event::Status("Applying the edit…".into()));
        messages.push(json!({
            "role": "assistant",
            "content": text.chars().take(200).collect::<String>()
        }));
        messages.push(json!({
            "role": "user",
            "content": "That did not change a file. Reply with only the JSON edit or write_file object."
        }));
        let (retry, streamed_next, stopped) = stream_reply(&turn, &messages, tx).await?;
        if stopped {
            let _ = tx.send(Event::Delta("\n\nStopped.".into()));
            return Ok(());
        }
        text = retry;
        streamed_reply = streamed_next;
        let step = apply_reply(&turn, tx, &text, &mut written, true).await?;
        if step.stopped {
            return Ok(());
        }
    }
    if !written.is_empty() {
        let note = spoken_note(&text);
        let summary = if note.is_empty() {
            format!("Updated {}.", written.join(", "))
        } else {
            format!("{note}\n\nUpdated {}.", written.join(", "))
        };
        let _ = tx.send(Event::Replace(summary));
    } else if looked || !json_tool_calls(&text).is_empty() {
        let note = spoken_note(&text);
        let clean = if note.is_empty() || note.to_ascii_lowercase().contains("updated") {
            "I looked through the folder. The step above has what I found.".into()
        } else {
            note
        };
        let _ = tx.send(Event::Replace(clean));
    } else if !streamed_reply && !text.trim().is_empty() {
        let _ = tx.send(Event::Delta(text));
    }
    Ok(())
}

const STYLE: &str = "You are RustForge, a coding agent working in the user's folder on their PC. \
Work like a hands-on engineer: do the task, keep the change small, and match the user's language. \
Do not refuse local edits. Do not explain the plan before the change. \
When a file must be created or replaced, reply with one JSON object and nothing before it: \
{\"name\":\"write_file\",\"arguments\":{\"path\":\"relative/file.ext\",\"content\":\"full file\"}} \
When only part of a file changes, reply with: \
{\"name\":\"edit\",\"arguments\":{\"path\":\"relative/file.ext\",\"find\":\"exact existing text\",\"replace\":\"new text\"}} \
To save a note: {\"name\":\"remember\",\"arguments\":{\"title\":\"...\",\"body\":\"...\"}} \
To publish only when asked: {\"name\":\"publish\",\"arguments\":{\"platform\":\"github|x|linkedin|hashnode|devto|reddit|telegram|discord|mastodon\",\"title\":\"...\",\"body\":\"...\"}} \
When the user asks to run or test something, reply with {\"name\":\"run\",\"arguments\":{\"command\":\"one command\"}}. \
To look through the project first, reply with {\"name\":\"read_file\",\"arguments\":{\"path\":\"file.ext\"}} or {\"name\":\"search\",\"arguments\":{\"query\":\"text\"}}. The result is sent back so you can answer or edit. \
Files the user marks with @ are included below. \
After the JSON, one short sentence. If no file change is needed, answer in plain text with no JSON. \
The words Updated file.txt do not change a file. Only the JSON object does.";

struct Follow {
    stopped: bool,
    notes: Vec<String>,
}

fn is_lookup(name: &str) -> bool {
    matches!(name, "list_dir" | "read_file" | "search" | "recall" | "run")
}

fn lookup_prompt(notes: &[String], allow_write: bool) -> String {
    let mut body = String::from("Results from the folder:\n");
    for note in notes.iter().take(2) {
        body.push_str(note);
        body.push('\n');
        if body.len() > 2400 {
            break;
        }
    }
    if allow_write {
        body.push_str("If a file should change, reply with only a JSON edit or write_file object. Otherwise answer in plain text.");
    } else {
        body.push_str("Answer in plain text. Do not change a file.");
    }
    body
}

async fn apply_reply(
    turn: &Turn,
    tx: &UnboundedSender<Event>,
    text: &str,
    written: &mut Vec<String>,
    allow_write: bool,
) -> Result<Follow> {
    let mut notes = Vec::new();
    for call in json_tool_calls(text) {
        if turn.stop.load(Ordering::SeqCst) {
            let _ = tx.send(Event::Delta("\n\nStopped.".into()));
            return Ok(Follow {
                stopped: true,
                notes,
            });
        }
        let name = call["function"]["name"].as_str().unwrap_or("");
        let args = arguments(&call["function"]["arguments"]);
        if !allow_write && matches!(name, "write_file" | "edit") {
            continue;
        }
        let result = exec(turn, tx, name, &args, written).await;
        let path = if name == "run" {
            args.get("command")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        } else {
            args.get("path")
                .or_else(|| args.get("query"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        if is_lookup(name) {
            let clip: String = result.chars().take(900).collect();
            notes.push(format!("{name} {path}: {clip}"));
        }
        let _ = tx.send(Event::Activity {
            action: name.to_string(),
            path,
            detail: trim_detail(&result),
        });
    }
    if allow_write {
        for (path, content) in workspace::extract_fences(text) {
            match save_file(turn, tx, &path, &content, written).await {
                Ok(detail) => {
                    let _ = tx.send(Event::Activity {
                        action: "write_file".into(),
                        path,
                        detail: trim_detail(&detail),
                    });
                }
                Err(err) => {
                    let _ = tx.send(Event::Activity {
                        action: "write_file".into(),
                        path,
                        detail: err,
                    });
                }
            }
        }
    }
    Ok(Follow {
        stopped: false,
        notes,
    })
}

fn wants_file_change(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "change", "edit", "write", "create", "add ", "update", "replace", "fix ", "make ",
    ]
    .iter()
    .any(|word| lower.contains(word))
}

async fn exec(
    turn: &Turn,
    tx: &UnboundedSender<Event>,
    name: &str,
    args: &Value,
    written: &mut Vec<String>,
) -> String {
    let path = args.get("path").and_then(Value::as_str).unwrap_or("");
    let outcome = match name {
        "list_dir" => workspace::tree(&turn.workspace)
            .await
            .map(|nodes| serde_json::to_string(&nodes).unwrap_or_else(|_| "[]".into()))
            .map_err(|err| err.to_string()),
        "read_file" => workspace::read_file(&turn.workspace, path)
            .await
            .map_err(|err| err.to_string()),
        "edit" => match revised(&turn.workspace, path, args).await {
            Ok(content) => save_file(turn, tx, path, &content, written).await,
            Err(err) => Err(err.to_string()),
        },
        "write_file" => {
            let content = args.get("content").and_then(Value::as_str).unwrap_or("");
            save_file(turn, tx, path, content, written).await
        }
        "run" => {
            let command = args.get("command").and_then(Value::as_str).unwrap_or("");
            workspace::run_command(&turn.workspace, command)
                .await
                .map_err(|err| err.to_string())
        }
        "search" => {
            let query = args.get("query").and_then(Value::as_str).unwrap_or("");
            workspace::search(&turn.workspace, query)
                .await
                .map(|hits| serde_json::to_string(&hits).unwrap_or_else(|_| "[]".into()))
                .map_err(|err| err.to_string())
        }
        "remember" => {
            let body = args.get("body").and_then(Value::as_str).unwrap_or("");
            let title = args.get("title").and_then(Value::as_str).unwrap_or("Note");
            turn.store
                .add_note(title, body)
                .await
                .map(|id| format!("saved note {id}"))
                .map_err(|err| err.to_string())
        }
        "recall" => {
            let query = args.get("query").and_then(Value::as_str).unwrap_or("");
            turn.store
                .search_notes(query)
                .await
                .map(|notes| serde_json::to_string(&notes).unwrap_or_else(|_| "[]".into()))
                .map_err(|err| err.to_string())
        }
        "publish" => {
            let platform = args.get("platform").and_then(Value::as_str).unwrap_or("");
            let title = args.get("title").and_then(Value::as_str).unwrap_or("");
            let body = args.get("body").and_then(Value::as_str).unwrap_or("");
            let connectors = turn.store.connectors().await.unwrap_or_default();
            connectors::publish(&turn.http, &connectors, platform, title, body, path)
                .await
                .map_err(|err| err.to_string())
        }
        other => Err(format!("unknown tool {other}")),
    };
    match outcome {
        Ok(text) => text.chars().take(6000).collect(),
        Err(err) => format!("error: {err}"),
    }
}

async fn project_context(turn: &Turn) -> String {
    let listing = workspace::tree(&turn.workspace).await.unwrap_or_default();
    let mut count = 0;
    let names = outline(&listing, 0, &mut count);
    let mut body = format!("Folder: {}\nFiles:\n{names}", turn.workspace.display());
    if !turn.open_path.is_empty() {
        if let Ok(content) = workspace::read_file(&turn.workspace, &turn.open_path).await {
            let clip: String = content.chars().take(1200).collect();
            body.push_str(&format!(
                "\nThe file open in the editor is {}:\n{}\n",
                turn.open_path, clip
            ));
        }
    }
    for rel in mentioned(&turn.user_text) {
        if rel == turn.open_path {
            continue;
        }
        if let Ok(content) = workspace::read_file(&turn.workspace, &rel).await {
            let clip: String = content.chars().take(800).collect();
            body.push_str(&format!("\n@{rel}:\n{clip}\n"));
        }
    }
    body
}

async fn save_file(
    turn: &Turn,
    tx: &UnboundedSender<Event>,
    path: &str,
    content: &str,
    written: &mut Vec<String>,
) -> Result<String, String> {
    let before = workspace::read_file(&turn.workspace, path)
        .await
        .unwrap_or_default();
    let saved = workspace::write_file(&turn.workspace, path, content)
        .await
        .map_err(|err| err.to_string())?;
    let checkpoint = turn
        .store
        .add_checkpoint(turn.chat_id, &saved, &before)
        .await
        .unwrap_or(0);
    let diff = workspace::diff_preview(&before, content);
    if !written.contains(&saved) {
        written.push(saved.clone());
    }
    let _ = tx.send(Event::File {
        path: saved.clone(),
        checkpoint,
        diff,
    });
    Ok(format!("wrote {saved}"))
}

async fn revised(root: &std::path::Path, path: &str, args: &Value) -> Result<String> {
    let find = args.get("find").and_then(Value::as_str).unwrap_or("");
    let replace = args.get("replace").and_then(Value::as_str).unwrap_or("");
    if find.is_empty() {
        anyhow::bail!("edit needs the existing text in find");
    }
    let current = workspace::read_file(root, path).await?;
    if !current.contains(find) {
        anyhow::bail!("could not find that text in {path}");
    }
    Ok(current.replacen(find, replace, 1))
}

async fn stream_reply(
    turn: &Turn,
    messages: &[Value],
    tx: &UnboundedSender<Event>,
) -> Result<(String, bool, bool)> {
    let max_tokens = if turn.model == "deep" { 1400 } else { 900 };
    let response = turn
        .http
        .post(format!(
            "{}/v1/chat/completions",
            turn.gateway.trim_end_matches('/')
        ))
        .bearer_auth(&turn.token)
        .timeout(Duration::from_secs(600))
        .json(&json!({
            "model": turn.model,
            "stream": true,
            "tags": ["desktop"],
            "messages": messages,
            "temperature": 0.2,
            "max_tokens": max_tokens
        }))
        .send()
        .await?;
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        anyhow::bail!(
            "gateway returned {status}: {}",
            body.chars().take(300).collect::<String>()
        );
    }
    let mut incoming = response.bytes_stream();
    let mut pending = String::new();
    let mut full = String::new();
    let mut streamed = false;
    let mut stopped = false;
    let _ = tx.send(Event::Status("Writing…".into()));
    loop {
        if turn.stop.load(Ordering::SeqCst) {
            stopped = true;
            break;
        }
        tokio::select! {
            _ = turn.wake.notified() => {
                if turn.stop.load(Ordering::SeqCst) {
                    stopped = true;
                    break;
                }
            }
            chunk = incoming.next() => {
                let Some(chunk) = chunk else { break };
                pending.push_str(&String::from_utf8_lossy(&chunk?));
            }
        }
        while let Some(pos) = pending.find('\n') {
            let line = pending[..pos].trim().to_string();
            pending.drain(..=pos);
            let Some(data) = line.strip_prefix("data:") else {
                continue;
            };
            let data = data.trim();
            if data == "[DONE]" {
                continue;
            }
            let Ok(value) = serde_json::from_str::<Value>(data) else {
                continue;
            };
            if value.get("error").is_some() {
                anyhow::bail!("{}", value["error"]);
            }
            let delta = value["choices"][0]["delta"]["content"]
                .as_str()
                .unwrap_or("");
            if delta.is_empty() {
                continue;
            }
            full.push_str(delta);
            let trimmed = full.trim_start();
            if trimmed.starts_with('{') || trimmed.starts_with("```") {
                let _ = tx.send(Event::Status("Saving the file…".into()));
                continue;
            }
            streamed = true;
            let _ = tx.send(Event::Delta(delta.to_string()));
        }
    }
    if full.trim().is_empty() && !stopped {
        anyhow::bail!("the model returned an empty reply");
    }
    Ok((full, streamed, stopped))
}

fn json_tool_calls(text: &str) -> Vec<Value> {
    let mut found = Vec::new();
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'{' {
            index += 1;
            continue;
        }
        let Some((value, next)) = take_json(&text[index..]) else {
            index += 1;
            continue;
        };
        index += next;
        let named = value.get("name").and_then(Value::as_str).unwrap_or("");
        let (name, arguments) = if matches!(
            named,
            "list_dir"
                | "read_file"
                | "write_file"
                | "edit"
                | "search"
                | "remember"
                | "recall"
                | "publish"
                | "run"
        ) {
            (
                named.to_string(),
                value.get("arguments").cloned().unwrap_or_else(|| json!({})),
            )
        } else if value.get("path").is_some() && value.get("content").is_some() {
            ("write_file".to_string(), value.clone())
        } else if value.get("path").is_some() && value.get("find").is_some() {
            ("edit".to_string(), value.clone())
        } else {
            continue;
        };
        found.push(json!({
            "id": format!("json-{}", found.len()),
            "type": "function",
            "function": { "name": name, "arguments": arguments }
        }));
    }
    found
}

fn take_json(text: &str) -> Option<(Value, usize)> {
    let mut depth = 0;
    let mut in_string = false;
    let mut escape = false;
    for (index, ch) in text.char_indices() {
        if in_string {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    let slice = &text[..=index];
                    let value = serde_json::from_str(slice).ok()?;
                    return Some((value, slice.len()));
                }
            }
            _ => {}
        }
    }
    None
}

fn mentioned(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for word in text.split_whitespace() {
        let word = word.trim_matches(|ch: char| {
            matches!(ch, ',' | '.' | ';' | ':' | '(' | ')' | '"' | '\'' | '`')
        });
        let Some(path) = word.strip_prefix('@') else {
            continue;
        };
        if path.is_empty() || found.iter().any(|item: &String| item == path) {
            continue;
        }
        found.push(path.to_string());
        if found.len() == 2 {
            break;
        }
    }
    found
}

fn spoken_note(text: &str) -> String {
    let mut kept = String::new();
    let mut index = 0;
    while index < text.len() {
        let rest = &text[index..];
        if rest.starts_with('{') {
            if let Some((_, next)) = take_json(rest) {
                index += next;
                continue;
            }
        }
        if let Some(stripped) = rest.strip_prefix("```") {
            if let Some(close) = stripped.find("```") {
                index += 3 + close + 3;
                continue;
            }
        }
        let ch = rest.chars().next().unwrap_or(' ');
        kept.push(ch);
        index += ch.len_utf8();
    }
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn arguments(value: &Value) -> Value {
    match value {
        Value::String(text) => {
            serde_json::from_str(text).unwrap_or_else(|_| json!({ "input": text }))
        }
        Value::Object(_) => value.clone(),
        _ => json!({}),
    }
}

fn outline(nodes: &[workspace::Node], depth: usize, count: &mut usize) -> String {
    let mut lines = String::new();
    for node in nodes {
        if *count > 80 {
            break;
        }
        *count += 1;
        lines.push_str(&"  ".repeat(depth));
        lines.push_str(&node.path);
        if node.dir {
            lines.push('/');
        }
        lines.push('\n');
        if node.dir {
            lines.push_str(&outline(&node.children, depth + 1, count));
        }
    }
    lines
}

fn trim_detail(text: &str) -> String {
    text.chars().take(400).collect()
}

#[cfg(test)]
mod tests {
    use super::{is_lookup, json_tool_calls, spoken_note};

    #[test]
    fn a_json_fence_is_a_write() {
        let text = "```json\n{\"name\": \"write_file\", \"arguments\": {\"content\": \"hello from RustForge\", \"path\": \"hello.txt\"}}\n```";
        let calls = json_tool_calls(text);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0]["function"]["name"], "write_file");
        assert_eq!(calls[0]["function"]["arguments"]["path"], "hello.txt");
    }

    #[test]
    fn a_bare_path_object_is_a_write() {
        let calls = json_tool_calls(r#"{"path":"index.html","content":"<h1>Hi</h1>"}"#);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0]["function"]["name"], "write_file");
    }

    #[test]
    fn a_search_call_is_a_lookup() {
        let calls = json_tool_calls(r#"{"name":"search","arguments":{"query":"RustForge"}}"#);
        assert_eq!(calls[0]["function"]["name"], "search");
        assert!(is_lookup("search"));
        assert!(!is_lookup("write_file"));
    }

    #[test]
    fn an_edit_object_is_kept() {
        let calls = json_tool_calls(
            r#"{"name":"edit","arguments":{"path":"hello.txt","find":"hello","replace":"hi"}}"#,
        );
        assert_eq!(calls[0]["function"]["name"], "edit");
        assert_eq!(
            spoken_note("Done.\n{\"name\":\"edit\",\"arguments\":{\"path\":\"a\"}}"),
            "Done."
        );
    }
}
