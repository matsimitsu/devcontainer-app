use serde::Serialize;

use crate::state::JobState;

#[derive(Serialize)]
pub struct JobSummary {
    pub id: String,
    pub repo: String,
    pub pr_number: u64,
    pub triggered_by: String,
    pub state: String,
    pub runner_id: Option<String>,
    pub exit_code: Option<i32>,
    pub duration_secs: Option<f64>,
    pub error: Option<String>,
    pub elapsed_secs: f64,
}

#[derive(Serialize)]
pub struct JobDetail {
    #[serde(flatten)]
    pub summary: JobSummary,
    pub output: Vec<serde_json::Value>,
}

#[derive(Serialize)]
pub struct RunnerInfo {
    pub id: String,
    pub agent: String,
    pub current_job: Option<String>,
    pub connected_secs: f64,
}

impl JobState {
    pub fn as_str(&self) -> &'static str {
        match self {
            JobState::Queued => "queued",
            JobState::Assigned => "assigned",
            JobState::Running => "running",
            JobState::Completed => "completed",
            JobState::Failed => "failed",
        }
    }
}
