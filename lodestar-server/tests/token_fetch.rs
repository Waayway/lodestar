//! Token-based fetch of a private repo (design 3.2): the server answers git's own credential
//! request from a token file instead of a system credential helper. Self-contained (does not
//! use `tests/support`): a bare origin, a `git` runner and a tiny `git http-backend` behind
//! Basic auth, all local to this file.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio as StdStdio};
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::response::Response;
use axum::routing::any;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use tokio::io::AsyncWriteExt;

use lodestar_server::config::{AccessConfig, OnlineSource, ServerConfig};
use lodestar_server::git_credential;
use lodestar_server::mirror::Mirror;

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

/// A bare repo with one commit on `main`, laid out at `root/repo.git` (as `git http-backend`
/// with `GIT_PROJECT_ROOT=root` expects).
fn bare_repo_with_a_commit(root: &Path) -> PathBuf {
    let bare = root.join("repo.git");
    std::fs::create_dir_all(&bare).unwrap();
    git(&bare, &["init", "--quiet", "--bare", "-b", "main"]);
    let work = root.join("work");
    std::fs::create_dir_all(&work).unwrap();
    git(&work, &["init", "--quiet", "-b", "main"]);
    git(&work, &["commit", "--allow-empty", "-q", "-m", "first"]);
    git(&work, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git(&work, &["push", "--quiet", "origin", "main"]);
    bare
}

fn config(state_dir: &Path, repo_url: &str) -> ServerConfig {
    ServerConfig {
        listen: "127.0.0.1:0".parse().unwrap(),
        agent_port: 7461,
        hosts_file: state_dir.join("hosts.json"),
        links_file: None,
        repo_url: repo_url.into(),
        push_url: repo_url.into(),
        deploy_key_file: None,
        state_dir: state_dir.to_path_buf(),
        access: AccessConfig::Disabled,
        online: OnlineSource::Tailscale,
        mirror_fetch_secs: 300,
        poll_secs: 60,
        tailscale_bin: PathBuf::from("tailscale"),
        promote: Some(lodestar_proto::PromoteChannels::default()),
        proxy: None,
        updates: Default::default(),
        builds: Default::default(),
        metrics: None,
        nix_bin: "nix".into(),
        allowed_hosts: Vec::new(),
        nix_sandbox_read_files: Vec::new(),
        agent_token_files: Default::default(),
    }
}

#[test]
fn git_credential_answers_get_only() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("token");
    std::fs::write(&file, "secret-token-value\nignored second line\n").unwrap();

    let mut out = Vec::new();
    git_credential::answer("get", &file, &mut out).unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "username=x-access-token\npassword=secret-token-value\n"
    );

    for operation in ["store", "erase", "unknown"] {
        let mut out = Vec::new();
        git_credential::answer(operation, &file, &mut out).unwrap();
        assert!(
            out.is_empty(),
            "{operation} must print nothing, got {out:?}"
        );
    }

    let mut out = Vec::new();
    git_credential::answer("get", &dir.path().join("missing"), &mut out).unwrap();
    assert!(out.is_empty(), "an unreadable file must print nothing");
}

#[tokio::test]
async fn argv_is_unchanged_without_a_token_file() {
    let root = tempfile::tempdir().unwrap();
    let bare = bare_repo_with_a_commit(root.path());
    let state = tempfile::tempdir().unwrap();
    let mirror = Mirror::open_or_init(&config(state.path(), bare.to_str().unwrap()))
        .await
        .unwrap();
    assert!(mirror.git_credential_args().is_empty());
    assert!(mirror.git_credential_env().is_empty());
}

struct BackendState {
    project_root: PathBuf,
    expected_token: String,
}

/// Starts a tiny HTTP server that requires Basic auth (`x-access-token` / `expected_token`)
/// and, once authorized, proxies to `git http-backend` as CGI.
async fn serve_http_backend(project_root: PathBuf, expected_token: String) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let state = Arc::new(BackendState {
        project_root,
        expected_token,
    });
    let app = Router::new()
        .fallback(any(backend_handler))
        .with_state(state);
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    addr
}

fn authorized(headers: &HeaderMap, expected_token: &str) -> bool {
    let Some(value) = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
    else {
        return false;
    };
    let Some(encoded) = value.strip_prefix("Basic ") else {
        return false;
    };
    let Ok(decoded) = STANDARD.decode(encoded) else {
        return false;
    };
    let Ok(text) = String::from_utf8(decoded) else {
        return false;
    };
    let Some((username, password)) = text.split_once(':') else {
        return false;
    };
    username == "x-access-token" && password == expected_token
}

async fn backend_handler(
    State(state): State<Arc<BackendState>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !authorized(&headers, &state.expected_token) {
        return Response::builder()
            .status(StatusCode::UNAUTHORIZED)
            .header(header::WWW_AUTHENTICATE, "Basic realm=\"token_fetch\"")
            .body(Body::empty())
            .unwrap();
    }
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_string();
    let mut command = tokio::process::Command::new("git");
    command
        .arg("http-backend")
        .env("GIT_PROJECT_ROOT", &state.project_root)
        .env("GIT_HTTP_EXPORT_ALL", "1")
        .env("REQUEST_METHOD", method.as_str())
        .env("QUERY_STRING", uri.query().unwrap_or(""))
        .env("PATH_INFO", uri.path())
        .env("CONTENT_TYPE", content_type)
        .env("CONTENT_LENGTH", body.len().to_string())
        .env("SERVER_PROTOCOL", "HTTP/1.1")
        .stdin(StdStdio::piped())
        .stdout(StdStdio::piped())
        .stderr(StdStdio::null());
    let mut child = command.spawn().expect("spawn git http-backend");
    let mut stdin = child.stdin.take().expect("http-backend stdin");
    stdin
        .write_all(&body)
        .await
        .expect("write request body to http-backend");
    drop(stdin);
    let output = child.wait_with_output().await.expect("http-backend output");
    parse_cgi_response(&output.stdout)
}

/// CGI output: `Name: value\r\n` header lines, a blank line, then the body.
fn parse_cgi_response(raw: &[u8]) -> Response {
    let separator = raw.windows(4).position(|window| window == b"\r\n\r\n");
    let (header_block, body) = match separator {
        Some(at) => (&raw[..at], &raw[at + 4..]),
        None => (raw, &raw[raw.len()..]),
    };
    let mut status = StatusCode::OK;
    let mut builder = Response::builder();
    for line in header_block.split(|&byte| byte == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() {
            continue;
        }
        let Some(position) = line.iter().position(|&byte| byte == b':') else {
            continue;
        };
        let name = String::from_utf8_lossy(&line[..position])
            .trim()
            .to_string();
        let value = String::from_utf8_lossy(&line[position + 1..])
            .trim()
            .to_string();
        if name.eq_ignore_ascii_case("status") {
            if let Some(code) = value
                .split_whitespace()
                .next()
                .and_then(|code| code.parse::<u16>().ok())
                .and_then(|code| StatusCode::from_u16(code).ok())
            {
                status = code;
            }
        } else {
            builder = builder.header(name, value);
        }
    }
    builder
        .status(status)
        .body(Body::from(body.to_vec()))
        .unwrap()
}

#[tokio::test]
async fn token_fetch_through_http_backend() {
    let root = tempfile::tempdir().unwrap();
    bare_repo_with_a_commit(root.path());

    let right_token = "right-token-value";
    let addr = serve_http_backend(root.path().to_path_buf(), right_token.to_string()).await;
    let repo_url = format!("http://{addr}/repo.git");
    let server_binary = PathBuf::from(env!("CARGO_BIN_EXE_lodestar-server"));

    let token_dir = tempfile::tempdir().unwrap();
    let token_file = token_dir.path().join("token");

    std::fs::write(&token_file, right_token).unwrap();
    let state = tempfile::tempdir().unwrap();
    let mirror = Mirror::open_or_init(&config(state.path(), &repo_url))
        .await
        .unwrap()
        .with_fetch_token_file(token_file.clone())
        .with_server_binary(server_binary.clone());
    mirror
        .fetch()
        .await
        .expect("fetch must succeed with the right token");
    assert!(mirror.head("main").await.is_some());

    std::fs::write(&token_file, "wrong-token-value").unwrap();
    let wrong_state = tempfile::tempdir().unwrap();
    let wrong_mirror = Mirror::open_or_init(&config(wrong_state.path(), &repo_url))
        .await
        .unwrap()
        .with_fetch_token_file(token_file.clone())
        .with_server_binary(server_binary);
    assert!(
        wrong_mirror.fetch().await.is_err(),
        "fetch must fail with a wrong token"
    );
}

/// With several repos each one carries its own token file (design 3.2): a repo with
/// `fetch_token_file` gets the credential helper on its git calls, a repo without one sees
/// today's argv.
#[tokio::test]
async fn each_repo_of_a_repo_list_gets_its_own_token_file() {
    use lodestar_server::config::{HostsSource, RepoConfig};
    use lodestar_server::repos::Repos;

    let state = tempfile::tempdir().unwrap();
    let hosts = state.path().join("hosts.json");
    std::fs::write(&hosts, "[]").unwrap();
    let token = state.path().join("token");
    std::fs::write(&token, "token-value").unwrap();
    let repo = |name: &str, url: &str, token_file: Option<PathBuf>| RepoConfig {
        name: name.into(),
        url: url.into(),
        push_url: None,
        deploy_key_file: None,
        fetch_token_file: token_file,
        promote: None,
        hosts: HostsSource::File {
            path: hosts.clone(),
        },
    };
    // Nothing listens on port 1: the first fetch fails fast and is not fatal.
    let configs = [
        repo("private", "https://127.0.0.1:1/a.git", Some(token.clone())),
        repo("public", "https://127.0.0.1:1/b.git", None),
    ];
    let repos = Repos::from_configs(&configs, state.path()).await.unwrap();

    let private = repos.get("private").unwrap();
    let public = repos.get("public").unwrap();
    assert!(!private.mirror.git_credential_args().is_empty());
    assert!(public.mirror.git_credential_args().is_empty());
}
