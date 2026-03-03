use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Json;

use crate::api_types::{JobDetail, JobSummary, RunnerInfo};
use crate::state::AppState;

pub async fn list_jobs(State(state): State<Arc<AppState>>) -> Json<Vec<JobSummary>> {
    let jobs = state.jobs.read().await;
    let mut list: Vec<JobSummary> = jobs
        .values()
        .map(|j| JobSummary {
            id: j.id.clone(),
            repo: j.repo.clone(),
            pr_number: j.pr_number,
            triggered_by: j.triggered_by.clone(),
            state: j.state.as_str().into(),
            runner_id: j.runner_id.clone(),
            exit_code: j.exit_code,
            duration_secs: j.duration_secs,
            error: j.error.clone(),
            elapsed_secs: j.created_at.elapsed().as_secs_f64(),
        })
        .collect();
    list.sort_by(|a, b| b.elapsed_secs.partial_cmp(&a.elapsed_secs).unwrap());
    Json(list)
}

pub async fn get_job(
    State(state): State<Arc<AppState>>,
    Path(job_id): Path<String>,
) -> Result<Json<JobDetail>, StatusCode> {
    let jobs = state.jobs.read().await;
    let job = jobs.get(&job_id).ok_or(StatusCode::NOT_FOUND)?;
    let output: Vec<serde_json::Value> = job
        .output
        .iter()
        .filter_map(|e| serde_json::to_value(e).ok())
        .collect();
    Ok(Json(JobDetail {
        summary: JobSummary {
            id: job.id.clone(),
            repo: job.repo.clone(),
            pr_number: job.pr_number,
            triggered_by: job.triggered_by.clone(),
            state: job.state.as_str().into(),
            runner_id: job.runner_id.clone(),
            exit_code: job.exit_code,
            duration_secs: job.duration_secs,
            error: job.error.clone(),
            elapsed_secs: job.created_at.elapsed().as_secs_f64(),
        },
        output,
    }))
}

pub async fn list_runners(State(state): State<Arc<AppState>>) -> Json<Vec<RunnerInfo>> {
    let runners = state.runners.read().await;
    let list: Vec<RunnerInfo> = runners
        .values()
        .map(|r| RunnerInfo {
            id: r.id.clone(),
            agent: r.agent.clone(),
            current_job: r.current_job.clone(),
            connected_secs: r.connected_at.elapsed().as_secs_f64(),
        })
        .collect();
    Json(list)
}
