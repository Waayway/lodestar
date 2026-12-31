//! `POST /api/promote` and `POST /api/repos/{repo}/promote` (design 6.2).

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use lodestar_proto::WsMessage;
use serde::Deserialize;
use serde_json::{Value, json};

use super::apply_request::fetch_mirror;
use super::error::{ApiError, unknown_repo};
use crate::access::Actor;
use crate::builds::promote_blocked;
use crate::clock::now;
use crate::db;
use crate::mirror::PromoteError;
use crate::repos::Repo;
use crate::state::{AppState, channels, repo_for_commit};

#[derive(Deserialize)]
pub(super) struct PromoteBody {
    commit: String,
    /// Wins over the commit scan when given (design 6.2); without it, as today (PR 5 slice B's
    /// fallback: the repo whose mirror has the commit).
    #[serde(default)]
    repo: Option<String>,
}

pub(super) async fn promote(
    State(state): State<AppState>,
    Extension(Actor(actor)): Extension<Actor>,
    Json(body): Json<PromoteBody>,
) -> Result<Json<Value>, ApiError> {
    promote_commit(state, &actor, body.repo.as_deref(), &body.commit).await
}

#[derive(Deserialize)]
pub(super) struct PromoteRepoBody {
    commit: String,
}

/// The same as `promote`, with the repo named in the path rather than the body.
pub(super) async fn promote_for_repo(
    State(state): State<AppState>,
    Extension(Actor(actor)): Extension<Actor>,
    Path(repo_name): Path<String>,
    Json(body): Json<PromoteRepoBody>,
) -> Result<Json<Value>, ApiError> {
    promote_commit(state, &actor, Some(&repo_name), &body.commit).await
}

async fn promote_commit(
    state: AppState,
    actor: &str,
    repo_name: Option<&str>,
    commit: &str,
) -> Result<Json<Value>, ApiError> {
    if !lodestar_proto::is_commit_hash(commit) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "commit must be 40 lowercase hex characters".into(),
        ));
    }
    let action = state.actions.lock().await;
    let repo: &Repo = match repo_name {
        Some(name) => {
            let repo = state.repos.get(name).ok_or_else(|| unknown_repo(name))?;
            if let Err(error) = repo.mirror.fetch().await {
                eprintln!(
                    "lodestar-server: api: mirror fetch ({}): {error:#}",
                    repo.name
                );
            }
            repo
        }
        None if state.repos.iter().count() > 1 => {
            // PR 5 slice B's fallback, kept as-is: fetch every repo (a commit pushed just
            // before this request must already be visible), then find whose mirror has it.
            for repo in state.repos.iter() {
                if let Err(error) = repo.mirror.fetch().await {
                    eprintln!(
                        "lodestar-server: api: mirror fetch ({}): {error:#}",
                        repo.name
                    );
                }
            }
            repo_for_commit(&state, commit).await.ok_or_else(|| {
                ApiError(
                    StatusCode::NOT_FOUND,
                    format!("commit {commit} is not known in any configured repo"),
                )
            })?
        }
        None => {
            fetch_mirror(&state).await?;
            state.repos.default_repo()
        }
    };
    let Some(target) = repo
        .mirror
        .promote_channels()
        .map(|channels| channels.to.clone())
    else {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "promote is disabled on this server".into(),
        ));
    };
    if let Some(reason) = promote_blocked(&state, repo, commit) {
        let short = commit.get(..7).unwrap_or(commit);
        let message = format!("cannot promote {short} yet: {reason}");
        eprintln!("lodestar-server: api: promote refused: {message}");
        let details = json!({
            "commit": commit,
            "channel": target,
            "repo": repo.name,
            "reason": reason,
        });
        if let Err(error) =
            db::insert_audit(&state.db, now(), None, "promote-refused", actor, details).await
        {
            eprintln!("lodestar-server: api: auditing refused promote: {error:#}");
        }
        return Err(ApiError(StatusCode::CONFLICT, message));
    }
    let previous = repo.mirror.head(&target).await;
    repo.mirror
        .promote(commit)
        .await
        .map_err(|error| match error {
            PromoteError::Rejected(message) => ApiError(StatusCode::CONFLICT, message),
            PromoteError::Git(error) => {
                eprintln!("lodestar-server: api: promote: {error:#}");
                ApiError(
                    StatusCode::BAD_GATEWAY,
                    format!("promote failed: {error:#}"),
                )
            }
        })?;
    // The push happened; a failure to record it must not turn the answer into an error.
    let details =
        json!({ "commit": commit, "previous": previous, "channel": target, "repo": repo.name });
    if let Err(error) = db::insert_audit(&state.db, now(), None, "promote", actor, details).await {
        eprintln!("lodestar-server: api: auditing promote: {error:#}");
    }
    if let Err(error) = repo.mirror.fetch().await {
        eprintln!("lodestar-server: api: mirror fetch after promote: {error:#}");
    }
    drop(action);
    state.broadcast(WsMessage::ChannelsUpdated(channels(&state).await));
    Ok(Json(json!({ "commit": commit })))
}
