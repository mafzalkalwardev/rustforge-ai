//! `rf-cli chat` - send a prompt to the RustForge gateway.

use anyhow::Result;
use clap::Args;
use serde_json::json;

use crate::client::RustForgeClient;
use crate::config::ClientConfig;

/// Arguments of the `chat` subcommand.
#[derive(Args, Debug)]
pub struct ChatArgs {
    /// The prompt that is sent to the model.
    #[arg(value_name = "PROMPT")]
    pub prompt: String,

    /// Base URL of the RustForge server.
    #[arg(long)]
    pub server: Option<String>,

    /// Bearer token for the RustForge server.
    #[arg(long)]
    pub token: Option<String>,

    /// Model to use (`fast`, `deep` or a concrete model id).
    #[arg(long)]
    pub model: Option<String>,

    /// Optional system prompt.
    #[arg(long)]
    pub system: Option<String>,

    /// Use Server-Sent Events streaming.
    #[arg(long)]
    pub stream: bool,

    /// Let the gateway call its built-in tools (web search, social, image, GitHub).
    #[arg(long)]
    pub agent: bool,
}

/// Run the `chat` subcommand.
pub async fn run(args: ChatArgs) -> Result<()> {
    let mut config = ClientConfig::from_env().with_overrides(args.server, args.token, args.model);
    if args.agent && config.model.is_none() {
        config.model = Some("deep".to_string());
    }
    let client = RustForgeClient::new(&config)?;

    let mut messages = Vec::new();
    if let Some(system) = args.system {
        messages.push(json!({ "role": "system", "content": system }));
    }
    messages.push(json!({ "role": "user", "content": args.prompt }));

    let tags = if args.agent {
        vec!["agent".to_string()]
    } else {
        Vec::new()
    };
    let reply = client
        .chat_with_tags(&messages, config.model.as_deref(), args.stream, &tags)
        .await?;
    println!("{reply}");
    Ok(())
}
