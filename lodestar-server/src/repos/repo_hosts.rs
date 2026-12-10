//! Loading a repo's host list from its `hosts` source (design 3.1).

use crate::config::{HostsSource, ManagedHost, RepoConfig, load_hosts};

/// `{kind: file}` is read today; `{kind: flake}` has no hosts until the first evaluation
/// (design 4: an empty list here, not an error, so the server still starts and fetches the
/// mirror before anything can be evaluated - `repos::hosts_eval::refresh_hosts` fills it in).
pub fn load_hosts_source(source: &HostsSource) -> anyhow::Result<Vec<ManagedHost>> {
    match source {
        HostsSource::File { path } => load_hosts(path),
        HostsSource::Flake { .. } => Ok(Vec::new()),
    }
}

/// The hosts of every configured repo, merged in config order; a host more than one repo lists
/// keeps the entry of the first repo that lists it here (design 4.6/D3's "else first"; the
/// repo a host's actions and mirror reads actually use is resolved per host, see
/// `crate::state::repo_for_host`).
pub fn load_all_hosts(configs: &[RepoConfig]) -> anyhow::Result<Vec<ManagedHost>> {
    let mut seen = std::collections::HashSet::new();
    let mut hosts = Vec::new();
    for config in configs {
        for host in load_hosts_source(&config.hosts)? {
            if seen.insert(host.name.to_lowercase()) {
                hosts.push(host);
            }
        }
    }
    Ok(hosts)
}
