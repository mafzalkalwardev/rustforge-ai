//! The token saving repair loop (FR-2).
//!
//! Instead of uploading whole repositories, only the item that contains the
//! compiler error is sent to the server. The model answers with the corrected
//! item, which is spliced back into the file and compiled again. The loop runs
//! at most five times.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use serde_json::json;

use crate::cargo_check::{self, CheckOutcome, Diagnostic};
use crate::client::RustForgeClient;
use crate::slicer;

/// Maximum number of repair attempts, as mandated by FR-2.
pub const MAX_ITERATIONS: u32 = 5;

/// Options controlling the repair loop.
#[derive(Debug, Clone)]
pub struct RepairOptions {
    /// Directory of the Rust project that should be repaired.
    pub project_dir: PathBuf,
    /// File to repair; defaults to the file reported by the compiler.
    pub target_file: Option<PathBuf>,
    /// Maximum number of iterations.
    pub max_iterations: u32,
    /// Model to use for the repair.
    pub model: Option<String>,
    /// When true the loop reports what it would do without writing anything.
    pub dry_run: bool,
}

/// The outcome of the repair loop.
#[derive(Debug, Clone, Default)]
pub struct RepairReport {
    /// How many iterations were executed.
    pub iterations: u32,
    /// Whether the project compiles cleanly now.
    pub fixed: bool,
    /// Whether a patch was written to disk.
    pub applied: bool,
    /// The errors that are still outstanding.
    pub diagnostics: Vec<Diagnostic>,
    /// A log of what happened in every iteration.
    pub history: Vec<String>,
}

/// Run the repair loop.
pub async fn run_repair(client: &RustForgeClient, options: &RepairOptions) -> Result<RepairReport> {
    let mut report = RepairReport::default();
    let max_iterations = options.max_iterations.clamp(1, MAX_ITERATIONS);

    for iteration in 1..=max_iterations {
        report.iterations = iteration;

        let outcome = cargo_check::run_check(&options.project_dir, &[]).await?;
        report.diagnostics = outcome.diagnostics.clone();

        if outcome.success {
            report.fixed = true;
            report.history.push(format!(
                "iteration {iteration}: the project compiles cleanly"
            ));
            break;
        }

        let Some(diagnostic) = outcome.diagnostics.first().cloned() else {
            report.history.push(format!(
                "iteration {iteration}: cargo failed without reporting an error"
            ));
            break;
        };

        let path = match resolve_target(
            &options.project_dir,
            options.target_file.as_deref(),
            &diagnostic,
        ) {
            Some(path) => path,
            None => {
                report.history.push(format!(
                    "iteration {iteration}: could not determine the file to repair"
                ));
                break;
            }
        };

        let source = std::fs::read_to_string(&path)
            .with_context(|| format!("failed to read {}", path.display()))?;

        // Extract only the item that contains the error (token saving).
        let item = match diagnostic.line {
            Some(line) => slicer::item_containing_line(&source, line as usize)?,
            None => None,
        };

        let (start_byte, end_byte, context, scope) = match &item {
            Some(item) => (
                item.start_byte,
                item.end_byte,
                item.text.clone(),
                format!(
                    "the item `{}` ({})",
                    item.name.clone().unwrap_or_else(|| "<anonymous>".into()),
                    item.kind
                ),
            ),
            None => (
                0,
                source.len(),
                source.clone(),
                "the whole file".to_string(),
            ),
        };

        let reply = match request_fix(
            client,
            options.model.as_deref(),
            &path,
            &outcome,
            &context,
            &scope,
        )
        .await
        {
            Ok(reply) => reply,
            Err(err) => {
                report
                    .history
                    .push(format!("iteration {iteration}: the request failed: {err}"));
                break;
            }
        };

        let Some(patch) = extract_code_block(&reply) else {
            report.history.push(format!(
                "iteration {iteration}: the model did not return a code block, retrying"
            ));
            continue;
        };

        if patch.trim().is_empty() {
            report.history.push(format!(
                "iteration {iteration}: the model returned an empty patch"
            ));
            continue;
        }

        let patched = format!("{}{}{}", &source[..start_byte], patch, &source[end_byte..]);

        if !slicer::is_valid_rust(&patched) {
            report.history.push(format!(
                "iteration {iteration}: the patch did not parse as Rust and was discarded"
            ));
            continue;
        }

        if options.dry_run {
            report.history.push(format!(
                "iteration {iteration}: dry run, the patch was not written"
            ));
            report.applied = false;
            continue;
        }

        std::fs::write(&path, &patched)
            .with_context(|| format!("failed to write {}", path.display()))?;
        report.applied = true;
        report.history.push(format!(
            "iteration {iteration}: patched {} ({} bytes of context sent)",
            path.display(),
            context.len()
        ));
    }

    Ok(report)
}

/// Determine which file has to be repaired.
fn resolve_target(
    project_dir: &Path,
    explicit: Option<&Path>,
    diagnostic: &Diagnostic,
) -> Option<PathBuf> {
    if let Some(path) = explicit {
        return Some(if path.is_absolute() {
            path.to_path_buf()
        } else {
            project_dir.join(path)
        });
    }

    let file = diagnostic.file.as_ref()?;
    Some(if file.is_absolute() {
        file.clone()
    } else {
        project_dir.join(file)
    })
}

/// Ask the model for a corrected version of the failing code.
async fn request_fix(
    client: &RustForgeClient,
    model: Option<&str>,
    path: &Path,
    outcome: &CheckOutcome,
    context: &str,
    scope: &str,
) -> Result<String> {
    let errors = outcome
        .diagnostics
        .iter()
        .map(Diagnostic::render)
        .collect::<Vec<_>>()
        .join("\n");

    let system = "You are a Rust compiler error repair bot. \
                  You receive the exact rustc errors and the source of the failing item. \
                  Reply with the complete corrected source of that item inside a single ```rust code block. \
                  Do not add explanations, do not wrap the code in additional markdown and never omit code.";

    let user = format!(
        "File: {}\n\
         Scope: {}\n\
         \n\
         Compiler errors:\n{errors}\n\
         \n\
         Current source:\n```rust\n{context}\n```\n\
         \n\
         Reply with the corrected source of {scope} in a single ```rust code block.",
        path.display(),
        scope,
    );

    let messages = vec![
        json!({ "role": "system", "content": system }),
        json!({ "role": "user", "content": user }),
    ];

    client.chat(&messages, model, false).await
}

/// Extract the contents of the first fenced code block of a reply.
pub fn extract_code_block(text: &str) -> Option<String> {
    let mut inside = false;
    let mut buffer: Vec<&str> = Vec::new();

    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            if inside {
                return Some(buffer.join("\n"));
            }
            inside = true;
            buffer.clear();
            continue;
        }
        if inside {
            buffer.push(line);
        }
    }

    if inside {
        return Some(buffer.join("\n"));
    }

    None
}

/// Render the report for the terminal.
pub fn render_report(report: &RepairReport) -> String {
    let mut lines = Vec::new();
    lines.push(format!("iterations: {}", report.iterations));
    lines.push(format!("fixed: {}", report.fixed));
    lines.push(format!("applied: {}", report.applied));
    for entry in &report.history {
        lines.push(format!("- {entry}"));
    }
    if !report.diagnostics.is_empty() {
        lines.push("remaining errors:".to_string());
        for diagnostic in &report.diagnostics {
            lines.push(format!("  {}", diagnostic.render()));
        }
    }
    lines.join("\n")
}

/// Helper used by the CLI to report an empty repair target.
pub fn missing_target_error() -> anyhow::Error {
    anyhow!("could not determine which file should be repaired")
}
