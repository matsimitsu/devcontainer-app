pub mod claude_code;
pub mod crush;

use std::collections::HashMap;

// Re-export wire types from shared crate.
pub use app_shared::events::{AgentEvent, Usage};

/// Everything needed to spawn the agent process. Returned by `AgentCli::build_command`.
pub struct AgentCommand {
    pub program: String,
    pub args: Vec<String>,
    pub env: HashMap<String, String>,
    pub working_dir: String,
}

/// Trait abstracting agent CLI interaction.
///
/// Implementations handle two concerns:
/// 1. Building the command to spawn (binary, args, env, cwd)
/// 2. Parsing stdout/stderr lines into structured `AgentEvent` values
///
/// The runner (not the trait) handles process lifecycle: spawn, stream, kill.
pub trait AgentCli: Send + Sync {
    /// Human-readable name for logging (e.g., "claude-code", "crush").
    fn name(&self) -> &str;

    /// Build the command specification for this agent.
    fn build_command(&self, prompt: &str, working_dir: &str) -> AgentCommand;

    /// Parse a single line of stdout into zero or more events.
    /// Empty vec means skip this line.
    fn parse_stdout_line(&self, line: &str) -> Vec<AgentEvent>;

    /// Parse a single line of stderr. Default: wrap as `RawOutput`.
    fn parse_stderr_line(&self, line: &str) -> AgentEvent {
        AgentEvent::RawOutput {
            line: line.to_string(),
            is_stderr: true,
        }
    }
}
