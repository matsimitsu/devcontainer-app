use std::sync::Arc;
use std::time::Instant;

use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::IntoResponse;
use futures_util::StreamExt;
use tracing::{error, info, warn};

use crate::dispatch;
use crate::state::{AppState, RunnerConnection};
use app_shared::protocol::RunnerMessage;

pub async fn ws_upgrade(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_runner(socket, state))
}

async fn handle_runner(socket: WebSocket, state: Arc<AppState>) {
    let (sink, mut stream) = socket.split();

    // Wait for Hello.
    let (runner_id, agent) = match wait_for_hello(&mut stream).await {
        Some(h) => h,
        None => return,
    };

    info!(runner_id = %runner_id, agent = %agent, "runner connected");

    // Store connection.
    {
        let mut runners = state.runners.write().await;
        runners.insert(
            runner_id.clone(),
            RunnerConnection {
                id: runner_id.clone(),
                agent,
                sink,
                current_job: None,
                connected_at: Instant::now(),
            },
        );
    }

    // Try to assign queued jobs to this new runner.
    dispatch::try_assign_queued(&state).await;

    // Read loop.
    while let Some(msg) = stream.next().await {
        match msg {
            Ok(Message::Text(text)) => {
                handle_text_message(&runner_id, &text, &state).await;
            }
            Ok(Message::Close(_)) => {
                info!(runner = %runner_id, "runner disconnected");
                break;
            }
            Err(e) => {
                error!(runner = %runner_id, error = %e, "ws error");
                break;
            }
            _ => {}
        }
    }

    // Cleanup.
    state.runners.write().await.remove(&runner_id);
    dispatch::handle_runner_disconnect(&state, &runner_id).await;
    info!(runner = %runner_id, "runner removed");
}

async fn handle_text_message(runner_id: &str, text: &str, state: &AppState) {
    let msg: RunnerMessage = match serde_json::from_str(text) {
        Ok(m) => m,
        Err(e) => {
            warn!(runner = %runner_id, error = %e, "failed to parse runner message");
            return;
        }
    };

    match msg {
        RunnerMessage::Hello { .. } => {
            // Already handled, ignore duplicates.
        }
        RunnerMessage::JobStarted { job_id } => {
            info!(runner = %runner_id, job = %job_id, "job started");
            dispatch::job_started(state, &job_id).await;
        }
        RunnerMessage::JobOutput { job_id, event } => {
            tracing::trace!(job = %job_id, "agent event");
            dispatch::job_output(state, &job_id, event).await;
        }
        RunnerMessage::JobCompleted {
            job_id,
            exit_code,
            duration_secs,
        } => {
            info!(runner = %runner_id, job = %job_id, exit_code, duration_secs, "job completed");
            dispatch::job_completed(state, &job_id, exit_code, duration_secs, runner_id).await;
        }
        RunnerMessage::JobFailed {
            job_id,
            error,
            exit_code,
        } => {
            error!(runner = %runner_id, job = %job_id, error = %error, "job failed");
            dispatch::job_failed(state, &job_id, &error, exit_code, runner_id).await;
        }
        RunnerMessage::Pong => {}
    }
}

async fn wait_for_hello(
    stream: &mut futures_util::stream::SplitStream<WebSocket>,
) -> Option<(String, String)> {
    match stream.next().await {
        Some(Ok(Message::Text(text))) => match serde_json::from_str::<RunnerMessage>(&text) {
            Ok(RunnerMessage::Hello { runner_id, agent }) => Some((runner_id, agent)),
            Ok(other) => {
                warn!("expected Hello, got {other:?}");
                None
            }
            Err(e) => {
                error!(error = %e, "failed to parse hello");
                None
            }
        },
        _ => {
            error!("no hello received");
            None
        }
    }
}
