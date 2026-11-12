//! `rf-cli doctor` - check that the server is reachable and healthy.

use anyhow::Result;
use clap::Args;

use crate::client::RustForgeClient;
use crate::config::ClientConfig;

/// Arguments of the `doctor` subcommand.
#[derive(Args, Debug)]
pub struct DoctorArgs {
    /// Base URL of the RustForge server.
    #[arg(long)]
    pub server: Option<String>,

    /// Bearer token for the RustForge server.
    #[arg(long)]
    pub token: Option<String>,
}

/// Run the `doctor` subcommand.
pub async fn run(args: DoctorArgs) -> Result<()> {
    let config = ClientConfig::from_env().with_overrides(args.server, args.token, None);
    println!("server: {}", config.normalised_base_url());

    let client = RustForgeClient::new(&config)?;
    match client.health().await {
        Ok(health) => {
            println!("health: {}", serde_json::to_string_pretty(&health)?);
        }
        Err(err) => {
            println!("health: unreachable ({err})");
        }
    }

    match client.list_models().await {
        Ok(models) => {
            let count = models
                .get("data")
                .and_then(serde_json::Value::as_array)
                .map(|list| list.len())
                .unwrap_or(0);
            println!("models: {count} available");
        }
        Err(err) => {
            println!("models: unavailable ({err})");
        }
    }

    Ok(())
}
