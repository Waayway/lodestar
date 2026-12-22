use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use anyhow::Context;
use lodestar_proto::PromoteChannels;
use serde::{Deserialize, Serialize};

use super::{
    AccessConfig, BuildsConfig, HostsSource, MetricsConfig, OnlineSource, ProxyConfig, RepoConfig,
    UpdatesConfig,
};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ServerConfig {
    pub listen: SocketAddr,
    pub agent_port: u16,
    pub hosts_file: PathBuf,
    /// `links.json` (service links); absent means no links.
    #[serde(default)]
    pub links_file: Option<PathBuf>,
    pub repo_url: String,
    pub push_url: String,
    #[serde(default)]
    pub deploy_key_file: Option<PathBuf>,
    pub state_dir: PathBuf,
    pub access: AccessConfig,
    /// Host names (and extra addresses) the tailnet listener answers to besides its listen
    /// address, e.g. the MagicDNS short name and FQDN; any other `Host` is refused (DNS
    /// rebinding). Absent means the listen address only (and `localhost` on loopback).
    #[serde(default)]
    pub allowed_hosts: Vec<String>,
    pub online: OnlineSource,
    #[serde(default = "default_mirror_fetch_secs")]
    pub mirror_fetch_secs: u64,
    #[serde(default = "default_poll_secs")]
    pub poll_secs: u64,
    #[serde(default = "default_tailscale_bin")]
    pub tailscale_bin: PathBuf,
    /// Promote pair; absent means `unstable` -> `stable`, `null` disables promote.
    #[serde(default = "default_promote")]
    pub promote: Option<PromoteChannels>,
    /// The router entrance; absent or `null` means only the tailnet listener.
    #[serde(default)]
    pub proxy: Option<ProxyConfig>,
    /// The software updater; absent means defaults with nothing tracked.
    #[serde(default)]
    pub updates: UpdatesConfig,
    /// Building on a builder and publishing; absent means off.
    #[serde(default)]
    pub builds: BuildsConfig,
    /// Prometheus metrics listener; absent means none.
    #[serde(default)]
    pub metrics: Option<MetricsConfig>,
    #[serde(default = "default_nix_bin")]
    pub nix_bin: PathBuf,
    /// Files a confined `nix` (and the git and ssh it starts) may read but not write: the token
    /// a git credential helper sends for a private flake input. A file that does not exist is
    /// left out.
    #[serde(default)]
    pub nix_sandbox_read_files: Vec<PathBuf>,
    /// Per managed host (by name), the secret file with the token the server sends to its
    /// agent (`Authorization: Bearer`). Every host needs one: the server refuses to start
    /// otherwise.
    #[serde(default)]
    pub agent_token_files: BTreeMap<String, PathBuf>,
}

fn default_mirror_fetch_secs() -> u64 {
    300
}
fn default_poll_secs() -> u64 {
    60
}
fn default_promote() -> Option<PromoteChannels> {
    Some(PromoteChannels::default())
}
fn default_tailscale_bin() -> PathBuf {
    PathBuf::from("tailscale")
}

fn default_nix_bin() -> PathBuf {
    PathBuf::from("nix")
}

impl ServerConfig {
    /// The parsed config, plus the full repo list it read (`repos`, or the old shape as one
    /// repo named `default`, 3.1): `main.rs` reads a repo's `fetch_token_file` from it (3.2).
    pub fn load(path: &Path) -> anyhow::Result<(Self, Vec<RepoConfig>)> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading config {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("parsing config {}", path.display()))
    }

    /// Reads `repos`, or the old shape as one repo named `default` (design 3.1), validates it,
    /// then builds the `ServerConfig` the rest of the server reads today: with the new shape
    /// the legacy fields come from the first repo, so `main.rs` and `mirror/git_mirror.rs` do
    /// not need to change before they read the repo list directly (design 3.1, PR 5).
    fn parse(text: &str) -> anyhow::Result<(Self, Vec<RepoConfig>)> {
        let repos = RepoConfig::read_all(text)?;
        let mut value: serde_json::Value = serde_json::from_str(text)?;
        if let Some(object) = value.as_object_mut()
            && object.remove("repos").is_some()
        {
            let first = &repos[0];
            object.insert(
                "repo_url".into(),
                serde_json::Value::String(first.url.clone()),
            );
            object.insert(
                "push_url".into(),
                serde_json::Value::String(first.push_url.clone().unwrap_or_default()),
            );
            object.insert(
                "deploy_key_file".into(),
                serde_json::to_value(&first.deploy_key_file)?,
            );
            object.insert("promote".into(), serde_json::to_value(&first.promote)?);
            let hosts_file = match &first.hosts {
                HostsSource::File { path } => path.clone(),
                HostsSource::Flake { .. } => PathBuf::new(),
            };
            object.insert("hosts_file".into(), serde_json::to_value(&hosts_file)?);
        }
        let config = serde_json::from_value(value)?;
        Ok((config, repos))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::OidcConfig;

    #[test]
    fn config_defaults_and_tags() {
        let config: ServerConfig = serde_json::from_str(
            r#"{"listen":"127.0.0.1:8080","agent_port":7461,"hosts_file":"/h.json",
            "repo_url":"u","push_url":"p","state_dir":"/s",
            "access":{"kind":"tailscale","allowed_users":["a@github"],"allowed_tags":["tag:lodestar"]},
            "online":{"kind":"static","addresses":{"h":"127.0.0.1"}}}"#,
        )
        .unwrap();
        assert_eq!((config.mirror_fetch_secs, config.poll_secs), (300, 60));
        assert_eq!(config.tailscale_bin, PathBuf::from("tailscale"));
        assert_eq!(config.deploy_key_file, None);
        assert_eq!(config.links_file, None);
        assert_eq!(config.promote, Some(PromoteChannels::default()));
        assert_eq!(config.proxy, None);
        assert!(matches!(config.access, AccessConfig::Tailscale { .. }));
        let disabled: AccessConfig = serde_json::from_str(r#"{"kind":"disabled"}"#).unwrap();
        assert_eq!(disabled, AccessConfig::Disabled);
    }

    #[test]
    fn promote_null_disables_and_pair_is_configurable() {
        let base = r#""listen":"127.0.0.1:8080","agent_port":7461,"hosts_file":"/h.json",
            "repo_url":"u","push_url":"p","state_dir":"/s","access":{"kind":"disabled"},
            "online":{"kind":"tailscale"}"#;
        let off: ServerConfig =
            serde_json::from_str(&format!("{{{base},\"promote\":null}}")).unwrap();
        assert_eq!(off.promote, None);
        let custom: ServerConfig = serde_json::from_str(&format!(
            "{{{base},\"promote\":{{\"from\":\"main\",\"to\":\"release\"}}}}"
        ))
        .unwrap();
        assert_eq!(
            custom.promote,
            Some(PromoteChannels {
                from: "main".into(),
                to: "release".into()
            })
        );
    }

    #[test]
    fn nix_sandbox_read_files_default_to_none_and_are_configurable() {
        let base = r#""listen":"127.0.0.1:8080","agent_port":7461,"hosts_file":"/h.json",
            "repo_url":"u","push_url":"p","state_dir":"/s","access":{"kind":"disabled"},
            "online":{"kind":"tailscale"}"#;
        let plain: ServerConfig = serde_json::from_str(&format!("{{{base}}}")).unwrap();
        assert!(plain.nix_sandbox_read_files.is_empty());
        let listed: ServerConfig = serde_json::from_str(&format!(
            "{{{base},\"nix_sandbox_read_files\":[\"/run/secrets/a\",\"/run/secrets/b\"]}}"
        ))
        .unwrap();
        assert_eq!(
            listed.nix_sandbox_read_files,
            [
                PathBuf::from("/run/secrets/a"),
                PathBuf::from("/run/secrets/b")
            ]
        );
    }

    #[test]
    fn proxy_parses() {
        let config: ServerConfig = serde_json::from_str(
            r#"{"listen":"127.0.0.1:8080","agent_port":7461,"hosts_file":"/h.json",
            "repo_url":"u","push_url":"p","state_dir":"/s","access":{"kind":"disabled"},
            "online":{"kind":"tailscale"},
            "proxy":{"listen":"10.0.10.170:8081","trusted_proxies":["10.0.10.110"],
            "public_url":"https://lodestar.example.com",
            "oidc":{"issuer":"https://id.example.com/oauth2/openid/lodestar",
            "client_id":"lodestar","client_secret_file":"/secret",
            "reader_group":"lodestar-users@example.com","admin_group":"admins@example.com"}}}"#,
        )
        .unwrap();
        assert_eq!(
            config.proxy,
            Some(ProxyConfig {
                listen: "10.0.10.170:8081".parse().unwrap(),
                trusted_proxies: vec!["10.0.10.110".parse().unwrap()],
                public_url: "https://lodestar.example.com".into(),
                oidc: OidcConfig {
                    issuer: "https://id.example.com/oauth2/openid/lodestar".into(),
                    client_id: "lodestar".into(),
                    client_secret_file: PathBuf::from("/secret"),
                    reader_group: "lodestar-users@example.com".into(),
                    admin_group: "admins@example.com".into(),
                },
            })
        );
    }
}
