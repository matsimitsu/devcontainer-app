use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use tracing::{error, info, warn};

use crate::dispatch;
use crate::github;
use crate::state::{AppState, Job};

pub async fn handle_webhook(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> StatusCode {
    // 1. Verify signature.
    let signature = match headers
        .get("x-hub-signature-256")
        .and_then(|v| v.to_str().ok())
    {
        Some(sig) => sig,
        None => return StatusCode::UNAUTHORIZED,
    };

    if !github::verify_webhook_signature(
        state.config.github.webhook_secret.as_bytes(),
        &body,
        signature,
    ) {
        return StatusCode::UNAUTHORIZED;
    }

    // 2. Dispatch by event type.
    let event_type = match headers.get("x-github-event").and_then(|v| v.to_str().ok()) {
        Some(t) => t,
        None => return StatusCode::BAD_REQUEST,
    };

    match event_type {
        "issue_comment" => handle_issue_comment(&state, &body).await,
        "ping" => StatusCode::OK,
        _ => StatusCode::OK,
    }
}

async fn handle_issue_comment(state: &AppState, body: &[u8]) -> StatusCode {
    let payload: IssueCommentPayload = match serde_json::from_slice(body) {
        Ok(p) => p,
        Err(e) => {
            warn!(error = %e, "failed to parse issue_comment payload");
            return StatusCode::BAD_REQUEST;
        }
    };

    // Only process new comments.
    if payload.action != "created" {
        return StatusCode::OK;
    }

    // Check for /run command.
    let prompt = match payload.comment.body.strip_prefix("/run") {
        Some(rest) => rest.trim(),
        None => return StatusCode::OK,
    };

    if prompt.is_empty() {
        return StatusCode::OK;
    }

    // Must be a PR comment (issue.pull_request must exist).
    if payload.issue.pull_request.is_none() {
        return StatusCode::OK;
    }

    // Get installation token.
    let token = match state
        .github
        .installation_token(payload.installation.id)
        .await
    {
        Ok(t) => t,
        Err(e) => {
            error!(error = %e, "failed to get installation token");
            return StatusCode::INTERNAL_SERVER_ERROR;
        }
    };

    let full_prompt = build_agent_prompt(
        &payload.repository.clone_url,
        &payload.repository.full_name,
        payload.issue.number,
        &token,
        prompt,
        &payload.comment.user.login,
    );

    let job = Job::new(
        payload.repository.full_name.clone(),
        payload.issue.number,
        payload.comment.user.login.clone(),
        full_prompt,
    );

    info!(
        job_id = %job.id,
        repo = %payload.repository.full_name,
        pr = payload.issue.number,
        user = %payload.comment.user.login,
        "queued job from /run comment"
    );

    dispatch::queue_and_maybe_assign(state, job).await;

    StatusCode::OK
}

fn build_agent_prompt(
    clone_url: &str,
    repo_full_name: &str,
    pr_number: u64,
    token: &str,
    user_prompt: &str,
    triggered_by: &str,
) -> String {
    let authed_clone_url = clone_url.replace(
        "https://github.com/",
        &format!("https://x-access-token:{token}@github.com/"),
    );

    format!(
        r#"You are working on a pull request in the repository {repo_full_name} (PR #{pr_number}).

## Setup instructions

First, clone the repository and check out the PR branch:

```bash
git clone {authed_clone_url} /home/user/project
cd /home/user/project
gh pr checkout {pr_number}
```

## Task

{user_prompt}

## Important

- You are running inside a CI environment triggered by {triggered_by} via a `/run` command on the PR.
- After completing your work, commit and push your changes to the PR branch.
- Use `git push` to push changes. The clone URL already includes authentication."#
    )
}

// Minimal webhook payload types — only fields we use.

#[derive(Deserialize)]
struct IssueCommentPayload {
    action: String,
    issue: Issue,
    comment: Comment,
    repository: Repository,
    installation: Installation,
}

#[derive(Deserialize)]
struct Issue {
    number: u64,
    pull_request: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct Comment {
    body: String,
    user: User,
}

#[derive(Deserialize)]
struct User {
    login: String,
}

#[derive(Deserialize)]
struct Repository {
    full_name: String,
    clone_url: String,
}

#[derive(Deserialize)]
struct Installation {
    id: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_prompt_inserts_token() {
        let prompt = build_agent_prompt(
            "https://github.com/owner/repo.git",
            "owner/repo",
            42,
            "ghs_abc123",
            "Fix the failing tests",
            "alice",
        );

        assert!(prompt.contains("x-access-token:ghs_abc123@github.com/owner/repo.git"));
        assert!(prompt.contains("PR #42"));
        assert!(prompt.contains("Fix the failing tests"));
        assert!(prompt.contains("triggered by alice"));
        assert!(prompt.contains("gh pr checkout 42"));
    }

    #[test]
    fn extract_run_command() {
        let body = "/run fix the tests";
        let prompt = body.strip_prefix("/run").unwrap().trim();
        assert_eq!(prompt, "fix the tests");
    }

    #[test]
    fn extract_run_with_slash_command() {
        let body = "/run /review-pr";
        let prompt = body.strip_prefix("/run").unwrap().trim();
        assert_eq!(prompt, "/review-pr");
    }

    #[test]
    fn extract_run_no_prompt_is_empty() {
        let body = "/run";
        let prompt = body.strip_prefix("/run").unwrap().trim();
        assert!(prompt.is_empty());
    }

    #[test]
    fn parse_issue_comment_payload() {
        let json = r#"{
            "action": "created",
            "issue": {
                "number": 42,
                "pull_request": {"url": "https://api.github.com/repos/o/r/pulls/42"}
            },
            "comment": {
                "body": "/run fix tests",
                "user": {"login": "alice"}
            },
            "repository": {
                "full_name": "owner/repo",
                "clone_url": "https://github.com/owner/repo.git"
            },
            "installation": {"id": 12345}
        }"#;

        let payload: IssueCommentPayload = serde_json::from_str(json).unwrap();
        assert_eq!(payload.action, "created");
        assert_eq!(payload.issue.number, 42);
        assert!(payload.issue.pull_request.is_some());
        assert_eq!(payload.comment.body, "/run fix tests");
        assert_eq!(payload.comment.user.login, "alice");
        assert_eq!(payload.repository.full_name, "owner/repo");
        assert_eq!(payload.installation.id, 12345);
    }

    #[test]
    fn parse_issue_comment_without_pr() {
        let json = r#"{
            "action": "created",
            "issue": {"number": 10},
            "comment": {
                "body": "/run fix",
                "user": {"login": "bob"}
            },
            "repository": {
                "full_name": "o/r",
                "clone_url": "https://github.com/o/r.git"
            },
            "installation": {"id": 1}
        }"#;

        let payload: IssueCommentPayload = serde_json::from_str(json).unwrap();
        assert!(payload.issue.pull_request.is_none());
    }
}
