//! `RepoView`: the dashboard's per-repo summary (design 6.1), scoped to this PR's own state
//! line - `ok`, `no host list: <error>` or `eval failed: <error>` - rather than every field
//! design 4.5's table lists (see `reports/pr6.md`).

use std::collections::{BTreeMap, BTreeSet};

use futures::future::join_all;
use lodestar_proto::RepoView;

use super::AppState;
use crate::builds::promote_blocked;
use crate::config::HostsSource;
use crate::repos::Repo;

/// `ok` (including a `{kind: file}` repo, which is never evaluated, and a `{kind: flake}` repo
/// that has not needed an evaluation yet), `no host list: <error>` once an evaluation has
/// failed and none ever succeeded, or `eval failed: <error>` once one has failed after a
/// previous success (the last good list is kept, design 4.5).
fn state_line(repo: &Repo) -> String {
    let HostsSource::Flake { .. } = &repo.hosts_source else {
        return "ok".to_string();
    };
    match repo.hosts_eval_error() {
        None => "ok".to_string(),
        Some(error) if repo.hosts().is_empty() => format!("no host list: {error}"),
        Some(error) => format!("eval failed: {error}"),
    }
}

/// This repo's own channels (from its own hosts), each with its mirror's current head.
async fn heads(repo: &Repo) -> BTreeMap<String, String> {
    let channels: BTreeSet<String> = repo
        .hosts()
        .iter()
        .map(|host| host.channel.clone())
        .collect();
    let heads = join_all(channels.into_iter().map(|channel| async {
        let head = repo.mirror.head(&channel).await;
        (channel, head)
    }))
    .await;
    heads
        .into_iter()
        .filter_map(|(channel, head)| head.map(|head| (channel, head)))
        .collect()
}

pub async fn repo_views(state: &AppState) -> Vec<RepoView> {
    join_all(state.repos.iter().map(|repo| async move {
        let (heads, promote_candidate) = tokio::join!(heads(repo), repo.mirror.promote_candidate());
        let blocked = promote_candidate
            .as_deref()
            .and_then(|commit| promote_blocked(state, repo, commit));
        RepoView {
            name: repo.name.clone(),
            hosts: repo.hosts().len() as u32,
            state: state_line(repo),
            heads,
            promote: repo.mirror.promote_channels().cloned(),
            promote_candidate,
            promote_blocked: blocked,
        }
    }))
    .await
}
