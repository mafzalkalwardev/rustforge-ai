//! `rf-cli slice` - extract individual items from a Rust file.

use anyhow::Result;
use clap::Args;
use std::path::PathBuf;

use crate::slicer::{self, SliceOptions};

/// Arguments of the `slice` subcommand.
#[derive(Args, Debug)]
pub struct SliceArgs {
    /// The Rust file to slice.
    #[arg(value_name = "FILE")]
    pub file: PathBuf,

    /// Name of an item to extract; can be repeated.
    #[arg(long = "symbol")]
    pub symbols: Vec<String>,

    /// Node kind to extract (`function_item`, `struct_item`, ...); can be repeated.
    #[arg(long = "kind")]
    pub kinds: Vec<String>,

    /// Print the result as JSON.
    #[arg(long)]
    pub json: bool,
}

/// Run the `slice` subcommand.
pub async fn run(args: SliceArgs) -> Result<()> {
    let options = SliceOptions {
        symbols: args.symbols,
        kinds: args.kinds,
        include_attributes: true,
    };

    let result = slicer::slice_file(&args.file, &options)?;

    if args.json {
        let payload = serde_json::json!({
            "file": args.file.display().to_string(),
            "source_bytes": result.source_bytes,
            "sliced_bytes": result.sliced_bytes,
            "saved_ratio": result.saved_ratio(),
            "items": result.items.iter().map(|item| serde_json::json!({
                "name": item.name,
                "kind": item.kind,
                "start_line": item.start_line,
                "end_line": item.end_line,
                "text": item.text,
            })).collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&payload)?);
        return Ok(());
    }

    for item in &result.items {
        println!(
            "// {} {} (lines {}-{})",
            item.kind,
            item.name.clone().unwrap_or_else(|| "<anonymous>".into()),
            item.start_line,
            item.end_line
        );
        println!("{}", item.text);
        println!();
    }

    eprintln!(
        "sent {} of {} bytes ({:.1}% saved)",
        result.sliced_bytes,
        result.source_bytes,
        result.saved_ratio() * 100.0
    );

    Ok(())
}
