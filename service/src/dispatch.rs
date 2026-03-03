use axum::extract::ws::Message;
use futures_util::SinkExt;
use tracing::{error, info};

use crate::state::{AppState, Job, JobState};
use app_shared::protocol::ServiceMessage;

/// Queue a job and try to assign it to an idle runner.
pub async fn queue_and_maybe_assign(state: &AppState, job: Job) {
    let job_id = job.id.clone();
    {
        let mut queue = state.job_queue.write().await;
        queue.push_back(job_id.clone());
    }
    {
        let mut jobs = state.jobs.write().await;
        jobs.insert(job_id, job);
    }
    try_assign_queued(state).await;
}

/// Try to assign the next queued job to an idle runner.
pub async fn try_assign_queued(state: &AppState) {
    let job_id = {
        let queue = state.job_queue.read().await;
        queue.front().cloned()
    };

    let Some(job_id) = job_id else { return };

    let runner_id = {
        let runners = state.runners.read().await;
        runners
            .values()
            .find(|r| r.current_job.is_none())
            .map(|r| r.id.clone())
    };

    let Some(runner_id) = runner_id else {
        info!(job = %job_id, "no idle runner, job stays queued");
        return;
    };

    // Dequeue.
    {
        let mut queue = state.job_queue.write().await;
        queue.pop_front();
    }

    // Update job state.
    let prompt = {
        let mut jobs = state.jobs.write().await;
        let Some(job) = jobs.get_mut(&job_id) else {
            return;
        };
        job.state = JobState::Assigned;
        job.runner_id = Some(runner_id.clone());
        job.prompt.clone()
    };

    // Mark runner as busy.
    {
        let mut runners = state.runners.write().await;
        if let Some(runner) = runners.get_mut(&runner_id) {
            runner.current_job = Some(job_id.clone());
        }
    }

    // Send RunJob.
    let msg = ServiceMessage::RunJob {
        job_id: job_id.clone(),
        prompt,
        working_dir: "/home/user/project".into(),
        timeout_secs: Some(600),
    };

    let json = serde_json::to_string(&msg).expect("serialize RunJob");
    let mut runners = state.runners.write().await;
    if let Some(runner) = runners.get_mut(&runner_id) {
        if let Err(e) = runner.sink.send(Message::Text(json.into())).await {
            error!(runner = %runner_id, job = %job_id, error = %e, "failed to send RunJob");
            runner.current_job = None;
            drop(runners);

            // Return job to queue.
            let mut jobs = state.jobs.write().await;
            if let Some(job) = jobs.get_mut(&job_id) {
                job.state = JobState::Queued;
                job.runner_id = None;
            }
            state.job_queue.write().await.push_front(job_id);
        } else {
            info!(runner = %runner_id, job = %job_id, "dispatched job");
        }
    }
}

/// Fail any jobs assigned to a disconnected runner.
pub async fn handle_runner_disconnect(state: &AppState, runner_id: &str) {
    let mut jobs = state.jobs.write().await;
    for job in jobs.values_mut() {
        if job.runner_id.as_deref() == Some(runner_id)
            && matches!(job.state, JobState::Assigned | JobState::Running)
        {
            job.state = JobState::Failed;
            job.error = Some("runner disconnected".into());
        }
    }
}

/// Mark a runner as idle after job completion and try to assign next queued job.
pub async fn mark_runner_idle(state: &AppState, runner_id: &str) {
    {
        let mut runners = state.runners.write().await;
        if let Some(runner) = runners.get_mut(runner_id) {
            runner.current_job = None;
        }
    }
    try_assign_queued(state).await;
}

/// Update job state to Running.
pub async fn job_started(state: &AppState, job_id: &str) {
    let mut jobs = state.jobs.write().await;
    if let Some(job) = jobs.get_mut(job_id) {
        job.state = JobState::Running;
    }
}

/// Append an agent event to the job output log.
pub async fn job_output(state: &AppState, job_id: &str, event: app_shared::events::AgentEvent) {
    let mut jobs = state.jobs.write().await;
    if let Some(job) = jobs.get_mut(job_id) {
        job.output.push(event);
    }
}

/// Mark job as completed.
pub async fn job_completed(
    state: &AppState,
    job_id: &str,
    exit_code: i32,
    duration_secs: f64,
    runner_id: &str,
) {
    {
        let mut jobs = state.jobs.write().await;
        if let Some(job) = jobs.get_mut(job_id) {
            job.state = JobState::Completed;
            job.exit_code = Some(exit_code);
            job.duration_secs = Some(duration_secs);
        }
    }
    mark_runner_idle(state, runner_id).await;
}

/// Mark job as failed.
pub async fn job_failed(
    state: &AppState,
    job_id: &str,
    error_msg: &str,
    exit_code: Option<i32>,
    runner_id: &str,
) {
    {
        let mut jobs = state.jobs.write().await;
        if let Some(job) = jobs.get_mut(job_id) {
            job.state = JobState::Failed;
            job.error = Some(error_msg.into());
            job.exit_code = exit_code;
        }
    }
    mark_runner_idle(state, runner_id).await;
}
