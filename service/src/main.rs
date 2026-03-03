mod api;
mod api_types;
mod config;
mod dispatch;
mod github;
mod state;
mod webhook;
mod ws;

use std::sync::Arc;

use axum::Router;
use axum::http::StatusCode;
use axum::routing::{get, post};
use clap::Parser;
use tracing::info;

use config::Config;
use github::GitHubApp;
use state::AppState;

#[derive(Parser)]
#[command(
    name = "job-service",
    about = "Webhook-driven job coordinator for devcontainer CI"
)]
struct Cli {
    /// Path to config file.
    #[arg(short, long, default_value = "/etc/devcontainer/service.toml")]
    config: String,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let cli = Cli::parse();

    info!(config = %cli.config, "loading configuration");
    let config = Config::load(&cli.config)?;

    let pem = std::fs::read(&config.github.private_key_path)?;
    let github = GitHubApp::new(config.github.app_id.clone(), &pem)?;

    let listen = config.listen.clone();
    let state = Arc::new(AppState::new(config, github));

    let app = Router::new()
        .route("/health", get(|| async { StatusCode::OK }))
        .route("/webhook", post(webhook::handle_webhook))
        .route("/ws/runner", get(ws::ws_upgrade))
        .route("/api/jobs", get(api::list_jobs))
        .route("/api/jobs/{id}", get(api::get_job))
        .route("/api/runners", get(api::list_runners))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(&listen).await?;
    info!(listen = %listen, "starting service");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

async fn shutdown_signal() {
    tokio::signal::ctrl_c()
        .await
        .expect("failed to listen for ctrl+c");
    info!("received SIGINT, shutting down");
}
