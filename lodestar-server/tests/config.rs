use lodestar_server::config::{HostsSource, RepoConfig, ServerConfig, Upstream};
use std::path::PathBuf;

const BASE: &str = r#""listen":"127.0.0.1:8080","agent_port":7461,"hosts_file":"/h.json",
    "repo_url":"u","push_url":"p","state_dir":"/s","access":{"kind":"disabled"},
    "online":{"kind":"tailscale"}"#;

fn parse(extra: &str) -> ServerConfig {
    serde_json::from_str(&format!("{{{BASE}{extra}}}")).unwrap()
}

fn with_updates(updates: &str) -> ServerConfig {
    parse(&format!(",\"updates\":{updates}"))
}

/// The server reads `repo_url`, `push_url` and `deploy_key_file` as given, and the
/// promote pair defaults to `unstable` -> `stable` when absent, off when `null`.
#[test]
fn old_repo_fields_are_read_as_given() {
    let config = parse(r#","deploy_key_file":"/etc/lodestar-server/deploy_key""#);
    assert_eq!(config.repo_url, "u");
    assert_eq!(config.push_url, "p");
    assert_eq!(
        config.deploy_key_file,
        Some(PathBuf::from("/etc/lodestar-server/deploy_key"))
    );
    assert_eq!(parse("").deploy_key_file, None);
    assert_eq!(
        parse("").promote,
        Some(lodestar_proto::PromoteChannels::default())
    );
    assert_eq!(parse(r#","promote":null"#).promote, None);
}

#[test]
fn nix_shape_parses() {
    let config = parse(
        r#","updates":{"channel":"unstable","interval_secs":86400,"upstream_interval_secs":21600,
        "software":{"tailscale":{"input":"nixpkgs-unstable","upstream":{"github":"tailscale/tailscale"}}}},
        "metrics":{"listen":"10.0.10.170:9466"}"#,
    );
    let software = &config.updates.software["tailscale"];
    assert_eq!(software.input, "nixpkgs-unstable");
    assert_eq!(
        software.upstream,
        Upstream::Github("tailscale/tailscale".into())
    );
    assert_eq!(
        config.metrics.unwrap().listen,
        "10.0.10.170:9466".parse().unwrap()
    );
    let v6 = parse(r#","metrics":{"listen":"[fd00::1]:9466"}"#);
    assert_eq!(v6.metrics.unwrap().listen.port(), 9466);
}

#[test]
fn absent_updates_and_metrics_default() {
    let config = parse("");
    assert_eq!(config.updates.channel, "unstable");
    assert_eq!(config.updates.interval_secs, 86400);
    assert_eq!(config.updates.upstream_interval_secs, 21600);
    assert!(config.updates.software.is_empty());
    assert_eq!(config.metrics, None);
    assert_eq!(config.nix_bin, PathBuf::from("nix"));
    config.check_updates().unwrap();
    let partial = with_updates(r#"{"channel":"next"}"#);
    assert_eq!(partial.updates.interval_secs, 86400);
}

fn software(name: &str, input: &str, github: &str) -> String {
    format!(
        r#"{{"software":{{"{name}":{{"input":"{input}","upstream":{{"github":"{github}"}}}}}}}}"#
    )
}

#[test]
fn check_accepts_valid() {
    with_updates(&software(
        "tail-scale_1",
        "nixpkgs-unstable",
        "tailscale/tail.scale",
    ))
    .check_updates()
    .unwrap();
}

#[test]
fn check_rejects_bad_values_naming_them() {
    let cases = [
        (
            software("tailscale", "nixpkgs unstable", "a/b"),
            "nixpkgs unstable",
        ),
        (software("tailscale", "nixpkgs", "tailscale"), "tailscale"),
        (software("Tail scale", "nixpkgs", "a/b"), "Tail scale"),
        (r#"{"channel":"-x"}"#.into(), "-x"),
        (r#"{"channel":"stable"}"#.into(), "stable"),
        (r#"{"interval_secs":0}"#.into(), "updates.interval_secs"),
        (
            r#"{"upstream_interval_secs":0}"#.into(),
            "upstream_interval_secs",
        ),
    ];
    for (updates, needle) in cases {
        let error = with_updates(&updates).check_updates().unwrap_err();
        assert!(error.to_string().contains(needle), "{error} lacks {needle}");
    }
}

#[test]
fn channel_may_not_be_the_configured_promote_target() {
    let config =
        parse(r#","promote":{"from":"main","to":"release"},"updates":{"channel":"release"}"#);
    assert!(config.check_updates().is_err());
    let ok = parse(r#","promote":{"from":"main","to":"release"},"updates":{"channel":"stable"}"#);
    ok.check_updates().unwrap();
    let off = parse(r#","promote":null,"updates":{"channel":"stable"}"#);
    assert!(off.check_updates().is_err());
}

#[test]
fn inputs_group_software() {
    let config = with_updates(
        r#"{"software":{
        "tailscale":{"input":"nixpkgs","upstream":{"github":"a/b"}},
        "caddy":{"input":"nixpkgs","upstream":{"github":"c/d"}},
        "other":{"input":"x","upstream":{"github":"e/f"}}}}"#,
    );
    let inputs = config.updates.inputs();
    assert_eq!(inputs["nixpkgs"], vec!["caddy", "tailscale"]);
    assert_eq!(inputs["x"], vec!["other"]);
}

fn with_builds(builds: &str) -> ServerConfig {
    parse(&format!(",\"builds\":{builds}"))
}

#[test]
fn builds_nix_shape_parses() {
    let config = with_builds(
        r#"{"enable":true,"store":"ssh-ng://lodestar@10.0.10.171","ssh_key_file":"/k",
        "publish_command":["cache-publish"],"timeout_secs":7200}"#,
    );
    assert!(config.builds.enable);
    assert_eq!(config.builds.store, "ssh-ng://lodestar@10.0.10.171");
    assert_eq!(config.builds.ssh_key_file, Some(PathBuf::from("/k")));
    assert_eq!(config.builds.publish_command, vec!["cache-publish"]);
    assert_eq!(config.builds.timeout_secs, 7200);
    config.builds.check().unwrap();
}

#[test]
fn absent_builds_default_disabled() {
    let config = parse("");
    assert!(!config.builds.enable);
    assert_eq!(config.builds.store, "");
    assert_eq!(config.builds.ssh_key_file, None);
    assert_eq!(config.builds.publish_command, vec!["cache-publish"]);
    assert_eq!(config.builds.timeout_secs, 7200);
    config.builds.check().unwrap();
}

#[test]
fn builds_check_rejects_invalid_when_enabled() {
    let ok = r#""enable":true,"store":"ssh://b@h","publish_command":["p"],"timeout_secs":1"#;
    with_builds(&format!("{{{ok}}}")).builds.check().unwrap();
    for bad in [
        r#"{"enable":true,"store":""}"#,
        r#"{"enable":true,"store":"https://cache"}"#,
        r#"{"enable":true,"store":"ssh-ng://b@h","publish_command":[]}"#,
        r#"{"enable":true,"store":"ssh-ng://b@h","timeout_secs":0}"#,
    ] {
        assert!(with_builds(bad).builds.check().is_err(), "{bad}");
    }
    for store in [
        "ssh-ng://lodestar@10.0.10.171",
        "ssh://builder",
        "ssh-ng://lodestar@cache.example:2222",
    ] {
        let json = format!(r#"{{"enable":true,"store":"{store}"}}"#);
        with_builds(&json).builds.check().unwrap();
    }
    for store in [
        "ssh-ng://-oProxyCommand=x",
        "ssh-ng://",
        "ssh-ng://lodestar@host name",
        "ssh-ng://host?remote-program=x",
        "ssh-ng://host/path",
        "ssh-ng://-o@host",
    ] {
        let json = format!(r#"{{"enable":true,"store":"{store}"}}"#);
        assert!(with_builds(&json).builds.check().is_err(), "{store}");
    }
    // Disabled configs are never checked.
    with_builds(r#"{"enable":false,"store":"x","timeout_secs":0}"#)
        .builds
        .check()
        .unwrap();
}

/// The `repos` config shape (design 3.1): the old four fields read as one repo named
/// `default`, a `repos` list of several, both together an error, and the validation list.
#[test]
fn old_fields_read_as_one_default_repo() {
    let repos = RepoConfig::read_all(&format!(
        "{{{BASE},\"deploy_key_file\":\"/etc/lodestar-server/deploy_key\"}}"
    ))
    .unwrap();
    assert_eq!(repos.len(), 1);
    let repo = &repos[0];
    assert_eq!(repo.name, "default");
    assert_eq!(repo.url, "u");
    assert_eq!(repo.push_url, Some("p".to_string()));
    assert_eq!(
        repo.deploy_key_file,
        Some(PathBuf::from("/etc/lodestar-server/deploy_key"))
    );
    assert_eq!(repo.fetch_token_file, None);
    assert_eq!(
        repo.promote,
        Some(lodestar_proto::PromoteChannels::default())
    );
    assert_eq!(
        repo.hosts,
        HostsSource::File {
            path: PathBuf::from("/h.json")
        }
    );

    let off = RepoConfig::read_all(&format!("{{{BASE},\"promote\":null}}")).unwrap();
    assert_eq!(off[0].promote, None);
}

#[test]
fn repos_with_repo_url_is_an_error() {
    let error = RepoConfig::read_all(&format!(
        "{{{BASE},\"repos\":[{{\"name\":\"alpha\",\"url\":\"https://example.com/alpha\",\
         \"hosts\":{{\"kind\":\"flake\"}}}}]}}"
    ))
    .unwrap_err();
    assert!(error.to_string().contains("not both"), "{error}");
}

#[test]
fn no_repos_is_an_error() {
    let error = RepoConfig::read_all(r#"{"repos":[]}"#).unwrap_err();
    assert!(error.to_string().contains("at least one repo"), "{error}");
}

fn repo_json(name: &str, url: &str, extra: &str) -> String {
    format!(r#"{{"name":"{name}","url":"{url}","hosts":{{"kind":"flake"}}{extra}}}"#)
}

fn repos_json(entries: &[String]) -> String {
    format!(r#"{{"repos":[{}]}}"#, entries.join(","))
}

#[test]
fn duplicate_repo_names_are_an_error() {
    let json = repos_json(&[
        repo_json("alpha", "https://example.com/alpha", ""),
        repo_json("alpha", "https://example.com/other", ""),
    ]);
    let error = RepoConfig::read_all(&json).unwrap_err();
    assert!(error.to_string().contains("alpha"), "{error}");
}

#[test]
fn duplicate_repo_urls_are_an_error() {
    let json = repos_json(&[
        repo_json("alpha", "https://example.com/shared", ""),
        repo_json("beta", "https://example.com/shared", ""),
    ]);
    let error = RepoConfig::read_all(&json).unwrap_err();
    assert!(error.to_string().contains("shared"), "{error}");
}

#[test]
fn bad_repo_name_is_an_error() {
    for name in ["Alpha", "1alpha", "", "has_underscore", &"a".repeat(33)] {
        let json = repos_json(&[repo_json(
            name,
            "https://example.com/alpha",
            r#","promote":null"#,
        )]);
        assert!(RepoConfig::read_all(&json).is_err(), "{name:?}");
    }
    let json = repos_json(&[repo_json(
        "alpha-2",
        "https://example.com/alpha",
        r#","promote":null"#,
    )]);
    RepoConfig::read_all(&json).unwrap();
}

#[test]
fn promote_from_equal_to_is_an_error() {
    let json = repos_json(&[repo_json(
        "alpha",
        "https://example.com/alpha",
        r#","push_url":"git@example.com:alpha.git","promote":{"from":"stable","to":"stable"}"#,
    )]);
    let error = RepoConfig::read_all(&json).unwrap_err();
    assert!(error.to_string().contains("differ"), "{error}");
}

#[test]
fn promote_needs_push_url() {
    let json = repos_json(&[repo_json(
        "alpha",
        "https://example.com/alpha",
        r#","promote":{"from":"unstable","to":"stable"}"#,
    )]);
    let error = RepoConfig::read_all(&json).unwrap_err();
    assert!(error.to_string().contains("push_url"), "{error}");
}

#[test]
fn fetch_token_file_needs_https_url() {
    let json = repo_json(
        "alpha",
        "git@example.com:alpha.git",
        r#","fetch_token_file":"/run/token","promote":null"#,
    );
    let error = RepoConfig::read_all(&repos_json(&[json])).unwrap_err();
    assert!(error.to_string().contains("https://"), "{error}");

    let ok = repo_json(
        "alpha",
        "https://example.com/alpha",
        r#","fetch_token_file":"/run/token","promote":null"#,
    );
    RepoConfig::read_all(&repos_json(&[ok])).unwrap();
}

#[test]
fn bad_hosts_attr_is_an_error() {
    let bad = format!(
        r#"{{"name":"alpha","url":"https://example.com/alpha","promote":null,"hosts":{{"kind":"flake","attr":"bad attr"}}}}"#
    );
    let error = RepoConfig::read_all(&repos_json(&[bad])).unwrap_err();
    assert!(error.to_string().contains("hosts.attr"), "{error}");

    let ok = format!(
        r#"{{"name":"alpha","url":"https://example.com/alpha","promote":null,"hosts":{{"kind":"flake","attr":"lodestar.hosts"}}}}"#
    );
    RepoConfig::read_all(&repos_json(&[ok])).unwrap();
}

#[test]
fn updates_repo_rules() {
    fn two_repos(updates: &str) -> String {
        format!(
            r#"{{"repos":[
                {{"name":"alpha","url":"https://example.com/alpha","push_url":"git@example.com:alpha.git",
                  "promote":{{"from":"unstable","to":"stable"}},"hosts":{{"kind":"flake"}}}},
                {{"name":"beta","url":"https://example.com/beta","promote":null,"hosts":{{"kind":"flake"}}}}
            ],"updates":{updates}}}"#
        )
    }

    let software = r#""software":{"x":{"input":"nixpkgs","upstream":{"github":"a/b"}}}"#;

    // Names a repo that is not configured.
    let error =
        RepoConfig::read_all(&two_repos(&format!(r#"{{"repo":"missing",{software}}}"#)))
            .unwrap_err();
    assert!(error.to_string().contains("missing"), "{error}");

    // Names a configured repo that has no push_url.
    let error = RepoConfig::read_all(&two_repos(&format!(r#"{{"repo":"beta",{software}}}"#)))
        .unwrap_err();
    assert!(error.to_string().contains("push_url"), "{error}");

    // Required: several repos, software tracked, no updates.repo given.
    let error = RepoConfig::read_all(&two_repos(&format!("{{{software}}}"))).unwrap_err();
    assert!(error.to_string().contains("updates.repo"), "{error}");

    // The named repo's own promote target, not refused.
    let error = RepoConfig::read_all(&two_repos(&format!(
        r#"{{"repo":"alpha","channel":"stable",{software}}}"#
    )))
    .unwrap_err();
    assert!(error.to_string().contains("promote target"), "{error}");

    // Valid: explicit repo with push_url, channel not its promote target.
    RepoConfig::read_all(&two_repos(&format!(
        r#"{{"repo":"alpha","channel":"unstable",{software}}}"#
    )))
    .unwrap();

    // Valid: several repos, nothing tracked, updates.repo left absent.
    RepoConfig::read_all(&two_repos(r#"{"channel":"dev"}"#)).unwrap();
}
