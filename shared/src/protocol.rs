use serde::{Deserialize, Serialize};

use crate::events::AgentEvent;

/// Messages sent from the app service to the job runner.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServiceMessage {
    /// Assign a job to this runner.
    RunJob {
        job_id: String,
        prompt: String,
        #[serde(default = "default_working_dir")]
        working_dir: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        timeout_secs: Option<u64>,
    },

    /// Cancel a running job.
    CancelJob { job_id: String },

    /// Liveness check.
    Ping,
}

fn default_working_dir() -> String {
    "/home/user/project".into()
}

/// Messages sent from the job runner to the app service.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RunnerMessage {
    /// Runner identifies itself on connect.
    Hello { runner_id: String, agent: String },

    /// Agent process has been spawned.
    JobStarted { job_id: String },

    /// Streaming event from the agent.
    JobOutput { job_id: String, event: AgentEvent },

    /// Job completed successfully.
    JobCompleted {
        job_id: String,
        exit_code: i32,
        duration_secs: f64,
    },

    /// Job failed (spawn error, timeout, crash).
    JobFailed {
        job_id: String,
        error: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        exit_code: Option<i32>,
    },

    /// Response to Ping.
    Pong,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_message_roundtrip() {
        let msg = ServiceMessage::RunJob {
            job_id: "job-1".into(),
            prompt: "Fix the tests".into(),
            working_dir: "/home/user/project".into(),
            timeout_secs: Some(300),
        };

        let json = serde_json::to_string(&msg).unwrap();
        assert!(json.contains("\"type\":\"run_job\""));
        let parsed: ServiceMessage = serde_json::from_str(&json).unwrap();
        if let ServiceMessage::RunJob { job_id, prompt, .. } = parsed {
            assert_eq!(job_id, "job-1");
            assert_eq!(prompt, "Fix the tests");
        } else {
            panic!("wrong variant");
        }
    }

    #[test]
    fn run_job_default_working_dir() {
        let json = r#"{"type":"run_job","job_id":"j1","prompt":"hi"}"#;
        let parsed: ServiceMessage = serde_json::from_str(json).unwrap();
        if let ServiceMessage::RunJob { working_dir, .. } = parsed {
            assert_eq!(working_dir, "/home/user/project");
        } else {
            panic!("wrong variant");
        }
    }

    #[test]
    fn runner_message_roundtrip() {
        let messages = vec![
            RunnerMessage::Hello {
                runner_id: "r1".into(),
                agent: "claude-code".into(),
            },
            RunnerMessage::JobStarted {
                job_id: "j1".into(),
            },
            RunnerMessage::JobCompleted {
                job_id: "j1".into(),
                exit_code: 0,
                duration_secs: 12.5,
            },
            RunnerMessage::JobFailed {
                job_id: "j1".into(),
                error: "timeout".into(),
                exit_code: None,
            },
            RunnerMessage::Pong,
        ];

        for msg in &messages {
            let json = serde_json::to_string(msg).unwrap();
            let parsed: RunnerMessage = serde_json::from_str(&json).unwrap();
            let json2 = serde_json::to_string(&parsed).unwrap();
            assert_eq!(json, json2);
        }
    }

    #[test]
    fn job_failed_omits_none_exit_code() {
        let msg = RunnerMessage::JobFailed {
            job_id: "j1".into(),
            error: "oops".into(),
            exit_code: None,
        };
        let json = serde_json::to_string(&msg).unwrap();
        assert!(!json.contains("exit_code"));
    }

    #[test]
    fn job_output_with_agent_event() {
        let msg = RunnerMessage::JobOutput {
            job_id: "j1".into(),
            event: AgentEvent::OutputDelta {
                text: "Hello".into(),
            },
        };
        let json = serde_json::to_string(&msg).unwrap();
        assert!(json.contains("\"type\":\"job_output\""));
        assert!(json.contains("output_delta"));
    }
}
