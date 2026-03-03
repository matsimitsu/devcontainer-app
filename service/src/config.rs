use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    #[serde(default = "default_listen")]
    pub listen: String,

    pub github: GitHubConfig,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GitHubConfig {
    pub app_id: String,
    pub private_key_path: String,
    pub webhook_secret: String,
}

fn default_listen() -> String {
    "0.0.0.0:9090".into()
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
    fn parse_config() {
        let toml = r#"
listen = "0.0.0.0:8080"

[github]
app_id = "123456"
private_key_path = "/etc/devcontainer/github-app.pem"
webhook_secret = "whsec_abc123"
"#;
        let config: Config = toml::from_str(toml).unwrap();
        assert_eq!(config.listen, "0.0.0.0:8080");
        assert_eq!(config.github.app_id, "123456");
        assert_eq!(config.github.webhook_secret, "whsec_abc123");
    }

    #[test]
    fn default_listen_address() {
        let toml = r#"
[github]
app_id = "1"
private_key_path = "/tmp/key.pem"
webhook_secret = "secret"
"#;
        let config: Config = toml::from_str(toml).unwrap();
        assert_eq!(config.listen, "0.0.0.0:9090");
    }
}
