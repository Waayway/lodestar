//! The repos Lodestar manages, in config order. Today's single config is read as one repo named
//! `default` (D1).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;

use crate::config::{HostsSource, ManagedHost, RepoConfig};
use crate::mirror::Mirror;

use super::repo::Repo;
use super::repo_hosts::load_hosts_source;
use super::repo_name::DEFAULT_REPO_NAME;

#[derive(Clone)]
pub struct Repos {
    repos: Vec<Repo>,
}

impl Repos {
    /// Today's single config, read as the one repo `default`. Its `hosts` is already loaded
    /// (from a file or a caller-built merge): this repo's `hosts_source` is irrelevant, since
    /// nothing ever re-evaluates it.
    pub fn single(mirror: Arc<Mirror>, hosts: Vec<ManagedHost>) -> Self {
        Self {
            repos: vec![Repo::new(
                DEFAULT_REPO_NAME,
                mirror,
                HostsSource::File {
                    path: PathBuf::new(),
                },
                hosts,
            )],
        }
    }

    /// Opens (or creates) every repo's mirror at its D5 path and loads its hosts, in config
    /// order. One repo failing to open or to load its hosts fails the whole call: the server
    /// does not start half-configured.
    pub async fn from_configs(configs: &[RepoConfig], state_dir: &Path) -> anyhow::Result<Repos> {
        let mut repos = Vec::with_capacity(configs.len());
        for config in configs {
            let mirror = Mirror::open_or_init_at(
                mirror_path(state_dir, &config.name),
                &config.url,
                config.push_url.as_deref().unwrap_or_default(),
                config.deploy_key_file.clone(),
                config.promote.clone(),
            )
            .await
            .with_context(|| format!("opening the mirror of repo {:?}", config.name))?;
            let mirror = match &config.fetch_token_file {
                // The first fetch in `open_or_init_at` ran without the token (a private repo
                // answers 401 and that is not fatal there): fetch again now that it is set.
                Some(token_file) => {
                    let mirror = mirror.with_fetch_token_file(token_file.clone());
                    if let Err(error) = mirror.fetch().await {
                        eprintln!(
                            "lodestar-server: repo {:?}: initial token fetch failed: {error:#}",
                            config.name
                        );
                    }
                    mirror
                }
                None => mirror,
            };
            let hosts = load_hosts_source(&config.hosts)
                .with_context(|| format!("loading the hosts of repo {:?}", config.name))?;
            repos.push(Repo::new(
                config.name.clone(),
                Arc::new(mirror),
                config.hosts.clone(),
                hosts,
            ));
        }
        Ok(Repos { repos })
    }

    /// The repo of a single-repo config.
    pub fn default_repo(&self) -> &Repo {
        &self.repos[0]
    }

    pub fn get(&self, name: &str) -> Option<&Repo> {
        self.repos.iter().find(|repo| repo.name == name)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Repo> {
        self.repos.iter()
    }

    /// The repos (by name, in config order) whose `hosts` list `host` (design 4.6/D3).
    pub fn listing(&self, host: &str) -> Vec<&str> {
        self.repos
            .iter()
            .filter(|repo| {
                repo.hosts()
                    .iter()
                    .any(|managed| managed.name.eq_ignore_ascii_case(host))
            })
            .map(|repo| repo.name.as_str())
            .collect()
    }
}

/// D5: the `default` repo keeps today's `<state_dir>/mirror.git`; any other repo gets
/// `<state_dir>/mirrors/<name>.git`.
fn mirror_path(state_dir: &Path, name: &str) -> PathBuf {
    if name == DEFAULT_REPO_NAME {
        state_dir.join("mirror.git")
    } else {
        state_dir.join("mirrors").join(format!("{name}.git"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_repo_keeps_the_single_repo_mirror_path() {
        let state_dir = Path::new("/var/lib/lodestar-server");
        assert_eq!(
            mirror_path(state_dir, DEFAULT_REPO_NAME),
            state_dir.join("mirror.git")
        );
    }

    #[test]
    fn another_repo_gets_a_named_path_under_mirrors() {
        let state_dir = Path::new("/var/lib/lodestar-server");
        assert_eq!(
            mirror_path(state_dir, "servers"),
            state_dir.join("mirrors/servers.git")
        );
    }
}
