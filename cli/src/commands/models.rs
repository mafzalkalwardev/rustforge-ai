//! `rf-cli models` - list the models hosted by the server.

use anyhow::Result;
use clap::Args;

use crate::client::RustForgeClient;
use crate::config::ClientConfig;

/// Arguments of the `models` subcommand.
#[derive(Args, Debug)]
pub struct ModelsArgs {
    /// Base URL of the RustForge server.
    #[arg(long)]
    pub server: Option<String>,

    /// Bearer token for the RustForge server.
    #[arg(long)]
    pub token: Option<String>,
}

/// Run the `models` subcommand.
pub async fn run(args: ModelsArgs) -> Result<()> {
    let config = ClientConfig::from_env().with_overrides(args.server, args.token, None);
    let client = RustForgeClient::new(&config)?;
    let models = client.list_models().await?;
    println!("{}", serde_json::to_string_pretty(&models)?);
    Ok(())
}
