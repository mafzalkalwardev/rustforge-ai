//! The project folder on this PC. Every path stays inside it.

use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{anyhow, Result};
use serde::Serialize;

const SKIP_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    "dist",
    ".next",
    "__pycache__",
];

const MAX_FILES: usize = 400;
const MAX_DEPTH: usize = 6;

/// One row in the file tree.
#[derive(Debug, Serialize)]
pub struct Node {
    pub name: String,
    pub path: String,
    pub dir: bool,
    pub children: Vec<Node>,
}

/// A search hit.
#[derive(Debug, Serialize)]
pub struct Hit {
    pub path: String,
    pub line: usize,
    pub text: String,
}

/// Join a user path onto the workspace and reject anything that escapes it.
pub fn resolve(root: &Path, rel: &str) -> Result<PathBuf> {
    let rel = rel.trim().trim_start_matches(['/', '\\']);
    if rel.is_empty() {
        return Err(anyhow!("path is required"));
    }
    let mut out = root.to_path_buf();
    for part in Path::new(rel).components() {
        match part {
            Component::Normal(name) => {
                let name = name.to_string_lossy();
                if name.contains('\0') {
                    return Err(anyhow!("invalid path"));
                }
                out.push(name.as_ref());
            }
            Component::CurDir => {}
            _ => return Err(anyhow!("that path is outside the folder")),
        }
    }
    Ok(out)
}

/// Relative path from the workspace, using forward slashes.
pub fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|part| part.as_os_str().to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join("/")
}

/// Read a text file from the workspace.
pub async fn read_file(root: &Path, rel: &str) -> Result<String> {
    let path = resolve(root, rel)?;
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|_| anyhow!("could not read {rel}"))?;
    if bytes.len() > 1_000_000 {
        return Err(anyhow!("file is larger than 1 MB"));
    }
    String::from_utf8(bytes).map_err(|_| anyhow!("file is not text"))
}

/// Write a text file, creating parent folders.
pub async fn write_file(root: &Path, rel: &str, content: &str) -> Result<String> {
    if content.len() > 1_000_000 {
        return Err(anyhow!("file is larger than 1 MB"));
    }
    let path = resolve(root, rel)?;
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(&path, content).await?;
    Ok(relative(root, &path))
}

/// Delete a file inside the workspace.
pub async fn remove_file(root: &Path, rel: &str) -> Result<()> {
    let path = resolve(root, rel)?;
    if path.is_file() {
        tokio::fs::remove_file(path).await?;
    }
    Ok(())
}

/// A short line diff for the chat.
pub fn diff_preview(before: &str, after: &str) -> String {
    if before == after {
        return "(no text change)".into();
    }
    if before.is_empty() {
        return after
            .lines()
            .take(12)
            .map(|line| format!("+ {line}"))
            .collect::<Vec<_>>()
            .join("\n");
    }
    let old: Vec<&str> = before.lines().collect();
    let new: Vec<&str> = after.lines().collect();
    let mut out = Vec::new();
    let rows = old.len().max(new.len());
    for index in 0..rows {
        let left = old.get(index).copied().unwrap_or("");
        let right = new.get(index).copied().unwrap_or("");
        if left == right {
            continue;
        }
        if index < old.len() {
            out.push(format!("- {left}"));
        }
        if index < new.len() {
            out.push(format!("+ {right}"));
        }
        if out.len() >= 16 {
            out.push("…".into());
            break;
        }
    }
    if out.is_empty() {
        "(no text change)".into()
    } else {
        out.join("\n")
    }
}

/// Reject commands that would damage the machine. Ordinary project commands stay allowed.
pub fn command_rejected(command: &str) -> Option<&'static str> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Some("command is empty");
    }
    if trimmed.len() > 180 || trimmed.contains('\n') || trimmed.contains('\r') {
        return Some("use one short command");
    }
    let lower = trimmed.to_ascii_lowercase();
    const BLOCKED: &[&str] = &[
        "shutdown",
        "restart-computer",
        "format ",
        "del /s",
        "erase /s",
        "rmdir /s",
        "rd /s",
        "rm -rf",
        "rm -fr",
        "reg delete",
        "cipher /w",
        "diskpart",
        "mkfs",
        "dd if=",
        "remove-item",
        "clear-disk",
        "format-volume",
    ];
    if BLOCKED.iter().any(|needle| lower.contains(needle)) {
        Some("that command is blocked")
    } else {
        None
    }
}

/// Run one command in the workspace and capture the output.
pub async fn run_command(root: &Path, command: &str) -> Result<String> {
    if let Some(reason) = command_rejected(command) {
        return Err(anyhow!(reason));
    }
    let child = tokio::process::Command::new("cmd")
        .args(["/C", command])
        .current_dir(root)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let output = match tokio::time::timeout(Duration::from_secs(20), child.wait_with_output()).await
    {
        Ok(result) => result?,
        Err(_) => return Err(anyhow!("stopped after 20 seconds")),
    };
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    let err = String::from_utf8_lossy(&output.stderr);
    if !err.trim().is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(err.trim_end());
    }
    let code = output.status.code().unwrap_or(-1);
    if !text.ends_with('\n') && !text.is_empty() {
        text.push('\n');
    }
    text.push_str(&format!("(exit {code})"));
    Ok(text.chars().take(4000).collect())
}

/// List the workspace as a tree.
pub async fn tree(root: &Path) -> Result<Vec<Node>> {
    let mut count = 0;
    let nodes = read_dir(root, root, 0, &mut count).await?;
    Ok(nodes)
}

/// Search text files for a short query.
pub async fn search(root: &Path, query: &str) -> Result<Vec<Hit>> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let mut hits = Vec::new();
    walk_search(root, root, query, &mut hits).await?;
    Ok(hits)
}

async fn read_dir(root: &Path, dir: &Path, depth: usize, count: &mut usize) -> Result<Vec<Node>> {
    if depth > MAX_DEPTH || *count > MAX_FILES {
        return Ok(Vec::new());
    }
    let mut entries = match tokio::fs::read_dir(dir).await {
        Ok(entries) => entries,
        Err(_) => return Ok(Vec::new()),
    };
    let mut nodes = Vec::new();
    while let Some(entry) = entries.next_entry().await? {
        if *count > MAX_FILES {
            break;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') && name != ".env.example" {
            continue;
        }
        let file_type = entry.file_type().await?;
        let path = entry.path();
        if file_type.is_dir() {
            if SKIP_DIRS.contains(&name.as_str()) {
                continue;
            }
            let children = Box::pin(read_dir(root, &path, depth + 1, count)).await?;
            nodes.push(Node {
                name,
                path: relative(root, &path),
                dir: true,
                children,
            });
        } else if file_type.is_file() {
            *count += 1;
            nodes.push(Node {
                name,
                path: relative(root, &path),
                dir: false,
                children: Vec::new(),
            });
        }
    }
    nodes.sort_by(|a, b| b.dir.cmp(&a.dir).then(a.name.cmp(&b.name)));
    Ok(nodes)
}

async fn walk_search(root: &Path, dir: &Path, query: &str, hits: &mut Vec<Hit>) -> Result<()> {
    if hits.len() >= 40 {
        return Ok(());
    }
    let mut entries = match tokio::fs::read_dir(dir).await {
        Ok(entries) => entries,
        Err(_) => return Ok(()),
    };
    while let Some(entry) = entries.next_entry().await? {
        if hits.len() >= 40 {
            break;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if SKIP_DIRS.contains(&name.as_str()) || (name.starts_with('.') && name != ".env.example") {
            continue;
        }
        let path = entry.path();
        let file_type = entry.file_type().await?;
        if file_type.is_dir() {
            Box::pin(walk_search(root, &path, query, hits)).await?;
            continue;
        }
        if !is_text_name(&name) {
            continue;
        }
        let Ok(bytes) = tokio::fs::read(&path).await else {
            continue;
        };
        if bytes.len() > 400_000 {
            continue;
        }
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        let lowered = query.to_ascii_lowercase();
        for (index, line) in text.lines().enumerate() {
            if line.to_ascii_lowercase().contains(&lowered) {
                hits.push(Hit {
                    path: relative(root, &path),
                    line: index + 1,
                    text: line.trim().chars().take(180).collect(),
                });
                if hits.len() >= 40 {
                    break;
                }
            }
        }
    }
    Ok(())
}

fn is_text_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        ".rs", ".html", ".css", ".js", ".ts", ".tsx", ".jsx", ".json", ".md", ".txt", ".py",
        ".toml", ".yml", ".yaml", ".sql", ".svg",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

/// Pull `file:path` fences out of a model reply.
pub fn extract_fences(text: &str) -> Vec<(String, String)> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut files = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let trimmed = lines[index].trim();
        if let Some(header) = trimmed.strip_prefix("```") {
            let path = fence_path(header.trim());
            index += 1;
            let start = index;
            while index < lines.len() && !lines[index].trim().starts_with("```") {
                index += 1;
            }
            if let Some(path) = path {
                let body = lines[start..index].join("\n");
                if !body.trim().is_empty() {
                    files.push((path, body));
                }
            }
        }
        index += 1;
    }
    files
}

fn fence_path(header: &str) -> Option<String> {
    let header = header.trim().trim_matches('`');
    if let Some(path) = header.strip_prefix("file:") {
        let path = path.trim();
        if looks_like_path(path) {
            return Some(path.to_string());
        }
    }
    let last = header.split_whitespace().last().unwrap_or("");
    if looks_like_path(last) {
        return Some(last.to_string());
    }
    None
}

fn looks_like_path(value: &str) -> bool {
    !value.is_empty()
        && value.len() < 180
        && !value.contains("://")
        && value.contains('.')
        && !value.contains('*')
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "/._-\\".contains(ch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parent_segments_are_rejected() {
        let root = Path::new("D:/work/app");
        assert!(resolve(root, "../secret.env").is_err());
        assert!(resolve(root, "src/main.rs").is_ok());
    }

    #[test]
    fn fences_carry_a_path() {
        let text = "Here\n```html index.html\n<h1>Hi</h1>\n```\n";
        let files = extract_fences(text);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].0, "index.html");
        assert!(files[0].1.contains("<h1>"));
    }

    #[test]
    fn a_line_change_shows_both_sides() {
        let diff = diff_preview("hello\n", "hi\n");
        assert!(diff.contains("- hello"));
        assert!(diff.contains("+ hi"));
    }

    #[test]
    fn destructive_commands_are_blocked() {
        assert!(command_rejected("echo ok").is_none());
        assert!(command_rejected("rmdir /s /q C:\\").is_some());
    }
}
