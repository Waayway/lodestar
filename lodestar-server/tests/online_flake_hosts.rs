//! The live bug found on nixos-manager: with `hostsFromFlake = true`, every host of a
//! flake-sourced repo showed offline even though its agent answered and the repo's own host
//! list was right. Cause: the Tailscale provider matched `tailscale status --json` against the
//! *start-time* host list (empty for a flake-sourced repo, PR 7 - its hosts arrive only after
//! the first evaluation), not the current one. These tests build a real `AppState` with a fake
//! `tailscale` binary (provider_from_config) and a fake `nix` binary (the `tests/hosts_eval.rs`
//! fixture idiom) and must be RED on `origin/main`.

mod support;

use std::net::IpAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use lodestar_proto::{AgentStatus, CheckoutStatus, OnlineState, PromoteChannels};
use lodestar_server::config::{AccessConfig, HostsSource, OnlineSource, RepoConfig, ServerConfig};
use lodestar_server::db;
use lodestar_server::nix_sandbox::NixSandbox;
use lodestar_server::poller::poll_once;
use lodestar_server::repos::{Repos, refresh_hosts};
use lodestar_server::state::{AppState, host_view};
use lodestar_server::tailscale::{OnlineProvider, provider_from_config};
use lodestar_server::updates::nix_runner::NixCommand;
use serde_json::json;
use support::{Origin, agent_token_files, require_agent_token};

/// The fake `nix`: shift the 14 confinement tokens `NixSandbox`/`RESTRICTED_EVALUATION` always
/// add (same idiom as `tests/hosts_eval.rs`), then answer `eval --json <attr>` from
/// `response.json` next to the script.
const NIX: &str = r#"#!/bin/sh
dir=$(dirname "$0")
shift 14
case "$1" in
  eval)
    cat "$dir/response.json"
    ;;
esac
"#;

/// One flake-sourced repo: its own origin and fake `nix`, under `root/<name>`.
struct FlakeRepo {
    name: String,
    dir: PathBuf,
    origin: Origin,
    nix: NixCommand,
}

impl FlakeRepo {
    fn new(root: &Path, name: &str) -> Self {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let origin = Origin::new(&dir);
        origin.commit("initial", "unstable");
        let bin = dir.join("nix");
        std::fs::write(&bin, NIX).unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let sandbox = NixSandbox::new(dir.join("sandbox")).also_allow(&dir);
        Self {
            name: name.to_string(),
            dir,
            origin,
            nix: NixCommand { bin, sandbox },
        }
    }

    fn config(&self) -> RepoConfig {
        RepoConfig {
            name: self.name.clone(),
            url: self.origin.bare.to_str().unwrap().into(),
            push_url: None,
            deploy_key_file: None,
            fetch_token_file: None,
            promote: Some(PromoteChannels::default()),
            hosts: HostsSource::Flake {
                attr: "lodestar.hosts".into(),
            },
        }
    }

    fn set_response(&self, hosts: &serde_json::Value) {
        std::fs::write(
            self.dir.join("response.json"),
            serde_json::to_string(hosts).unwrap(),
        )
        .unwrap();
    }
}

/// One entry of the flake's `lodestar.hosts` output (design 4.2).
fn flake_host(channel: &str, dns_name: &str) -> serde_json::Value {
    json!({
        "channel": channel,
        "user": "alice",
        "os": "linux",
        "system": "x86_64-linux",
        "dnsName": dns_name,
    })
}

/// A `tailscale status --json` peer entry.
fn peer_json(node_id: &str, host_name: &str, dns_name: &str, ip: IpAddr, online: bool) -> String {
    format!(
        r#""nodekey:{node_id}":{{"ID":"{node_id}","HostName":"{host_name}","DNSName":"{dns_name}.","OS":"linux","TailscaleIPs":["{ip}"],"Online":{online},"LastSeen":"2026-12-10T09:00:00Z"}}"#
    )
}

/// A fake `tailscale` that always answers `status --json` with `peers`.
fn write_tailscale(bin: &Path, status_path: &Path, peers: &[String]) {
    std::fs::write(
        status_path,
        format!(r#"{{"Peer":{{{}}}}}"#, peers.join(",")),
    )
    .unwrap();
    std::fs::write(bin, format!("#!/bin/sh\ncat {}\n", status_path.display())).unwrap();
    std::fs::set_permissions(bin, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// A free loopback port (same trick `demo/start.rs` uses for its "closed" port): the exact
/// number is then reused across every host's own loopback address, since Tailscale online
/// hosts all share one `agent_port`.
fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// A fake agent: counts `/status` hits and always answers the same status.
struct FakeAgent {
    hits: Mutex<u32>,
}

type SharedAgent = Arc<FakeAgent>;

async fn status(State(agent): State<SharedAgent>) -> Json<AgentStatus> {
    *agent.hits.lock().unwrap() += 1;
    Json(AgentStatus {
        host: "h".into(),
        os: "linux".into(),
        agent_version: "0.1.0".into(),
        running: "deadbeef".into(),
        checkout: CheckoutStatus {
            branch: Some("unstable".into()),
            head: Some("deadbeef".into()),
            dirty: false,
            untracked: 0,
            ahead: Some(0),
            last_fetch_at: None,
            flake_path: None,
        },
        apply: None,
        versions: Default::default(),
    })
}

async fn serve_agent(listener: tokio::net::TcpListener) -> SharedAgent {
    let shared = Arc::new(FakeAgent {
        hits: Mutex::new(0),
    });
    let app = Router::new()
        .route("/status", get(status))
        .layer(axum::middleware::from_fn(require_agent_token))
        .with_state(shared.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    shared
}

fn build_config(
    state_dir: &Path,
    tailscale_bin: PathBuf,
    agent_port: u16,
    agent_token_files: std::collections::BTreeMap<String, PathBuf>,
) -> ServerConfig {
    ServerConfig {
        listen: "127.0.0.1:0".parse().unwrap(),
        agent_port,
        hosts_file: state_dir.join("unused-hosts.json"),
        links_file: None,
        repo_url: "unused".into(),
        push_url: "unused".into(),
        deploy_key_file: None,
        state_dir: state_dir.to_path_buf(),
        access: AccessConfig::Disabled,
        allowed_hosts: Vec::new(),
        online: OnlineSource::Tailscale,
        mirror_fetch_secs: 300,
        poll_secs: 60,
        tailscale_bin,
        promote: None,
        proxy: None,
        updates: Default::default(),
        builds: Default::default(),
        metrics: None,
        nix_bin: "nix".into(),
        nix_sandbox_read_files: Vec::new(),
        agent_token_files,
    }
}

/// `AppState` with `repos` installed, like `server::start` does (`repos_state.rs`'s own
/// `build_state` pattern).
async fn build_state(
    config: ServerConfig,
    repos: Repos,
    online: Arc<dyn OnlineProvider>,
) -> AppState {
    let connection = db::connect(&config.state_dir).await.unwrap();
    let mirror = repos.default_repo().mirror.clone();
    let mut state =
        AppState::new(Arc::new(config), connection, mirror, online, Vec::new()).unwrap();
    state.repos = repos;
    state
}

/// (a) A repo's hosts known only after the first flake evaluation: once accepted, the host is
/// online (`tailscale` already answers for it) and the poller actually contacts its agent.
#[tokio::test]
async fn flake_hosts_known_only_after_first_eval_are_polled_online() {
    let dir = tempfile::tempdir().unwrap();
    let flake = FlakeRepo::new(dir.path(), "default");
    let state_dir = dir.path().join("state");
    let repos = Repos::from_configs(&[flake.config()], &state_dir)
        .await
        .unwrap();
    assert!(
        repos.default_repo().hosts().is_empty(),
        "sanity: no hosts before the first eval"
    );

    let port = free_port();
    let agent = serve_agent(
        tokio::net::TcpListener::bind(("127.0.0.2", port))
            .await
            .unwrap(),
    )
    .await;
    let tailscale_bin = dir.path().join("tailscale");
    write_tailscale(
        &tailscale_bin,
        &dir.path().join("status.json"),
        &[peer_json(
            "nA1",
            "a",
            "a.example.ts.net",
            "127.0.0.2".parse().unwrap(),
            true,
        )],
    );

    flake.set_response(&json!({ "a": flake_host("unstable", "a.example.ts.net") }));
    refresh_hosts(
        repos.default_repo(),
        &flake.nix,
        &state_dir,
        Duration::from_secs(30),
        &OnlineSource::Tailscale,
    )
    .await;
    assert_eq!(
        repos.default_repo().hosts().len(),
        1,
        "{:?}",
        repos.default_repo().hosts()
    );
    assert!(
        repos.default_repo().hosts_eval_error().is_none(),
        "{:?}",
        repos.default_repo().hosts_eval_error()
    );

    let online = provider_from_config(&OnlineSource::Tailscale, &tailscale_bin, &[]).unwrap();
    let config = build_config(
        &state_dir,
        tailscale_bin,
        port,
        agent_token_files(dir.path(), ["a"]),
    );
    let state = build_state(config, repos, online).await;

    poll_once(&state).await;

    assert_eq!(
        *agent.hits.lock().unwrap(),
        1,
        "the flake-discovered host was never polled"
    );
    let host = state.hosts().into_iter().next().unwrap();
    let view = host_view(&state, &host).await;
    assert_eq!(view.online, OnlineState::On);
}

/// (b) A host a later evaluation adds becomes pollable at once, without restarting the server
/// (the same `AppState`/`OnlineProvider` as the first round).
#[tokio::test]
async fn a_host_added_by_a_later_eval_becomes_pollable_without_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let flake = FlakeRepo::new(dir.path(), "default");
    let state_dir = dir.path().join("state");
    let repos = Repos::from_configs(&[flake.config()], &state_dir)
        .await
        .unwrap();

    let port = free_port();
    let agent_a = serve_agent(
        tokio::net::TcpListener::bind(("127.0.0.2", port))
            .await
            .unwrap(),
    )
    .await;
    let agent_b = serve_agent(
        tokio::net::TcpListener::bind(("127.0.0.3", port))
            .await
            .unwrap(),
    )
    .await;
    let tailscale_bin = dir.path().join("tailscale");
    // Tailscale already knows about both physical nodes before Lodestar manages "b": only the
    // flake's own output (what `refresh_hosts` accepts) changes between rounds.
    write_tailscale(
        &tailscale_bin,
        &dir.path().join("status.json"),
        &[
            peer_json(
                "nA1",
                "a",
                "a.example.ts.net",
                "127.0.0.2".parse().unwrap(),
                true,
            ),
            peer_json(
                "nB1",
                "b",
                "b.example.ts.net",
                "127.0.0.3".parse().unwrap(),
                true,
            ),
        ],
    );

    flake.set_response(&json!({ "a": flake_host("unstable", "a.example.ts.net") }));
    refresh_hosts(
        repos.default_repo(),
        &flake.nix,
        &state_dir,
        Duration::from_secs(30),
        &OnlineSource::Tailscale,
    )
    .await;
    assert_eq!(repos.default_repo().hosts().len(), 1);

    let online = provider_from_config(&OnlineSource::Tailscale, &tailscale_bin, &[]).unwrap();
    let config = build_config(
        &state_dir,
        tailscale_bin,
        port,
        agent_token_files(dir.path(), ["a", "b"]),
    );
    let state = build_state(config, repos, online).await;

    poll_once(&state).await;
    assert_eq!(*agent_a.hits.lock().unwrap(), 1);
    assert_eq!(*agent_b.hits.lock().unwrap(), 0, "b is not managed yet");

    // A later evaluation (a new commit, so the cache-by-commit does not skip it) adds "b".
    flake.origin.commit("second", "unstable");
    state.repos.default_repo().mirror.fetch().await.unwrap();
    flake.set_response(&json!({
        "a": flake_host("unstable", "a.example.ts.net"),
        "b": flake_host("unstable", "b.example.ts.net"),
    }));
    refresh_hosts(
        state.repos.default_repo(),
        &flake.nix,
        &state_dir,
        Duration::from_secs(30),
        &OnlineSource::Tailscale,
    )
    .await;
    assert_eq!(state.repos.default_repo().hosts().len(), 2);

    poll_once(&state).await;
    assert_eq!(
        *agent_b.hits.lock().unwrap(),
        1,
        "the later-added host was never polled without a restart"
    );
}
