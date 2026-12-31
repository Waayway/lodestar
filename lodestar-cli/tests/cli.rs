//! Runs the CLI library against the real server in demo mode.

use lodestar_cli::{BuildAction, Client, Command, run};
use lodestar_server::demo::{self, DemoHandle};
use std::time::Duration;

async fn start() -> (DemoHandle, Client) {
    let demo_handle = demo::start("127.0.0.1:0".parse().unwrap(), 20.0)
        .await
        .unwrap();
    let mut client = Client::new(&format!("http://{}", demo_handle.addr));
    client.poll = Duration::from_millis(100);
    (demo_handle, client)
}

async fn go(client: &Client, command: Command) -> (i32, String) {
    let mut out = Vec::new();
    let code = run(client, command, &mut out).await.unwrap();
    (code, String::from_utf8(out).unwrap())
}

fn rebuild(host: &str, wait: bool) -> Command {
    Command::Rebuild {
        host: Some(host.into()),
        channel: None,
        repo: None,
        wait,
        timeout: 30,
    }
}

#[tokio::test]
async fn status_lists_seven_hosts() {
    let (_demo_handle, client) = start().await;
    let (code, out) = go(&client, Command::Status).await;
    assert_eq!(code, 0);
    assert_eq!(out.lines().count(), 8, "{out}"); // header + 7
    assert!(out.contains("desktop") && out.contains("laptop-1"), "{out}");
}

/// The exact table `lodestar status` prints right after the demo starts, before any poll
/// reaches a host: every host still reads `agent-down` or `offline`, and `running`/`behind`/
/// `last apply` are all `-`, so nothing here depends on a commit hash or elapsed time.
#[tokio::test]
async fn status_output_is_pinned() {
    let (_demo_handle, client) = start().await;
    let (code, out) = go(&client, Command::Status).await;
    assert_eq!(code, 0);
    assert_eq!(
        out,
        concat!(
            "HOST         OS      CHANNEL   ONLINE      RUNNING  BEHIND  LAST APPLY\n",
            "laptop-1     darwin  unstable  agent-down  -        -       -\n",
            "laptop-2     darwin  unstable  offline     -        -       -\n",
            "desktop      linux   unstable  agent-down  -        -       -\n",
            "workstation  linux   unstable  agent-down  -        -       -\n",
            "server-1     linux   stable    agent-down  -        -       -\n",
            "vpn          linux   stable    agent-down  -        -       -\n",
            "media        linux   stable    agent-down  -        -       -\n",
        ),
        "{out}"
    );
}

#[tokio::test]
async fn rebuild_desktop_wait_succeeds() {
    let (_demo_handle, client) = start().await;
    // Wait until the agent has been polled so the apply reaches it.
    tokio::time::sleep(Duration::from_secs(1)).await;
    let (code, out) = go(&client, rebuild("desktop", true)).await;
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("apply_id") && out.contains("desktop: ok"),
        "{out}"
    );
}

#[tokio::test]
async fn rebuild_laptop_1_wait_reports_skipped_dirty() {
    let (_demo_handle, client) = start().await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let (code, out) = go(&client, rebuild("laptop-1", true)).await;
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("skipped (dirty)"), "{out}");
}

#[tokio::test]
async fn posts_carry_x_lodestar_and_errors_are_clear() {
    let (_demo_handle, client) = start().await;
    // The demo server rejects a POST without X-Lodestar, so success proves the header is sent.
    let (code, _) = go(&client, rebuild("desktop", false)).await;
    assert_eq!(code, 0);
    let error = run(&client, rebuild("nope", false), &mut Vec::new())
        .await
        .unwrap_err();
    assert!(format!("{error:#}").contains("404"), "{error:#}");
    let dead = Client::new("http://127.0.0.1:1");
    let error = run(&dead, Command::Status, &mut Vec::new())
        .await
        .unwrap_err();
    assert!(format!("{error:#}").contains("cannot reach"), "{error:#}");
}

#[test]
fn server_from_config_file() {
    use lodestar_cli::server_from_config;
    assert_eq!(
        server_from_config("# lodestar\nserver = \"http://manager:8080\"\n").as_deref(),
        Some("http://manager:8080")
    );
    assert_eq!(
        server_from_config("server='manager:8080' # x").as_deref(),
        Some("manager:8080")
    );
    assert_eq!(server_from_config("[other]\nserver = \"x\""), None);
    assert_eq!(server_from_config("servers = \"x\""), None);
    assert_eq!(server_from_config(""), None);
}

#[test]
fn explicit_server_wins() {
    assert_eq!(
        lodestar_cli::resolve_server(Some("http://a:1".into())).unwrap(),
        "http://a:1"
    );
}

#[tokio::test]
async fn promote_reports_the_configured_pair() {
    let (_demo_handle, client) = start().await;
    let (code, out) = go(
        &client,
        Command::Promote {
            repo: None,
            yes: false,
        },
    )
    .await;
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("unstable -> stable"), "{out}");
    assert!(out.contains("move stable"), "{out}");
}

/// Starts a slow demo (applies take seconds) and `rebuild desktop --wait` in the background,
/// and returns once the apply is running on the agent.
async fn waiting_rebuild(
    timeout: u64,
) -> (
    DemoHandle,
    tokio::task::JoinHandle<(anyhow::Result<i32>, String)>,
) {
    let demo_handle = demo::start("127.0.0.1:0".parse().unwrap(), 2.0)
        .await
        .unwrap();
    let mut client = Client::new(&format!("http://{}", demo_handle.addr));
    client.poll = Duration::from_millis(100);
    client.retry = (Duration::from_millis(200), Duration::from_millis(500));
    let probe = Client::new(&format!("http://{}", demo_handle.addr));
    // The first poll must have reached the agent, or the apply only starts on a re-send.
    wait_until(&probe, |host| host.checkout.is_some()).await;
    let wait = tokio::spawn(async move {
        let mut out = Vec::new();
        let command = Command::Rebuild {
            host: Some("desktop".into()),
            channel: None,
            repo: None,
            wait: true,
            timeout,
        };
        let result = run(&client, command, &mut out).await;
        (result, String::from_utf8(out).unwrap())
    });
    wait_until(&probe, |host| {
        host.last_apply
            .as_ref()
            .is_some_and(|apply| apply.state == lodestar_proto::ApplyState::Running)
    })
    .await;
    assert!(!wait.is_finished(), "the CLI returned before the apply ran");
    (demo_handle, wait)
}

/// Polls the snapshot until `desktop` satisfies `ok` (at most 20 s).
async fn wait_until(client: &Client, ok: impl Fn(&lodestar_proto::HostView) -> bool) {
    for _ in 0..200 {
        let snapshot = client.snapshot().await.unwrap();
        if snapshot
            .hosts
            .iter()
            .any(|host| host.name == "desktop" && ok(host))
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("desktop never reached the expected state");
}

/// `rebuild --wait` survives a restart of the server mid-wait (the apply switched the host
/// that runs it): it retries quietly and still reports the final result.
#[tokio::test]
async fn rebuild_wait_survives_a_server_restart() {
    let (mut demo_handle, wait) = waiting_rebuild(60).await;
    demo_handle
        .restart(Duration::from_millis(1500))
        .await
        .unwrap();
    let (result, out) = wait.await.unwrap();
    assert_eq!(result.unwrap(), 0, "{out}");
    assert!(out.contains("desktop: ok"), "{out}");
    assert_eq!(out.matches("server restarting").count(), 1, "{out}");
}

/// Replaces the stopped demo server with one that answers every request with `status`
/// and `body`.
async fn impostor(addr: std::net::SocketAddr, status: u16, body: &'static str) {
    let app = axum::Router::new()
        .fallback(move || async move { (axum::http::StatusCode::from_u16(status).unwrap(), body) });
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
}

/// During the wait, an answer the server decided on (403, or a body that is not the
/// expected JSON) ends the wait at once instead of being retried until the timeout.
#[tokio::test]
async fn rebuild_wait_stops_on_a_non_transient_error() {
    for (status, body, expect) in [
        (403, r#"{"error":"forbidden"}"#, "not allowed"),
        (200, "not json", "decoding response"),
    ] {
        let (mut demo_handle, wait) = waiting_rebuild(60).await;
        demo_handle.stop_server().await;
        impostor(demo_handle.addr, status, body).await;
        let started = std::time::Instant::now();
        let (result, out) = tokio::time::timeout(Duration::from_secs(10), wait)
            .await
            .expect("the wait did not stop")
            .unwrap();
        let error = result.expect_err(&out);
        assert!(format!("{error:#}").contains(expect), "{error:#}");
        assert!(!lodestar_cli::is_transient(&error), "{error:#}");
        assert!(!out.contains("server restarting"), "{out}");
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}

/// The wait never outlasts --timeout, even when the server accepts a request and never
/// answers it (the client's own request timeout is a minute).
#[tokio::test]
async fn rebuild_wait_respects_the_timeout_with_a_hanging_server() {
    let (mut demo_handle, wait) = waiting_rebuild(5).await;
    demo_handle.stop_server().await;
    let listener = tokio::net::TcpListener::bind(demo_handle.addr)
        .await
        .unwrap();
    let app = axum::Router::new().fallback(|| async {
        tokio::time::sleep(Duration::from_secs(300)).await;
        ""
    });
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let (result, out) = tokio::time::timeout(Duration::from_secs(10), wait)
        .await
        .expect("the wait overshot --timeout")
        .unwrap();
    assert_eq!(result.unwrap(), 1, "{out}");
    assert!(out.contains("timed out waiting for: desktop"), "{out}");
}

#[test]
fn transient_errors() {
    use lodestar_cli::{RequestError, is_transient};
    let transient = |error: RequestError| is_transient(&anyhow::Error::new(error));
    assert!(transient(RequestError::Unreachable("refused".into())));
    assert!(transient(RequestError::Status(503, String::new())));
    assert!(!transient(RequestError::Status(403, String::new())));
    assert!(!transient(RequestError::Status(404, String::new())));
    assert!(!is_transient(&anyhow::anyhow!("decoding response")));
}

/// A server that answers `GET /api/updates` with the next of `views` (the last one repeats)
/// and `POST /api/updates/run` with 202. Returns its client and the number of POSTs seen.
async fn updates_server(
    views: Vec<lodestar_proto::UpdatesView>,
) -> (Client, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (gets, posts) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (get_count, post_count) = (gets.clone(), posts.clone());
    let app = axum::Router::new().route(
        "/api/updates",
        axum::routing::get(move || {
            let index = get_count
                .fetch_add(1, Ordering::SeqCst)
                .min(views.len() - 1);
            let view = views[index].clone();
            async move { axum::Json(view) }
        }),
    );
    let app = app.route(
        "/api/updates/run",
        axum::routing::post(move || {
            post_count.fetch_add(1, Ordering::SeqCst);
            async {
                (
                    axum::http::StatusCode::ACCEPTED,
                    axum::Json(serde_json::json!({})),
                )
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut client = Client::new(&format!("http://{addr}"));
    client.poll = Duration::from_millis(50);
    (client, posts)
}

fn updates_view(running: bool, result: &str) -> lodestar_proto::UpdatesView {
    use lodestar_proto::{InputView, SoftwareView, UpdateRunView, VersionChangeView};
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    lodestar_proto::UpdatesView {
        software: vec![SoftwareView {
            name: "tailscale".into(),
            input: "nixpkgs".into(),
            latest: Some("1.98.10".into()),
            checked_at: Some(now),
            error: None,
        }],
        inputs: vec![InputView {
            name: "nixpkgs".into(),
            last: Some(UpdateRunView {
                finished_at: now - 2 * 3600,
                result: result.into(),
                commit: None,
                changes: vec![VersionChangeView {
                    software: "tailscale".into(),
                    from: "1.98.8".into(),
                    to: "1.98.10".into(),
                }],
                host: None,
            }),
        }],
        running,
    }
}

#[tokio::test]
async fn updates_prints_a_table() {
    let (client, _) = updates_server(vec![updates_view(false, "pushed")]).await;
    let (code, out) = go(&client, Command::Updates { action: None }).await;
    assert_eq!(code, 0, "{out}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines[0].split_whitespace().collect::<Vec<_>>(),
        ["SOFTWARE", "LATEST", "INPUT", "LAST", "RESULT", "AGE"]
    );
    assert_eq!(
        lines[1].split_whitespace().collect::<Vec<_>>(),
        ["tailscale", "1.98.10", "nixpkgs", "pushed", "2h"],
        "{out}"
    );
}

#[tokio::test]
async fn updates_run_wait_polls_until_done() {
    use lodestar_cli::UpdatesAction;
    let action = Some(UpdatesAction::Run {
        wait: true,
        timeout: 30,
    });
    let (client, posts) = updates_server(vec![
        updates_view(true, "pushed"),
        updates_view(false, "pushed"),
    ])
    .await;
    let (code, out) = go(&client, Command::Updates { action }).await;
    assert_eq!(code, 0, "{out}");
    assert_eq!(posts.load(std::sync::atomic::Ordering::SeqCst), 1);

    let action = Some(UpdatesAction::Run {
        wait: true,
        timeout: 30,
    });
    let (client, _) = updates_server(vec![
        updates_view(true, "pushed"),
        updates_view(false, "build-failed"),
    ])
    .await;
    let (code, out) = go(&client, Command::Updates { action }).await;
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("build-failed"), "{out}");
}

#[tokio::test]
async fn updates_run_without_wait_returns_at_once() {
    use lodestar_cli::UpdatesAction;
    let (client, posts) = updates_server(vec![updates_view(true, "pushed")]).await;
    let action = Some(UpdatesAction::Run {
        wait: false,
        timeout: 30,
    });
    let (code, _) = go(&client, Command::Updates { action }).await;
    assert_eq!(code, 0);
    assert_eq!(posts.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn updates_run_waits_two_hours_by_default() {
    use clap::{CommandFactory, Parser};
    let cli = lodestar_cli::Cli::try_parse_from(["lodestar", "updates", "run", "--wait"]).unwrap();
    match cli.command {
        Command::Updates {
            action: Some(lodestar_cli::UpdatesAction::Run { wait, timeout }),
        } => {
            assert!(wait);
            assert_eq!(timeout, 7200);
        }
        _ => panic!("expected updates run"),
    }
    let mut command = lodestar_cli::Cli::command();
    let help = command
        .find_subcommand_mut("updates")
        .unwrap()
        .find_subcommand_mut("run")
        .unwrap()
        .render_long_help()
        .to_string();
    assert!(help.contains("[default: 7200]"), "{help}");
    assert!(help.contains("builds can take"), "{help}");
}

fn channel_view(
    name: &str,
    build: Option<lodestar_proto::ChannelBuildView>,
) -> lodestar_proto::ChannelView {
    lodestar_proto::ChannelView {
        name: name.into(),
        repo: Some("default".into()),
        head: Some("abcdef0123456789abcdef0123456789abcdef01".into()),
        head_subject: Some("subject".into()),
        build,
    }
}

/// A server with `GET /api/builds` and `POST /api/builds/{commit}/retry` (answering `retry`).
/// Returns its client and the commits retried.
async fn builds_server(
    channels: Vec<lodestar_proto::ChannelView>,
    retry: (u16, serde_json::Value),
) -> (Client, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::sync::{Arc, Mutex};
    let retried = Arc::new(Mutex::new(Vec::new()));
    let seen = retried.clone();
    let app = axum::Router::new()
        .route(
            "/api/builds",
            axum::routing::get(move || {
                let channels = channels.clone();
                async move { axum::Json(channels) }
            }),
        )
        .route(
            "/api/builds/{commit}/retry",
            axum::routing::post(
                move |axum::extract::Path(commit): axum::extract::Path<String>| {
                    seen.lock().unwrap().push(commit);
                    let (status, body) = retry.clone();
                    async move {
                        (
                            axum::http::StatusCode::from_u16(status).unwrap(),
                            axum::Json(body),
                        )
                    }
                },
            ),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (Client::new(&format!("http://{addr}")), retried)
}

#[tokio::test]
async fn build_status_prints_a_table() {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let (client, _) = builds_server(
        vec![
            channel_view(
                "stable",
                Some(lodestar_proto::ChannelBuildView {
                    commit: "abcdef0123456789abcdef0123456789abcdef01".into(),
                    state: "failed".into(),
                    failed_hosts: vec!["manager".into(), "prod".into()],
                    finished_at: Some(now - 2 * 3600),
                }),
            ),
            channel_view("unstable", None),
        ],
        (200, serde_json::json!({})),
    )
    .await;
    let (code, out) = go(
        &client,
        Command::Build {
            action: BuildAction::Status,
        },
    )
    .await;
    assert_eq!(code, 0, "{out}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines[0].split_whitespace().collect::<Vec<_>>(),
        ["CHANNEL", "COMMIT", "STATE", "FAILED", "HOSTS", "AGE"]
    );
    assert_eq!(
        lines[1].split_whitespace().collect::<Vec<_>>(),
        ["stable", "abcdef0", "failed", "manager,", "prod", "2h"],
        "{out}"
    );
    assert_eq!(
        lines[2].split_whitespace().collect::<Vec<_>>(),
        ["unstable", "abcdef0", "-", "-", "-"],
        "{out}"
    );
}

/// `build status` gains the same REPO column as `status`, gated the same way (design 6.3), but
/// reads it off the channels themselves (`/api/builds` already returns them) rather than a
/// separate `/api/snapshot` call.
#[tokio::test]
async fn build_status_has_repo_column_with_several_repos() {
    let (client, _) = builds_server(
        vec![
            channel_view_for("unstable", "servers", None, None),
            channel_view_for("unstable", "workstations", None, None),
        ],
        (200, serde_json::json!({})),
    )
    .await;
    let (code, out) = go(
        &client,
        Command::Build {
            action: BuildAction::Status,
        },
    )
    .await;
    assert_eq!(code, 0, "{out}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines[0].split_whitespace().collect::<Vec<_>>(),
        [
            "CHANNEL", "REPO", "COMMIT", "STATE", "FAILED", "HOSTS", "AGE"
        ]
    );
    assert!(
        lines[1].starts_with("unstable") && lines[1].contains("servers"),
        "{out}"
    );
    assert!(
        lines[2].starts_with("unstable") && lines[2].contains("workstations"),
        "{out}"
    );
}

#[tokio::test]
async fn build_retry_reports_the_hosts() {
    let commit = "a".repeat(40);
    let (client, retried) = builds_server(
        Vec::new(),
        (200, serde_json::json!({ "retried": ["prod"] })),
    )
    .await;
    let (code, out) = go(
        &client,
        Command::Build {
            action: BuildAction::Retry {
                commit: commit.clone(),
            },
        },
    )
    .await;
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("retrying prod"), "{out}");
    assert_eq!(*retried.lock().unwrap(), vec![commit]);
}

#[tokio::test]
async fn build_retry_of_an_unknown_commit_fails() {
    let (client, _) = builds_server(
        Vec::new(),
        (
            404,
            serde_json::json!({ "error": "no build result for that commit" }),
        ),
    )
    .await;
    let mut out = Vec::new();
    let result = run(
        &client,
        Command::Build {
            action: BuildAction::Retry {
                commit: "b".repeat(40),
            },
        },
        &mut out,
    )
    .await;
    assert!(result.is_err());
}

/// A server whose applies answer after `delay`, with `GET /api/snapshot` (host H1 on `main`)
/// and `GET /api/builds` answering `channels`.
async fn slow_apply_server(channels: Vec<lodestar_proto::ChannelView>, delay: Duration) -> Client {
    let snapshot = lodestar_proto::Snapshot {
        hosts: vec![
            serde_json::from_value(serde_json::json!({
                "name": "H1", "os": "nixos", "channel": "main", "online": "on",
                "last_seen": null, "running": null, "running_dirty": false, "behind": null,
                "checkout": null, "last_apply": null, "desired_apply_id": null,
                "last_activation": null, "versions": {}
            }))
            .unwrap(),
        ],
        channels: channels.clone(),
        repos: Vec::new(),
        promote_candidate: None,
        promote: None,
        viewer: "alice".into(),
        demo: false,
        services: Vec::new(),
    };
    let apply = move || async move {
        tokio::time::sleep(delay).await;
        axum::Json(serde_json::json!({
            "apply_id": "a1", "agent_status": "202",
            "apply_ids": { "H1": "a1" }, "agent_status_by_host": {}
        }))
    };
    let app = axum::Router::new()
        .route(
            "/api/snapshot",
            axum::routing::get(move || {
                let snapshot = snapshot.clone();
                async move { axum::Json(snapshot) }
            }),
        )
        .route(
            "/api/builds",
            axum::routing::get(move || {
                let channels = channels.clone();
                async move { axum::Json(channels) }
            }),
        )
        .route("/api/hosts/{host}/apply", axum::routing::post(apply))
        .route("/api/channels/{channel}/apply", axum::routing::post(apply));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut client = Client::new(&format!("http://{addr}"));
    client.request_timeout = Duration::from_millis(200);
    client
}

fn rebuild_channel(channel: &str) -> Command {
    rebuild_channel_repo(channel, None)
}

fn rebuild_channel_repo(channel: &str, repo: Option<&str>) -> Command {
    Command::Rebuild {
        host: None,
        channel: Some(channel.into()),
        repo: repo.map(String::from),
        wait: false,
        timeout: 30,
    }
}

/// An apply waits for the gate's build on the server: it is not cut off by the request
/// timeout, and the CLI says what it waits for.
#[tokio::test]
async fn an_apply_waits_for_the_build_past_the_request_timeout() {
    let gate_on = Some(lodestar_proto::ChannelBuildView {
        commit: "0123456789abcdef0123456789abcdef01234567".into(),
        state: "ok".into(),
        failed_hosts: Vec::new(),
        finished_at: Some(1),
    });
    let building = lodestar_proto::ChannelBuildView {
        commit: "fedcba9876543210fedcba9876543210fedcba98".into(),
        state: "building".into(),
        failed_hosts: Vec::new(),
        finished_at: None,
    };
    // main has no result for its head yet (another channel shows the gate is on).
    let client = slow_apply_server(
        vec![
            channel_view("main", None),
            channel_view("stable", gate_on.clone()),
        ],
        Duration::from_millis(600),
    )
    .await;
    let (code, out) = go(&client, rebuild_channel("main")).await;
    assert_eq!(code, 0, "{out}");
    assert!(
        out.starts_with("waiting for the build of abcdef0 on the builder…\n"),
        "{out}"
    );
    assert!(out.contains("H1: apply_id a1"), "{out}");

    // A host apply looks up the host's channel; a running build names its commit.
    let client = slow_apply_server(
        vec![channel_view("main", Some(building))],
        Duration::from_millis(600),
    )
    .await;
    let (code, out) = go(&client, rebuild("H1", false)).await;
    assert_eq!(code, 0, "{out}");
    assert!(
        out.starts_with("waiting for the build of fedcba9 on the builder…\n"),
        "{out}"
    );

    // A built head, or the gate off: no note.
    for channels in [
        vec![channel_view("main", gate_on)],
        vec![channel_view("main", None)],
    ] {
        let client = slow_apply_server(channels, Duration::ZERO).await;
        let (code, out) = go(&client, rebuild_channel("main")).await;
        assert_eq!(code, 0, "{out}");
        assert!(!out.contains("waiting for the build"), "{out}");
    }
}

// --- Repo-aware fixtures (design 6.3, PR 8: the CLI knows the repo) ---

fn repo_view(
    name: &str,
    promote: Option<(&str, &str)>,
    candidate: Option<String>,
) -> lodestar_proto::RepoView {
    lodestar_proto::RepoView {
        name: name.into(),
        hosts: 1,
        state: "ok".into(),
        heads: std::collections::BTreeMap::new(),
        promote: promote.map(|(from, to)| lodestar_proto::PromoteChannels {
            from: from.into(),
            to: to.into(),
        }),
        promote_candidate: candidate,
        promote_blocked: None,
    }
}

fn channel_view_for(
    name: &str,
    repo: &str,
    head: Option<String>,
    head_subject: Option<String>,
) -> lodestar_proto::ChannelView {
    lodestar_proto::ChannelView {
        name: name.into(),
        repo: Some(repo.into()),
        head,
        head_subject,
        build: None,
    }
}

fn host_view(name: &str, repo: Option<&str>, channel: &str) -> lodestar_proto::HostView {
    serde_json::from_value(serde_json::json!({
        "name": name, "repo": repo, "os": "nixos", "role": null, "location": null,
        "channel": channel, "online": "on", "last_seen": null, "running": null,
        "running_dirty": false, "behind": null, "checkout": null, "last_apply": null,
        "desired_apply_id": null, "last_activation": null, "versions": {}
    }))
    .unwrap()
}

fn snapshot_with(
    repos: Vec<lodestar_proto::RepoView>,
    channels: Vec<lodestar_proto::ChannelView>,
    hosts: Vec<lodestar_proto::HostView>,
) -> lodestar_proto::Snapshot {
    lodestar_proto::Snapshot {
        hosts,
        channels,
        repos,
        promote_candidate: None,
        promote: None,
        viewer: "alice".into(),
        demo: false,
        services: Vec::new(),
    }
}

/// A fake server for repo-aware CLI tests: `GET /api/snapshot` and `/api/builds` answer the
/// given values; every `POST` under `/api/promote`, `/api/repos/{repo}/promote`,
/// `/api/channels/{channel}/apply` and `/api/repos/{repo}/channels/{channel}/apply` records its
/// path and body and answers a generic success.
async fn repo_aware_server(
    snapshot: lodestar_proto::Snapshot,
    builds: Vec<lodestar_proto::ChannelView>,
) -> (
    Client,
    std::sync::Arc<std::sync::Mutex<Vec<(String, serde_json::Value)>>>,
) {
    use std::sync::{Arc, Mutex};
    let calls: Arc<Mutex<Vec<(String, serde_json::Value)>>> = Arc::new(Mutex::new(Vec::new()));

    let snapshot_route = axum::routing::get(move || {
        let snapshot = snapshot.clone();
        async move { axum::Json(snapshot) }
    });
    let builds_route = axum::routing::get(move || {
        let builds = builds.clone();
        async move { axum::Json(builds) }
    });
    let promote_calls = calls.clone();
    let promote_route =
        axum::routing::post(move |axum::Json(body): axum::Json<serde_json::Value>| {
            let calls = promote_calls.clone();
            async move {
                calls.lock().unwrap().push(("/api/promote".into(), body));
                axum::Json(serde_json::json!({ "commit": "ignored" }))
            }
        });
    let repo_promote_calls = calls.clone();
    let repo_promote_route = axum::routing::post(
        move |axum::extract::Path(repo): axum::extract::Path<String>,
              axum::Json(body): axum::Json<serde_json::Value>| {
            let calls = repo_promote_calls.clone();
            async move {
                calls
                    .lock()
                    .unwrap()
                    .push((format!("/api/repos/{repo}/promote"), body));
                axum::Json(serde_json::json!({ "commit": "ignored" }))
            }
        },
    );
    let channel_apply_calls = calls.clone();
    let channel_apply_route = axum::routing::post(
        move |axum::extract::Path(channel): axum::extract::Path<String>,
              axum::Json(body): axum::Json<serde_json::Value>| {
            let calls = channel_apply_calls.clone();
            async move {
                calls
                    .lock()
                    .unwrap()
                    .push((format!("/api/channels/{channel}/apply"), body));
                axum::Json(serde_json::json!({ "apply_ids": {}, "agent_status": {} }))
            }
        },
    );
    let repo_channel_apply_calls = calls.clone();
    let repo_channel_apply_route = axum::routing::post(
        move |axum::extract::Path((repo, channel)): axum::extract::Path<(String, String)>,
              axum::Json(body): axum::Json<serde_json::Value>| {
            let calls = repo_channel_apply_calls.clone();
            async move {
                calls
                    .lock()
                    .unwrap()
                    .push((format!("/api/repos/{repo}/channels/{channel}/apply"), body));
                axum::Json(serde_json::json!({ "apply_ids": {}, "agent_status": {} }))
            }
        },
    );
    let app = axum::Router::new()
        .route("/api/snapshot", snapshot_route)
        .route("/api/builds", builds_route)
        .route("/api/promote", promote_route)
        .route("/api/repos/{repo}/promote", repo_promote_route)
        .route("/api/channels/{channel}/apply", channel_apply_route)
        .route(
            "/api/repos/{repo}/channels/{channel}/apply",
            repo_channel_apply_route,
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (Client::new(&format!("http://{addr}")), calls)
}

#[tokio::test]
async fn promote_picks_the_only_repo() {
    let commit = "abcdef0123456789abcdef0123456789abcdef01".to_string();
    let snapshot = snapshot_with(
        vec![repo_view(
            "default",
            Some(("unstable", "stable")),
            Some(commit.clone()),
        )],
        vec![channel_view_for(
            "unstable",
            "default",
            Some(commit.clone()),
            Some("a commit".into()),
        )],
        Vec::new(),
    );
    let (client, calls) = repo_aware_server(snapshot, Vec::new()).await;
    let command = Command::Promote {
        repo: None,
        yes: true,
    };
    let (code, out) = go(&client, command).await;
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("unstable -> stable"), "{out}");
    assert!(out.contains("a commit"), "{out}");
    assert!(out.contains("stable promoted to"), "{out}");
    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "/api/repos/default/promote");
    assert_eq!(calls[0].1["commit"], commit);
}

#[tokio::test]
async fn promote_with_two_repos_needs_repo() {
    let snapshot = snapshot_with(
        vec![
            repo_view(
                "servers",
                Some(("unstable", "stable")),
                Some("a".repeat(40)),
            ),
            repo_view(
                "workstations",
                Some(("unstable", "stable")),
                Some("b".repeat(40)),
            ),
        ],
        Vec::new(),
        Vec::new(),
    );
    let (client, _) = repo_aware_server(snapshot, Vec::new()).await;
    let mut out = Vec::new();
    let error = run(
        &client,
        Command::Promote {
            repo: None,
            yes: false,
        },
        &mut out,
    )
    .await
    .unwrap_err();
    assert!(
        format!("{error:#}").contains("promote is on in repos servers, workstations: add --repo"),
        "{error:#}"
    );
}

#[tokio::test]
async fn promote_repo_flag_promotes_that_repo() {
    let candidate = "b".repeat(40);
    let snapshot = snapshot_with(
        vec![
            repo_view(
                "servers",
                Some(("unstable", "stable")),
                Some("a".repeat(40)),
            ),
            repo_view(
                "workstations",
                Some(("unstable", "stable")),
                Some(candidate.clone()),
            ),
        ],
        vec![channel_view_for(
            "unstable",
            "workstations",
            Some(candidate.clone()),
            Some("ws change".into()),
        )],
        Vec::new(),
    );
    let (client, calls) = repo_aware_server(snapshot, Vec::new()).await;
    let command = Command::Promote {
        repo: Some("workstations".into()),
        yes: true,
    };
    let (code, out) = go(&client, command).await;
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("ws change"), "{out}");
    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "/api/repos/workstations/promote");
    assert_eq!(calls[0].1["commit"], candidate);
}

#[tokio::test]
async fn promote_unknown_repo_lists_the_repos() {
    let snapshot = snapshot_with(
        vec![
            repo_view("servers", None, None),
            repo_view("workstations", None, None),
        ],
        Vec::new(),
        Vec::new(),
    );
    let (client, _) = repo_aware_server(snapshot, Vec::new()).await;
    let mut out = Vec::new();
    let error = run(
        &client,
        Command::Promote {
            repo: Some("bogus".into()),
            yes: false,
        },
        &mut out,
    )
    .await
    .unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("unknown repo bogus"), "{message}");
    assert!(
        message.contains("servers") && message.contains("workstations"),
        "{message}"
    );
}

#[tokio::test]
async fn rebuild_channel_needs_repo_when_ambiguous() {
    let snapshot = snapshot_with(
        vec![
            repo_view("servers", None, None),
            repo_view("workstations", None, None),
        ],
        vec![
            channel_view_for("unstable", "servers", None, None),
            channel_view_for("unstable", "workstations", None, None),
        ],
        Vec::new(),
    );
    let (client, _) = repo_aware_server(snapshot, Vec::new()).await;
    let mut out = Vec::new();
    let error = run(&client, rebuild_channel("unstable"), &mut out)
        .await
        .unwrap_err();
    assert!(
        format!("{error:#}")
            .contains("channel unstable is in repos servers, workstations: add --repo"),
        "{error:#}"
    );
}

#[tokio::test]
async fn rebuild_channel_repo_flag() {
    let snapshot = snapshot_with(
        vec![
            repo_view("servers", None, None),
            repo_view("workstations", None, None),
        ],
        vec![
            channel_view_for("unstable", "servers", None, None),
            channel_view_for("unstable", "workstations", None, None),
        ],
        Vec::new(),
    );
    let (client, calls) = repo_aware_server(snapshot, Vec::new()).await;
    let command = rebuild_channel_repo("unstable", Some("workstations"));
    let (code, out) = go(&client, command).await;
    assert_eq!(code, 0, "{out}");
    // The server skips machines already on the head, so it may apply none.
    assert!(out.contains("nothing to apply"), "{out}");
    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].0,
        "/api/repos/workstations/channels/unstable/apply"
    );
}

#[tokio::test]
async fn status_has_repo_column_only_with_several_repos() {
    let snapshot = snapshot_with(
        vec![
            repo_view("servers", None, None),
            repo_view("workstations", None, None),
        ],
        Vec::new(),
        vec![
            host_view("prod", Some("servers"), "stable"),
            host_view("ws1", Some("workstations"), "unstable"),
        ],
    );
    let (client, _) = repo_aware_server(snapshot, Vec::new()).await;
    let (code, out) = go(&client, Command::Status).await;
    assert_eq!(code, 0, "{out}");
    let head: Vec<&str> = out.lines().next().unwrap().split_whitespace().collect();
    assert_eq!(head[0], "HOST");
    assert_eq!(head[1], "REPO");
    assert!(
        out.lines()
            .any(|line| line.starts_with("prod") && line.contains("servers")),
        "{out}"
    );
    assert!(
        out.lines()
            .any(|line| line.starts_with("ws1") && line.contains("workstations")),
        "{out}"
    );
}

#[tokio::test]
async fn status_warns_per_repo_error() {
    let mut broken = repo_view("flaky", None, None);
    broken.state = "no host list: eval timed out".into();
    let snapshot = snapshot_with(
        vec![repo_view("default", None, None), broken],
        Vec::new(),
        Vec::new(),
    );
    let (client, _) = repo_aware_server(snapshot, Vec::new()).await;
    let (code, out) = go(&client, Command::Status).await;
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("warning: repo flaky: no host list: eval timed out"),
        "{out}"
    );
}

/// A server whose `/api/snapshot` JSON predates `repos` (the key is absent, not even `[]`):
/// the exact shape a pre-PR-6 `lodestar-server` sends.
async fn old_server_without_repos_field() -> Client {
    let app = axum::Router::new().route(
        "/api/snapshot",
        axum::routing::get(|| async {
            concat!(
                "{\"hosts\":[],\"channels\":[],",
                "\"promote_candidate\":\"abcdef0123456789abcdef0123456789abcdef01\",",
                "\"promote\":{\"from\":\"unstable\",\"to\":\"stable\"},",
                "\"viewer\":\"alice\",\"demo\":false,\"services\":[]}"
            )
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Client::new(&format!("http://{addr}"))
}

#[tokio::test]
async fn old_server_missing_repos_field_promotes_as_before() {
    let client = old_server_without_repos_field().await;
    let (code, out) = go(
        &client,
        Command::Promote {
            repo: None,
            yes: false,
        },
    )
    .await;
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("unstable -> stable"), "{out}");
    assert!(out.contains("re-run with --yes"), "{out}");
}
