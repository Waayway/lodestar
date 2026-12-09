//! `Repo`, the repos Lodestar manages (`Repos`), and the channel key that tells their channels
//! apart (`ChannelKey`). Today's config is still one repo, read as `default` (D1).

mod channel_key;
mod repo;
mod repo_list;
mod repo_name;

pub use channel_key::ChannelKey;
pub use repo::Repo;
pub use repo_list::Repos;
pub use repo_name::{DEFAULT_REPO_NAME, valid_repo_name};
