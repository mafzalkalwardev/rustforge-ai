//! Thin wrapper around `cargo check --message-format=json`.
//!
//! FR-2 requires that only the exact compiler errors travel to the server, so
//! warnings and the rest of the verbose cargo output are dropped here.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use anyhow::{Context, Result};
use serde_json::Value;
use tokio::process::Command;

/// A single compiler error.
#[derive(Debug, Clone)]
pub struct Diagnostic {
    /// File the error was reported in, relative to the project directory.
    pub file: Option<PathBuf>,
    /// One based line number.
    pub line: Option<u32>,
    /// One based column number.
    pub column: Option<u32>,
    /// Error code, for example `E0308`.
    pub code: Option<String>,
    /// Human readable error message.
    pub message: String,
}

impl Diagnostic {
    /// Render the diagnostic as a single line.
    pub fn render(&self) -> String {
        let location = match (&self.file, self.line) {
            (Some(file), Some(line)) => format!("{}:{}", file.display(), line),
            (Some(file), None) => file.display().to_string(),
            _ => "<unknown>".to_string(),
        };
        match &self.code {
            Some(code) => format!("{location} [{code}]: {}", self.message),
            None => format!("{location}: {}", self.message),
        }
    }
}

/// The outcome of a `cargo check` run.
#[derive(Debug, Clone, Default)]
pub struct CheckOutcome {
    /// Whether the crate compiled without errors.
    pub success: bool,
    /// The errors that were reported.
    pub diagnostics: Vec<Diagnostic>,
    /// How many warnings were suppressed.
    pub warnings_suppressed: usize,
    /// How many cargo JSON messages were parsed.
    pub messages_parsed: usize,
    /// Tail of the human readable cargo output.
    pub stderr_tail: String,
}

/// Run `cargo check` inside `project_dir` and collect the errors.
pub async fn run_check(project_dir: &Path, extra_args: &[String]) -> Result<CheckOutcome> {
    let mut command = Command::new("cargo");
    command
        .arg("check")
        .arg("--message-format=json")
        .arg("--all-targets")
        .args(extra_args)
        .current_dir(project_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let output = command
        .output()
        .await
        .context("failed to run `cargo check`; make sure cargo is installed and on PATH")?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    let mut outcome = CheckOutcome {
        success: output.status.success(),
        warnings_suppressed: 0,
        messages_parsed: 0,
        stderr_tail: tail(&stderr, 20),
        diagnostics: Vec::new(),
    };

    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        outcome.messages_parsed += 1;

        match value.get("reason").and_then(Value::as_str) {
            Some("compiler-message") => {
                let Some(message) = value.get("message") else {
                    continue;
                };
                let level = message
                    .get("level")
                    .and_then(Value::as_str)
                    .unwrap_or("error");
                if level != "error" && level != "failure-note" {
                    outcome.warnings_suppressed += 1;
                    continue;
                }
                outcome.diagnostics.push(parse_diagnostic(message));
            }
            Some("build-finished") => {
                if let Some(success) = value.get("success").and_then(Value::as_bool) {
                    outcome.success = success;
                }
            }
            _ => {}
        }
    }

    Ok(outcome)
}

/// Convert a cargo compiler message into a [`Diagnostic`].
fn parse_diagnostic(message: &Value) -> Diagnostic {
    let spans = message.get("spans").and_then(Value::as_array);
    let primary = spans.and_then(|list| {
        list.iter()
            .find(|span| {
                span.get("is_primary")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            })
            .or_else(|| list.first())
    });

    Diagnostic {
        file: primary
            .and_then(|span| span.get("file_name"))
            .and_then(Value::as_str)
            .map(PathBuf::from),
        line: primary
            .and_then(|span| span.get("line_start"))
            .and_then(Value::as_u64)
            .map(|value| value as u32),
        column: primary
            .and_then(|span| span.get("column_start"))
            .and_then(Value::as_u64)
            .map(|value| value as u32),
        code: message
            .get("code")
            .and_then(|code| code.get("code"))
            .and_then(Value::as_str)
            .map(str::to_string),
        message: message
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown error")
            .to_string(),
    }
}

/// Last `count` lines of a text block.
fn tail(text: &str, count: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(count);
    lines[start..].join("\n")
}
