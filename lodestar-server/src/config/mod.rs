//! Server configuration (JSON file), the managed host list (`hosts.json`) and the service links (`links.json`).

mod access_config;
mod builds_config;
mod hosts_source;
mod link;
mod listen_check;
mod managed_host;
mod oidc_config;
mod online_source;
mod proxy_check;
mod proxy_config;
mod repo_config;
mod repos_check;
mod server_config;
mod updates_config;

pub use access_config::AccessConfig;
pub use builds_config::BuildsConfig;
pub use hosts_source::HostsSource;
pub use link::{Link, LinkCheck, load_links};
pub use listen_check::is_tailscale_ip;
pub use managed_host::{
    ManagedHost, check_tailscale_identities, load_hosts, normalize_dns_name, valid_host_name,
};
pub use oidc_config::OidcConfig;
pub use online_source::OnlineSource;
pub use proxy_config::ProxyConfig;
pub use repo_config::{DEFAULT_REPO_NAME, RepoConfig, is_valid_repo_name};
pub use repos_check::{check_repos, check_updates_repo};
pub use server_config::ServerConfig;
pub use updates_config::{MetricsConfig, SoftwareConfig, UpdatesConfig, Upstream};
