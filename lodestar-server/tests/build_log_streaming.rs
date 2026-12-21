//! Proves the builder's output is streamed into the commit's log file as it is produced, not
//! only once the process exits: a fake, slow `nix` prints lines with real sleeps between them,
//! then fails, and the log file on disk grows while the build is still running.

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lodestar_proto::WsMessage;
use lodestar_server::builds::{BuildLogSink, BuildLogWriter, Builder, RemoteBuilder};
use lodestar_server::config::ManagedHost;
use lodestar_server::nix_sandbox::NixSandbox;
use tokio::sync::broadcast;

fn host(name: &str) -> ManagedHost {
    ManagedHost {
        name: name.into(),
        system: "x86_64-linux".into(),
        user: "alice".into(),
        channel: "unstable".into(),
        os: "linux".into(),
        node_id: None,
        dns_name: None,
        role: None,
        location: None,
    }
}

/// An executable `sh` script in `dir` (same shape as `tests/builder.rs`'s own helper).
fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// `eval` prints host `a`'s out path at once (so the build step is reached quickly); `build`
/// redraws a `\r`-terminated copy-progress line three times (like `nix build -L`'s own copy
/// and build phases do, never sending a `\n` until the phase ends), then prints an ordinary
/// line, with a real sleep between each, then fails.
const NIX: &str = r#"
shift 14
case "$1" in
  eval) printf '%s' /nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-nixos-system-a ;;
  copy) exit 0 ;;
  build)
    echo "evaluating derivation 1/1"
    sleep 0.2
    printf 'copying path (1 of 3)\r'
    sleep 0.2
    printf 'copying path (2 of 3)\r'
    sleep 0.2
    printf 'copying path (3 of 3)\r'
    sleep 0.2
    echo "building '/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-nixos-system-a.drv'"
    sleep 0.2
    echo "error: build of a failed" >&2
    exit 1
    ;;
  store) echo 'Store URL: ssh-ng://alice@example.com' ;;
  path-info) echo "error: path '$4' is not valid" >&2; exit 1 ;;
esac
"#;

#[tokio::test]
async fn lines_reach_the_log_file_before_the_slow_build_process_exits() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("flake")).unwrap();
    let builder = RemoteBuilder {
        nix_bin: script(dir.path(), "nix", NIX),
        ssh_bin: script(dir.path(), "ssh", "exit 0"),
        store: "ssh-ng://alice@example.com".into(),
        ssh_key_file: None,
        publish_command: vec!["cache-publish".into()],
        timeout: Duration::from_secs(30),
        sandbox: NixSandbox::new(dir.path().join("sandbox")).also_allow(dir.path()),
    };

    let log_path = dir.path().join("commit.log");
    let (writer, attempt) = BuildLogWriter::open(&log_path).unwrap();
    assert_eq!(attempt, 1);
    let (tx, mut rx) = broadcast::channel(64);
    let sink = BuildLogSink::new(
        "0123456789abcdef0123456789abcdef01234567".into(),
        writer,
        0,
        ["a".to_string()],
        Arc::new(Mutex::new(BTreeMap::new())),
        tx,
    );

    // Every `BuildLog` push the sink makes while the build runs, with when it arrived: proof
    // the dashboard would see this live, not only once the whole build ends.
    let pushes = Arc::new(Mutex::new(Vec::<(std::time::Instant, String)>::new()));
    let collector = {
        let pushes = pushes.clone();
        tokio::spawn(async move {
            while let Ok(message) = rx.recv().await {
                if let WsMessage::BuildLog(chunk) = message {
                    pushes
                        .lock()
                        .unwrap()
                        .push((std::time::Instant::now(), chunk.data));
                }
            }
        })
    };

    // Polls the log file on disk every 20ms *while the build runs*, concurrently with the
    // `.await` below: the direct proof that lines reach it before the process exits, not only
    // once `build_with_log` returns (a buffered run would show nothing until then).
    let snapshots = Arc::new(Mutex::new(Vec::<(std::time::Instant, String)>::new()));
    let poller = {
        let snapshots = snapshots.clone();
        let log_path = log_path.clone();
        tokio::spawn(async move {
            loop {
                let text = std::fs::read_to_string(&log_path).unwrap_or_default();
                snapshots
                    .lock()
                    .unwrap()
                    .push((std::time::Instant::now(), text));
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
    };

    let started = std::time::Instant::now();
    let results = builder
        .build_with_log(&dir.path().join("flake"), &[host("a")], Some(&sink))
        .await;
    let build_elapsed = started.elapsed();
    poller.abort();
    sink.finalize();
    // Let the background writer task and the broadcast collector catch up.
    tokio::time::sleep(Duration::from_millis(200)).await;
    collector.abort();

    let a = &results["a"];
    assert!(!a.ok, "the fake build was made to fail");
    assert_eq!(a.log_tail.as_deref(), Some("error: build of a failed"));
    // The five sleeps alone take ~1.0s; a build that actually streamed its output spent at
    // least that long inside `build_with_log`, instead of the near-instant return a
    // buffered-then-replayed run would allow.
    assert!(
        build_elapsed >= Duration::from_millis(900),
        "{build_elapsed:?}"
    );

    let log_text = std::fs::read_to_string(&log_path).unwrap();
    assert!(log_text.contains("evaluating derivation 1/1"), "{log_text}");
    assert!(log_text.contains("building '/nix/store/"), "{log_text}");
    assert!(log_text.contains("error: build of a failed"), "{log_text}");
    // Each `\r`-terminated progress redraw became its own log line (the `\r` ended it just like
    // a `\n` would have) instead of the three updates coalescing into one line that embeds raw
    // `\r` bytes, which is what a reader that only splits on `\n` would have produced.
    assert!(log_text.contains("copying path (1 of 3)\n"), "{log_text:?}");
    assert!(log_text.contains("copying path (2 of 3)\n"), "{log_text:?}");
    assert!(log_text.contains("copying path (3 of 3)\n"), "{log_text:?}");
    assert!(
        !log_text.contains('\r'),
        "the log should hold no raw carriage returns: {log_text:?}"
    );

    // The direct proof: at some point while the build was still running, the file already had
    // the first line but not yet the one printed 0.3s later (which a buffered run could never
    // show mid-flight: it writes nothing until the whole process has exited).
    let snapshots = snapshots.lock().unwrap();
    println!(
        "polled the log file {} times while the build ran ({build_elapsed:?} total):",
        snapshots.len()
    );
    for (at, text) in snapshots.iter() {
        println!(
            "  t={:>6?}  {} bytes  {:?}",
            *at - started,
            text.len(),
            text.replace('\n', "\\n")
        );
    }
    let saw_partial = snapshots.iter().any(|(_, text)| {
        text.contains("evaluating derivation 1/1") && !text.contains("building '/nix/store/")
    });
    assert!(
        saw_partial,
        "never observed the first line on disk without the second: streaming did not happen \
         before the process exited"
    );

    // The `\r` proof: at some point while the build was still running, the file already held
    // the first `\r`-terminated progress update but not the second one printed 0.2s later
    // (which it never could, had `\r` not ended a line: the three updates would still be stuck
    // together in one growing, un-flushed line until the final `\n` arrived).
    let saw_cr_partial = snapshots.iter().any(|(_, text)| {
        text.contains("copying path (1 of 3)") && !text.contains("copying path (2 of 3)")
    });
    assert!(
        saw_cr_partial,
        "never observed the first \\r-terminated progress update on disk without the second: \
         \\r updates did not stream separately"
    );

    // The crucial proof: the first line's WebSocket push landed *before* the build call
    // returned, not all at once afterwards (which is what a buffer-then-flush would look
    // like). Pushes are batched (at most ~4/s), so this checks arrival order and timing, not
    // that every single line got its own push.
    let pushes = pushes.lock().unwrap();
    assert!(!pushes.is_empty(), "no BuildLog pushes were seen at all");
    let (first_push_at, _) = pushes[0];
    assert!(
        first_push_at - started < build_elapsed,
        "the first push ({:?} after start) did not arrive before the build finished ({build_elapsed:?})",
        first_push_at - started,
    );
    let joined: String = pushes.iter().map(|(_, data)| data.as_str()).collect();
    assert!(joined.contains("evaluating derivation"), "{joined}");
}
