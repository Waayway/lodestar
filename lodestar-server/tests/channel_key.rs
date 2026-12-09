//! `ChannelKey` (the pair repo, channel) and the repo name check (D1).

use lodestar_server::repos::{ChannelKey, DEFAULT_REPO_NAME, valid_repo_name};

#[test]
fn channel_key_display_and_index_key() {
    let default = ChannelKey::new(DEFAULT_REPO_NAME, "stable");
    assert_eq!(default.to_string(), "stable");
    assert_eq!(default.index_key(), "stable");

    let other = ChannelKey::new("servers", "stable");
    assert_eq!(other.to_string(), "servers:stable");
    assert_eq!(other.index_key(), "servers:stable");
}

#[test]
fn repo_names_follow_d1() {
    assert!(valid_repo_name("default"));
    assert!(valid_repo_name("servers"));
    assert!(valid_repo_name("a"));
    assert!(valid_repo_name(&"a".repeat(32)));
    assert!(!valid_repo_name(&"a".repeat(33)));
    assert!(!valid_repo_name(""));
    assert!(!valid_repo_name("Servers"));
    assert!(!valid_repo_name("1servers"));
    assert!(!valid_repo_name("-servers"));
    assert!(!valid_repo_name("servers_two"));
}
