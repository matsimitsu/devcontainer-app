use serde::{Deserialize, Serialize};

/// Structured event emitted by any agent CLI.
/// Sent over WebSocket inside `RunnerMessage::JobOutput`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEvent {
    /// A chunk of streaming text output from the agent.
    OutputDelta { text: String },

    /// Agent is invoking a tool.
    ToolUse {
        tool_name: String,
        input: serde_json::Value,
    },

    /// Result returned from a tool invocation.
    ToolResult {
        tool_name: String,
        output: String,
        #[serde(default)]
        is_error: bool,
    },

    /// Final result from the agent run.
    Result {
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        usage: Option<Usage>,
        #[serde(skip_serializing_if = "Option::is_none")]
        cost_usd: Option<f64>,
    },

    /// Unstructured line of output (Crush, or unrecognized Claude Code output).
    RawOutput {
        line: String,
        #[serde(default)]
        is_stderr: bool,
    },

    /// Agent-level error (parse failure, unexpected output).
    Error { message: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_event_serialization_roundtrip() {
        let events = vec![
            AgentEvent::OutputDelta {
                text: "Hello".into(),
            },
            AgentEvent::ToolUse {
                tool_name: "Read".into(),
                input: serde_json::json!({"file_path": "/tmp/test"}),
            },
            AgentEvent::ToolResult {
                tool_name: "Read".into(),
                output: "file contents".into(),
                is_error: false,
            },
            AgentEvent::Result {
                text: "Done".into(),
                usage: Some(Usage {
                    input_tokens: 100,
                    output_tokens: 50,
                }),
                cost_usd: Some(0.003),
            },
            AgentEvent::RawOutput {
                line: "some output".into(),
                is_stderr: false,
            },
            AgentEvent::Error {
                message: "oops".into(),
            },
        ];

        for event in &events {
            let json = serde_json::to_string(event).unwrap();
            let parsed: AgentEvent = serde_json::from_str(&json).unwrap();
            let json2 = serde_json::to_string(&parsed).unwrap();
            assert_eq!(json, json2);
        }
    }

    #[test]
    fn result_omits_none_fields() {
        let event = AgentEvent::Result {
            text: "Done".into(),
            usage: None,
            cost_usd: None,
        };
        let json = serde_json::to_string(&event).unwrap();
        assert!(!json.contains("usage"));
        assert!(!json.contains("cost_usd"));
    }
}
