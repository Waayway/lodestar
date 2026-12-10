//! The build gate as the callers see it: one channel key at one commit (apply, re-send,
//! prebuild).

use super::building_guard::BuildingGuard;
use super::result_file::is_built_here;
use crate::config::ManagedHost;
use crate::repos::{ChannelKey, DEFAULT_REPO_NAME};
use crate::state::AppState;

/// Every host of `key` (the gate picks the Linux ones, from `key.repo`'s own host list), when
/// the gate applies to it: builds are on and at least one of them is a Linux host. `None` means
/// nothing waits on a build (including when `key.repo` is not configured).
pub(crate) fn gated_hosts(state: &AppState, key: &ChannelKey) -> Option<Vec<ManagedHost>> {
    if !state.config.builds.enable {
        return None;
    }
    let repo_hosts = state.repos.get(&key.repo)?.hosts();
    let hosts: Vec<ManagedHost> = repo_hosts
        .iter()
        .filter(|host| host.channel == key.channel)
        .cloned()
        .collect();
    hosts.iter().any(is_built_here).then_some(hosts)
}

/// Whether an apply of `hosts` never waits on the gate: none of them is a Linux host (a
/// darwin-only apply). Any Linux host among them gates the whole channel.
pub fn skips_gate(hosts: &[&ManagedHost]) -> bool {
    !hosts.iter().any(|host| is_built_here(host))
}

/// What is known about `commit` on `key` without building or waiting: `Some` with the failed
/// hosts (sorted; empty means ready, also when the gate does not apply) once every Linux host of
/// the channel key has a result, `None` while one is still missing.
pub fn known_failures(state: &AppState, key: &ChannelKey, commit: &str) -> Option<Vec<String>> {
    let Some(hosts) = gated_hosts(state, key) else {
        return Some(Vec::new());
    };
    let result = state.builds.read(commit)?;
    result
        .missing(&hosts)
        .is_empty()
        .then(|| sorted(result.failed_hosts(&hosts)))
}

/// `build_channel_for`, for the default repo's channel (today's single-repo behaviour: used
/// directly by every pinned test).
pub async fn build_channel(
    state: &AppState,
    channel: &str,
    commit: &str,
) -> anyhow::Result<Vec<String>> {
    build_channel_for(state, &ChannelKey::new(DEFAULT_REPO_NAME, channel), commit).await
}

/// Builds `commit` for channel key `key` through the gate (waiting for it) and returns the
/// failed hosts, sorted; empty when all are built or the gate does not apply. The channel shows
/// as building meanwhile. The work runs in a task of its own, so a caller that goes away does
/// not end the building state while the build goes on. An error (the build could not run:
/// builder unreachable, publish failed) starts or extends the channel key's backoff for the
/// commit; any answer ends it.
pub async fn build_channel_for(
    state: &AppState,
    key: &ChannelKey,
    commit: &str,
) -> anyhow::Result<Vec<String>> {
    let label = key.index_key();
    let outcome = gate_channel(state, key, commit).await;
    match &outcome {
        Ok(_) => state.build_backoff.succeeded(&label, commit),
        Err(_) => state.build_backoff.failed(&label, commit),
    }
    outcome
}

async fn gate_channel(
    state: &AppState,
    key: &ChannelKey,
    commit: &str,
) -> anyhow::Result<Vec<String>> {
    let Some(hosts) = gated_hosts(state, key) else {
        return Ok(Vec::new());
    };
    let Some(repo) = state.repos.get(&key.repo) else {
        return Ok(Vec::new());
    };
    if let Some(failed) = known_failures(state, key, commit) {
        if failed.is_empty() {
            // Built already: the gate still advances the channel to it (realising its hosts
            // again and publishing) when it is the head and the index lags behind; the channel
            // keeps showing the recorded result meanwhile.
            state
                .builds
                .ensure_built_for(state, repo, commit, &hosts)
                .await?;
        }
        return Ok(failed);
    }
    let task_state = state.clone();
    let task_repo = repo.clone();
    let label = key.index_key();
    let commit = commit.to_string();
    let task = tokio::spawn(async move {
        let _building = BuildingGuard::start(&task_state, &label, &commit);
        let started = std::time::Instant::now();
        let result = task_state
            .builds
            .ensure_built_for(&task_state, &task_repo, &commit, &hosts)
            .await?;
        task_state
            .build_durations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(label.clone(), started.elapsed().as_secs_f64());
        Ok(sorted(result.failed_hosts(&hosts)))
    });
    match task.await {
        Ok(result) => result,
        Err(error) if error.is_panic() => anyhow::bail!("the build task panicked"),
        Err(error) => anyhow::bail!("the build task was cancelled: {error}"),
    }
}

fn sorted(mut names: Vec<String>) -> Vec<String> {
    names.sort();
    names
}
