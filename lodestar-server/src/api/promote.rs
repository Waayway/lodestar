//! `POST /api/promote`.

use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use lodestar_proto::WsMessage;
use serde::Deserialize;
use serde_json::{Value, json};

use super::apply_request::fetch_mirror;
use super::error::ApiError;
use crate::access::Actor;
use crate::clock::now;
use crate::db;
use crate::mirror::PromoteError;
use crate::repos::Repo;
use crate::state::{AppState, channels};

#[derive(Deserialize)]
pub(super) struct PromoteBody {
    commit: String,
}

/// The repo whose mirror has `commit` (its history is its own, so this tells two repos'
/// commits apart without a `repo` field on the request); the first in config order that has it.
async fn repo_for_commit<'a>(state: &'a AppState, commit: &str) -> Option<&'a Repo> {
    for repo in state.repos.iter() {
        if repo.mirror.has_commit(commit).await {
            return Some(repo);
        }
    }
    None
}

pub(super) async fn promote(
    State(state): State<AppState>,
    Extension(Actor(actor)): Extension<Actor>,
    Json(body): Json<PromoteBody>,
) -> Result<Json<Value>, ApiError> {
    if !lodestar_proto::is_commit_hash(&body.commit) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "commit must be 40 lowercase hex characters".into(),
        ));
    }
    let action = state.actions.lock().await;
    let many_repos = state.repos.iter().count() > 1;
    // With one repo: the default repo, exactly as today (same mirror, same errors, no lookup).
    // With several: the repo whose history holds the commit, found after fetching every repo so
    // a commit pushed just before this request is already visible.
    let repo = if many_repos {
        for repo in state.repos.iter() {
            if let Err(error) = repo.mirror.fetch().await {
                eprintln!(
                    "lodestar-server: api: mirror fetch ({}): {error:#}",
                    repo.name
                );
            }
        }
        repo_for_commit(&state, &body.commit).await.ok_or_else(|| {
            ApiError(
                StatusCode::NOT_FOUND,
                format!("commit {} is not known in any configured repo", body.commit),
            )
        })?
    } else {
        fetch_mirror(&state).await?;
        state.repos.default_repo()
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
    let previous = repo.mirror.head(&target).await;
    repo.mirror
        .promote(&body.commit)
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
    let mut details = json!({ "commit": body.commit, "previous": previous, "channel": target });
    if many_repos {
        details["repo"] = json!(repo.name);
    }
    if let Err(error) = db::insert_audit(&state.db, now(), None, "promote", &actor, details).await {
        eprintln!("lodestar-server: api: auditing promote: {error:#}");
    }
    if let Err(error) = repo.mirror.fetch().await {
        eprintln!("lodestar-server: api: mirror fetch after promote: {error:#}");
    }
    drop(action);
    state.broadcast(WsMessage::ChannelsUpdated(channels(&state).await));
    Ok(Json(json!({ "commit": body.commit })))
}
