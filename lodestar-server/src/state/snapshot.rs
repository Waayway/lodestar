use std::collections::BTreeSet;

use futures::future::join_all;
use lodestar_proto::{ChannelView, Snapshot};

use super::AppState;
use super::host_view::host_view_with;
use super::repo_view::repo_views;
use super::service_view::service_views;
use crate::builds::channel_build;
use crate::repos::{ChannelKey, Repo};

/// The repo whose own `hosts` list a channel name: the first, in config order, that lists a
/// host on it (falling back to the default repo for a name no repo lists, which cannot happen
/// for a name drawn from `state.hosts()`). Two repos sharing a channel name is ambiguous and
/// resolved to the first in config order, like D3's fallback. Used only by the bare-channel-name
/// aggregations of `GET /api/builds/recent` and `POST /api/builds/{commit}/retry`; `channels()`
/// itself enumerates per repo instead, so it never needs to guess.
pub(crate) fn channel_repo<'a>(state: &'a AppState, channel: &str) -> &'a Repo {
    state
        .repos
        .iter()
        .find(|repo| repo.hosts().iter().any(|host| host.channel == channel))
        .unwrap_or_else(|| state.repos.default_repo())
}

/// One view per (repo, channel) used by a managed host, sorted by repo (config order) then
/// channel name; the head and subject come from that channel's own repo mirror (design 5, 6.1).
/// With one repo this is exactly today's list (by name only) plus the new `repo` field.
pub async fn channels(state: &AppState) -> Vec<ChannelView> {
    let mut views = Vec::new();
    for repo in state.repos.iter() {
        let repo_hosts = repo.hosts();
        let names: BTreeSet<&str> = repo_hosts
            .iter()
            .map(|host| host.channel.as_str())
            .collect();
        for name in names {
            let head = repo.mirror.head(name).await;
            let head_subject = match &head {
                Some(commit) => repo.mirror.subject(commit).await,
                None => None,
            };
            let key = ChannelKey::new(repo.name.clone(), name.to_string());
            let build = channel_build(state, &key, head.as_deref());
            views.push(ChannelView {
                name: name.to_string(),
                repo: Some(repo.name.clone()),
                head,
                head_subject,
                build,
            });
        }
    }
    views
}

pub async fn snapshot(state: &AppState, viewer: String) -> Snapshot {
    let managed_hosts = state.hosts();
    let peers = state.online.peers(&managed_hosts).await;
    let hosts = join_all(
        managed_hosts
            .iter()
            .map(|host| host_view_with(state, host, &peers)),
    )
    .await;
    let services = service_views(state, &peers);
    // With several repos there is no single unambiguous promote pair to show on the old
    // wire shape; old clients hide promote rather than show one repo's pair arbitrarily
    // (design 6.1).
    let several_repos = state.repos.iter().count() > 1;
    let (promote_candidate, promote) = if several_repos {
        (None, None)
    } else {
        (
            state.mirror.promote_candidate().await,
            state.mirror.promote_channels().cloned(),
        )
    };
    Snapshot {
        hosts,
        channels: channels(state).await,
        repos: repo_views(state).await,
        promote_candidate,
        promote,
        viewer,
        demo: state.demo,
        services,
    }
}
