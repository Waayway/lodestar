use std::path::PathBuf;

use anyhow::Context;
use lodestar_proto::PromoteChannels;
use serde::{Deserialize, Serialize};

use super::{UpdatesConfig, check_repos, check_updates_repo};
use crate::config::HostsSource;

/// The name an old-shape config (`repo_url`, `push_url`, ...) is read as (design D1, 3.1).
pub const DEFAULT_REPO_NAME: &str = "default";

/// One git repository Lodestar mirrors, builds and (optionally) promotes and pushes to
/// (design 3.1).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RepoConfig {
    pub name: String,
    pub url: String,
    /// `null`: this repo is never pushed to (no promote, no updater).
    #[serde(default)]
    pub push_url: Option<String>,
    #[serde(default)]
    pub deploy_key_file: Option<PathBuf>,
    /// A read-only token for `url`; only meaningful with an `https://` `url`.
    #[serde(default)]
    pub fetch_token_file: Option<PathBuf>,
    /// Promote pair; absent means `unstable` -> `stable`, `null` disables promote for this repo.
    #[serde(default = "default_promote")]
    pub promote: Option<PromoteChannels>,
    pub hosts: HostsSource,
}

fn default_promote() -> Option<PromoteChannels> {
    Some(PromoteChannels::default())
}

/// `[a-z][a-z0-9-]{0,31}` (design D1): safe to use in paths, URLs and metric labels.
///
/// `repos/repo_name.rs` does not exist yet (PR 2, the `Repo`/`Repos` refactor, is not merged
/// on this branch); this is written as a free function with no dependency on `RepoConfig` so
/// that module can reuse it once it lands, instead of duplicating the rule.
pub fn is_valid_repo_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 32 {
        return false;
    }
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && chars.all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
        })
}

/// The old four-field shape, read as given (matches `ServerConfig`'s own fields exactly).
#[derive(Deserialize)]
struct OldShapeFields {
    repo_url: String,
    push_url: String,
    #[serde(default)]
    deploy_key_file: Option<PathBuf>,
    #[serde(default = "default_promote")]
    promote: Option<PromoteChannels>,
    hosts_file: PathBuf,
}

impl RepoConfig {
    /// `read_all` of the config file at `path`.
    pub fn read_all_from_file(path: &std::path::Path) -> anyhow::Result<Vec<RepoConfig>> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading config {}", path.display()))?;
        Self::read_all(&text).with_context(|| format!("parsing config {}", path.display()))
    }

    /// Reads `repos`, or the old shape as one repo named `default` (design 3.1); both shapes
    /// together, or neither, is an error. Validates the result (3.1) before returning it.
    pub fn read_all(config_json: &str) -> anyhow::Result<Vec<RepoConfig>> {
        let value: serde_json::Value =
            serde_json::from_str(config_json).context("parsing config")?;
        let repos = Self::resolve(&value)?;
        check_repos(&repos)?;
        let updates: UpdatesConfig = match value.get("updates") {
            Some(updates) => serde_json::from_value(updates.clone()).context("parsing updates")?,
            None => UpdatesConfig::default(),
        };
        check_updates_repo(&updates, &repos)?;
        Ok(repos)
    }

    fn resolve(value: &serde_json::Value) -> anyhow::Result<Vec<RepoConfig>> {
        let object = value.as_object().context("config must be a JSON object")?;
        match (
            object.contains_key("repo_url"),
            object.contains_key("repos"),
        ) {
            (true, true) => anyhow::bail!(
                "config must set either \"repo_url\" (one repo) or \"repos\" (several repos), not both"
            ),
            (true, false) => {
                let old: OldShapeFields =
                    serde_json::from_value(value.clone()).context("parsing the old repo fields")?;
                Ok(vec![RepoConfig::from_old_shape(old)])
            }
            (false, true) => {
                serde_json::from_value(object["repos"].clone()).context("parsing \"repos\"")
            }
            (false, false) => {
                anyhow::bail!(
                    "config must set \"repo_url\" (one repo) or \"repos\" (several repos)"
                )
            }
        }
    }

    fn from_old_shape(old: OldShapeFields) -> RepoConfig {
        RepoConfig {
            name: DEFAULT_REPO_NAME.into(),
            url: old.repo_url,
            push_url: Some(old.push_url),
            deploy_key_file: old.deploy_key_file,
            fetch_token_file: None,
            promote: old.promote,
            hosts: HostsSource::File {
                path: old.hosts_file,
            },
        }
    }
}
