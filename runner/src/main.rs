mod agent;
mod config;
mod runner;
mod ws;

use std::sync::Arc;

use clap::Parser;
use tracing::info;

use agent::AgentCli;
use agent::claude_code::ClaudeCode;
use agent::crush::Crush;
use config::Config;

#[derive(Parser)]
#[command(
    name = "job-runner",
    about = "In-container job runner for devcontainer CI"
)]
struct Cli {
    /// Path to config file.
    #[arg(short, long, default_value = "/etc/devcontainer/job-runner.toml")]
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
    let config = Arc::new(Config::load(&cli.config)?);

    let agent: Arc<dyn AgentCli> = match config.agent.as_str() {
        "claude-code" => {
            let binary = config
                .agent_config
                .binary
                .clone()
                .unwrap_or_else(|| "claude".into());
            let mut cc = ClaudeCode::new(binary);
            cc.model = config.agent_config.model.clone();
            cc.max_turns = config.agent_config.max_turns;
            cc.max_budget_usd = config.agent_config.max_budget_usd;
            cc.allowed_tools = config.agent_config.allowed_tools.clone();
            Arc::new(cc)
        }
        "crush" => {
            let binary = config
                .agent_config
                .binary
                .clone()
                .unwrap_or_else(|| "crush".into());
            let mut crush = Crush::new(binary);
            crush.model = config.agent_config.model.clone();
            crush.verbose = config.agent_config.verbose;
            Arc::new(crush)
        }
        other => {
            anyhow::bail!("unknown agent: {other}. Supported: claude-code, crush");
        }
    };

    info!(
        runner_id = %config.runner_id,
        agent = agent.name(),
        service = %config.service_url,
        "starting job runner"
    );

    tokio::select! {
        result = ws::run(config, agent) => result,
        _ = tokio::signal::ctrl_c() => {
            info!("received SIGINT, shutting down");
            Ok(())
        }
    }
}
