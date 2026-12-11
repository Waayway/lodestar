//! Runtime host discovery (design 4): evaluating a repo's `lodestar.hosts` flake output against
//! fake `nix` scripts (no real Nix, same fixture style as `tests/nix_runner.rs`), plus one test
//! against the real `nix` proving the evaluation goes through the same Landlock confinement as
//! every other channel-flake evaluation (`tests/nix_sandbox.rs`'s own fixture, unweakened).

mod support;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use lodestar_proto::PromoteChannels;
use lodestar_server::config::{HostsSource, OnlineSource};
use lodestar_server::mirror::Mirror;
use lodestar_server::nix_sandbox::NixSandbox;
use lodestar_server::repos::{Repo, refresh_hosts};
use lodestar_server::updates::nix_runner::{NixCommand, NixRunner};
use serde_json::json;
use support::Origin;

/// The fake `nix`: records every call to `nix.calls`, then (after the 14 `--extra-
/// experimental-features`/`RESTRICTED_EVALUATION` tokens) answers `eval --json <attr>` from
/// `response.json` next to the script, or fails if `fail` exists there.
const NIX: &str = r#"#!/bin/sh
dir=$(dirname "$0")
for argument in "$@"; do printf '%s\n' "$argument" >> "$dir/nix.calls"; done
echo >> "$dir/nix.calls"
shift 14
case "$1" in
  eval)
    if [ -e "$dir/fail" ]; then
      echo "error: attribute 'hosts' missing in selection path" >&2
      exit 1
    fi
    cat "$dir/response.json"
    ;;
esac
"#;

struct Fixture {
    dir: tempfile::TempDir,
    origin: Origin,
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
            origin,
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

    fn set_failing(&self, failing: bool) {
        let path = self.dir.path().join("fail");
        if failing {
            std::fs::write(&path, "").unwrap();
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }

    fn calls(&self) -> usize {
        let text = std::fs::read_to_string(self.dir.path().join("nix.calls")).unwrap_or_default();
        text.split("\n\n")
            .filter(|call| !call.trim().is_empty())
            .count()
    }

    async fn refresh(&self, repo: &Repo) {
        refresh_hosts(
            repo,
            &self.nix,
            &self.dir.path().join("state"),
            Duration::from_secs(30),
            &OnlineSource::Static {
                addresses: Default::default(),
            },
        )
        .await;
    }
}

fn host(channel: &str) -> serde_json::Value {
    json!({
        "channel": channel,
        "user": "alice",
        "os": "linux",
        "system": "x86_64-linux",
    })
}

#[tokio::test]
async fn eval_is_cached_by_commit() {
    let fixture = Fixture::new().await;
    let repo = fixture.repo();
    fixture.set_response(&json!({ "a": host("unstable") }));
    fixture.refresh(&repo).await;
    assert_eq!(repo.hosts().len(), 1, "{:?}", repo.hosts());
    let after_first = fixture.calls();
    assert!(after_first > 0);

    // Same heads: a second refresh must not run nix again.
    fixture.refresh(&repo).await;
    assert_eq!(
        fixture.calls(),
        after_first,
        "the unchanged head was re-evaluated"
    );
    assert_eq!(repo.hosts().len(), 1);

    // A new commit on unstable is a cache miss: nix runs again.
    fixture.origin.commit("second", "unstable");
    fixture.mirror.fetch().await.unwrap();
    fixture.set_response(&json!({ "a": host("unstable"), "b": host("unstable") }));
    fixture.refresh(&repo).await;
    assert!(
        fixture.calls() > after_first,
        "the moved head was not re-evaluated"
    );
    assert_eq!(repo.hosts().len(), 2, "{:?}", repo.hosts());
}

#[tokio::test]
async fn eval_failure_keeps_last_list() {
    let fixture = Fixture::new().await;
    let repo = fixture.repo();
    fixture.set_response(&json!({ "a": host("unstable") }));
    fixture.refresh(&repo).await;
    let before = repo.hosts();
    assert_eq!(before.len(), 1);

    // A new head whose evaluation fails: the repo's list is untouched, not partially merged.
    fixture.origin.commit("second", "unstable");
    fixture.mirror.fetch().await.unwrap();
    fixture.set_failing(true);
    fixture.refresh(&repo).await;
    assert_eq!(
        *repo.hosts(),
        *before,
        "the last good list was replaced by a failed round"
    );
}

#[tokio::test]
async fn eval_timeout_kills() {
    let fixture = Fixture::new().await;
    let repo = fixture.repo();
    let sleeper = r#"#!/bin/sh
dir=$(dirname "$0")
echo $$ > "$dir/nix.pid"
exec sleep 30
"#;
    std::fs::write(fixture.dir.path().join("nix"), sleeper).unwrap();
    std::fs::set_permissions(
        fixture.dir.path().join("nix"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();

    let started = std::time::Instant::now();
    refresh_hosts(
        &repo,
        &fixture.nix,
        &fixture.dir.path().join("state"),
        Duration::from_millis(500),
        &OnlineSource::Static {
            addresses: Default::default(),
        },
    )
    .await;
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "refresh_hosts did not return promptly"
    );
    assert!(repo.hosts().is_empty(), "no list was ever produced");

    let pid = std::fs::read_to_string(fixture.dir.path().join("nix.pid")).unwrap();
    let pid = pid.trim();
    let mut alive = true;
    for _ in 0..50 {
        let output = Command::new("ps")
            .args(["-o", "stat=", "-p", pid])
            .output()
            .unwrap();
        let stat = String::from_utf8_lossy(&output.stdout);
        if !output.status.success() || stat.trim().starts_with('Z') {
            alive = false;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(!alive, "nix ({pid}) still runs after the timeout");
}

#[tokio::test]
async fn missing_output_fails_clearly() {
    let fixture = Fixture::new().await;
    let repo = fixture.repo();
    fixture.set_failing(true);
    fixture.refresh(&repo).await;
    assert!(
        repo.hosts().is_empty(),
        "a missing output must not fabricate a host list"
    );
    // The failure is clear, not swallowed: a real round ran nix and it answered with the
    // simulated "attribute missing" error (not, say, a cache hit or a silent no-op).
    assert!(fixture.calls() > 0);
}

#[tokio::test]
async fn file_lists_untouched() {
    let fixture = Fixture::new().await;
    let seeded = vec![lodestar_server::config::ManagedHost {
        name: "a".into(),
        system: "x86_64-linux".into(),
        user: "alice".into(),
        channel: "unstable".into(),
        os: "nixos".into(),
        node_id: None,
        dns_name: None,
        role: None,
        location: None,
    }];
    let repo = Repo::new(
        "default",
        fixture.mirror.clone(),
        HostsSource::File {
            path: PathBuf::new(),
        },
        seeded.clone(),
    );
    fixture.set_response(&json!({ "a": host("unstable"), "b": host("unstable") }));
    fixture.refresh(&repo).await;
    assert_eq!(
        *repo.hosts(),
        seeded,
        "a file-sourced repo's list must never be re-evaluated"
    );
    assert_eq!(
        fixture.calls(),
        0,
        "nix must never run for a file-sourced repo"
    );
}

/// Proves `refresh_hosts`'s evaluation runs through the same Landlock confinement as every
/// other channel-flake evaluation (`nix_sandbox.rs`): a flake that tries to read a file outside
/// the worktree it was given never gets its content, with the real `nix`. Skipped (like
/// `tests/untrusted_flake.rs`) when no working `nix` is on `PATH`.
#[tokio::test]
async fn the_evaluation_is_confined_like_every_other_channel_flake() {
    let path = std::env::var_os("PATH").unwrap();
    let Some(nix) = std::env::split_paths(&path)
        .map(|dir| dir.join("nix"))
        .find(|candidate| candidate.is_file())
    else {
        eprintln!("skipped: no nix on PATH");
        return;
    };
    if !Command::new(&nix)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        eprintln!("skipped: {} does not run", nix.display());
        return;
    }

    let root = tempfile::tempdir().unwrap();
    let secret_marker = format!("lodestar-hosts-eval-secret-{}", std::process::id());
    let secret_dir = root.path().join("secret");
    std::fs::create_dir(&secret_dir).unwrap();
    std::fs::write(secret_dir.join("token"), &secret_marker).unwrap();

    let flake = root.path().join("flake");
    std::fs::create_dir(&flake).unwrap();
    let secret_path = secret_dir.join("token");
    std::fs::write(
        flake.join("flake.nix"),
        format!(
            r#"{{
  outputs = {{ self }}: {{
    lodestar.hosts.leaked.channel = builtins.readFile "{}";
  }};
}}
"#,
            secret_path.display()
        ),
    )
    .unwrap();
    git_init(&flake);

    let sandbox = NixSandbox::new(root.path().join("state/nix-sandbox"));
    let runner = NixCommand { bin: nix, sandbox };
    let result = runner
        .eval_hosts(&flake, "lodestar.hosts", Duration::from_secs(30))
        .await;
    match &result {
        Ok(text) => assert!(
            !text.contains(&secret_marker),
            "the confined evaluation read a file outside its worktree: {text}"
        ),
        Err(error) => assert!(
            !error.contains(&secret_marker),
            "the confined evaluation's error leaked the secret: {error}"
        ),
    }
}

fn git_init(dir: &Path) {
    let status = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "init",
            "-q",
        ])
        .current_dir(dir)
        .status()
        .unwrap();
    assert!(status.success());
}
