//! The pair (repo, channel): a channel's identity across repos.

use std::fmt;

use super::repo_name::DEFAULT_REPO_NAME;

/// A channel of a repo. D4: the build index key and the log text are the same as `Display`: the
/// bare channel for repo `default`, `<repo>:<channel>` otherwise (`:` is not a legal channel
/// character).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChannelKey {
    pub repo: String,
    pub channel: String,
}

impl ChannelKey {
    pub fn new(repo: impl Into<String>, channel: impl Into<String>) -> Self {
        Self {
            repo: repo.into(),
            channel: channel.into(),
        }
    }

    /// D4: the key used in the build index (`builds/channels.json`).
    pub fn index_key(&self) -> String {
        self.to_string()
    }
}

impl fmt::Display for ChannelKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.repo == DEFAULT_REPO_NAME {
            write!(f, "{}", self.channel)
        } else {
            write!(f, "{}:{}", self.repo, self.channel)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_repo_is_bare() {
        let key = ChannelKey::new(DEFAULT_REPO_NAME, "stable");
        assert_eq!(key.to_string(), "stable");
        assert_eq!(key.index_key(), "stable");
    }

    #[test]
    fn other_repo_is_prefixed() {
        let key = ChannelKey::new("servers", "stable");
        assert_eq!(key.to_string(), "servers:stable");
        assert_eq!(key.index_key(), "servers:stable");
    }
}
