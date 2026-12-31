//! Prebuilds: after a mirror fetch, every channel whose head moved is built in the background, so
//! an apply of it finds the build done.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use tokio::task::JoinHandle;

use super::channel_gate::{build_channel_for, gated_hosts, known_failures};
use super::promote_gate::promote_gate_key;
use crate::repos::{ChannelKey, DEFAULT_REPO_NAME, Repo};
use crate::state::AppState;

/// One prebuild at a time; prebuilds still waiting for their turn collapse to the newest head of
/// their channel key.
#[derive(Default)]
pub struct PrebuildQueue {
    /// Held by the prebuild that is running.
    run: tokio::sync::Mutex<()>,
    /// The newest head waiting to be prebuilt, per channel key (D4 index key).
    pending: Mutex<BTreeMap<String, String>>,
    /// The head each channel key had at the last fetch (none yet at server start).
    seen: Mutex<BTreeMap<String, String>>,
}

/// `spawn_prebuild_for`, for the default repo's channel (used directly by pinned tests).
pub fn spawn_prebuild(state: &AppState, channel: &str, head: &str) -> Option<JoinHandle<()>> {
    spawn_prebuild_for(state, &ChannelKey::new(DEFAULT_REPO_NAME, channel), head)
}

/// Queues a prebuild of `head` for channel key `key`. A new task is spawned only when the key had
/// nothing queued (at most one waiting task per key); otherwise the waiting task builds this
/// newer head instead, and `None` is returned. The task waits its turn, then builds the newest
/// head queued for the key by then.
pub fn spawn_prebuild_for(
    state: &AppState,
    key: &ChannelKey,
    head: &str,
) -> Option<JoinHandle<()>> {
    queue_prebuild(state, key.index_key(), key, head)
}

/// `spawn_prebuild_for`, waiting in the queue under `label`.
fn queue_prebuild(
    state: &AppState,
    label: String,
    key: &ChannelKey,
    head: &str,
) -> Option<JoinHandle<()>> {
    let queued = state
        .prebuilds
        .pending
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(label.clone(), head.to_string());
    if queued.is_some() {
        return None;
    }
    let state = state.clone();
    let key = key.clone();
    Some(tokio::spawn(async move {
        let _run = state.prebuilds.run.lock().await;
        let head = state
            .prebuilds
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&label);
        let Some(head) = head else {
            return;
        };
        match build_channel_for(&state, &key, &head).await {
            Ok(failed) if failed.is_empty() => {}
            Ok(failed) => eprintln!(
                "lodestar-server: prebuild of {key} at {head} failed on the builder: {}",
                failed.join(", ")
            ),
            Err(error) => eprintln!("lodestar-server: prebuild of {key} at {head}: {error:#}"),
        }
    }))
}

/// After a mirror fetch: queues a prebuild for every gated channel key whose head differs from the
/// one it had at the previous call (the first call, at server start, prebuilds every head once),
/// and for every head whose last build could not run once its backoff has passed (30 s doubling
/// to 10 min, checked at each fetch). A promote candidate the gate has no result for is queued
/// too. Returns the tasks it spawned; none while builds are off.
pub async fn prebuild_new_heads(state: &AppState) -> Vec<JoinHandle<()>> {
    if !state.config.builds.enable {
        return Vec::new();
    }
    let mut keys = Vec::new();
    for repo in state.repos.iter() {
        let repo_hosts = repo.hosts();
        let channels: BTreeSet<&str> = repo_hosts
            .iter()
            .map(|host| host.channel.as_str())
            .collect();
        for channel in channels {
            let key = ChannelKey::new(repo.name.clone(), channel.to_string());
            if gated_hosts(state, &key).is_some() {
                keys.push(key);
            }
        }
    }
    let mut tasks = Vec::new();
    let mut queued = BTreeSet::new();
    for key in keys {
        let Some(repo) = state.repos.get(&key.repo) else {
            continue;
        };
        let Some(head) = repo.mirror.head(&key.channel).await else {
            continue;
        };
        let label = key.index_key();
        let moved = state
            .prebuilds
            .seen
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(label.clone(), head.clone())
            .as_ref()
            != Some(&head);
        // A head whose build could not run is tried again once its backoff has passed.
        let due =
            state.build_backoff.waiting(&label, &head) && state.build_backoff.ready(&label, &head);
        if moved || due {
            queued.insert((label, head.clone()));
            tasks.extend(spawn_prebuild_for(state, &key, &head));
        }
    }
    for repo in state.repos.iter() {
        tasks.extend(prebuild_candidate(state, repo, &queued).await);
    }
    tasks
}

/// Queues the build a promote of `repo` waits for, when nothing else builds it: the candidate is
/// not the head of a channel with machines (the source channel has none), or hosts were added
/// since it was built.
async fn prebuild_candidate(
    state: &AppState,
    repo: &Repo,
    queued: &BTreeSet<(String, String)>,
) -> Option<JoinHandle<()>> {
    let key = promote_gate_key(state, repo)?;
    let commit = repo.mirror.promote_candidate().await?;
    let label = key.index_key();
    let building = state
        .building
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&label)
        == Some(&commit);
    let backing_off =
        state.build_backoff.waiting(&label, &commit) && !state.build_backoff.ready(&label, &commit);
    if building
        || backing_off
        || queued.contains(&(label.clone(), commit.clone()))
        || known_failures(state, &key, &commit).is_some()
    {
        return None;
    }
    // A queue of its own, so it does not replace a waiting build of the channel's head.
    queue_prebuild(state, format!("{label}?promote"), &key, &commit)
}
