use std::collections::BTreeSet;

use super::{HostsSource, RepoConfig, UpdatesConfig, is_valid_repo_name};
use crate::mirror::valid_channel;

impl RepoConfig {
    /// Validates one repo entry (3.1): its name, the promote pair, the token file and the
    /// flake hosts attribute.
    pub fn check(&self) -> anyhow::Result<()> {
        if !is_valid_repo_name(&self.name) {
            anyhow::bail!(
                "repo name {:?} must match [a-z][a-z0-9-]{{0,31}}",
                self.name
            );
        }
        if let Some(promote) = &self.promote {
            if promote.from == promote.to {
                anyhow::bail!(
                    "repo {:?}: promote.from and promote.to must differ (both {:?})",
                    self.name,
                    promote.from
                );
            }
            if !valid_channel(&promote.from) || !valid_channel(&promote.to) {
                anyhow::bail!(
                    "repo {:?}: promote.from and promote.to must be valid branch names",
                    self.name
                );
            }
            if self.push_url.is_none() {
                anyhow::bail!("repo {:?}: promote needs push_url", self.name);
            }
        }
        if self.fetch_token_file.is_some() && !self.url.starts_with("https://") {
            anyhow::bail!(
                "repo {:?}: fetch_token_file needs an https:// url",
                self.name
            );
        }
        if let HostsSource::Flake { attr } = &self.hosts {
            if !is_valid_hosts_attr(attr) {
                anyhow::bail!(
                    "repo {:?}: hosts.attr {:?} must be dotted [A-Za-z0-9_-]+",
                    self.name,
                    attr
                );
            }
        }
        Ok(())
    }
}

/// Dotted attribute path (`lodestar.hosts`): non-empty parts of `[A-Za-z0-9_-]+`.
fn is_valid_hosts_attr(attr: &str) -> bool {
    !attr.is_empty()
        && attr.split('.').all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
        })
}

/// Validates the whole list (3.1): at least one repo, unique names, unique urls, then each
/// repo on its own.
pub fn check_repos(repos: &[RepoConfig]) -> anyhow::Result<()> {
    if repos.is_empty() {
        anyhow::bail!("at least one repo must be configured");
    }
    let mut names = BTreeSet::new();
    let mut urls = BTreeSet::new();
    for repo in repos {
        if !names.insert(repo.name.as_str()) {
            anyhow::bail!("repo name {:?} is configured more than once", repo.name);
        }
        if !urls.insert(repo.url.as_str()) {
            anyhow::bail!("repo url {:?} is configured more than once", repo.url);
        }
    }
    for repo in repos {
        repo.check()?;
    }
    Ok(())
}

/// Validates `updates.repo` against the repo list (3.1): it must name a configured repo that
/// has a `push_url`; it is required when several repos are configured and `updates.software`
/// tracks something; `updates.channel` must not be that repo's promote target. A repo is
/// still named-checked with nothing tracked, but `push_url` and the promote target only
/// matter once the updater actually pushes something.
pub fn check_updates_repo(updates: &UpdatesConfig, repos: &[RepoConfig]) -> anyhow::Result<()> {
    let target = match &updates.repo {
        Some(name) => repos
            .iter()
            .find(|repo| &repo.name == name)
            .ok_or_else(|| anyhow::anyhow!("updates.repo {name:?} is not a configured repo"))?,
        None if repos.len() > 1 => {
            if !updates.software.is_empty() {
                anyhow::bail!(
                    "updates.repo is required: several repos are configured and updates.software tracks something"
                );
            }
            return Ok(());
        }
        None => &repos[0],
    };
    if updates.software.is_empty() {
        return Ok(());
    }
    if target.push_url.is_none() {
        anyhow::bail!(
            "updates.repo {:?} has no push_url; the updater cannot push there",
            target.name
        );
    }
    let protected = target.promote.as_ref().map(|promote| promote.to.as_str());
    if protected == Some(updates.channel.as_str()) {
        anyhow::bail!(
            "updates.channel {:?} is the promote target of repo {:?}; the updater must not push there",
            updates.channel,
            target.name
        );
    }
    Ok(())
}
