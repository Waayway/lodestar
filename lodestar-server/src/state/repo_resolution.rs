//! Which `Repo` a host's mirror reads and applies use (design 4.6/D3).

use std::collections::HashMap;

use crate::db;
use crate::repos::{Repo, resolve_contested_host};

use super::AppState;

/// The repo host `name` belongs to: the one repo that lists it, or (D3) among several, the one
/// whose mirror holds its last known running commit, else the first that lists it in config
/// order. A host no repo lists (not managed yet) resolves to the default repo, like today's
/// single-repo behaviour.
pub(crate) async fn repo_for_host<'a>(state: &'a AppState, name: &str) -> &'a Repo {
    match state.repos.listing(name).as_slice() {
        [] => state.repos.default_repo(),
        [only] => state
            .repos
            .get(only)
            .unwrap_or_else(|| state.repos.default_repo()),
        listing => resolve(state, name, listing).await,
    }
}

/// D3 for a host more than one repo lists: checks which of those repos' mirrors hold its last
/// known running commit.
async fn resolve<'a>(state: &'a AppState, name: &str, listing: &[&str]) -> &'a Repo {
    let running = db::load_status(&state.db, name)
        .await
        .ok()
        .flatten()
        .map(|(status, _)| status.running);
    let running = running
        .as_deref()
        .map(|commit| commit.strip_suffix("-dirty").unwrap_or(commit));
    let mut holds_commit: HashMap<&str, bool> = HashMap::new();
    if let Some(commit) = running {
        for repo_name in listing {
            if let Some(repo) = state.repos.get(repo_name) {
                holds_commit.insert(*repo_name, repo.mirror.has_commit(commit).await);
            }
        }
    }
    let winner = resolve_contested_host(listing, |repo_name| {
        holds_commit.get(repo_name).copied().unwrap_or(false)
    });
    state
        .repos
        .get(winner)
        .unwrap_or_else(|| state.repos.default_repo())
}

/// The repo whose mirror has `commit`: the first, in config order, whose `has_commit` says
/// yes. A commit's history is its own (the repos are unrelated git histories, design 4.6), so
/// this tells two repos' commits apart without needing a `repo` field from the caller.
pub(crate) async fn repo_for_commit<'a>(state: &'a AppState, commit: &str) -> Option<&'a Repo> {
    for repo in state.repos.iter() {
        if repo.mirror.has_commit(commit).await {
            return Some(repo);
        }
    }
    None
}
