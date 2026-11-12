//! `rf-cli check` - the cargo check repair loop.

use anyhow::Result;
use clap::Args;
use std::path::PathBuf;

use crate::cargo_check;
use crate::client::RustForgeClient;
use crate::config::ClientConfig;
use crate::repair::{self, RepairOptions};

/// Arguments of the `check` subcommand.
#[derive(Args, Debug)]
pub struct CheckArgs {
    /// Directory of the Rust project.
    #[arg(long, default_value = ".")]
    pub project: PathBuf,

    /// File to repair; defaults to the file reported by the compiler.
    #[arg(long)]
    pub file: Option<PathBuf>,

    /// Maximum number of repair iterations.
    #[arg(long, default_value_t = repair::MAX_ITERATIONS)]
    pub max_iterations: u32,

    /// Model to use for the repair.
    #[arg(long)]
    pub model: Option<String>,

    /// Report what would be patched without writing any file.
    #[arg(long)]
    pub dry_run: bool,

    /// Base URL of the RustForge server.
    #[arg(long)]
    pub server: Option<String>,

    /// Bearer token for the RustForge server.
    #[arg(long)]
    pub token: Option<String>,
}

/// Run the `check` subcommand.
pub async fn run(args: CheckArgs) -> Result<()> {
    let project_dir = std::fs::canonicalize(&args.project).unwrap_or_else(|_| args.project.clone());

    println!("> cargo check in {}", project_dir.display());

    let outcome = cargo_check::run_check(&project_dir, &[]).await?;
    if outcome.success {
        println!("the project compiles cleanly");
        return Ok(());
    }

    for diagnostic in &outcome.diagnostics {
        println!("error: {}", diagnostic.render());
    }
    println!(
        "({} warnings suppressed, {} cargo messages parsed)",
        outcome.warnings_suppressed, outcome.messages_parsed
    );

    let config = ClientConfig::from_env().with_overrides(args.server, args.token, args.model);
    let client = RustForgeClient::new(&config)?;

    let options = RepairOptions {
        project_dir,
        target_file: args.file,
        max_iterations: args.max_iterations,
        model: config.model.clone(),
        dry_run: args.dry_run,
    };

    let report = repair::run_repair(&client, &options).await?;
    println!("{}", repair::render_report(&report));

    if !report.fixed {
        std::process::exit(1);
    }
    Ok(())
}
