//! Poller against in-process fake agents (axum on 127.0.0.1:0).

mod support;

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use lodestar_proto::{
    ActivationEvent, ActivationsResponse, AgentStatus, ApplyRecord, ApplyRequest, ApplyState,
    CheckoutStatus, LogChunk, OnlineState, WsMessage,
};
use lodestar_server::builds::HostResult;
use lodestar_server::config::{
    AccessConfig, BuildsConfig, ManagedHost, OnlineSource, ServerConfig,
};
use lodestar_server::db;
use lodestar_server::mirror::Mirror;
use lodestar_server::poller::{MAX_LOG_BYTES, poll_once};
use lodestar_server::state::{AppState, host_view};
use lodestar_server::tailscale::{Identity, OnlineProvider, PeerInfo, StaticOnline};
use serde::Deserialize;
use support::{FakeBuilder, Origin, agent_token_files, require_agent_token};

const OLD: &str = "0000000000000000000000000000000000000000";
const NEW: &str = "1111111111111111111111111111111111111111";

#[derive(Default)]
struct Fake {
    status: Option<AgentStatus>,
    activations: Vec<ActivationEvent>,
    applied: Vec<ApplyRequest>,
    status_hits: u32,
    log: String,
    /// `/apply/log` answers 500 this many times first.
    log_failures: u32,
    /// When non-empty: successive (log bytes so far, finished) states, one per `/apply/log`
    /// call (the last one repeats). Overrides `log`.
    log_script: Vec<(Vec<u8>, bool)>,
    log_hits: u32,
    /// The offsets `/apply/log` was asked for.
    log_offsets: Vec<u64>,
    /// `/apply/log` answers 1 MiB of new text at every offset and never reaches eof.
    log_endless: bool,
    /// `/apply/log` answers no data but claims 1 MiB more consumed, never reaching eof.
    log_forged: bool,
}

type Shared = Arc<Mutex<Fake>>;

#[derive(Deserialize)]
struct Since {
    since: u64,
}

#[derive(Deserialize)]
struct LogQuery {
    apply_id: String,
    offset: u64,
}

async fn fake_agent(fake: Shared) -> SocketAddr {
    /// `503` while `status` is unset.
    async fn status(State(agent): State<Shared>) -> Result<Json<AgentStatus>, StatusCode> {
        let mut agent = agent.lock().unwrap();
        agent.status_hits += 1;
        agent
            .status
            .clone()
            .map(Json)
            .ok_or(StatusCode::SERVICE_UNAVAILABLE)
    }
    async fn activations(
        State(agent): State<Shared>,
        Query(query): Query<Since>,
    ) -> Json<ActivationsResponse> {
        let agent = agent.lock().unwrap();
        Json(ActivationsResponse {
            events: agent
                .activations
                .iter()
                .skip(query.since as usize)
                .cloned()
                .collect(),
            next: agent.activations.len() as u64,
        })
    }
    async fn apply(State(agent): State<Shared>, Json(request): Json<ApplyRequest>) -> StatusCode {
        agent.lock().unwrap().applied.push(request);
        StatusCode::ACCEPTED
    }
    async fn log(
        State(agent): State<Shared>,
        Query(query): Query<LogQuery>,
    ) -> Result<Json<LogChunk>, StatusCode> {
        let mut agent = agent.lock().unwrap();
        agent.log_hits += 1;
        agent.log_offsets.push(query.offset);
        if agent.log_failures > 0 {
            agent.log_failures -= 1;
            return Err(StatusCode::INTERNAL_SERVER_ERROR);
        }
        if agent.log_forged {
            return Ok(Json(LogChunk {
                apply_id: query.apply_id,
                offset: query.offset,
                data: String::new(),
                next: query.offset + 1024 * 1024,
                eof: false,
            }));
        }
        if agent.log_endless {
            return Ok(Json(LogChunk {
                apply_id: query.apply_id,
                offset: query.offset,
                data: "y".repeat(1024 * 1024),
                next: query.offset + 1024 * 1024,
                eof: false,
            }));
        }
        let (full, eof) = if agent.log_script.is_empty() {
            (agent.log.clone().into_bytes(), true)
        } else if agent.log_script.len() == 1 {
            agent.log_script[0].clone()
        } else {
            agent.log_script.remove(0)
        };
        // Like the real agent: raw bytes from `offset`, invalid UTF-8 replaced.
        let raw = full.get(query.offset as usize..).unwrap_or_default();
        Ok(Json(LogChunk {
            apply_id: query.apply_id,
            offset: query.offset,
            data: String::from_utf8_lossy(raw).into_owned(),
            next: query.offset + raw.len() as u64,
            eof,
        }))
    }
    let app = Router::new()
        .route("/status", get(status))
        .route("/activations", get(activations))
        .route("/apply", post(apply))
        .route("/apply/log", get(log))
        .layer(axum::middleware::from_fn(require_agent_token))
        .with_state(fake);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    addr
}

fn agent_status(running: &str, apply: Option<ApplyRecord>) -> AgentStatus {
    AgentStatus {
        host: "h1".into(),
        os: "nixos".into(),
        agent_version: "0.1.0".into(),
        running: running.into(),
        checkout: CheckoutStatus {
            branch: Some("main".into()),
            head: None,
            dirty: false,
            untracked: 0,
            ahead: None,
            last_fetch_at: None,
            flake_path: None,
        },
        apply,
        versions: Default::default(),
    }
}

fn record(id: &str, commit: &str, state: ApplyState) -> ApplyRecord {
    ApplyRecord {
        apply_id: id.into(),
        commit: commit.into(),
        state,
        skip_reason: None,
        message: None,
        exit_code: None,
        started_at: None,
        finished_at: None,
    }
}

fn activation(line: u64) -> ActivationEvent {
    ActivationEvent {
        line,
        time: 1000 + line as i64,
        store_path: format!("/nix/store/{line}-system"),
        revision: OLD.into(),
        generation: Some(line),
        trigger: "manual".into(),
        sudo_user: Some("alice".into()),
    }
}

fn host() -> ManagedHost {
    ManagedHost {
        name: "H1".into(),
        system: "x86_64-linux".into(),
        user: "u".into(),
        channel: "main".into(),
        node_id: None,
        dns_name: None,
        os: "nixos".into(),
        role: None,
        location: None,
    }
}

fn empty_origin(dir: &Path) -> PathBuf {
    let bare = dir.join("origin.git");
    let output = Command::new("git")
        .args(["init", "--bare", "--quiet", bare.to_str().unwrap()])
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(output.status.success());
    bare
}

struct Env {
    state: AppState,
    _dir: tempfile::TempDir,
}

async fn env(agent: SocketAddr, online: Option<Arc<dyn OnlineProvider>>) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let origin = empty_origin(dir.path());
    env_in(dir, origin, agent, online, false).await
}

async fn env_in(
    dir: tempfile::TempDir,
    origin: PathBuf,
    agent: SocketAddr,
    online: Option<Arc<dyn OnlineProvider>>,
    builds: bool,
) -> Env {
    let addresses = HashMap::from([("h1".to_string(), agent.to_string())]);
    let config = ServerConfig {
        listen: "127.0.0.1:0".parse().unwrap(),
        agent_port: 7461,
        hosts_file: dir.path().join("hosts.json"),
        links_file: None,
        repo_url: origin.to_str().unwrap().into(),
        push_url: origin.to_str().unwrap().into(),
        deploy_key_file: None,
        state_dir: dir.path().join("state"),
        access: AccessConfig::Disabled,
        allowed_hosts: Vec::new(),
        online: OnlineSource::Static {
            addresses: addresses.clone(),
        },
        mirror_fetch_secs: 300,
        poll_secs: 60,
        tailscale_bin: PathBuf::from("tailscale"),
        promote: Some(lodestar_proto::PromoteChannels::default()),
        proxy: None,
        updates: Default::default(),
        builds: BuildsConfig {
            enable: builds,
            ..Default::default()
        },
        metrics: None,
        nix_bin: "nix".into(),
        nix_sandbox_read_files: Vec::new(),
        agent_token_files: agent_token_files(dir.path(), ["H1"]),
    };
    let connection = db::connect(&config.state_dir).await.unwrap();
    let mirror = Arc::new(Mirror::open_or_init(&config).await.unwrap());
    let online = online.unwrap_or_else(|| Arc::new(StaticOnline::new(&addresses).unwrap()));
    let state = AppState::new(Arc::new(config), connection, mirror, online, vec![host()]).unwrap();
    Env { state, _dir: dir }
}

fn count_kind(events: &[lodestar_proto::AuditEvent], kind: &str) -> usize {
    events
        .iter()
        .filter(|environment| environment.kind == kind)
        .count()
}

#[tokio::test]
async fn poll_saves_status_and_ingests_activations_once() {
    let fake = Shared::default();
    {
        let mut agent = fake.lock().unwrap();
        agent.status = Some(agent_status(OLD, None));
        agent.activations = vec![activation(0), activation(1)];
    }
    let addr = fake_agent(fake.clone()).await;
    let environment = env(addr, None).await;
    let mut receiver = environment.state.tx.subscribe();

    poll_once(&environment.state).await;
    poll_once(&environment.state).await;

    let (saved, ok_at) = db::load_status(&environment.state.db, "H1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(saved.running, OLD);
    assert!(ok_at.is_some());
    let audit = db::recent_audit(&environment.state.db, 100).await.unwrap();
    assert_eq!(count_kind(&audit, "activation"), 2, "{audit:?}");
    assert_eq!(
        db::activations_next(&environment.state.db, "H1")
            .await
            .unwrap(),
        2
    );
    assert_eq!(fake.lock().unwrap().status_hits, 2);

    match receiver.recv().await.unwrap() {
        WsMessage::HostUpdated(host_view) => {
            assert_eq!(host_view.name, "H1");
            assert_eq!(host_view.online, OnlineState::On);
            assert_eq!(host_view.running.as_deref(), Some(OLD));
            assert_eq!(host_view.last_activation.map(|event| event.line), Some(1));
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn host_view_versions_are_replaced_by_each_status() {
    let fake = Shared::default();
    let with_versions = |versions: &[(&str, &str)]| {
        let mut status = agent_status(OLD, None);
        status.versions = versions
            .iter()
            .map(|(name, version)| (name.to_string(), version.to_string()))
            .collect();
        status
    };
    fake.lock().unwrap().status = Some(with_versions(&[("tailscale", "1.98.10")]));
    let addr = fake_agent(fake.clone()).await;
    let environment = env(addr, None).await;

    poll_once(&environment.state).await;
    let view = host_view(&environment.state, &host()).await;
    assert_eq!(view.versions.len(), 1, "{:?}", view.versions);
    assert_eq!(view.versions["tailscale"], "1.98.10");

    fake.lock().unwrap().status = Some(with_versions(&[]));
    poll_once(&environment.state).await;
    let view = host_view(&environment.state, &host()).await;
    assert!(view.versions.is_empty(), "{:?}", view.versions);
}

#[tokio::test]
async fn poll_resends_missed_apply() {
    let fake = Shared::default();
    fake.lock().unwrap().status = Some(agent_status(OLD, Some(record("a0", OLD, ApplyState::Ok))));
    let addr = fake_agent(fake.clone()).await;
    let environment = env(addr, None).await;
    db::insert_apply(
        &environment.state.db,
        "H1",
        "alice",
        1,
        &record("a1", NEW, ApplyState::Idle),
    )
    .await
    .unwrap();
    db::set_desired(&environment.state.db, "H1", "a1")
        .await
        .unwrap();

    poll_once(&environment.state).await;

    assert_eq!(
        fake.lock().unwrap().applied,
        vec![ApplyRequest {
            apply_id: "a1".into(),
            commit: NEW.into()
        }]
    );
}

#[tokio::test]
async fn poll_does_not_resend_failed() {
    let fake = Shared::default();
    {
        let mut agent = fake.lock().unwrap();
        let mut failed_record = record("a1", NEW, ApplyState::Failed);
        failed_record.exit_code = Some(1);
        failed_record.finished_at = Some(50);
        agent.status = Some(agent_status(OLD, Some(failed_record)));
        agent.log = "building...\nerror: boom\n".into();
    }
    let addr = fake_agent(fake.clone()).await;
    let environment = env(addr, None).await;
    db::insert_apply(
        &environment.state.db,
        "H1",
        "alice",
        1,
        &record("a1", NEW, ApplyState::Running),
    )
    .await
    .unwrap();
    db::set_desired(&environment.state.db, "H1", "a1")
        .await
        .unwrap();

    poll_once(&environment.state).await;
    poll_once(&environment.state).await;

    assert!(fake.lock().unwrap().applied.is_empty());
    let row = db::get_apply(&environment.state.db, "a1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.state, "failed");
    assert_eq!(row.exit_code, Some(1));
    assert_eq!(row.log.as_deref(), Some("building...\nerror: boom\n"));
    let audit = db::recent_audit(&environment.state.db, 100).await.unwrap();
    assert_eq!(count_kind(&audit, "apply_finished"), 1, "{audit:?}");
    let finished = audit
        .iter()
        .find(|event| event.kind == "apply_finished")
        .unwrap();
    assert_eq!(finished.actor, "agent");
    assert_eq!(finished.host.as_deref(), Some("H1"));
    assert_eq!(finished.details["apply_id"], "a1");
}

/// Tailscale reports the host offline (but with an address).
struct Offline;

#[async_trait::async_trait]
impl OnlineProvider for Offline {
    async fn peers(&self, _hosts: &[ManagedHost]) -> HashMap<String, PeerInfo> {
        HashMap::from([(
            "h1".to_string(),
            PeerInfo {
                host: "h1".into(),
                node_id: String::new(),
                dns_name: String::new(),
                online: false,
                last_seen: Some(42),
                os: "linux".into(),
                addr: Some(IpAddr::from([127, 0, 0, 1])),
            },
        )])
    }
    async fn whois(&self, _ip: IpAddr) -> Option<Identity> {
        None
    }
}

#[tokio::test]
async fn offline_host_not_contacted() {
    let fake = Shared::default();
    fake.lock().unwrap().status = Some(agent_status(OLD, None));
    let addr = fake_agent(fake.clone()).await;
    let environment = env(addr, Some(Arc::new(Offline))).await;
    db::insert_apply(
        &environment.state.db,
        "H1",
        "alice",
        1,
        &record("a1", NEW, ApplyState::Idle),
    )
    .await
    .unwrap();
    db::set_desired(&environment.state.db, "H1", "a1")
        .await
        .unwrap();
    let mut receiver = environment.state.tx.subscribe();

    poll_once(&environment.state).await;

    {
        let agent = fake.lock().unwrap();
        assert_eq!(agent.status_hits, 0);
        assert!(agent.applied.is_empty());
    }
    match receiver.recv().await.unwrap() {
        WsMessage::HostUpdated(host_view) => {
            assert_eq!(host_view.online, OnlineState::Off);
            assert_eq!(host_view.last_seen, Some(42));
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn apply_finished_retried_when_log_fetch_fails() {
    let fake = Shared::default();
    {
        let mut agent = fake.lock().unwrap();
        agent.status = Some(agent_status(
            OLD,
            Some(record("a1", NEW, ApplyState::Failed)),
        ));
        agent.log = "error: boom\n".into();
        agent.log_failures = 1;
    }
    let addr = fake_agent(fake.clone()).await;
    let environment = env(addr, None).await;
    db::insert_apply(
        &environment.state.db,
        "H1",
        "alice",
        1,
        &record("a1", NEW, ApplyState::Running),
    )
    .await
    .unwrap();

    poll_once(&environment.state).await;
    let row = db::get_apply(&environment.state.db, "a1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.state, "running");
    assert_eq!(row.log, None);
    let audit = db::recent_audit(&environment.state.db, 100).await.unwrap();
    assert_eq!(count_kind(&audit, "apply_finished"), 0, "{audit:?}");

    poll_once(&environment.state).await;
    poll_once(&environment.state).await;
    let row = db::get_apply(&environment.state.db, "a1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.state, "failed");
    assert_eq!(row.log.as_deref(), Some("error: boom\n"));
    let audit = db::recent_audit(&environment.state.db, 100).await.unwrap();
    assert_eq!(count_kind(&audit, "apply_finished"), 1, "{audit:?}");
}

#[tokio::test]
async fn follow_log_streams_running_apply_once() {
    let fake = Shared::default();
    {
        let mut agent = fake.lock().unwrap();
        agent.status = Some(agent_status(
            OLD,
            Some(record("a1", NEW, ApplyState::Running)),
        ));
        agent.log_script = vec![
            ("one\n".into(), false),
            ("one\ntwo\n".into(), false),
            ("one\ntwo\nthree\n".into(), true),
        ];
    }
    let addr = fake_agent(fake.clone()).await;
    let environment = env(addr, None).await;
    db::insert_apply(
        &environment.state.db,
        "H1",
        "alice",
        1,
        &record("a1", NEW, ApplyState::Running),
    )
    .await
    .unwrap();
    let mut receiver = environment.state.tx.subscribe();

    poll_once(&environment.state).await;
    poll_once(&environment.state).await;

    let mut chunks = Vec::new();
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let WsMessage::ApplyLog(chunk) = receiver.recv().await.unwrap() {
                let eof = chunk.eof;
                chunks.push(chunk);
                if eof {
                    break;
                }
            }
        }
    })
    .await
    .expect("log reached eof");
    let got: Vec<(u64, &str, bool)> = chunks
        .iter()
        .map(|chunk| (chunk.offset, chunk.data.as_str(), chunk.eof))
        .collect();
    assert_eq!(
        got,
        vec![
            (0, "one\n", false),
            (4, "two\n", false),
            (8, "three\n", true)
        ]
    );
    assert!(chunks.iter().all(|chunk| chunk.apply_id == "a1"));

    let stored = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let row = db::get_apply(&environment.state.db, "a1")
                .await
                .unwrap()
                .unwrap();
            if let Some(log) = row.log {
                return log;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("log stored");
    assert_eq!(stored, "one\ntwo\nthree\n");
    // One follower only: exactly one read per scripted state.
    assert_eq!(fake.lock().unwrap().log_hits, 3);
}

#[tokio::test]
async fn follow_log_stops_at_the_log_cap() {
    let fake = Shared::default();
    {
        let mut agent = fake.lock().unwrap();
        agent.status = Some(agent_status(
            OLD,
            Some(record("a1", NEW, ApplyState::Running)),
        ));
        agent.log_endless = true;
    }
    let addr = fake_agent(fake.clone()).await;
    let environment = env(addr, None).await;
    db::insert_apply(
        &environment.state.db,
        "H1",
        "alice",
        1,
        &record("a1", NEW, ApplyState::Running),
    )
    .await
    .unwrap();

    poll_once(&environment.state).await;

    let stored = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let row = db::get_apply(&environment.state.db, "a1")
                .await
                .unwrap()
                .unwrap();
            if let Some(log) = row.log {
                return log;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the follower stopped at the cap and stored the log");
    assert!(stored.len() <= MAX_LOG_BYTES + 100, "{}", stored.len());
    assert!(
        stored.len() >= MAX_LOG_BYTES - 1024 * 1024,
        "{}",
        stored.len()
    );
    assert!(
        stored.ends_with("[lodestar: log truncated]\n"),
        "{:?}",
        &stored[stored.len() - 40..]
    );
    // The follower is gone: no more reads.
    let hits = fake.lock().unwrap().log_hits;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(fake.lock().unwrap().log_hits, hits);
}

#[tokio::test]
async fn finished_apply_log_is_read_up_to_the_cap() {
    let fake = Shared::default();
    {
        let mut agent = fake.lock().unwrap();
        agent.status = Some(agent_status(NEW, Some(record("a1", NEW, ApplyState::Ok))));
        agent.log_endless = true;
    }
    let addr = fake_agent(fake.clone()).await;
    let environment = env(addr, None).await;
    db::insert_apply(
        &environment.state.db,
        "H1",
        "alice",
        1,
        &record("a1", NEW, ApplyState::Running),
    )
    .await
    .unwrap();

    tokio::time::timeout(Duration::from_secs(60), poll_once(&environment.state))
        .await
        .expect("the poll ends although the log never does");

    let row = db::get_apply(&environment.state.db, "a1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.state, "ok");
    let stored = row.log.unwrap();
    assert!(stored.len() <= MAX_LOG_BYTES + 100, "{}", stored.len());
    assert!(stored.ends_with("[lodestar: log truncated]\n"));
}

#[tokio::test]
async fn unreachable_agent_logged_once_per_change() {
    // Nothing listens on this port once the listener is dropped.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let closed_addr = closed.local_addr().unwrap();
    drop(closed);
    let environment = env(closed_addr, None).await;
    let mut lines = Vec::new();
    for _ in 0..3 {
        lines.extend(poll_once(&environment.state).await);
    }
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("H1: agent unreachable: "), "{lines:?}");
}

#[tokio::test]
async fn agent_recovery_logged_once() {
    let fake = Shared::default();
    let addr = fake_agent(fake.clone()).await;
    let environment = env(addr, None).await;
    let mut lines = Vec::new();
    for _ in 0..2 {
        lines.extend(poll_once(&environment.state).await);
    }
    fake.lock().unwrap().status = Some(agent_status(OLD, None));
    for _ in 0..2 {
        lines.extend(poll_once(&environment.state).await);
    }
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].starts_with("H1: agent unreachable: "), "{lines:?}");
    assert_eq!(lines[1], "H1: agent reachable again");
}

#[tokio::test]
async fn follow_log_continues_at_next_after_invalid_utf8() {
    let fake = Shared::default();
    {
        let mut agent = fake.lock().unwrap();
        agent.status = Some(agent_status(
            OLD,
            Some(record("a1", NEW, ApplyState::Running)),
        ));
        // An invalid byte mid-chunk: the text gets U+FFFD (3 bytes) for 1 raw byte.
        agent.log_script = vec![
            (b"a\xffb\n".to_vec(), false),
            (b"a\xffb\nmore\n".to_vec(), true),
        ];
    }
    let addr = fake_agent(fake.clone()).await;
    let environment = env(addr, None).await;
    db::insert_apply(
        &environment.state.db,
        "H1",
        "alice",
        1,
        &record("a1", NEW, ApplyState::Running),
    )
    .await
    .unwrap();
    let mut receiver = environment.state.tx.subscribe();

    poll_once(&environment.state).await;

    let mut chunks = Vec::new();
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let WsMessage::ApplyLog(chunk) = receiver.recv().await.unwrap() {
                let eof = chunk.eof;
                chunks.push(chunk);
                if eof {
                    break;
                }
            }
        }
    })
    .await
    .expect("log reached eof");
    let got: Vec<(u64, &str, u64, bool)> = chunks
        .iter()
        .map(|chunk| (chunk.offset, chunk.data.as_str(), chunk.next, chunk.eof))
        .collect();
    assert_eq!(
        got,
        vec![(0, "a\u{fffd}b\n", 4, false), (4, "more\n", 9, true)]
    );
    let stored = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let row = db::get_apply(&environment.state.db, "a1")
                .await
                .unwrap()
                .unwrap();
            if let Some(log) = row.log {
                return log;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("log stored");
    assert_eq!(stored, "a\u{fffd}b\nmore\n");
    assert_eq!(fake.lock().unwrap().log_offsets, vec![0, 4]);
}

/// A poller env with the build gate on, `builder` as its builder and one commit on `main`.
async fn gated_env(agent: SocketAddr, builder: Arc<FakeBuilder>) -> (Env, String) {
    let dir = tempfile::tempdir().unwrap();
    let origin = Origin::new(dir.path());
    let commit = origin.commit("one", "main");
    let bare = origin.bare.clone();
    let mut environment = env_in(dir, bare, agent, None, true).await;
    environment.state.builder = builder;
    (environment, commit)
}

async fn desire(state: &AppState, id: &str, commit: &str) {
    db::insert_apply(
        &state.db,
        "H1",
        "alice",
        1,
        &record(id, commit, ApplyState::Idle),
    )
    .await
    .unwrap();
    db::set_desired(&state.db, "H1", id).await.unwrap();
}

#[tokio::test]
async fn poll_does_not_resend_a_commit_whose_build_failed() {
    let fake = Shared::default();
    fake.lock().unwrap().status = Some(agent_status(OLD, Some(record("a0", OLD, ApplyState::Ok))));
    let addr = fake_agent(fake.clone()).await;
    let builder = Arc::new(FakeBuilder::default());
    let (environment, commit) = gated_env(addr, builder.clone()).await;
    let state = &environment.state;
    let failed = HostResult {
        ok: false,
        path: None,
        log_tail: Some("error: builder said no".into()),
        built_at: 1,
    };
    state
        .builds
        .record_built(state, &commit, [("H1".to_string(), failed)].into())
        .await
        .unwrap();
    desire(state, "a1", &commit).await;

    poll_once(state).await;
    poll_once(state).await;

    assert!(fake.lock().unwrap().applied.is_empty());
    assert!(builder.calls().is_empty());
}

#[tokio::test]
async fn poll_resend_builds_first_without_blocking_the_poller() {
    let fake = Shared::default();
    fake.lock().unwrap().status = Some(agent_status(OLD, Some(record("a0", OLD, ApplyState::Ok))));
    let addr = fake_agent(fake.clone()).await;
    let hold = Arc::new(tokio::sync::Semaphore::new(0));
    let builder = Arc::new(FakeBuilder::held(hold.clone()));
    let (environment, commit) = gated_env(addr, builder.clone()).await;
    let state = &environment.state;
    desire(state, "a1", &commit).await;

    tokio::time::timeout(Duration::from_secs(10), poll_once(state))
        .await
        .expect("the poller waited for the build");
    builder.entered.notified().await;
    assert_eq!(state.building.lock().unwrap().get("main"), Some(&commit));
    tokio::time::timeout(Duration::from_secs(10), poll_once(state))
        .await
        .expect("the poller waited for the build");
    assert!(fake.lock().unwrap().applied.is_empty());

    hold.add_permits(1);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while fake.lock().unwrap().applied.is_empty() {
        assert!(tokio::time::Instant::now() < deadline, "never re-sent");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(
        fake.lock().unwrap().applied,
        vec![ApplyRequest {
            apply_id: "a1".into(),
            commit: commit.clone()
        }]
    );
    assert_eq!(builder.calls(), vec![(commit, vec!["H1".to_string()])]);
}

#[tokio::test]
async fn poll_resend_backs_off_while_the_builder_is_unreachable() {
    let fake = Shared::default();
    fake.lock().unwrap().status = Some(agent_status(OLD, Some(record("a0", OLD, ApplyState::Ok))));
    let addr = fake_agent(fake.clone()).await;
    let builder = Arc::new(FakeBuilder::default());
    builder.set_unreachable(true);
    let (mut environment, commit) = gated_env(addr, builder.clone()).await;
    {
        let state = &environment.state;
        desire(state, "a1", &commit).await;
        poll_once(state).await;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while !state.build_backoff.waiting("main", &commit) {
            assert!(tokio::time::Instant::now() < deadline, "never failed");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(builder.calls().len(), 1);
        // Backing off: the next polls build nothing.
        poll_once(state).await;
        poll_once(state).await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(builder.calls().len(), 1);
        assert!(fake.lock().unwrap().applied.is_empty());
        assert!(state.builds.read(&commit).is_none());
    }

    // The backoff passed and the builder is back: the re-send builds and goes out.
    environment.state.build_backoff = Arc::new(lodestar_server::builds::BuildBackoff::new(
        Duration::ZERO,
        Duration::ZERO,
    ));
    builder.set_unreachable(false);
    let state = &environment.state;
    poll_once(state).await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while fake.lock().unwrap().applied.is_empty() {
        assert!(tokio::time::Instant::now() < deadline, "never re-sent");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(builder.calls().len(), 2);
}

/// A poller env whose agent runs (or finished) apply `a1` with the given log behaviour.
async fn log_env(state: ApplyState, setup: impl FnOnce(&mut Fake)) -> (Env, Shared) {
    let fake = Shared::default();
    {
        let mut agent = fake.lock().unwrap();
        agent.status = Some(agent_status(OLD, Some(record("a1", NEW, state))));
        setup(&mut agent);
    }
    let addr = fake_agent(fake.clone()).await;
    let environment = env(addr, None).await;
    db::insert_apply(
        &environment.state.db,
        "H1",
        "alice",
        1,
        &record("a1", NEW, ApplyState::Running),
    )
    .await
    .unwrap();
    (environment, fake)
}

#[tokio::test]
async fn forged_log_progress_is_not_followed() {
    let (environment, fake) = log_env(ApplyState::Running, |agent| agent.log_forged = true).await;
    poll_once(&environment.state).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    let hits = fake.lock().unwrap().log_hits;
    assert!(hits <= 3, "{hits} log reads in 3 s");
}

#[tokio::test]
async fn forged_log_progress_does_not_hang_a_finished_apply() {
    let (environment, fake) = log_env(ApplyState::Ok, |agent| agent.log_forged = true).await;
    tokio::time::timeout(Duration::from_secs(10), poll_once(&environment.state))
        .await
        .expect("the poll ends");
    let hits = fake.lock().unwrap().log_hits;
    assert!(hits <= 2, "{hits} log reads");
    // The forged log is refused: the apply stays open and is retried at the next poll.
    let row = db::get_apply(&environment.state.db, "a1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.state, "running");
}

#[tokio::test]
async fn a_truncated_log_is_not_followed_again_while_the_apply_runs() {
    let (environment, fake) = log_env(ApplyState::Running, |agent| agent.log_endless = true).await;
    let mut receiver = environment.state.tx.subscribe();
    poll_once(&environment.state).await;
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let row = db::get_apply(&environment.state.db, "a1")
                .await
                .unwrap()
                .unwrap();
            if row.log.is_some() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the follower stopped at the cap");
    tokio::time::sleep(Duration::from_millis(200)).await;
    let hits = fake.lock().unwrap().log_hits;
    while receiver.try_recv().is_ok() {}

    poll_once(&environment.state).await;
    poll_once(&environment.state).await;
    tokio::time::sleep(Duration::from_secs(1)).await;

    assert_eq!(fake.lock().unwrap().log_hits, hits);
    let mut log_messages = 0;
    while let Ok(message) = receiver.try_recv() {
        if matches!(message, WsMessage::ApplyLog(_)) {
            log_messages += 1;
        }
    }
    assert_eq!(log_messages, 0);
}
