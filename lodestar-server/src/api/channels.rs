//! `POST /api/channels/{channel}/apply` and `POST /api/repos/{repo}/channels/{channel}/apply`
//! (design 6.2).

use std::collections::BTreeMap;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use futures::future::join_all;
use serde::Deserialize;
use serde_json::{Value, json};

use super::apply_request::{request_applies, send_apply};
use super::error::{ApiError, unknown_repo};
use crate::access::Actor;
use crate::config::ManagedHost;
use crate::repos::Repo;
use crate::state::AppState;

/// The optional body of a channel apply.
#[derive(Deserialize, Default)]
pub(super) struct ChannelApplyBody {
    /// Narrows the apply to these machines of the channel (the ones the dashboard's
    /// confirmation listed); without it, every machine of the channel.
    #[serde(default)]
    hosts: Option<Vec<String>>,
}

/// The old route: as today when one repo has hosts on `channel`; with several, refuses rather
/// than guess (design 6.2).
pub(super) async fn apply_channel(
    State(state): State<AppState>,
    Extension(Actor(actor)): Extension<Actor>,
    Path(channel): Path<String>,
    body: Option<Json<ChannelApplyBody>>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let repos = repos_on_channel(&state, &channel);
    let repo = match repos.len() {
        0 => return Err(no_host_on_channel(&channel)),
        1 => repos[0],
        _ => {
            let names: Vec<&str> = repos.iter().map(|repo| repo.name.as_str()).collect();
            return Err(ApiError(
                StatusCode::CONFLICT,
                format!(
                    "channel {channel} is in repos {}: use /api/repos/<repo>/channels/{channel}/apply",
                    names.join(", ")
                ),
            ));
        }
    };
    let only = body.and_then(|Json(body)| body.hosts);
    apply_channel_of(&state, &actor, repo, &channel, only.as_deref()).await
}

/// The new route: the repo is named, never ambiguous.
pub(super) async fn apply_channel_for_repo(
    State(state): State<AppState>,
    Extension(Actor(actor)): Extension<Actor>,
    Path((repo_name, channel)): Path<(String, String)>,
    body: Option<Json<ChannelApplyBody>>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let repo = state
        .repos
        .get(&repo_name)
        .ok_or_else(|| unknown_repo(&repo_name))?;
    let only = body.and_then(|Json(body)| body.hosts);
    apply_channel_of(&state, &actor, repo, &channel, only.as_deref()).await
}

/// The repos (config order) with at least one host on `channel`: empty, one, or more than one
/// when two repos share the name.
fn repos_on_channel<'a>(state: &'a AppState, channel: &str) -> Vec<&'a Repo> {
    state
        .repos
        .iter()
        .filter(|repo| repo.hosts().iter().any(|host| host.channel == channel))
        .collect()
}

fn no_host_on_channel(channel: &str) -> ApiError {
    ApiError(
        StatusCode::NOT_FOUND,
        format!("no host on channel {channel}"),
    )
}

/// Applies the channel's head to its machines that do not run it yet.
async fn apply_channel_of(
    state: &AppState,
    actor: &str,
    repo: &Repo,
    channel: &str,
    only: Option<&[String]>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let repo_hosts = repo.hosts();
    let mut hosts: Vec<&ManagedHost> = repo_hosts
        .iter()
        .filter(|host| host.channel == channel)
        .collect();
    if hosts.is_empty() {
        return Err(no_host_on_channel(channel));
    }
    if let Some(names) = only {
        hosts.retain(|host| {
            names
                .iter()
                .any(|name| host.name.eq_ignore_ascii_case(name))
        });
    }
    let (commit, applies) = if hosts.is_empty() {
        (String::new(), Vec::new())
    } else {
        request_applies(state, actor, &hosts, channel, true).await?
    };
    let statuses = join_all(
        applies
            .iter()
            .map(|(host, id)| send_apply(state, host, id, &commit)),
    )
    .await;
    let mut apply_ids = BTreeMap::new();
    let mut agent_status = BTreeMap::new();
    for ((host, id), status) in applies.into_iter().zip(statuses) {
        apply_ids.insert(host.name.clone(), id);
        agent_status.insert(host.name.clone(), status);
    }
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({ "apply_ids": apply_ids, "agent_status": agent_status })),
    ))
}
