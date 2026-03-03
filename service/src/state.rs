use std::collections::{HashMap, VecDeque};
use std::time::Instant;

use axum::extract::ws::{Message, WebSocket};
use futures_util::stream::SplitSink;
use tokio::sync::RwLock;

use crate::config::Config;
use crate::github::GitHubApp;
use app_shared::events::AgentEvent;

pub struct RunnerConnection {
    pub id: String,
    pub agent: String,
    pub sink: SplitSink<WebSocket, Message>,
    pub current_job: Option<String>,
    pub connected_at: Instant,
}

#[derive(Debug, Clone, PartialEq)]
pub enum JobState {
    Queued,
    Assigned,
    Running,
    Completed,
    Failed,
}

#[derive(Debug, Clone)]
pub struct Job {
    pub id: String,
    pub repo: String,
    pub pr_number: u64,
    pub triggered_by: String,
    pub prompt: String,
    pub state: JobState,
    pub runner_id: Option<String>,
    pub exit_code: Option<i32>,
    pub duration_secs: Option<f64>,
    pub error: Option<String>,
    pub output: Vec<AgentEvent>,
    pub created_at: Instant,
}

impl Job {
    pub fn new(repo: String, pr_number: u64, triggered_by: String, prompt: String) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            repo,
            pr_number,
            triggered_by,
            prompt,
            state: JobState::Queued,
            runner_id: None,
            exit_code: None,
            duration_secs: None,
            error: None,
            output: Vec::new(),
            created_at: Instant::now(),
        }
    }
}

pub struct AppState {
    pub config: Config,
    pub github: GitHubApp,
    pub runners: RwLock<HashMap<String, RunnerConnection>>,
    pub jobs: RwLock<HashMap<String, Job>>,
    pub job_queue: RwLock<VecDeque<String>>,
}

impl AppState {
    pub fn new(config: Config, github: GitHubApp) -> Self {
        Self {
            config,
            github,
            runners: RwLock::new(HashMap::new()),
            jobs: RwLock::new(HashMap::new()),
            job_queue: RwLock::new(VecDeque::new()),
        }
    }
}
