use std::collections::HashMap;

use super::{AgentCli, AgentCommand, AgentEvent, Usage};

pub struct ClaudeCode {
    pub binary: String,
    pub model: Option<String>,
    pub max_turns: Option<u32>,
    pub max_budget_usd: Option<f64>,
    pub allowed_tools: Vec<String>,
}

impl ClaudeCode {
    pub fn new(binary: String) -> Self {
        Self {
            binary,
            model: None,
            max_turns: None,
            max_budget_usd: None,
            allowed_tools: vec![],
        }
    }
}

impl AgentCli for ClaudeCode {
    fn name(&self) -> &str {
        "claude-code"
    }

    fn build_command(&self, prompt: &str, working_dir: &str) -> AgentCommand {
        let mut args = vec![
            "-p".into(),
            prompt.into(),
            "--output-format".into(),
            "stream-json".into(),
            "--dangerously-skip-permissions".into(),
            "--verbose".into(),
        ];

        if let Some(model) = &self.model {
            args.push("--model".into());
            args.push(model.clone());
        }

        if let Some(turns) = self.max_turns {
            args.push("--max-turns".into());
            args.push(turns.to_string());
        }

        if let Some(budget) = self.max_budget_usd {
            args.push("--max-budget-usd".into());
            args.push(budget.to_string());
        }

        for tool in &self.allowed_tools {
            args.push("--allowedTools".into());
            args.push(tool.clone());
        }

        AgentCommand {
            program: self.binary.clone(),
            args,
            env: HashMap::new(),
            working_dir: working_dir.into(),
        }
    }

    fn parse_stdout_line(&self, line: &str) -> Vec<AgentEvent> {
        let line = line.trim();
        if line.is_empty() {
            return vec![];
        }

        let value: serde_json::Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => {
                return vec![AgentEvent::RawOutput {
                    line: line.into(),
                    is_stderr: false,
                }];
            }
        };

        let event_type = value.get("type").and_then(|v| v.as_str()).unwrap_or("");

        match event_type {
            "assistant" => self.parse_assistant_message(&value),
            "content_block_delta" => self.parse_content_block_delta(&value),
            "tool_use" => self.parse_tool_use(&value),
            "tool_result" => self.parse_tool_result(&value),
            "result" => self.parse_result(&value),
            _ => vec![AgentEvent::RawOutput {
                line: line.into(),
                is_stderr: false,
            }],
        }
    }
}

impl ClaudeCode {
    fn parse_assistant_message(&self, value: &serde_json::Value) -> Vec<AgentEvent> {
        let Some(content) = value.pointer("/message/content").and_then(|c| c.as_array()) else {
            return vec![];
        };

        let mut events = vec![];
        for block in content {
            match block.get("type").and_then(|t| t.as_str()) {
                Some("text") => {
                    if let Some(text) = block.get("text").and_then(|t| t.as_str()) {
                        events.push(AgentEvent::OutputDelta { text: text.into() });
                    }
                }
                Some("tool_use") => {
                    let tool_name = block
                        .get("name")
                        .and_then(|n| n.as_str())
                        .unwrap_or("unknown")
                        .into();
                    let input = block
                        .get("input")
                        .cloned()
                        .unwrap_or(serde_json::Value::Null);
                    events.push(AgentEvent::ToolUse { tool_name, input });
                }
                _ => {}
            }
        }
        events
    }

    fn parse_content_block_delta(&self, value: &serde_json::Value) -> Vec<AgentEvent> {
        if let Some(text) = value.pointer("/delta/text").and_then(|t| t.as_str()) {
            vec![AgentEvent::OutputDelta { text: text.into() }]
        } else {
            vec![]
        }
    }

    fn parse_tool_use(&self, value: &serde_json::Value) -> Vec<AgentEvent> {
        let tool_name = value
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("unknown")
            .into();
        let input = value
            .get("input")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        vec![AgentEvent::ToolUse { tool_name, input }]
    }

    fn parse_tool_result(&self, value: &serde_json::Value) -> Vec<AgentEvent> {
        let tool_name = value
            .get("tool_name")
            .and_then(|n| n.as_str())
            .unwrap_or("unknown")
            .into();
        let output = value
            .get("output")
            .and_then(|o| o.as_str())
            .unwrap_or("")
            .into();
        let is_error = value
            .get("is_error")
            .and_then(|e| e.as_bool())
            .unwrap_or(false);
        vec![AgentEvent::ToolResult {
            tool_name,
            output,
            is_error,
        }]
    }

    fn parse_result(&self, value: &serde_json::Value) -> Vec<AgentEvent> {
        let text = value
            .get("result")
            .or_else(|| value.get("text"))
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .into();

        let usage = value.get("usage").and_then(|u| {
            Some(Usage {
                input_tokens: u.get("input_tokens")?.as_u64()?,
                output_tokens: u.get("output_tokens")?.as_u64()?,
            })
        });

        let cost_usd = value.get("cost_usd").and_then(|c| c.as_f64());

        vec![AgentEvent::Result {
            text,
            usage,
            cost_usd,
        }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_command_basic() {
        let cc = ClaudeCode::new("claude".into());
        let cmd = cc.build_command("Fix the bug", "/home/user/project");

        assert_eq!(cmd.program, "claude");
        assert!(cmd.args.contains(&"-p".into()));
        assert!(cmd.args.contains(&"Fix the bug".into()));
        assert!(cmd.args.contains(&"--output-format".into()));
        assert!(cmd.args.contains(&"stream-json".into()));
        assert!(cmd.args.contains(&"--dangerously-skip-permissions".into()));
        assert_eq!(cmd.working_dir, "/home/user/project");
    }

    #[test]
    fn build_command_with_options() {
        let mut cc = ClaudeCode::new("claude".into());
        cc.model = Some("sonnet".into());
        cc.max_turns = Some(10);
        cc.max_budget_usd = Some(5.0);
        cc.allowed_tools = vec!["Read".into(), "Edit".into()];

        let cmd = cc.build_command("prompt", "/tmp");

        assert!(cmd.args.contains(&"--model".into()));
        assert!(cmd.args.contains(&"sonnet".into()));
        assert!(cmd.args.contains(&"--max-turns".into()));
        assert!(cmd.args.contains(&"10".into()));
        assert!(cmd.args.contains(&"--max-budget-usd".into()));
        assert!(cmd.args.contains(&"5".into()));
        // Two --allowedTools flags
        assert_eq!(
            cmd.args.iter().filter(|a| *a == "--allowedTools").count(),
            2
        );
    }

    #[test]
    fn parse_empty_line() {
        let cc = ClaudeCode::new("claude".into());
        assert!(cc.parse_stdout_line("").is_empty());
        assert!(cc.parse_stdout_line("   ").is_empty());
    }

    #[test]
    fn parse_non_json() {
        let cc = ClaudeCode::new("claude".into());
        let events = cc.parse_stdout_line("Starting claude...");
        assert_eq!(events.len(), 1);
        assert!(
            matches!(&events[0], AgentEvent::RawOutput { line, is_stderr: false } if line == "Starting claude...")
        );
    }

    #[test]
    fn parse_content_block_delta() {
        let cc = ClaudeCode::new("claude".into());
        let line = r#"{"type":"content_block_delta","delta":{"text":"Hello world"}}"#;
        let events = cc.parse_stdout_line(line);
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], AgentEvent::OutputDelta { text } if text == "Hello world"));
    }

    #[test]
    fn parse_tool_use_event() {
        let cc = ClaudeCode::new("claude".into());
        let line = r#"{"type":"tool_use","name":"Read","input":{"file_path":"/tmp/test.rs"}}"#;
        let events = cc.parse_stdout_line(line);
        assert_eq!(events.len(), 1);
        assert!(
            matches!(&events[0], AgentEvent::ToolUse { tool_name, input } if tool_name == "Read" && input["file_path"] == "/tmp/test.rs")
        );
    }

    #[test]
    fn parse_tool_result_event() {
        let cc = ClaudeCode::new("claude".into());
        let line =
            r#"{"type":"tool_result","tool_name":"Read","output":"fn main() {}","is_error":false}"#;
        let events = cc.parse_stdout_line(line);
        assert_eq!(events.len(), 1);
        assert!(
            matches!(&events[0], AgentEvent::ToolResult { tool_name, output, is_error } if tool_name == "Read" && output == "fn main() {}" && !is_error)
        );
    }

    #[test]
    fn parse_result_event() {
        let cc = ClaudeCode::new("claude".into());
        let line = r#"{"type":"result","result":"Task completed","usage":{"input_tokens":1000,"output_tokens":500},"cost_usd":0.015}"#;
        let events = cc.parse_stdout_line(line);
        assert_eq!(events.len(), 1);
        match &events[0] {
            AgentEvent::Result {
                text,
                usage,
                cost_usd,
            } => {
                assert_eq!(text, "Task completed");
                let u = usage.as_ref().unwrap();
                assert_eq!(u.input_tokens, 1000);
                assert_eq!(u.output_tokens, 500);
                assert_eq!(*cost_usd, Some(0.015));
            }
            other => panic!("expected Result, got {:?}", other),
        }
    }

    #[test]
    fn parse_result_without_usage() {
        let cc = ClaudeCode::new("claude".into());
        let line = r#"{"type":"result","result":"Done"}"#;
        let events = cc.parse_stdout_line(line);
        assert_eq!(events.len(), 1);
        assert!(
            matches!(&events[0], AgentEvent::Result { text, usage, cost_usd } if text == "Done" && usage.is_none() && cost_usd.is_none())
        );
    }

    #[test]
    fn parse_assistant_with_text_content() {
        let cc = ClaudeCode::new("claude".into());
        let line = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Let me help you"}]}}"#;
        let events = cc.parse_stdout_line(line);
        assert_eq!(events.len(), 1);
        assert!(
            matches!(&events[0], AgentEvent::OutputDelta { text } if text == "Let me help you")
        );
    }

    #[test]
    fn parse_assistant_with_tool_use_content() {
        let cc = ClaudeCode::new("claude".into());
        let line = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Edit","input":{"file":"a.rs"}}]}}"#;
        let events = cc.parse_stdout_line(line);
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], AgentEvent::ToolUse { tool_name, .. } if tool_name == "Edit"));
    }

    #[test]
    fn parse_unknown_type_as_raw() {
        let cc = ClaudeCode::new("claude".into());
        let line = r#"{"type":"message_start","data":{}}"#;
        let events = cc.parse_stdout_line(line);
        assert_eq!(events.len(), 1);
        assert!(matches!(
            &events[0],
            AgentEvent::RawOutput {
                is_stderr: false,
                ..
            }
        ));
    }
}
