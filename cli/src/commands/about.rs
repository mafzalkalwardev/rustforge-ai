//! `rf-cli about` - developer, brand and ecosystem identity metadata.
//!
//! The command renders the canonical identity document of the project. It works
//! completely offline (the metadata is compiled into the binary) and can also
//! fetch the live document from a running gateway with `--remote`.

use anyhow::Result;
use clap::Args;

use crate::client::RustForgeClient;
use crate::config::ClientConfig;

/// Arguments of the `about` subcommand.
#[derive(Args, Debug)]
pub struct AboutArgs {
    /// Print the raw JSON document instead of the human readable report.
    #[arg(long)]
    pub json: bool,

    /// Fetch the identity document from a running server instead of using the
    /// compiled-in copy.
    #[arg(long)]
    pub remote: bool,

    /// Base URL of the RustForge server (used with `--remote`).
    #[arg(long)]
    pub server: Option<String>,

    /// Bearer token for the RustForge server (used with `--remote`).
    #[arg(long)]
    pub token: Option<String>,
}

/// Run the `about` subcommand.
pub async fn run(args: AboutArgs) -> Result<()> {
    if args.remote {
        let config = ClientConfig::from_env().with_overrides(args.server, args.token, None);
        let client = RustForgeClient::new(&config)?;
        let document = client.about().await?;
        println!("{}", serde_json::to_string_pretty(&document)?);
        return Ok(());
    }

    let identity = rustforge_identity::identity();

    if args.json {
        println!("{}", identity.to_json());
    } else {
        // The banner is only shown for the human readable report so that the
        // JSON output stays machine readable.
        crate::banner::print_banner();
        println!();
        println!("{}", identity.to_report());
    }

    Ok(())
}
