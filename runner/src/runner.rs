use std::time::{Duration, Instant};

use tokio::io::AsyncBufReadExt;
use tokio::process::Command;
use tokio::sync::mpsc;
use tracing::{info, warn};

use crate::agent::AgentCli;
use app_shared::events::AgentEvent;

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error("failed to spawn agent: {0}")]
    SpawnFailed(String),
    #[error("agent timed out")]
    Timeout,
    #[error("failed to wait for agent: {0}")]
    WaitFailed(String),
}

/// Spawn an agent CLI process, stream events through `event_tx`.
/// Returns `(exit_code, duration)` on completion.
pub async fn run_agent(
    agent: &dyn AgentCli,
    prompt: &str,
    working_dir: &str,
    timeout: Option<Duration>,
    event_tx: mpsc::UnboundedSender<AgentEvent>,
) -> Result<(i32, Duration), AgentError> {
    let cmd_spec = agent.build_command(prompt, working_dir);

    let mut command = Command::new(&cmd_spec.program);
    command
        .args(&cmd_spec.args)
        .envs(&cmd_spec.env)
        .current_dir(&cmd_spec.working_dir)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);

    info!(agent = agent.name(), "spawning agent process");
    let mut child = command
        .spawn()
        .map_err(|e| AgentError::SpawnFailed(e.to_string()))?;

    let stdout = child.stdout.take().expect("stdout piped");
    let stderr = child.stderr.take().expect("stderr piped");

    let start = Instant::now();

    let mut stdout_lines = tokio::io::BufReader::new(stdout).lines();
    let mut stderr_lines = tokio::io::BufReader::new(stderr).lines();
    let mut stdout_done = false;
    let mut stderr_done = false;

    let timeout_fut = async {
        match timeout {
            Some(d) => tokio::time::sleep(d).await,
            None => std::future::pending().await,
        }
    };
    tokio::pin!(timeout_fut);

    loop {
        if stdout_done && stderr_done {
            break;
        }

        tokio::select! {
            line = stdout_lines.next_line(), if !stdout_done => {
                match line {
                    Ok(Some(line)) => {
                        for event in agent.parse_stdout_line(&line) {
                            let _ = event_tx.send(event);
                        }
                    }
                    Ok(None) => stdout_done = true,
                    Err(e) => {
                        warn!(error = %e, "error reading stdout");
                        stdout_done = true;
                    }
                }
            }
            line = stderr_lines.next_line(), if !stderr_done => {
                match line {
                    Ok(Some(line)) => {
                        let event = agent.parse_stderr_line(&line);
                        let _ = event_tx.send(event);
                    }
                    Ok(None) => stderr_done = true,
                    Err(e) => {
                        warn!(error = %e, "error reading stderr");
                        stderr_done = true;
                    }
                }
            }
            _ = &mut timeout_fut => {
                warn!("agent timed out, killing process");
                let _ = child.kill().await;
                return Err(AgentError::Timeout);
            }
        }
    }

    let status = child
        .wait()
        .await
        .map_err(|e| AgentError::WaitFailed(e.to_string()))?;

    let duration = start.elapsed();
    let exit_code = status.code().unwrap_or(-1);

    info!(
        agent = agent.name(),
        exit_code,
        duration_secs = duration.as_secs_f64(),
        "agent process exited"
    );

    Ok((exit_code, duration))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::crush::Crush;

    #[tokio::test]
    async fn run_echo_as_agent() {
        // Use `echo` as a fake agent to test the pipeline.
        let agent = FakeEchoAgent;
        let (tx, mut rx) = mpsc::unbounded_channel();

        let result = run_agent(&agent, "unused", "/tmp", None, tx).await;

        let (exit_code, duration) = result.unwrap();
        assert_eq!(exit_code, 0);
        assert!(duration.as_millis() < 5000);

        // Should have received the output line.
        let event = rx.recv().await.unwrap();
        assert!(
            matches!(event, AgentEvent::RawOutput { ref line, .. } if line.contains("hello from fake agent"))
        );
    }

    #[tokio::test]
    async fn run_agent_timeout() {
        let agent = FakeSleepAgent;
        let (tx, _rx) = mpsc::unbounded_channel();

        let result = run_agent(
            &agent,
            "unused",
            "/tmp",
            Some(Duration::from_millis(100)),
            tx,
        )
        .await;

        assert!(matches!(result, Err(AgentError::Timeout)));
    }

    #[tokio::test]
    async fn run_agent_spawn_failure() {
        let agent = Crush::new("/nonexistent/binary".into());
        let (tx, _rx) = mpsc::unbounded_channel();

        let result = run_agent(&agent, "prompt", "/tmp", None, tx).await;
        assert!(matches!(result, Err(AgentError::SpawnFailed(_))));
    }

    /// Fake agent that just echoes a line.
    struct FakeEchoAgent;

    impl crate::agent::AgentCli for FakeEchoAgent {
        fn name(&self) -> &str {
            "fake-echo"
        }

        fn build_command(&self, _prompt: &str, _working_dir: &str) -> crate::agent::AgentCommand {
            crate::agent::AgentCommand {
                program: "echo".into(),
                args: vec!["hello from fake agent".into()],
                env: std::collections::HashMap::new(),
                working_dir: "/tmp".into(),
            }
        }

        fn parse_stdout_line(&self, line: &str) -> Vec<AgentEvent> {
            vec![AgentEvent::RawOutput {
                line: line.into(),
                is_stderr: false,
            }]
        }
    }

    /// Fake agent that sleeps forever (for timeout testing).
    struct FakeSleepAgent;

    impl crate::agent::AgentCli for FakeSleepAgent {
        fn name(&self) -> &str {
            "fake-sleep"
        }

        fn build_command(&self, _prompt: &str, _working_dir: &str) -> crate::agent::AgentCommand {
            crate::agent::AgentCommand {
                program: "sleep".into(),
                args: vec!["60".into()],
                env: std::collections::HashMap::new(),
                working_dir: "/tmp".into(),
            }
        }

        fn parse_stdout_line(&self, line: &str) -> Vec<AgentEvent> {
            vec![AgentEvent::RawOutput {
                line: line.into(),
                is_stderr: false,
            }]
        }
    }
}
