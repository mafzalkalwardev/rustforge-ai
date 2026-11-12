//! RustForge AI command line client entry point.

use clap::{CommandFactory, Parser, Subcommand};
use rf_cli::{banner, commands};

#[derive(Parser, Debug)]
#[command(
    name = "rf-cli",
    version,
    about = "RustForge AI client: chat, tree-sitter slicing and the cargo check repair loop",
    long_about = None
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Send a prompt to the RustForge gateway.
    Chat(commands::chat::ChatArgs),
    /// Compile the project and let the model repair the errors.
    Check(commands::check::CheckArgs),
    /// Extract individual items from a Rust file.
    Slice(commands::slice::SliceArgs),
    /// List the models hosted by the server.
    Models(commands::models::ModelsArgs),
    /// Show the developer, brand and ecosystem identity metadata.
    About(commands::about::AboutArgs),
    /// Check that the server is reachable.
    Doctor(commands::doctor::DoctorArgs),
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();

    let cli = Cli::parse();

    // Without a subcommand the client shows its banner and the help text.
    let Some(command) = cli.command else {
        banner::print_banner();
        println!();
        Cli::command().print_help()?;
        println!();
        return Ok(());
    };

    match command {
        Command::Chat(args) => commands::chat::run(args).await,
        Command::Check(args) => commands::check::run(args).await,
        Command::Slice(args) => commands::slice::run(args).await,
        Command::Models(args) => commands::models::run(args).await,
        Command::About(args) => commands::about::run(args).await,
        Command::Doctor(args) => commands::doctor::run(args).await,
    }
}
