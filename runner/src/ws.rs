use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;
use tracing::{error, info, warn};

use crate::agent::AgentCli;
use crate::config::Config;
use crate::runner;
use app_shared::events::AgentEvent;
use app_shared::protocol::{RunnerMessage, ServiceMessage};

/// Connect to the app service and process jobs. Reconnects on disconnect.
pub async fn run(config: Arc<Config>, agent: Arc<dyn AgentCli>) -> anyhow::Result<()> {
    let mut backoff = Duration::from_secs(1);
    let max_backoff = Duration::from_secs(30);

    loop {
        info!(url = %config.service_url, "connecting to app service");

        match connect_and_handle(&config, &agent).await {
            Ok(()) => {
                info!("disconnected from service");
                backoff = Duration::from_secs(1);
            }
            Err(e) => {
                error!(error = %e, "websocket connection error");
            }
        }

        warn!(backoff_secs = backoff.as_secs(), "reconnecting");
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(max_backoff);
    }
}

async fn connect_and_handle(config: &Config, agent: &Arc<dyn AgentCli>) -> anyhow::Result<()> {
    let (ws_stream, _) = connect_async(&config.service_url).await?;
    let (mut sink, mut stream) = ws_stream.split();

    // Identify ourselves.
    let hello = RunnerMessage::Hello {
        runner_id: config.runner_id.clone(),
        agent: agent.name().into(),
    };
    send_msg(&mut sink, &hello).await?;
    info!("registered with service");

    // Channel for job task to send messages back to the WS send loop.
    let (msg_tx, mut msg_rx) = mpsc::unbounded_channel::<RunnerMessage>();

    let mut current_job: Option<tokio::task::JoinHandle<()>> = None;
    let mut current_job_id: Option<String> = None;

    loop {
        tokio::select! {
            frame = stream.next() => {
                let frame = match frame {
                    Some(Ok(f)) => f,
                    Some(Err(e)) => {
                        error!(error = %e, "ws read error");
                        break;
                    }
                    None => break,
                };

                match frame {
                    Message::Text(text) => {
                        handle_text_message(
                            &text,
                            agent,
                            &mut sink,
                            &msg_tx,
                            &mut current_job,
                            &mut current_job_id,
                        ).await?;
                    }
                    Message::Ping(data) => {
                        sink.send(Message::Pong(data)).await?;
                    }
                    Message::Close(_) => break,
                    _ => {}
                }
            }

            msg = msg_rx.recv() => {
                if let Some(msg) = msg {
                    // Clear job tracking on terminal states.
                    if matches!(&msg, RunnerMessage::JobCompleted { .. } | RunnerMessage::JobFailed { .. }) {
                        current_job = None;
                        current_job_id = None;
                    }
                    send_msg(&mut sink, &msg).await?;
                }
            }
        }
    }

    // Abort any running job on disconnect.
    if let Some(handle) = current_job.take() {
        handle.abort();
    }

    Ok(())
}

async fn handle_text_message(
    text: &str,
    agent: &Arc<dyn AgentCli>,
    sink: &mut futures_util::stream::SplitSink<
        tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
        Message,
    >,
    msg_tx: &mpsc::UnboundedSender<RunnerMessage>,
    current_job: &mut Option<tokio::task::JoinHandle<()>>,
    current_job_id: &mut Option<String>,
) -> anyhow::Result<()> {
    let service_msg: ServiceMessage = match serde_json::from_str(text) {
        Ok(m) => m,
        Err(e) => {
            warn!(error = %e, "failed to parse service message");
            return Ok(());
        }
    };

    match service_msg {
        ServiceMessage::RunJob {
            job_id,
            prompt,
            working_dir,
            timeout_secs,
        } => {
            if current_job.is_some() {
                let msg = RunnerMessage::JobFailed {
                    job_id,
                    error: "runner already has an active job".into(),
                    exit_code: None,
                };
                send_msg(sink, &msg).await?;
                return Ok(());
            }

            info!(job_id = %job_id, "received job");
            *current_job_id = Some(job_id.clone());

            let agent = Arc::clone(agent);
            let tx = msg_tx.clone();
            let jid = job_id.clone();

            let handle = tokio::spawn(async move {
                run_job(agent, jid, prompt, working_dir, timeout_secs, tx).await;
            });

            *current_job = Some(handle);
        }

        ServiceMessage::CancelJob { job_id } => {
            if current_job_id.as_deref() == Some(&job_id) {
                info!(job_id = %job_id, "cancelling job");
                if let Some(handle) = current_job.take() {
                    handle.abort();
                }
                let msg = RunnerMessage::JobFailed {
                    job_id,
                    error: "cancelled".into(),
                    exit_code: None,
                };
                let _ = msg_tx.send(msg);
                *current_job_id = None;
            }
        }

        ServiceMessage::Ping => {
            send_msg(sink, &RunnerMessage::Pong).await?;
        }
    }

    Ok(())
}

async fn run_job(
    agent: Arc<dyn AgentCli>,
    job_id: String,
    prompt: String,
    working_dir: String,
    timeout_secs: Option<u64>,
    msg_tx: mpsc::UnboundedSender<RunnerMessage>,
) {
    let _ = msg_tx.send(RunnerMessage::JobStarted {
        job_id: job_id.clone(),
    });

    let (event_tx, mut event_rx) = mpsc::unbounded_channel::<AgentEvent>();
    let timeout = timeout_secs.map(Duration::from_secs);

    // Spawn the agent process.
    let agent_handle = tokio::spawn({
        let agent = Arc::clone(&agent);
        async move { runner::run_agent(agent.as_ref(), &prompt, &working_dir, timeout, event_tx).await }
    });

    // Forward agent events as RunnerMessages.
    let jid = job_id.clone();
    while let Some(event) = event_rx.recv().await {
        let _ = msg_tx.send(RunnerMessage::JobOutput {
            job_id: jid.clone(),
            event,
        });
    }

    // Agent finished — get exit status.
    match agent_handle.await {
        Ok(Ok((exit_code, duration))) => {
            let _ = msg_tx.send(RunnerMessage::JobCompleted {
                job_id,
                exit_code,
                duration_secs: duration.as_secs_f64(),
            });
        }
        Ok(Err(e)) => {
            let _ = msg_tx.send(RunnerMessage::JobFailed {
                job_id,
                error: e.to_string(),
                exit_code: None,
            });
        }
        Err(e) => {
            let _ = msg_tx.send(RunnerMessage::JobFailed {
                job_id,
                error: format!("task panicked: {e}"),
                exit_code: None,
            });
        }
    }
}

async fn send_msg<S>(sink: &mut S, msg: &RunnerMessage) -> anyhow::Result<()>
where
    S: SinkExt<Message> + Unpin,
    S::Error: std::error::Error + Send + Sync + 'static,
{
    let json = serde_json::to_string(msg)?;
    sink.send(Message::Text(json.into())).await?;
    Ok(())
}
