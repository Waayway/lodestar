//! PR 6: the API, proto and routes become repo-aware (design 6.1, 6.2). Reuses
//! `tests/multi_repo.rs`'s fixture style (`repo_config`, `write_hosts`, `file_hosts`,
//! `origin_dir`) for building several repos, and `tests/api.rs`'s HTTP-serving style
//! (`dashboard_client`, axum::serve) to drive the routes.

mod support;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::http::StatusCode;
use lodestar_proto::PromoteChannels;
use lodestar_server::config::{
    AccessConfig, HostsSource, ManagedHost, OnlineSource, RepoConfig, ServerConfig,
};
use lodestar_server::db;
use lodestar_server::repos::Repos;
use lodestar_server::state::AppState;
use lodestar_server::tailscale::StaticOnline;
use serde_json::{Value, json};
use support::{Origin, agent_token_files};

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

/// Like `multi_repo.rs`'s `repo_config`: a repo entry with a push URL and the default
/// `unstable` -> `stable` promote pair.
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
        builds: Default::default(),
        metrics: None,
        nix_bin: "nix".into(),
        nix_sandbox_read_files: Vec::new(),
        agent_token_files: agent_token_files(
            state_dir,
            hosts.iter().map(|host| host.name.as_str()),
        ),
    }
}

struct Env {
    state: AppState,
    base: String,
    _dir: tempfile::TempDir,
}

/// A client that sends the header the dashboard sends (`X-Lodestar: 1`, CSRF guard).
fn dashboard_client() -> reqwest::Client {
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert("x-lodestar", reqwest::header::HeaderValue::from_static("1"));
    reqwest::Client::builder()
        .default_headers(headers)
        .build()
        .unwrap()
}

/// Serves `state` on the dashboard app (no access control), like `tests/api.rs`'s `env_build`
/// tail.
async fn serve(dir: tempfile::TempDir, state: AppState) -> Env {
    let app = lodestar_server::api::app(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap()
    });
    Env {
        state,
        base: format!("http://{addr}"),
        _dir: dir,
    }
}

/// One repo, named `default` (today's single-repo shape, built through `Repos::from_configs`
/// like a real start rather than `AppState::new`'s own `Repos::single`, so the gate's handling
/// of a genuinely-configured one-repo list is exercised too).
async fn one_repo_env(hosts: Vec<ManagedHost>) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let origin = Origin::new(&origin_dir(dir.path(), "default-origin"));
    origin.commit("one", "unstable");
    let hosts_path = write_hosts(&dir.path().join("hosts.json"), &hosts);
    let state_dir = dir.path().join("state");
    let configs = vec![repo_config(
        "default",
        origin.bare.to_str().unwrap(),
        file_hosts(&hosts_path),
    )];
    let repos = Repos::from_configs(&configs, &state_dir).await.unwrap();
    let app_config = config(&state_dir, &hosts);
    let connection = db::connect(&app_config.state_dir).await.unwrap();
    let mirror = repos.default_repo().mirror.clone();
    let online = Arc::new(StaticOnline::new(&Default::default()).unwrap());
    let mut state = AppState::new(Arc::new(app_config), connection, mirror, online, hosts).unwrap();
    state.repos = repos;
    serve(dir, state).await
}

/// Two repos, `default` and `extra`, each its own bare origin; `hosts` is split by the
/// caller into each repo's own host list.
async fn two_repo_env(default_hosts: Vec<ManagedHost>, extra_hosts: Vec<ManagedHost>) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let default_origin = Origin::new(&origin_dir(dir.path(), "default-origin"));
    default_origin.commit("default one", "unstable");
    let extra_origin = Origin::new(&origin_dir(dir.path(), "extra-origin"));
    extra_origin.commit("extra one", "unstable");
    let default_hosts_path = write_hosts(&dir.path().join("default-hosts.json"), &default_hosts);
    let extra_hosts_path = write_hosts(&dir.path().join("extra-hosts.json"), &extra_hosts);
    let state_dir = dir.path().join("state");
    let configs = vec![
        repo_config(
            "default",
            default_origin.bare.to_str().unwrap(),
            file_hosts(&default_hosts_path),
        ),
        repo_config(
            "extra",
            extra_origin.bare.to_str().unwrap(),
            file_hosts(&extra_hosts_path),
        ),
    ];
    let repos = Repos::from_configs(&configs, &state_dir).await.unwrap();
    let mut all_hosts = default_hosts;
    all_hosts.extend(extra_hosts);
    let app_config = config(&state_dir, &all_hosts);
    let connection = db::connect(&app_config.state_dir).await.unwrap();
    let mirror = repos.default_repo().mirror.clone();
    let online = Arc::new(StaticOnline::new(&Default::default()).unwrap());
    let mut state =
        AppState::new(Arc::new(app_config), connection, mirror, online, all_hosts).unwrap();
    state.repos = repos;
    serve(dir, state).await
}

#[tokio::test]
async fn old_channel_route_refuses_when_ambiguous() {
    let environment = two_repo_env(vec![host("ha", "stable")], vec![host("hb", "stable")]).await;
    let http = dashboard_client();

    let response = http
        .post(format!("{}/api/channels/stable/apply", environment.base))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body: Value = response.json().await.unwrap();
    let message = body["error"].as_str().unwrap();
    assert!(message.contains("stable"), "{message}");
    assert!(message.contains("default"), "{message}");
    assert!(message.contains("extra"), "{message}");
    assert!(
        message.contains("/api/repos/<repo>/channels/stable/apply"),
        "{message}"
    );
}

#[tokio::test]
async fn one_repo_keeps_working_unchanged() {
    let environment = one_repo_env(vec![host("H1", "unstable"), host("H2", "stable")]).await;
    let http = dashboard_client();

    let response = http
        .post(format!("{}/api/channels/unstable/apply", environment.base))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let body: Value = response.json().await.unwrap();
    let ids = body["apply_ids"].as_object().unwrap();
    assert_eq!(ids.len(), 1);
    assert!(ids.contains_key("H1"));

    let response = http
        .post(format!("{}/api/channels/nope/apply", environment.base))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let response = http
        .post(format!("{}/api/promote", environment.base))
        .json(&json!({ "commit": "0".repeat(40) }))
        .send()
        .await
        .unwrap();
    // No `repo` key in the body at all (old clients): still resolves to the one repo.
    assert_eq!(
        response.status(),
        StatusCode::CONFLICT,
        "{:?}",
        response.text().await
    );
}

#[tokio::test]
async fn promote_without_repo_needs_one_repo() {
    let environment = one_repo_env(vec![]).await;
    let http = dashboard_client();
    let head = environment
        .state
        .repos
        .default_repo()
        .mirror
        .head("unstable")
        .await
        .unwrap();

    let response = http
        .post(format!("{}/api/promote", environment.base))
        .json(&json!({ "commit": head }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{:?}",
        response.text().await
    );
    assert_eq!(
        environment
            .state
            .repos
            .default_repo()
            .mirror
            .head("stable")
            .await,
        Some(head)
    );
}

/// The commit is only in `default`'s history. Without `repo`, the commit scan (kept as the
/// fallback) finds it there and promote succeeds; naming `extra` explicitly must not fall back
/// to that scan (which would "helpfully" find it in `default` instead) - it has to fail on
/// `extra`'s own mirror not having the commit. This is red against today's code, which has no
/// `repo` field at all: an unknown JSON key is ignored, so both calls would take the same old
/// commit-scan path and the first (wrongly) succeed.
#[tokio::test]
async fn explicit_repo_wins_over_the_commit_scan() {
    let environment = two_repo_env(vec![], vec![]).await;
    let http = dashboard_client();
    let default_head = environment
        .state
        .repos
        .default_repo()
        .mirror
        .head("unstable")
        .await
        .unwrap();

    let response = http
        .post(format!("{}/api/promote", environment.base))
        .json(&json!({ "commit": default_head, "repo": "extra" }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::CONFLICT,
        "explicit repo must not fall back to the scan: {:?}",
        response.text().await
    );
    assert_eq!(
        environment
            .state
            .repos
            .get("extra")
            .unwrap()
            .mirror
            .head("stable")
            .await,
        None,
        "extra must not have been touched"
    );

    let response = http
        .post(format!("{}/api/promote", environment.base))
        .json(&json!({ "commit": default_head, "repo": "default" }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{:?}",
        response.text().await
    );
    assert_eq!(
        environment
            .state
            .repos
            .default_repo()
            .mirror
            .head("stable")
            .await,
        Some(default_head)
    );

    let audit = db::recent_audit(&environment.state.db, 100).await.unwrap();
    let promoted = audit.iter().find(|event| event.kind == "promote").unwrap();
    assert_eq!(promoted.details["repo"], "default");
}

#[tokio::test]
async fn unknown_repo_is_404() {
    let environment = one_repo_env(vec![]).await;
    let http = dashboard_client();

    let response = http
        .post(format!(
            "{}/api/repos/nope/channels/stable/apply",
            environment.base
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body, json!({ "error": "unknown repo nope" }));

    let response = http
        .post(format!("{}/api/repos/nope/promote", environment.base))
        .json(&json!({ "commit": "0".repeat(40) }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body, json!({ "error": "unknown repo nope" }));

    let response = http
        .post(format!("{}/api/promote", environment.base))
        .json(&json!({ "commit": "0".repeat(40), "repo": "nope" }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body, json!({ "error": "unknown repo nope" }));
}

#[tokio::test]
async fn snapshot_carries_repos_and_per_view_repo() {
    let environment =
        two_repo_env(vec![host("ha", "unstable")], vec![host("hb", "unstable")]).await;
    let http = dashboard_client();

    let snapshot: Value = http
        .get(format!("{}/api/snapshot", environment.base))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let repos = snapshot["repos"].as_array().unwrap();
    let mut names: Vec<&str> = repos
        .iter()
        .map(|repo| repo["name"].as_str().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["default", "extra"]);

    let host_repo = |name: &str| -> String {
        snapshot["hosts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|host| host["name"] == name)
            .unwrap()["repo"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(host_repo("ha"), "default");
    assert_eq!(host_repo("hb"), "extra");

    for channel in snapshot["channels"].as_array().unwrap() {
        let repo = channel["repo"].as_str().unwrap();
        assert!(repo == "default" || repo == "extra", "{channel}");
    }
}

#[tokio::test]
async fn channel_head_is_read_from_the_channels_own_repo() {
    let dir = tempfile::tempdir().unwrap();
    let default_origin = Origin::new(&origin_dir(dir.path(), "default-origin"));
    let extra_origin = Origin::new(&origin_dir(dir.path(), "extra-origin"));
    let default_head = default_origin.commit("default stable", "stable");
    let extra_head = extra_origin.commit("extra stable", "stable");
    let default_hosts = vec![host("ha", "stable")];
    let extra_hosts = vec![host("hb", "stable")];
    let default_hosts_path = write_hosts(&dir.path().join("default-hosts.json"), &default_hosts);
    let extra_hosts_path = write_hosts(&dir.path().join("extra-hosts.json"), &extra_hosts);
    let state_dir = dir.path().join("state");
    let configs = vec![
        repo_config(
            "default",
            default_origin.bare.to_str().unwrap(),
            file_hosts(&default_hosts_path),
        ),
        repo_config(
            "extra",
            extra_origin.bare.to_str().unwrap(),
            file_hosts(&extra_hosts_path),
        ),
    ];
    let repos = Repos::from_configs(&configs, &state_dir).await.unwrap();
    let mut all_hosts = default_hosts;
    all_hosts.extend(extra_hosts);
    let app_config = config(&state_dir, &all_hosts);
    let connection = db::connect(&app_config.state_dir).await.unwrap();
    let mirror = repos.default_repo().mirror.clone();
    let online = Arc::new(StaticOnline::new(&Default::default()).unwrap());
    let mut state =
        AppState::new(Arc::new(app_config), connection, mirror, online, all_hosts).unwrap();
    state.repos = repos;
    let environment = serve(dir, state).await;
    let http = dashboard_client();

    let snapshot: Value = http
        .get(format!("{}/api/snapshot", environment.base))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let channels = snapshot["channels"].as_array().unwrap();
    let stables: Vec<&Value> = channels
        .iter()
        .filter(|channel| channel["name"] == "stable")
        .collect();
    assert_eq!(stables.len(), 2, "{channels:?}");
    for channel in stables {
        let repo = channel["repo"].as_str().unwrap();
        let expected_head = if repo == "default" {
            &default_head
        } else {
            &extra_head
        };
        assert_eq!(
            channel["head"].as_str().unwrap(),
            expected_head,
            "{channel}"
        );
    }
}
