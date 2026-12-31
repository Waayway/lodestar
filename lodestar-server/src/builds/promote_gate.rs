//! The build a promote waits for. A promote moves the target channel to a commit of the source
//! channel, so it is offered and accepted only once that commit's build is done and good.

use super::channel_gate::{gated_hosts, known_failures};
use crate::config::HostsSource;
use crate::repos::{ChannelKey, Repo};
use crate::state::AppState;

/// The channel key whose hosts a promote of `repo` waits for: the source channel when it has a
/// Linux host, else the target (nothing else would ever build the commit). `None` when promote
/// is off, builds are off, or neither channel has a Linux host.
pub(super) fn promote_gate_key(state: &AppState, repo: &Repo) -> Option<ChannelKey> {
    let pair = repo.mirror.promote_channels()?;
    [&pair.from, &pair.to]
        .into_iter()
        .map(|channel| ChannelKey::new(repo.name.clone(), channel.clone()))
        .find(|key| gated_hosts(state, key).is_some())
}

/// Why `commit` may not be promoted in `repo` yet; `None` when it may.
pub(crate) fn promote_blocked(state: &AppState, repo: &Repo, commit: &str) -> Option<String> {
    if !state.config.builds.enable {
        return None;
    }
    // A flake repo without hosts may only be one not evaluated yet: nothing says which builds
    // the commit would need.
    if matches!(repo.hosts_source, HostsSource::Flake { .. }) && repo.hosts().is_empty() {
        return Some("there is no machine list, so nothing was built".into());
    }
    let key = promote_gate_key(state, repo)?;
    match known_failures(state, &key, commit) {
        None => Some("its build has not finished".into()),
        Some(failed) if !failed.is_empty() => {
            Some(format!("its build failed on {}", failed.join(", ")))
        }
        Some(_) => None,
    }
}
