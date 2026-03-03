use std::collections::HashMap;

use super::{AgentCli, AgentCommand, AgentEvent};

pub struct Crush {
    pub binary: String,
    pub model: Option<String>,
    pub verbose: bool,
}

impl Crush {
    pub fn new(binary: String) -> Self {
        Self {
            binary,
            model: None,
            verbose: true,
        }
    }
}

impl AgentCli for Crush {
    fn name(&self) -> &str {
        "crush"
    }

    fn build_command(&self, prompt: &str, working_dir: &str) -> AgentCommand {
        let mut args = vec!["run".into(), prompt.into()];

        args.push("--cwd".into());
        args.push(working_dir.into());

        if let Some(model) = &self.model {
            args.push("--model".into());
            args.push(model.clone());
        }

        if self.verbose {
            args.push("--verbose".into());
        }

        AgentCommand {
            program: self.binary.clone(),
            args,
            env: HashMap::new(),
            working_dir: working_dir.into(),
        }
    }

    fn parse_stdout_line(&self, line: &str) -> Vec<AgentEvent> {
        if line.trim().is_empty() {
            return vec![];
        }

        vec![AgentEvent::RawOutput {
            line: line.into(),
            is_stderr: false,
        }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_command_basic() {
        let crush = Crush::new("crush".into());
        let cmd = crush.build_command("Fix the bug", "/home/user/project");

        assert_eq!(cmd.program, "crush");
        assert_eq!(cmd.args[0], "run");
        assert_eq!(cmd.args[1], "Fix the bug");
        assert!(cmd.args.contains(&"--cwd".into()));
        assert!(cmd.args.contains(&"/home/user/project".into()));
        assert!(cmd.args.contains(&"--verbose".into()));
    }

    #[test]
    fn build_command_with_model() {
        let mut crush = Crush::new("crush".into());
        crush.model = Some("anthropic/claude-sonnet-4-20250514".into());

        let cmd = crush.build_command("prompt", "/tmp");
        assert!(cmd.args.contains(&"--model".into()));
        assert!(
            cmd.args
                .contains(&"anthropic/claude-sonnet-4-20250514".into())
        );
    }

    #[test]
    fn build_command_quiet_mode() {
        let mut crush = Crush::new("crush".into());
        crush.verbose = false;

        let cmd = crush.build_command("prompt", "/tmp");
        assert!(!cmd.args.contains(&"--verbose".into()));
    }

    #[test]
    fn parse_empty_line() {
        let crush = Crush::new("crush".into());
        assert!(crush.parse_stdout_line("").is_empty());
        assert!(crush.parse_stdout_line("   ").is_empty());
    }

    #[test]
    fn parse_output_line() {
        let crush = Crush::new("crush".into());
        let events = crush.parse_stdout_line("Generated README.md successfully");
        assert_eq!(events.len(), 1);
        assert!(
            matches!(&events[0], AgentEvent::RawOutput { line, is_stderr: false } if line == "Generated README.md successfully")
        );
    }
}
