//! `GET /api/builds`, `GET /api/builds/recent`, `GET /api/builds/{commit}/log` and
//! `POST /api/builds/{commit}/retry`.

use std::collections::{BTreeMap, BTreeSet};

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use lodestar_proto::{BuildLogChunk, BuildView, BuildsView, ChannelView, HostBuildView};
use serde::Deserialize;
use serde_json::{Value, json};

use super::error::{ApiError, internal};
use crate::access::Actor;
use crate::builds::{BuildResult, log_path, read_chunk, spawn_prebuild_for};
use crate::clock::now;
use crate::db;
use crate::repos::ChannelKey;
use crate::state::{AppState, channel_repo, channels, repo_for_commit};

/// Every channel with the build state of its head.
pub(super) async fn get_builds(State(state): State<AppState>) -> Json<Vec<ChannelView>> {
    Json(channels(&state).await)
}

/// How many builds `GET /api/builds/recent` lists.
const RECENT_BUILDS: usize = 20;

/// Whether the gate is on, and the newest builds with every host's result: the commits being
/// built now first, then recorded results by when they were last written.
pub(super) async fn recent_builds(State(state): State<AppState>) -> Json<BuildsView> {
    let mut building: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (channel, commit) in state
        .building
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .iter()
    {
        building
            .entry(commit.clone())
            .or_default()
            .push(channel.clone());
    }
    let mut cached_for: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (channel, heads) in state.builds.channel_heads() {
        for commit in std::iter::once(heads.current).chain(heads.previous) {
            cached_for.entry(commit).or_default().push(channel.clone());
        }
    }
    let hosts = state.hosts();
    let channels: BTreeSet<&str> = hosts.iter().map(|host| host.channel.as_str()).collect();
    let mut head_of: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for channel in channels {
        let repo = channel_repo(&state, channel);
        if let Some(head) = repo.mirror.head(channel).await {
            head_of.entry(head).or_default().push(channel.to_string());
        }
    }

    let recorded = state.builds.recent(RECENT_BUILDS);
    let mut commits: Vec<String> = building.keys().cloned().collect();
    for result in &recorded {
        if !commits.contains(&result.commit) {
            commits.push(result.commit.clone());
        }
    }
    commits.truncate(RECENT_BUILDS);

    // With one repo there is nothing to disambiguate: reads the same single mirror as today,
    // with no extra `has_commit` scan.
    let single_repo = state.repos.iter().count() == 1;
    let mut builds = Vec::with_capacity(commits.len());
    for commit in commits {
        let result = recorded
            .iter()
            .find(|result| result.commit == commit)
            .cloned()
            .or_else(|| state.builds.read(&commit))
            .unwrap_or_else(|| BuildResult::empty(&commit));
        let repo = if single_repo {
            Some(state.repos.default_repo())
        } else {
            repo_for_commit(&state, &commit).await
        };
        let subject = match repo {
            Some(repo) => repo.mirror.subject(&commit).await,
            None => None,
        };
        builds.push(BuildView {
            repo: repo.map(|repo| repo.name.clone()),
            subject,
            building: building.remove(&commit).unwrap_or_default(),
            head_of: head_of.remove(&commit).unwrap_or_default(),
            cached_for: cached_for.remove(&commit).unwrap_or_default(),
            finished_at: result.hosts.values().map(|host| host.built_at).max(),
            progress: state
                .build_progress
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .get(&commit)
                .map(|progress| progress.to_view(&commit)),
            hosts: result
                .hosts
                .into_iter()
                .map(|(name, host)| HostBuildView {
                    name,
                    ok: host.ok,
                    path: host.path,
                    log: host.log_tail,
                    built_at: host.built_at,
                })
                .collect(),
            commit,
        });
    }
    Json(BuildsView {
        enabled: state.config.builds.enable,
        builds,
    })
}

#[derive(Deserialize)]
pub(super) struct LogOffsetQuery {
    #[serde(default)]
    offset: u64,
}

/// One chunk of `commit`'s build log from `offset` on: the same gate (a logged-in reader or
/// admin) as `GET /api/builds` and `/api/builds/recent`, since a build log can hold anything a
/// derivation printed, including secrets. 404 when the commit was never built here.
pub(super) async fn build_log(
    State(state): State<AppState>,
    Path(commit): Path<String>,
    Query(query): Query<LogOffsetQuery>,
) -> Result<Json<BuildLogChunk>, ApiError> {
    if !lodestar_proto::is_commit_hash(&commit) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "commit must be 40 lowercase hex characters".into(),
        ));
    }
    let building = state
        .build_progress
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .contains_key(&commit);
    let path = log_path(&state.config.state_dir.join("builds"), &commit);
    match read_chunk(&path, query.offset) {
        Some((data, next, at_end)) => Ok(Json(BuildLogChunk {
            commit,
            offset: query.offset,
            data,
            next,
            eof: at_end && !building,
        })),
        None if building => Ok(Json(BuildLogChunk {
            commit,
            offset: query.offset,
            data: String::new(),
            next: query.offset,
            eof: false,
        })),
        None => Err(ApiError(
            StatusCode::NOT_FOUND,
            format!("no build log for {commit}"),
        )),
    }
}

/// Removes the failed hosts from `commit`'s result; when the commit is a channel's head the
/// channel is rebuilt right away instead of at the next apply.
pub(super) async fn retry_build(
    State(state): State<AppState>,
    Extension(Actor(actor)): Extension<Actor>,
    Path(commit): Path<String>,
) -> Result<Json<Value>, ApiError> {
    if !lodestar_proto::is_commit_hash(&commit) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "commit must be 40 lowercase hex characters".into(),
        ));
    }
    if state.builds.read(&commit).is_none() {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            format!("no build result for {commit}"),
        ));
    }
    let hosts = state.builds.retry(&commit).await.map_err(internal)?;
    let details = json!({ "commit": commit, "hosts": hosts });
    if let Err(error) =
        db::insert_audit(&state.db, now(), None, "build-retry", &actor, details).await
    {
        eprintln!("lodestar-server: api: auditing build retry: {error:#}");
    }
    if !hosts.is_empty() {
        let all_hosts = state.hosts();
        let names: BTreeSet<&str> = all_hosts.iter().map(|host| host.channel.as_str()).collect();
        for channel in names {
            let repo = channel_repo(&state, channel);
            if repo.mirror.head(channel).await.as_deref() == Some(commit.as_str()) {
                let key = ChannelKey::new(repo.name.clone(), channel.to_string());
                spawn_prebuild_for(&state, &key, &commit);
            }
        }
    }
    Ok(Json(json!({ "retried": hosts })))
}
