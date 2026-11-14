//! RustForge AI server entry point.

use std::sync::Arc;

use rustforge_server::config::Config;
use rustforge_server::db;
use rustforge_server::engine::LlamaClient;
use rustforge_server::routes;
use rustforge_server::scheduler;
use rustforge_server::state::AppState;
use rustforge_server::tools::generate_image::GenerateImageTool;
use rustforge_server::tools::github_ops::GitHubOpsTool;
use rustforge_server::tools::memory_search::MemorySearchTool;
use rustforge_server::tools::site::SiteTool;
use rustforge_server::tools::social_post::SocialPostTool;
use rustforge_server::tools::web_search::WebSearchTool;
use rustforge_server::tools::ToolRegistry;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    init_tracing();

    let config = Config::from_env()?;
    tracing::info!(
        bind = %config.bind_description(),
        database = %config.database_path.display(),
        engine = %config.llama_base_url,
        fast_model = %config.model_fast,
        deep_model = %config.model_deep,
        "starting rustforge server"
    );

    let pool = db::init_pool(&config.database_path).await?;
    db::run_migrations(&pool).await?;
    tracing::info!("database migrations applied");

    // Seed the developer, organization and ecosystem facts into the system
    // memory table so the autonomous agent always knows who created it.
    if let Err(err) = db::seed::seed_identity(&pool).await {
        tracing::warn!(error = %err, "failed to seed the developer identity into system memory");
    }

    if let Some(parent) = config.image_dir.parent() {
        if !parent.as_os_str().is_empty() {
            tokio::fs::create_dir_all(parent).await.ok();
        }
    }
    tokio::fs::create_dir_all(&config.image_dir).await.ok();
    tokio::fs::create_dir_all(&config.sites_dir).await.ok();
    let index = config.sites_dir.join("index.html");
    if !index.exists() {
        tokio::fs::write(&index, rustforge_server::preview::welcome_html())
            .await
            .ok();
    }

    let http = reqwest::Client::builder()
        .user_agent(concat!("rustforge-ai/", env!("CARGO_PKG_VERSION")))
        .timeout(config.upstream_timeout)
        .build()?;

    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(MemorySearchTool::new(pool.clone())));
    registry.register(Arc::new(SiteTool::new(config.sites_dir.clone())));
    if let Some(searxng_url) = config.searxng_url.clone() {
        registry.register(Arc::new(WebSearchTool::new(http.clone(), searxng_url)));
    }
    registry.register(Arc::new(SocialPostTool::new(
        http.clone(),
        pool.clone(),
        config.telegram.clone(),
        config.x_bearer_token.clone(),
        config.linkedin.clone(),
    )));
    registry.register(Arc::new(GenerateImageTool::new(
        http.clone(),
        config.image_endpoint.clone(),
        config.image_dir.clone(),
    )));
    registry.register(Arc::new(GitHubOpsTool::new(
        http.clone(),
        config.github_token.clone(),
        config.github_default_repo.clone(),
    )));

    let llama = LlamaClient::new(
        config.llama_base_url.clone(),
        config.llama_fast_url.clone(),
        config.llama_deep_url.clone(),
        config.model_fast.clone(),
        config.model_deep.clone(),
        config.upstream_timeout,
    );
    let state = Arc::new(AppState::new(
        config.clone(),
        pool.clone(),
        registry,
        llama,
        http,
    ));

    if config.scheduler_enabled {
        let scheduler_state = Arc::clone(&state);
        let cron = config.scheduler_cron.clone();
        tokio::spawn(async move {
            if let Err(err) = scheduler::spawn(scheduler_state, &cron).await {
                tracing::error!(error = %err, "scheduler failed to start");
            }
        });
    }

    let router = routes::build_router(Arc::clone(&state));
    let listener = tokio::net::TcpListener::bind(config.bind_addr).await?;
    tracing::info!(addr = %config.bind_addr, "rustforge server is listening");

    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    tracing::info!("rustforge server stopped");
    Ok(())
}

/// Configure the tracing subscriber.
fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .init();
}

/// Wait for SIGINT or SIGTERM before shutting down.
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            signal.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }

    tracing::info!("shutdown signal received");
}
