//! `Repo`, the repos Lodestar manages (`Repos`), and the channel key that tells their channels
//! apart (`ChannelKey`). Today's config is still one repo, read as `default` (D1).

mod channel_key;
mod contested_host;
mod host_rule;
mod hosts_eval;
mod repo;
mod repo_hosts;
mod repo_list;
mod repo_name;

pub use channel_key::ChannelKey;
pub use contested_host::resolve_contested_host;
pub use host_rule::{ChannelHosts, resolve_channels};
pub use hosts_eval::{HOSTS_EVAL_TIMEOUT, refresh_hosts};
pub use repo::Repo;
pub use repo_hosts::load_all_hosts;
pub use repo_list::Repos;
pub use repo_name::{DEFAULT_REPO_NAME, valid_repo_name};
