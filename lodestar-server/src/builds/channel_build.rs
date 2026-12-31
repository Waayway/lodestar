//! What the dashboard, `GET /api/builds` and the metrics know of a channel's build.

use std::collections::{BTreeMap, BTreeSet};

use lodestar_proto::ChannelBuildView;

use super::build_metric::BuildMetric;
use super::channel_gate::gated_hosts;
use crate::repos::ChannelKey;
use crate::state::AppState;

/// The recorded build of `commit` on channel key `key`: `failed` when any Linux host of the
/// channel failed, `ok` when every one is ok, `None` while one has no result (or builds are
/// off).
fn recorded(state: &AppState, key: &ChannelKey, commit: &str) -> Option<ChannelBuildView> {
    let hosts = gated_hosts(state, key)?;
    let result = state.builds.read(commit)?;
    let mut failed = result.failed_hosts(&hosts);
    failed.sort();
    if failed.is_empty() && !result.missing(&hosts).is_empty() {
        return None;
    }
    let finished_at = hosts
        .iter()
        .filter_map(|host| result.hosts.get(&host.name))
        .map(|host_result| host_result.built_at)
        .max();
    Some(ChannelBuildView {
        commit: commit.to_string(),
        state: if failed.is_empty() { "ok" } else { "failed" }.to_string(),
        failed_hosts: failed,
        finished_at,
    })
}

/// The build state of channel key `key` whose head is `head`: `building` while the gate builds
/// for it, else the recorded result of the head. A build of another commit (a promote candidate)
/// does not hide the head's recorded result. `None` when builds are off, the channel has no
/// Linux host or the head has no (complete) result yet.
pub fn channel_build(
    state: &AppState,
    key: &ChannelKey,
    head: Option<&str>,
) -> Option<ChannelBuildView> {
    gated_hosts(state, key)?;
    let label = key.index_key();
    let building = state
        .building
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&label)
        .cloned();
    if let Some(commit) = building {
        if head != Some(commit.as_str())
            && let Some(view) = head.and_then(|head| recorded(state, key, head))
        {
            return Some(view);
        }
        return Some(ChannelBuildView {
            commit,
            state: "building".to_string(),
            failed_hosts: Vec::new(),
            finished_at: None,
        });
    }
    recorded(state, key, head?)
}

/// The metrics per gated channel key that has a recorded build of its head: keyed by the bare
/// channel name with exactly one repo configured (today's behaviour, byte-identical), or by
/// `"<repo>:<channel>"` with several, so the renderer can tell them apart and add a `repo`
/// label (design 5's metrics table).
pub async fn build_metrics(state: &AppState) -> BTreeMap<String, BuildMetric> {
    let several_repos = state.repos.iter().count() > 1;
    let durations = state
        .build_durations
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let mut metrics = BTreeMap::new();
    for repo in state.repos.iter() {
        let repo_hosts = repo.hosts();
        let channels: BTreeSet<&str> = repo_hosts
            .iter()
            .map(|host| host.channel.as_str())
            .collect();
        for channel in channels {
            let Some(head) = repo.mirror.head(channel).await else {
                continue;
            };
            let key = ChannelKey::new(repo.name.clone(), channel.to_string());
            let Some(build) = recorded(state, &key, &head) else {
                continue;
            };
            let label = if several_repos {
                format!("{}:{}", repo.name, channel)
            } else {
                channel.to_string()
            };
            metrics.insert(
                label,
                BuildMetric {
                    result: build.state,
                    finished_at: build.finished_at.unwrap_or(0),
                    duration_seconds: durations.get(&key.index_key()).copied(),
                },
            );
        }
    }
    metrics
}
