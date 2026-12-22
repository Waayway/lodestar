//! Several repos (design 2, 4.6/D3, 5): each with its own mirror and host list, fetched and
//! resolved independently. Slice A of PR 5 (design section 8, split at the brief's request);
//! slice B adds `ChannelKey` to the gate, index, prebuild, promote, re-send and retry.

mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use lodestar_proto::{AgentStatus, CheckoutStatus};
use lodestar_server::config::{
    AccessConfig, HostsSource, ManagedHost, OnlineSource, RepoConfig, ServerConfig,
};
use lodestar_server::db;
use lodestar_server::poller::fetch_all_repos;
use lodestar_server::repos::{Repos, load_all_hosts};
use lodestar_server::state::{AppState, host_view};
use lodestar_server::tailscale::StaticOnline;
use support::{Origin, agent_token_files, git};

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

fn repo_config(name: &str, url: &str, hosts: HostsSource) -> RepoConfig {
    RepoConfig {
        name: name.into(),
        url: url.into(),
        push_url: None,
        deploy_key_file: None,
        fetch_token_file: None,
        promote: None,
        hosts,
    }
}

/// A new, empty directory to put one repo's bare origin and work clone in (so two origins in
/// one test never share a directory).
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

/// `AppState` with `repos` installed as the repo set (`AppState::new`'s own single-repo
/// default is overwritten), like `server::start` does.
async fn build_state(root: &Path, repos: Repos, hosts: Vec<ManagedHost>) -> AppState {
    let config = config(&root.join("state"), &hosts);
    let connection = db::connect(&config.state_dir).await.unwrap();
    let mirror = repos.default_repo().mirror.clone();
    let online = Arc::new(StaticOnline::new(&Default::default()).unwrap());
    let mut state = AppState::new(Arc::new(config), connection, mirror, online, hosts).unwrap();
    state.repos = repos;
    state
}

fn status(running: &str) -> AgentStatus {
    AgentStatus {
        host: "h".into(),
        os: "nixos".into(),
        agent_version: "0.1.0".into(),
        running: running.into(),
        checkout: CheckoutStatus {
            branch: Some("unstable".into()),
            head: Some(running.into()),
            dirty: false,
            untracked: 0,
            ahead: Some(0),
            last_fetch_at: None,
            flake_path: None,
        },
        apply: None,
        versions: Default::default(),
    }
}

/// Two bare repos, in config order, each at its D5 mirror path: `default` keeps today's
/// `mirror.git`, another repo gets `mirrors/<name>.git`.
#[tokio::test]
async fn repos_open_at_their_d5_mirror_paths_in_config_order() {
    let dir = tempfile::tempdir().unwrap();
    let default_origin = Origin::new(&origin_dir(dir.path(), "default-origin"));
    default_origin.commit("one", "unstable");
    let extra_origin = Origin::new(&origin_dir(dir.path(), "extra-origin"));
    extra_origin.commit("two", "unstable");
    let hosts_path = write_hosts(&dir.path().join("hosts.json"), &[]);
    let state_dir = dir.path().join("state");

    let configs = vec![
        repo_config(
            "default",
            default_origin.bare.to_str().unwrap(),
            file_hosts(&hosts_path),
        ),
        repo_config(
            "extra",
            extra_origin.bare.to_str().unwrap(),
            file_hosts(&hosts_path),
        ),
    ];
    let repos = Repos::from_configs(&configs, &state_dir).await.unwrap();

    let names: Vec<&str> = repos.iter().map(|repo| repo.name.as_str()).collect();
    assert_eq!(names, ["default", "extra"]);
    assert!(state_dir.join("mirror.git/HEAD").exists());
    assert!(state_dir.join("mirrors/extra.git/HEAD").exists());
}

/// `{kind: flake}` is runtime host discovery (PR 7): a repo has no hosts until the first
/// evaluation (which needs a mirror and a commit, not just this config), not an error.
#[tokio::test]
async fn a_flake_hosts_source_has_no_hosts_before_the_first_eval() {
    let config = repo_config(
        "default",
        "unused",
        HostsSource::Flake {
            attr: "lodestar.hosts".into(),
        },
    );
    let hosts = load_all_hosts(&[config]).unwrap();
    assert!(hosts.is_empty(), "{hosts:?}");
}

/// `load_all_hosts` merges every repo's host list, in config order.
#[tokio::test]
async fn load_all_hosts_merges_every_repos_hosts_in_config_order() {
    let dir = tempfile::tempdir().unwrap();
    let a_hosts = write_hosts(&dir.path().join("a-hosts.json"), &[host("a1", "unstable")]);
    let b_hosts = write_hosts(&dir.path().join("b-hosts.json"), &[host("b1", "unstable")]);
    let configs = vec![
        repo_config("default", "unused", file_hosts(&a_hosts)),
        repo_config("extra", "unused", file_hosts(&b_hosts)),
    ];

    let hosts = load_all_hosts(&configs).unwrap();

    let names: Vec<&str> = hosts.iter().map(|host| host.name.as_str()).collect();
    assert_eq!(names, ["a1", "b1"]);
}

/// A failing fetch of one repo is logged and does not stop another repo's fetch (design 5).
#[tokio::test]
async fn a_repo_failing_to_fetch_leaves_the_others_fetch_done() {
    let dir = tempfile::tempdir().unwrap();
    let ok_origin = Origin::new(&origin_dir(dir.path(), "ok-origin"));
    ok_origin.commit("one", "unstable");
    let hosts_path = write_hosts(&dir.path().join("hosts.json"), &[]);
    let bad_url = dir.path().join("does-not-exist.git");
    let state_dir = dir.path().join("state");

    let configs = vec![
        repo_config(
            "default",
            ok_origin.bare.to_str().unwrap(),
            file_hosts(&hosts_path),
        ),
        repo_config("extra", bad_url.to_str().unwrap(), file_hosts(&hosts_path)),
    ];
    let repos = Repos::from_configs(&configs, &state_dir).await.unwrap();
    let state = build_state(dir.path(), repos, vec![]).await;

    let second_commit = ok_origin.commit("two", "unstable");
    fetch_all_repos(&state).await;

    assert_eq!(
        state.repos.default_repo().mirror.head("unstable").await,
        Some(second_commit)
    );
}

/// `host_view`'s `behind` reads the mirror of the host's own repo, not always the first one.
#[tokio::test]
async fn behind_is_read_from_the_hosts_own_repo() {
    let dir = tempfile::tempdir().unwrap();
    let default_origin = Origin::new(&origin_dir(dir.path(), "default-origin"));
    let running = default_origin.commit("base", "unstable");
    default_origin.commit("ahead", "unstable");
    // No commits at all: "unstable" does not exist in this mirror.
    let extra_origin = Origin::new(&origin_dir(dir.path(), "extra-origin"));

    let h1_hosts = write_hosts(&dir.path().join("h1-hosts.json"), &[host("h1", "unstable")]);
    let empty_hosts = write_hosts(&dir.path().join("empty-hosts.json"), &[]);
    let state_dir = dir.path().join("state");

    let configs = vec![
        repo_config(
            "default",
            default_origin.bare.to_str().unwrap(),
            file_hosts(&h1_hosts),
        ),
        repo_config(
            "extra",
            extra_origin.bare.to_str().unwrap(),
            file_hosts(&empty_hosts),
        ),
    ];
    let repos = Repos::from_configs(&configs, &state_dir).await.unwrap();
    let state = build_state(dir.path(), repos, vec![host("h1", "unstable")]).await;
    db::save_status(&state.db, "h1", &status(&running), 0)
        .await
        .unwrap();

    let view = host_view(&state, &host("h1", "unstable")).await;

    // One commit separates `running` from `unstable`'s head in "default"'s mirror; if this
    // wrongly read "extra"'s mirror (which does not have `running` at all) it would be `None`.
    assert_eq!(view.behind, Some(1));
}

/// A host two repos list belongs to the repo whose mirror holds its running commit (design
/// 4.6/D3).
#[tokio::test]
async fn a_host_in_two_repos_follows_its_running_commit() {
    let dir = tempfile::tempdir().unwrap();
    let default_origin = Origin::new(&origin_dir(dir.path(), "default-origin"));
    default_origin.commit("default-one", "unstable");
    let extra_origin = Origin::new(&origin_dir(dir.path(), "extra-origin"));
    let extra_commit = extra_origin.commit("extra-one", "unstable");

    let shared_hosts = write_hosts(
        &dir.path().join("shared-hosts.json"),
        &[host("shared", "unstable")],
    );
    let state_dir = dir.path().join("state");

    let configs = vec![
        repo_config(
            "default",
            default_origin.bare.to_str().unwrap(),
            file_hosts(&shared_hosts),
        ),
        repo_config(
            "extra",
            extra_origin.bare.to_str().unwrap(),
            file_hosts(&shared_hosts),
        ),
    ];
    let repos = Repos::from_configs(&configs, &state_dir).await.unwrap();
    let state = build_state(dir.path(), repos, vec![host("shared", "unstable")]).await;
    db::save_status(&state.db, "shared", &status(&extra_commit), 0)
        .await
        .unwrap();

    let view = host_view(&state, &host("shared", "unstable")).await;

    // `extra_commit` only exists in "extra"'s mirror: `behind` resolving to `Some` (here 0,
    // running is the head) proves the host resolved to "extra", not "default" (the first repo
    // in config order, which it would fall back to without the running-commit check).
    assert_eq!(view.behind, Some(0));
}

/// `clear_stale_work_all` prunes stale worktrees in every repo's mirror, not just the first.
#[tokio::test]
async fn clear_stale_work_all_prunes_every_repos_worktrees() {
    let dir = tempfile::tempdir().unwrap();
    let default_origin = Origin::new(&origin_dir(dir.path(), "default-origin"));
    let default_commit = default_origin.commit("one", "unstable");
    let extra_origin = Origin::new(&origin_dir(dir.path(), "extra-origin"));
    let extra_commit = extra_origin.commit("two", "unstable");
    let hosts_path = write_hosts(&dir.path().join("hosts.json"), &[]);
    let state_dir = dir.path().join("state");

    let configs = vec![
        repo_config(
            "default",
            default_origin.bare.to_str().unwrap(),
            file_hosts(&hosts_path),
        ),
        repo_config(
            "extra",
            extra_origin.bare.to_str().unwrap(),
            file_hosts(&hosts_path),
        ),
    ];
    let repos = Repos::from_configs(&configs, &state_dir).await.unwrap();
    let default_work = state_dir.join("builds/work").join(&default_commit);
    let extra_work = state_dir.join("builds/work").join(&extra_commit);
    repos
        .default_repo()
        .mirror
        .worktree_at(&default_commit, &default_work)
        .await
        .unwrap();
    repos
        .get("extra")
        .unwrap()
        .mirror
        .worktree_at(&extra_commit, &extra_work)
        .await
        .unwrap();
    let state = build_state(dir.path(), repos, vec![]).await;

    state.builds.clear_stale_work_all(&state.repos).await;

    assert!(!default_work.exists());
    assert!(!extra_work.exists());
    let default_mirror = state_dir.join("mirror.git");
    let extra_mirror = state_dir.join("mirrors/extra.git");
    assert!(!git(&default_mirror, &["worktree", "list", "--porcelain"]).contains(&default_commit));
    assert!(!git(&extra_mirror, &["worktree", "list", "--porcelain"]).contains(&extra_commit));
}
