//! The server's agent client authenticates every call with the host's token, never sends
//! it anywhere else, never puts it in an error, follows no redirect and reads no more than
//! `MAX_RESPONSE_BYTES` of an answer.

mod support;

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use lodestar_proto::{ActivationsResponse, AgentStatus, ApplyRequest, CheckoutStatus, LogChunk};
use lodestar_server::agent_client::{AgentClient, AgentEndpoint, MAX_RESPONSE_BYTES};
use support::{AGENT_TOKEN, agent_token_files, require_agent_token};

const OTHER_TOKEN: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";

/// The `Authorization` header of every request a listener saw (`None` when absent).
type Seen = Arc<Mutex<Vec<Option<String>>>>;

async fn record(State(seen): State<Seen>, request: Request, next: Next) -> Response {
    let authorization = request
        .headers()
        .get(header::AUTHORIZATION)
        .map(|value| value.to_str().unwrap().to_string());
    seen.lock().unwrap().push(authorization);
    next.run(request).await
}

async fn serve(app: Router) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    addr
}

fn agent_status() -> AgentStatus {
    AgentStatus {
        host: "box".into(),
        os: "linux".into(),
        agent_version: "0".into(),
        running: "rev1".into(),
        checkout: CheckoutStatus {
            branch: None,
            head: None,
            dirty: false,
            untracked: 0,
            ahead: None,
            last_fetch_at: None,
            flake_path: None,
        },
        apply: None,
        versions: Default::default(),
    }
}

/// A fake agent that demands `AGENT_TOKEN`, recording what it was sent.
async fn fake_agent(seen: Seen) -> SocketAddr {
    let app = Router::new()
        .route("/status", get(|| async { axum::Json(agent_status()) }))
        .route("/apply", post(|| async { StatusCode::ACCEPTED }))
        .route(
            "/apply/log",
            get(|| async {
                axum::Json(LogChunk {
                    apply_id: "a1".into(),
                    offset: 0,
                    data: String::new(),
                    next: 0,
                    eof: true,
                })
            }),
        )
        .route(
            "/activations",
            get(|| async {
                axum::Json(ActivationsResponse {
                    events: vec![],
                    next: 0,
                })
            }),
        )
        .layer(middleware::from_fn(require_agent_token))
        .layer(middleware::from_fn_with_state(seen, record));
    serve(app).await
}

fn endpoint(host: &str, addr: SocketAddr) -> AgentEndpoint {
    AgentEndpoint {
        host: host.into(),
        addr: addr.to_string(),
    }
}

fn apply_request() -> ApplyRequest {
    ApplyRequest {
        apply_id: "a1".into(),
        commit: "0".repeat(40),
    }
}

#[tokio::test]
async fn every_call_carries_the_hosts_token() {
    let dir = tempfile::tempdir().unwrap();
    let client = AgentClient::new(agent_token_files(dir.path(), ["box"]), ["box"]).unwrap();
    let seen = Seen::default();
    let agent = endpoint("box", fake_agent(seen.clone()).await);

    client.status(&agent).await.unwrap();
    assert_eq!(
        client.apply(&agent, &apply_request()).await.unwrap(),
        StatusCode::ACCEPTED
    );
    client.log(&agent, "a1", 0).await.unwrap();
    client.activations(&agent, 0).await.unwrap();

    let expected = Some(format!("Bearer {AGENT_TOKEN}"));
    assert_eq!(*seen.lock().unwrap(), vec![expected; 4]);
}

#[tokio::test]
async fn each_host_gets_its_own_token() {
    let dir = tempfile::tempdir().unwrap();
    let mut files = agent_token_files(dir.path(), ["box"]);
    let other = dir.path().join("other-token");
    std::fs::write(&other, OTHER_TOKEN).unwrap();
    std::fs::set_permissions(&other, std::fs::Permissions::from_mode(0o400)).unwrap();
    files.insert("laptop".into(), other);
    let client = AgentClient::new(files, ["box", "laptop"]).unwrap();
    let seen = Seen::default();
    let addr = fake_agent(seen.clone()).await;

    // The fake accepts only box's token: laptop's token does not open box's agent.
    assert!(client.status(&endpoint("laptop", addr)).await.is_err());
    assert_eq!(
        *seen.lock().unwrap(),
        vec![Some(format!("Bearer {OTHER_TOKEN}"))]
    );
}

#[test]
fn every_managed_host_needs_a_token_file() {
    let dir = tempfile::tempdir().unwrap();
    let files = agent_token_files(dir.path(), ["box"]);
    let error = AgentClient::new(files, ["box", "laptop"]).err().unwrap();
    assert!(format!("{error:#}").contains("laptop"), "{error:#}");
}

#[tokio::test]
async fn an_unusable_token_file_fails_the_call_before_contacting_the_agent() {
    let dir = tempfile::tempdir().unwrap();
    let files = agent_token_files(dir.path(), ["box"]);
    let path = files["box"].clone();
    let client = AgentClient::new(files, ["box"]).unwrap();
    let seen = Seen::default();
    let agent = endpoint("box", fake_agent(seen.clone()).await);

    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let error = format!("{:#}", client.status(&agent).await.unwrap_err());
    assert!(error.contains("box"), "{error}");
    assert!(!error.contains(AGENT_TOKEN), "{error}");
    std::fs::remove_file(&path).unwrap();
    assert!(client.apply(&agent, &apply_request()).await.is_err());
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn redirects_are_not_followed_so_the_token_stays_with_the_agent() {
    let dir = tempfile::tempdir().unwrap();
    let client = AgentClient::new(agent_token_files(dir.path(), ["box"]), ["box"]).unwrap();
    let elsewhere_seen = Seen::default();
    let elsewhere = serve(
        Router::new()
            .route("/{*path}", any(|| async { axum::Json(agent_status()) }))
            .layer(middleware::from_fn_with_state(
                elsewhere_seen.clone(),
                record,
            )),
    )
    .await;
    let target = format!("http://{elsewhere}/status");
    let redirecting =
        serve(Router::new().route(
            "/{*path}",
            any(move || {
                let target = target.clone();
                async move {
                    (StatusCode::TEMPORARY_REDIRECT, [(header::LOCATION, target)]).into_response()
                }
            }),
        ))
        .await;
    let agent = endpoint("box", redirecting);

    assert!(client.status(&agent).await.is_err());
    assert_eq!(
        client.apply(&agent, &apply_request()).await.unwrap(),
        StatusCode::TEMPORARY_REDIRECT
    );
    assert!(client.log(&agent, "a1", 0).await.is_err());
    assert!(client.activations(&agent, 0).await.is_err());
    assert!(elsewhere_seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn errors_never_contain_the_token() {
    let dir = tempfile::tempdir().unwrap();
    let client = AgentClient::new(agent_token_files(dir.path(), ["box"]), ["box"]).unwrap();
    let refusing =
        serve(Router::new().route("/{*path}", any(|| async { StatusCode::UNAUTHORIZED }))).await;
    let agent = endpoint("box", refusing);
    for error in [
        client.status(&agent).await.unwrap_err(),
        client.log(&agent, "a1", 0).await.unwrap_err(),
        client.activations(&agent, 0).await.unwrap_err(),
    ] {
        let text = format!("{error:#} {error:?}");
        assert!(!text.contains(AGENT_TOKEN), "{text}");
    }
    let closed = endpoint("box", "127.0.0.1:1".parse().unwrap());
    let error = client.status(&closed).await.unwrap_err();
    assert!(!format!("{error:#} {error:?}").contains(AGENT_TOKEN));
}

#[test]
fn token_files_are_read_from_the_config_never_inlined() {
    let config: lodestar_server::config::ServerConfig = serde_json::from_str(
        r#"{"listen":"127.0.0.1:8080","agent_port":7461,"hosts_file":"/h.json",
        "repo_url":"u","push_url":"p","state_dir":"/s","access":{"kind":"disabled"},
        "online":{"kind":"tailscale"},
        "agent_token_files":{"box":"/run/secrets/lodestar-agent-box"}}"#,
    )
    .unwrap();
    assert_eq!(
        config.agent_token_files,
        BTreeMap::from([(
            "box".to_string(),
            PathBuf::from("/run/secrets/lodestar-agent-box")
        )])
    );
}

#[test]
fn every_token_file_is_checked_before_the_server_starts() {
    let dir = tempfile::tempdir().unwrap();
    let files = agent_token_files(dir.path(), ["box", "laptop"]);
    assert!(AgentClient::new(files.clone(), ["box", "laptop"]).is_ok());
    let broken = |content: Option<&str>, mode: u32| {
        let path = files["laptop"].clone();
        let _ = std::fs::remove_file(&path);
        if let Some(content) = content {
            std::fs::write(&path, content).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        let error = AgentClient::new(files.clone(), ["box", "laptop"])
            .err()
            .map(|error| format!("{error:#}"))
            .expect("must refuse to start");
        assert!(error.contains("laptop"), "{error}");
        assert!(!error.contains(AGENT_TOKEN), "{error}");
    };
    broken(None, 0o600);
    broken(Some(AGENT_TOKEN), 0o644);
    broken(Some("short"), 0o600);
    broken(Some(&format!("{AGENT_TOKEN}\n{OTHER_TOKEN}\n")), 0o600);
}

/// A server that counts every request it gets.
async fn counting_target() -> (SocketAddr, Arc<AtomicU32>) {
    let hits = Arc::new(AtomicU32::new(0));
    let counter = hits.clone();
    let app = Router::new().fallback(move || {
        let counter = counter.clone();
        async move {
            counter.fetch_add(1, Ordering::SeqCst);
            StatusCode::ACCEPTED
        }
    });
    (serve(app).await, hits)
}

fn redirect_to(target: SocketAddr, path: &str) -> Response {
    (
        StatusCode::TEMPORARY_REDIRECT,
        [(header::LOCATION, format!("http://{target}{path}"))],
    )
        .into_response()
}

#[tokio::test]
async fn redirects_are_not_followed() {
    let dir = tempfile::tempdir().unwrap();
    let client = AgentClient::new(agent_token_files(dir.path(), ["box"]), ["box"]).unwrap();
    let (target, hits) = counting_target().await;
    let app = Router::new()
        .route(
            "/status",
            get(move || async move { redirect_to(target, "/status") }),
        )
        .route(
            "/apply/log",
            get(move || async move { redirect_to(target, "/apply/log") }),
        )
        .route(
            "/apply",
            post(move || async move { redirect_to(target, "/apply") }),
        );
    let agent = endpoint("box", serve(app).await);

    assert!(client.status(&agent).await.is_err());
    assert!(client.log(&agent, "a1", 0).await.is_err());
    let code = client.apply(&agent, &apply_request()).await.unwrap();
    assert_eq!(code, StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

/// An answer that never ends (and claims no length).
fn endless() -> Response {
    let chunk = Bytes::from(vec![b' '; 64 * 1024]);
    let stream = futures::stream::repeat_with(move || Ok::<_, std::io::Error>(chunk.clone()));
    (
        [(header::CONTENT_TYPE, "application/json")],
        Body::from_stream(stream),
    )
        .into_response()
}

/// A JSON log chunk just over the cap.
fn oversized_log() -> Response {
    let data = "x".repeat(MAX_RESPONSE_BYTES);
    let body = format!(r#"{{"apply_id":"a1","offset":0,"data":"{data}","next":1,"eof":true}}"#);
    ([(header::CONTENT_TYPE, "application/json")], body).into_response()
}

#[tokio::test]
async fn endless_answers_are_cut_off() {
    let dir = tempfile::tempdir().unwrap();
    let client = AgentClient::new(agent_token_files(dir.path(), ["box"]), ["box"]).unwrap();
    let app = Router::new()
        .route("/status", get(|| async { endless() }))
        .route("/apply/log", get(|| async { endless() }))
        .route("/activations", get(|| async { endless() }));
    let agent = endpoint("box", serve(app).await);
    let error = client.status(&agent).await.unwrap_err();
    assert!(format!("{error:#}").contains("too large"), "{error:#}");
    assert!(client.log(&agent, "a1", 0).await.is_err());
    assert!(client.activations(&agent, 0).await.is_err());
}

#[tokio::test]
async fn answers_over_the_cap_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let client = AgentClient::new(agent_token_files(dir.path(), ["box"]), ["box"]).unwrap();
    let app = Router::new().route("/apply/log", get(|| async { oversized_log() }));
    let agent = endpoint("box", serve(app).await);
    let error = client.log(&agent, "a1", 0).await.unwrap_err();
    assert!(format!("{error:#}").contains("too large"), "{error:#}");
}

#[tokio::test]
async fn answers_under_the_cap_are_read() {
    let dir = tempfile::tempdir().unwrap();
    let client = AgentClient::new(agent_token_files(dir.path(), ["box"]), ["box"]).unwrap();
    let app = Router::new().route(
        "/apply/log",
        get(|| async {
            let data = "x".repeat(1024 * 1024);
            let body = format!(
                r#"{{"apply_id":"a1","offset":0,"data":"{data}","next":1048576,"eof":true}}"#
            );
            ([(header::CONTENT_TYPE, "application/json")], body)
        }),
    );
    let agent = endpoint("box", serve(app).await);
    let chunk = client.log(&agent, "a1", 0).await.unwrap();
    assert_eq!(chunk.data.len(), 1024 * 1024);
}
