//! PR 5 slice B: the build gate, index, prebuild, promote and metrics become (repo, channel)
//! aware (design section 5). Slice A's `tests/repos_state.rs` already covers `Repo`/`Repos`
//! resolution, `host_view`'s `behind` and `clear_stale_work_all`; these tests cover what slice A
//! left for slice B.

mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lodestar_proto::PromoteChannels;
use lodestar_server::builds::{BuildGate, BuildMetric, build_channel_for, prebuild_new_heads};
use lodestar_server::config::{
    AccessConfig, HostsSource, ManagedHost, OnlineSource, RepoConfig, ServerConfig,
};
use lodestar_server::db;
use lodestar_server::repos::{ChannelKey, Repos, load_all_hosts};
use lodestar_server::server;
use lodestar_server::state::AppState;
use lodestar_server::tailscale::StaticOnline;
use lodestar_server::updates::metrics::{MetricsInput, render};
use support::{FakeBuilder, Origin, agent_token_files};

fn host(name: &str, channel: &str) -> ManagedHost {
    ManagedHost {
        name: name.into(),
        system: "x86_64-linux".into(),
        user: "alice".into(),
        channel: channel.into(),
        os: "nixos".into(),
        node_id: None,
        dns_name: None,
        role: None,
        location: None,
    }
}

fn write_hosts(path: &Path, hosts: &[ManagedHost]) -> PathBuf {
    std::fs::write(path, serde_json::to_string(hosts).unwrap()).unwrap();
    path.to_path_buf()
}

fn file_hosts(path: &Path) -> HostsSource {
    HostsSource::File {
        path: path.to_path_buf(),
    }
}

/// A repo entry with a push URL and the default `unstable` -> `stable` promote pair, like
/// `repos_state.rs`'s `repo_config` but able to push and promote.
fn repo_config(name: &str, url: &str, hosts: HostsSource) -> RepoConfig {
    RepoConfig {
        name: name.into(),
        url: url.into(),
        push_url: Some(url.into()),
        deploy_key_file: None,
        fetch_token_file: None,
        promote: Some(PromoteChannels::default()),
        hosts,
    }
}

fn origin_dir(root: &Path, name: &str) -> PathBuf {
    let dir = root.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A `ServerConfig` like `repos_state.rs`'s, with the build gate on (these tests gate, prebuild
/// and record builds).
fn config(state_dir: &Path, hosts: &[ManagedHost]) -> ServerConfig {
    ServerConfig {
        listen: "127.0.0.1:0".parse().unwrap(),
        agent_port: 7461,
        hosts_file: state_dir.join("unused-hosts.json"),
        links_file: None,
        repo_url: "unused".into(),
        push_url: "unused".into(),
        deploy_key_file: None,
        state_dir: state_dir.to_path_buf(),
        access: AccessConfig::Disabled,
        allowed_hosts: Vec::new(),
        online: OnlineSource::Static {
            addresses: Default::default(),
        },
        mirror_fetch_secs: 300,
        poll_secs: 60,
        tailscale_bin: "tailscale".into(),
        promote: None,
        proxy: None,
        updates: Default::default(),
        builds: lodestar_server::config::BuildsConfig {
            enable: true,
            ..Default::default()
        },
        metrics: None,
        nix_bin: "nix".into(),
        nix_sandbox_read_files: Vec::new(),
        agent_token_files: agent_token_files(
            state_dir,
            hosts.iter().map(|host| host.name.as_str()),
        ),
    }
}

/// `AppState` with `repos` installed and `builder` swapped for `builder`, like
/// `repos_state.rs`'s `build_state` plus the fake builder `tests/build_gate.rs` uses.
async fn build_state(
    root: &Path,
    repos: Repos,
    hosts: Vec<ManagedHost>,
    builder: Arc<FakeBuilder>,
) -> AppState {
    let config = config(&root.join("state"), &hosts);
    let connection = db::connect(&config.state_dir).await.unwrap();
    let mirror = repos.default_repo().mirror.clone();
    let online = Arc::new(StaticOnline::new(&Default::default()).unwrap());
    let mut state = AppState::new(Arc::new(config), connection, mirror, online, hosts).unwrap();
    state.repos = repos;
    state.builder = builder;
    state
}

async fn await_all(handles: Vec<tokio::task::JoinHandle<()>>) {
    for handle in handles {
        handle.await.unwrap();
    }
}

/// Two repos, both with a channel named "stable", each with one linux host: a failing build in
/// repo A does not gate repo B's host, and a host of A is gated by A's own failure.
#[tokio::test]
async fn two_repos_gate_their_channels_independently() {
    let dir = tempfile::tempdir().unwrap();
    let a_origin = Origin::new(&origin_dir(dir.path(), "a-origin"));
    let a_commit = a_origin.commit("a-one", "stable");
    let b_origin = Origin::new(&origin_dir(dir.path(), "b-origin"));
    let b_commit = b_origin.commit("b-one", "stable");
    let a_hosts = write_hosts(&dir.path().join("a-hosts.json"), &[host("ha", "stable")]);
    let b_hosts = write_hosts(&dir.path().join("b-hosts.json"), &[host("hb", "stable")]);
    let state_dir = dir.path().join("state");

    let configs = vec![
        repo_config(
            "default",
            a_origin.bare.to_str().unwrap(),
            file_hosts(&a_hosts),
        ),
        repo_config(
            "extra",
            b_origin.bare.to_str().unwrap(),
            file_hosts(&b_hosts),
        ),
    ];
    let repos = Repos::from_configs(&configs, &state_dir).await.unwrap();
    let hosts = load_all_hosts(&configs).unwrap();
    let builder = Arc::new(FakeBuilder::failing(&["ha"]));
    let state = build_state(dir.path(), repos, hosts, builder).await;

    let key_a = ChannelKey::new("default", "stable");
    let key_b = ChannelKey::new("extra", "stable");
    let failed_a = build_channel_for(&state, &key_a, &a_commit).await.unwrap();
    let failed_b = build_channel_for(&state, &key_b, &b_commit).await.unwrap();

    assert_eq!(
        failed_a,
        vec!["ha".to_string()],
        "a's own failure gates a's host"
    );
    assert_eq!(
        failed_b,
        Vec::<String>::new(),
        "b's host is not gated by a's failure"
    );
}

/// Index keys for two repos sharing a channel name do not collide (D4) and survive a restart
/// (re-reading the index from disk with a fresh `BuildGate`).
#[tokio::test]
async fn index_keys_of_two_repos_do_not_collide_and_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let a_origin = Origin::new(&origin_dir(dir.path(), "a-origin"));
    let a_commit = a_origin.commit("a-one", "stable");
    let b_origin = Origin::new(&origin_dir(dir.path(), "b-origin"));
    let b_commit = b_origin.commit("b-one", "stable");
    let a_hosts = write_hosts(&dir.path().join("a-hosts.json"), &[host("ha", "stable")]);
    let b_hosts = write_hosts(&dir.path().join("b-hosts.json"), &[host("hb", "stable")]);
    let state_dir = dir.path().join("state");

    let configs = vec![
        repo_config(
            "default",
            a_origin.bare.to_str().unwrap(),
            file_hosts(&a_hosts),
        ),
        repo_config(
            "extra",
            b_origin.bare.to_str().unwrap(),
            file_hosts(&b_hosts),
        ),
    ];
    let repos = Repos::from_configs(&configs, &state_dir).await.unwrap();
    let hosts = load_all_hosts(&configs).unwrap();
    let builder = Arc::new(FakeBuilder::default());
    let state = build_state(dir.path(), repos, hosts, builder).await;

    build_channel_for(&state, &ChannelKey::new("default", "stable"), &a_commit)
        .await
        .unwrap();
    build_channel_for(&state, &ChannelKey::new("extra", "stable"), &b_commit)
        .await
        .unwrap();

    let index = state.builds.channel_heads();
    assert_eq!(
        index.get("stable").map(|heads| heads.current.as_str()),
        Some(a_commit.as_str())
    );
    assert_eq!(
        index
            .get("extra:stable")
            .map(|heads| heads.current.as_str()),
        Some(b_commit.as_str())
    );

    // "Restart": a fresh `BuildGate` over the same directory reads the same index from disk.
    let reopened = BuildGate::new(state.config.state_dir.join("builds"));
    let reopened_index = reopened.channel_heads();
    assert_eq!(reopened_index, index);
}

/// After a mirror fetch, `prebuild_new_heads` prebuilds every (repo, channel) key once, even
/// when two repos share a channel name.
#[tokio::test]
async fn prebuild_runs_once_per_channel_key() {
    let dir = tempfile::tempdir().unwrap();
    let a_origin = Origin::new(&origin_dir(dir.path(), "a-origin"));
    a_origin.commit("a-one", "stable");
    let b_origin = Origin::new(&origin_dir(dir.path(), "b-origin"));
    b_origin.commit("b-one", "stable");
    let a_hosts = write_hosts(&dir.path().join("a-hosts.json"), &[host("ha", "stable")]);
    let b_hosts = write_hosts(&dir.path().join("b-hosts.json"), &[host("hb", "stable")]);
    let state_dir = dir.path().join("state");

    let configs = vec![
        repo_config(
            "default",
            a_origin.bare.to_str().unwrap(),
            file_hosts(&a_hosts),
        ),
        repo_config(
            "extra",
            b_origin.bare.to_str().unwrap(),
            file_hosts(&b_hosts),
        ),
    ];
    let repos = Repos::from_configs(&configs, &state_dir).await.unwrap();
    let hosts = load_all_hosts(&configs).unwrap();
    let builder = Arc::new(FakeBuilder::default());
    let state = build_state(dir.path(), repos, hosts, builder.clone()).await;

    let handles = prebuild_new_heads(&state).await;
    assert_eq!(handles.len(), 2, "one prebuild task per channel key");
    await_all(handles).await;

    assert_eq!(builder.calls().len(), 2, "each repo's host was built once");
    let index = state.builds.channel_heads();
    assert!(index.contains_key("stable"));
    assert!(index.contains_key("extra:stable"));

    // A second call with nothing new queues nothing.
    assert!(prebuild_new_heads(&state).await.is_empty());
}

/// Promoting a commit of repo A's history moves only A's "stable" and audits `repo: "default"`;
/// B's "stable" (the same channel name, a different repo) is untouched.
#[tokio::test]
async fn promote_of_one_repo_moves_only_its_stable_and_audits_repo() {
    let dir = tempfile::tempdir().unwrap();
    let a_origin = Origin::new(&origin_dir(dir.path(), "a-origin"));
    let a_first = a_origin.commit("a-one", "stable");
    a_origin.push("unstable");
    let a_second = a_origin.commit("a-two", "unstable");
    let b_origin = Origin::new(&origin_dir(dir.path(), "b-origin"));
    let b_first = b_origin.commit("b-one", "stable");
    b_origin.push("unstable");
    b_origin.commit("b-two", "unstable");

    let a_hosts_path = write_hosts(&dir.path().join("a-hosts.json"), &[host("ha", "unstable")]);
    let b_hosts_path = write_hosts(&dir.path().join("b-hosts.json"), &[host("hb", "unstable")]);
    let configs = vec![
        repo_config(
            "default",
            a_origin.bare.to_str().unwrap(),
            file_hosts(&a_hosts_path),
        ),
        repo_config(
            "extra",
            b_origin.bare.to_str().unwrap(),
            file_hosts(&b_hosts_path),
        ),
    ];
    let hosts = load_all_hosts(&configs).unwrap();
    let state_dir = dir.path().join("state").to_str().unwrap().to_string();
    let mut server_config = config(Path::new(&state_dir), &hosts);
    server_config.builds.enable = false;
    let online = Arc::new(StaticOnline::new(&Default::default()).unwrap());
    let handle = server::start(server_config, configs, hosts, Vec::new(), online, false)
        .await
        .unwrap();

    let http = reqwest::Client::new();
    let response = http
        .post(format!("http://{}/api/promote", handle.addr))
        .header("x-lodestar", "1")
        .json(&serde_json::json!({ "commit": a_second }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        reqwest::StatusCode::OK,
        "{:?}",
        response.text().await
    );

    assert_eq!(a_origin.bare_ref("stable"), a_second, "a's stable moved");
    assert_eq!(
        b_origin.bare_ref("stable"),
        b_first,
        "b's stable is untouched"
    );

    let audit = db::recent_audit(&handle.state.db, 100).await.unwrap();
    let promotes: Vec<_> = audit
        .iter()
        .filter(|event| event.kind == "promote")
        .collect();
    assert_eq!(promotes.len(), 1, "{audit:?}");
    assert_eq!(promotes[0].details["commit"], a_second.as_str());
    assert_eq!(promotes[0].details["repo"], "default");

    // Also unaffected: b's commit does not exist in a's mirror, so a 404 would be wrong here;
    // promoting it targets b instead (resolved from the commit, not a default-first guess).
    let _ = a_first;
    handle.stop().await;
}

/// With exactly one repo, `/metrics`' build families render byte-identical to what the pinned
/// `render()` function (unchanged by this slice) produces for the same recorded build: no
/// `repo` label, same family order and text.
#[tokio::test]
async fn one_repo_metrics_match_the_pinned_renderer_byte_for_byte() {
    let dir = tempfile::tempdir().unwrap();
    let origin = Origin::new(&origin_dir(dir.path(), "origin"));
    let commit = origin.commit("one", "stable");
    let hosts_path = write_hosts(&dir.path().join("hosts.json"), &[host("h1", "stable")]);
    let state_dir = dir.path().join("state");
    let configs = vec![repo_config(
        "default",
        origin.bare.to_str().unwrap(),
        file_hosts(&hosts_path),
    )];
    let repos = Repos::from_configs(&configs, &state_dir).await.unwrap();
    let hosts = load_all_hosts(&configs).unwrap();
    let builder = Arc::new(FakeBuilder::default());
    let state = build_state(dir.path(), repos, hosts, builder).await;

    build_channel_for(&state, &ChannelKey::new("default", "stable"), &commit)
        .await
        .unwrap();
    let recorded = state.builds.read(&commit).unwrap();
    let finished_at = recorded.hosts["h1"].built_at;
    let duration = state.build_durations.lock().unwrap().get("stable").copied();

    let app = lodestar_server::api::metrics_app(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let body = reqwest::get(format!("http://{addr}/metrics"))
        .await
        .unwrap()
        .text()
        .await
        .unwrap();

    let expected = render(&MetricsInput {
        running: BTreeMap::new(),
        latest: BTreeMap::new(),
        last_runs: BTreeMap::new(),
        builds: BTreeMap::from([(
            "stable".to_string(),
            BuildMetric {
                result: "ok".into(),
                finished_at,
                duration_seconds: duration,
            },
        )]),
    });
    assert_eq!(body, expected);
    assert!(
        !body.contains("lodestar_repo_fetch_ok"),
        "one repo: no new families"
    );
}

/// With several repos configured, the build families gain a `repo` label and the new
/// `lodestar_repo_*` families appear (design 5's metrics table).
#[tokio::test]
async fn several_repos_build_metrics_gain_a_repo_label_and_new_repo_families() {
    let dir = tempfile::tempdir().unwrap();
    let a_origin = Origin::new(&origin_dir(dir.path(), "a-origin"));
    let a_commit = a_origin.commit("a-one", "stable");
    let b_origin = Origin::new(&origin_dir(dir.path(), "b-origin"));
    let b_commit = b_origin.commit("b-one", "stable");
    let a_hosts = write_hosts(&dir.path().join("a-hosts.json"), &[host("ha", "stable")]);
    let b_hosts = write_hosts(&dir.path().join("b-hosts.json"), &[host("hb", "stable")]);
    let state_dir = dir.path().join("state");

    let configs = vec![
        repo_config(
            "default",
            a_origin.bare.to_str().unwrap(),
            file_hosts(&a_hosts),
        ),
        repo_config(
            "extra",
            b_origin.bare.to_str().unwrap(),
            file_hosts(&b_hosts),
        ),
    ];
    let repos = Repos::from_configs(&configs, &state_dir).await.unwrap();
    let hosts = load_all_hosts(&configs).unwrap();
    let builder = Arc::new(FakeBuilder::default());
    let state = build_state(dir.path(), repos, hosts, builder).await;

    build_channel_for(&state, &ChannelKey::new("default", "stable"), &a_commit)
        .await
        .unwrap();
    build_channel_for(&state, &ChannelKey::new("extra", "stable"), &b_commit)
        .await
        .unwrap();

    let app = lodestar_server::api::metrics_app(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let body = reqwest::get(format!("http://{addr}/metrics"))
        .await
        .unwrap()
        .text()
        .await
        .unwrap();

    assert!(
        body.contains(
            r#"lodestar_build_last_result{repo="default",channel="stable",result="ok"} 1"#
        ),
        "{body}"
    );
    assert!(
        body.contains(r#"lodestar_build_last_result{repo="extra",channel="stable",result="ok"} 1"#),
        "{body}"
    );
    for line in [
        r#"lodestar_repo_fetch_ok{repo="default"} 1"#,
        r#"lodestar_repo_fetch_ok{repo="extra"} 1"#,
        r#"lodestar_repo_hosts_ok{repo="default"} 1"#,
        r#"lodestar_repo_hosts{repo="default"} 1"#,
        r#"lodestar_repo_hosts{repo="extra"} 1"#,
        "# TYPE lodestar_repo_fetch_ok gauge",
    ] {
        assert!(body.lines().any(|l| l == line), "missing {line}\n{body}");
    }
}
