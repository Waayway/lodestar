use std::collections::BTreeSet;

use futures::future::join_all;
use lodestar_proto::{ChannelView, Snapshot};

use super::AppState;
use super::host_view::host_view_with;
use super::service_view::service_views;
use crate::builds::channel_build;
use crate::repos::{ChannelKey, Repo};

/// The repo whose own `hosts` list a channel name: the first, in config order, that lists a
/// host on it (falling back to the default repo for a name no repo lists, which cannot happen
/// for a name drawn from `state.hosts()`). Two repos sharing a channel name is ambiguous and
/// resolved to the first in config order, like D3's fallback; disambiguating it on the wire is
/// PR 6 (`ChannelView` has no `repo` field yet).
pub(crate) fn channel_repo<'a>(state: &'a AppState, channel: &str) -> &'a Repo {
    state
        .repos
        .iter()
        .find(|repo| repo.hosts.iter().any(|host| host.channel == channel))
        .unwrap_or_else(|| state.repos.default_repo())
}

/// One view per channel used by a managed host, sorted by name; the head comes from the
/// channel's own repo mirror (design 5).
pub async fn channels(state: &AppState) -> Vec<ChannelView> {
    let names: BTreeSet<&str> = state
        .hosts()
        .iter()
        .map(|host| host.channel.as_str())
        .collect();
    join_all(names.into_iter().map(|name| async move {
        let repo = channel_repo(state, name);
        let head = repo.mirror.head(name).await;
        let head_subject = match &head {
            Some(commit) => repo.mirror.subject(commit).await,
            None => None,
        };
        let key = ChannelKey::new(repo.name.clone(), name.to_string());
        let build = channel_build(state, &key, head.as_deref());
        ChannelView {
            name: name.to_string(),
            head,
            head_subject,
            build,
        }
    }))
    .await
}

pub async fn snapshot(state: &AppState, viewer: String) -> Snapshot {
    let peers = state.online.peers().await;
    let hosts = join_all(
        state
            .hosts()
            .iter()
            .map(|host| host_view_with(state, host, &peers)),
    )
    .await;
    let services = service_views(state, &peers);
    Snapshot {
        hosts,
        channels: channels(state).await,
        promote_candidate: state.mirror.promote_candidate().await,
        promote: state.mirror.promote_channels().cloned(),
        viewer,
        demo: state.demo,
        services,
    }
}
