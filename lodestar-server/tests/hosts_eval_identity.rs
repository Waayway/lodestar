//! A flake-sourced repo's hosts are validated as Tailscale identities when the round that
//! discovered them is accepted (reusing `config::check_tailscale_identities`, the same check a
//! `{kind: file}` repo's hosts file gets at load): same fixture idiom as `tests/hosts_eval.rs`,
//! extended with `refresh_hosts`'s new `online: &OnlineSource` parameter (item 2 of the brief).
//! Needs that parameter to exist, so (unlike `tests/online_flake_hosts.rs`) this file does not
//! compile against `origin/main` until the signature change lands - itself the "red" this test
//! starts from.

mod support;

use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::time::Duration;

use lodestar_proto::PromoteChannels;
use lodestar_server::config::{HostsSource, OnlineSource};
use lodestar_server::mirror::Mirror;
use lodestar_server::nix_sandbox::NixSandbox;
use lodestar_server::repos::{Repo, refresh_hosts};
use lodestar_server::updates::nix_runner::NixCommand;
use serde_json::json;
use support::Origin;

/// Same fake `nix` idiom as `tests/hosts_eval.rs`: shift the 14 confinement tokens, then answer
/// `eval --json <attr>` from `response.json` next to the script.
const NIX: &str = r#"#!/bin/sh
dir=$(dirname "$0")
shift 14
case "$1" in
  eval)
    cat "$dir/response.json"
    ;;
esac
"#;

struct Fixture {
    dir: tempfile::TempDir,
    mirror: Arc<Mirror>,
    nix: NixCommand,
}

impl Fixture {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let origin = Origin::new(dir.path());
        origin.commit("initial", "unstable");
        let bin = dir.path().join("nix");
        std::fs::write(&bin, NIX).unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let sandbox = NixSandbox::new(dir.path().join("sandbox")).also_allow(dir.path());
        let mirror = Mirror::open_or_init_at(
            dir.path().join("mirror.git"),
            origin.bare.to_str().unwrap(),
            "",
            None,
            Some(PromoteChannels::default()),
        )
        .await
        .unwrap();
        Self {
            dir,
            mirror: Arc::new(mirror),
            nix: NixCommand { bin, sandbox },
        }
    }

    fn repo(&self) -> Repo {
        Repo::new(
            "default",
            self.mirror.clone(),
            HostsSource::Flake {
                attr: "lodestar.hosts".into(),
            },
            Vec::new(),
        )
    }

    fn set_response(&self, hosts: &serde_json::Value) {
        std::fs::write(
            self.dir.path().join("response.json"),
            serde_json::to_string(hosts).unwrap(),
        )
        .unwrap();
    }

    async fn refresh(&self, repo: &Repo, online: &OnlineSource) {
        refresh_hosts(
            repo,
            &self.nix,
            &self.dir.path().join("state"),
            Duration::from_secs(30),
            online,
        )
        .await;
    }
}

fn flake_host(channel: &str, dns_name: &str) -> serde_json::Value {
    json!({
        "channel": channel,
        "user": "alice",
        "os": "linux",
        "system": "x86_64-linux",
        "dnsName": dns_name,
    })
}

fn flake_host_without_identity(channel: &str) -> serde_json::Value {
    json!({
        "channel": channel,
        "user": "alice",
        "os": "linux",
        "system": "x86_64-linux",
    })
}

/// Two hosts of one repo claiming the same Tailscale DNS name fail that repo's own evaluation
/// (amber state line, no hosts accepted), never a panic.
#[tokio::test]
async fn a_duplicate_tailscale_identity_fails_the_evaluation() {
    let fixture = Fixture::new().await;
    let repo = fixture.repo();
    fixture.set_response(&json!({
        "a": flake_host("unstable", "dup.example.ts.net"),
        "b": flake_host("unstable", "dup.example.ts.net"),
    }));

    fixture.refresh(&repo, &OnlineSource::Tailscale).await;

    assert!(
        repo.hosts().is_empty(),
        "a repo whose evaluation fails must keep no hosts (no previous good round yet): {:?}",
        repo.hosts()
    );
    let error = repo
        .hosts_eval_error()
        .expect("a duplicate identity must set the amber state line");
    assert!(error.contains("dup.example.ts.net"), "{error}");
}

/// A host missing a Tailscale identity altogether also fails the evaluation, the same way.
#[tokio::test]
async fn a_missing_tailscale_identity_fails_the_evaluation() {
    let fixture = Fixture::new().await;
    let repo = fixture.repo();
    fixture.set_response(&json!({ "a": flake_host_without_identity("unstable") }));

    fixture.refresh(&repo, &OnlineSource::Tailscale).await;

    assert!(repo.hosts().is_empty(), "{:?}", repo.hosts());
    assert!(repo.hosts_eval_error().is_some());
}

/// With `online: Static` (tests/dev, no Tailscale), a flake host with no identity is accepted:
/// the check is about matching tailnet nodes, which is irrelevant without Tailscale.
#[tokio::test]
async fn no_identity_check_without_tailscale() {
    let fixture = Fixture::new().await;
    let repo = fixture.repo();
    fixture.set_response(&json!({ "a": flake_host_without_identity("unstable") }));

    fixture
        .refresh(
            &repo,
            &OnlineSource::Static {
                addresses: Default::default(),
            },
        )
        .await;

    assert_eq!(repo.hosts().len(), 1, "{:?}", repo.hosts());
    assert!(repo.hosts_eval_error().is_none());
}

/// Two independent repos: one's flake lists a duplicate identity, the other's does not. Only
/// the bad repo's evaluation fails; the good repo's round is unaffected.
#[tokio::test]
async fn a_duplicate_identity_in_one_repo_never_affects_another() {
    let bad = Fixture::new().await;
    let bad_repo = bad.repo();
    bad.set_response(&json!({
        "a": flake_host("unstable", "dup.example.ts.net"),
        "b": flake_host("unstable", "dup.example.ts.net"),
    }));

    let good = Fixture::new().await;
    let good_repo = good.repo();
    good.set_response(&json!({ "c": flake_host("unstable", "c.example.ts.net") }));

    bad.refresh(&bad_repo, &OnlineSource::Tailscale).await;
    good.refresh(&good_repo, &OnlineSource::Tailscale).await;

    assert!(bad_repo.hosts().is_empty(), "{:?}", bad_repo.hosts());
    assert!(bad_repo.hosts_eval_error().is_some());
    assert_eq!(good_repo.hosts().len(), 1, "{:?}", good_repo.hosts());
    assert!(good_repo.hosts_eval_error().is_none());
}
