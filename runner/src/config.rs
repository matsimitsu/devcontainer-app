use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct Config {
    #[serde(default = "default_service_url")]
    pub service_url: String,

    #[serde(default = "default_runner_id")]
    pub runner_id: String,

    #[serde(default = "default_agent")]
    pub agent: String,

    #[serde(default)]
    pub agent_config: AgentConfig,
}

#[derive(Debug, Deserialize)]
pub struct AgentConfig {
    /// Binary path override (e.g., "/usr/local/bin/claude").
    pub binary: Option<String>,
    /// Model override.
    pub model: Option<String>,
    /// Max agentic turns (Claude Code).
    pub max_turns: Option<u32>,
    /// Max budget in USD (Claude Code).
    pub max_budget_usd: Option<f64>,
    /// Allowed tools (Claude Code).
    #[serde(default)]
    pub allowed_tools: Vec<String>,
    /// Verbose mode (Crush).
    #[serde(default = "default_true")]
    pub verbose: bool,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            binary: None,
            model: None,
            max_turns: None,
            max_budget_usd: None,
            allowed_tools: vec![],
            verbose: true,
        }
    }
}

fn default_service_url() -> String {
    "ws://127.0.0.1:9090/ws/runner".into()
}

fn default_runner_id() -> String {
    hostname::get()
        .ok()
        .and_then(|h| h.into_string().ok())
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string())
}

fn default_agent() -> String {
    "claude-code".into()
}

fn default_true() -> bool {
    true
}

impl Config {
    pub fn load(path: &str) -> anyhow::Result<Self> {
        let content = std::fs::read_to_string(path)?;
        let config: Config = toml::from_str(&content)?;
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_full_config() {
        let toml = r#"
service_url = "ws://10.0.200.1:9090/ws/runner"
runner_id = "dev01"
agent = "claude-code"

[agent_config]
model = "sonnet"
max_turns = 50
max_budget_usd = 5.0
allowed_tools = ["Read", "Edit"]
"#;
        let config: Config = toml::from_str(toml).unwrap();
        assert_eq!(config.service_url, "ws://10.0.200.1:9090/ws/runner");
        assert_eq!(config.runner_id, "dev01");
        assert_eq!(config.agent, "claude-code");
        assert_eq!(config.agent_config.model.as_deref(), Some("sonnet"));
        assert_eq!(config.agent_config.max_turns, Some(50));
        assert_eq!(config.agent_config.max_budget_usd, Some(5.0));
        assert_eq!(config.agent_config.allowed_tools, vec!["Read", "Edit"]);
    }

    #[test]
    fn parse_minimal_config() {
        let toml = r#"
agent = "crush"
"#;
        let config: Config = toml::from_str(toml).unwrap();
        assert_eq!(config.agent, "crush");
        assert!(config.agent_config.model.is_none());
        assert!(config.agent_config.verbose);
    }

    #[test]
    fn defaults_applied() {
        let config: Config = toml::from_str("").unwrap();
        assert_eq!(config.service_url, "ws://127.0.0.1:9090/ws/runner");
        assert_eq!(config.agent, "claude-code");
        // runner_id is dynamic (hostname or uuid), just check it's non-empty
        assert!(!config.runner_id.is_empty());
    }
}
