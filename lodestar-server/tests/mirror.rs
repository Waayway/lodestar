use std::path::{Path, PathBuf};
use std::process::Command;

use lodestar_server::config::{AccessConfig, OnlineSource, ServerConfig};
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

/// A bare "origin" plus a working clone used to create commits on it.
struct Origin {
    _dir: tempfile::TempDir,
    bare: PathBuf,
    work: PathBuf,
}

impl Origin {
    fn new() -> Origin {
        let dir = tempfile::tempdir().unwrap();
        let bare = dir.path().join("origin.git");
        let work = dir.path().join("work");
        std::fs::create_dir_all(&work).unwrap();
        git(
            dir.path(),
            &["init", "--bare", "-b", "main", bare.to_str().unwrap()],
        );
        git(&work, &["init", "-b", "unstable"]);
        git(&work, &["remote", "add", "origin", bare.to_str().unwrap()]);
        Origin {
            _dir: dir,
            bare,
            work,
        }
    }

    /// Commit on the current branch and push it; returns the new hash.
    fn commit(&self, subject: &str, push_branch: &str) -> String {
        git(&self.work, &["commit", "--allow-empty", "-m", subject]);
        let commit = git(&self.work, &["rev-parse", "HEAD"]);
        git(
            &self.work,
            &["push", "origin", &format!("HEAD:refs/heads/{push_branch}")],
        );
        commit
    }

    fn bare_ref(&self, branch: &str) -> String {
        git(&self.bare, &["rev-parse", &format!("refs/heads/{branch}")])
    }
}

fn config(state_dir: &Path, repository_url: &str) -> ServerConfig {
    ServerConfig {
        listen: "127.0.0.1:0".parse().unwrap(),
        agent_port: 7461,
        hosts_file: state_dir.join("hosts.json"),
        links_file: None,
        repo_url: repository_url.into(),
        push_url: repository_url.into(),
        deploy_key_file: None,
        state_dir: state_dir.to_path_buf(),
        access: AccessConfig::Disabled,
        allowed_hosts: Vec::new(),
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
        nix_sandbox_read_files: Vec::new(),
        agent_token_files: Default::default(),
    }
}

async fn mirror_of(origin: &Origin) -> (Mirror, tempfile::TempDir) {
    let state = tempfile::tempdir().unwrap();
    let mirror = Mirror::open_or_init(&config(state.path(), origin.bare.to_str().unwrap()))
        .await
        .unwrap();
    (mirror, state)
}

#[tokio::test]
async fn mirror_is_created_at_state_dir_mirror_git() {
    let origin = Origin::new();
    origin.commit("first", "unstable");
    let state = tempfile::tempdir().unwrap();
    let _mirror = Mirror::open_or_init(&config(state.path(), origin.bare.to_str().unwrap()))
        .await
        .unwrap();
    let mirror_dir = state.path().join("mirror.git");
    assert!(mirror_dir.join("HEAD").exists());
    assert_eq!(
        git(&mirror_dir, &["rev-parse", "--is-bare-repository"]),
        "true"
    );
    let entries: Vec<_> = std::fs::read_dir(state.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(entries, vec![std::ffi::OsString::from("mirror.git")]);
}

#[tokio::test]
async fn fetch_uses_repo_url_and_push_uses_push_url() {
    // Two separate bare repos: fetching must read the first, and promote's push must land
    // only on the second.
    let fetch_origin = Origin::new();
    let commit = fetch_origin.commit("first", "unstable");
    let push_origin = Origin::new();
    let state = tempfile::tempdir().unwrap();
    let mut server_config = config(state.path(), fetch_origin.bare.to_str().unwrap());
    server_config.push_url = push_origin.bare.to_str().unwrap().into();
    let mirror = Mirror::open_or_init(&server_config).await.unwrap();
    assert_eq!(mirror.head("unstable").await, Some(commit.clone()));

    mirror.promote(&commit).await.unwrap();
    assert_eq!(push_origin.bare_ref("stable"), commit);
    assert_eq!(
        git(&fetch_origin.bare, &["for-each-ref", "refs/heads/stable"]),
        "",
        "the push must not touch repo_url's remote"
    );
}

#[tokio::test]
async fn head_after_fetch() {
    let origin = Origin::new();
    let first_commit = origin.commit("first", "unstable");
    let (mirror, _state_dir) = mirror_of(&origin).await;
    assert_eq!(mirror.head("unstable").await, Some(first_commit.clone()));
    assert_eq!(mirror.head("stable").await, None);
    assert_eq!(
        mirror.subject(&first_commit).await.as_deref(),
        Some("first")
    );
    assert_eq!(mirror.subject("--output=x").await, None);
    let second_commit = origin.commit("second", "unstable");
    mirror.fetch().await.unwrap();
    assert_eq!(mirror.head("unstable").await, Some(second_commit));
}

#[tokio::test]
async fn try_head_tells_absent_from_git_error() {
    let origin = Origin::new();
    let first_commit = origin.commit("first", "unstable");
    let (mirror, state_dir) = mirror_of(&origin).await;
    assert_eq!(
        mirror.try_head("unstable").await.unwrap(),
        Some(first_commit)
    );
    assert_eq!(mirror.try_head("stable").await.unwrap(), None);
    // A broken mirror: git fails, which is not the same as "no stable branch".
    std::fs::remove_file(state_dir.path().join("mirror.git/HEAD")).unwrap();
    assert!(mirror.try_head("stable").await.is_err());
    assert_eq!(mirror.head("stable").await, None);
}

#[tokio::test]
async fn behind_strips_dirty() {
    let origin = Origin::new();
    let first_commit = origin.commit("one", "unstable");
    origin.commit("two", "unstable");
    origin.commit("three", "unstable");
    let (mirror, _state_dir) = mirror_of(&origin).await;
    assert_eq!(
        mirror
            .behind_count(&format!("{first_commit}-dirty"), "unstable")
            .await,
        Some(2)
    );
    assert_eq!(
        mirror.behind_count(&first_commit, "unstable").await,
        Some(2)
    );
}

#[tokio::test]
async fn behind_unknown_for_foreign_or_unknown() {
    let origin = Origin::new();
    origin.commit("one", "unstable");
    let (mirror, _state_dir) = mirror_of(&origin).await;
    assert_eq!(mirror.behind_count("unknown", "unstable").await, None);
    assert_eq!(mirror.behind_count(&"a".repeat(40), "unstable").await, None);
    assert_eq!(mirror.behind_count("--help", "unstable").await, None);
}

#[tokio::test]
async fn promote_rejects_non_ancestor() {
    let origin = Origin::new();
    let first_commit = origin.commit("one", "unstable");
    origin.commit("two", "stable");
    // A commit on a divergent line: on a side branch, not an ancestor of unstable.
    git(&origin.work, &["checkout", "-b", "side", &first_commit]);
    let side = origin.commit("side", "side");
    git(&origin.work, &["checkout", "unstable"]);
    let (mirror, _state_dir) = mirror_of(&origin).await;
    assert!(mirror.promote(&side).await.is_err());
    assert!(mirror.promote(&"b".repeat(40)).await.is_err());
    assert!(mirror.promote("--delete").await.is_err());
    // stable is not an ancestor of c1 (stable is ahead), so c1 is also rejected.
    assert!(mirror.promote(&first_commit).await.is_err());
}

#[tokio::test]
async fn promote_fast_forwards_stable() {
    let origin = Origin::new();
    let first_commit = origin.commit("one", "stable");
    git(
        &origin.work,
        &["push", "origin", "HEAD:refs/heads/unstable"],
    );
    let second_commit = origin.commit("two", "unstable");
    let third_commit = origin.commit("three", "unstable");
    let (mirror, _state_dir) = mirror_of(&origin).await;
    assert_eq!(mirror.promote_candidate().await, Some(third_commit.clone()));
    mirror.promote(&second_commit).await.unwrap();
    assert_eq!(origin.bare_ref("stable"), second_commit);
    assert_ne!(first_commit, second_commit);
    mirror.fetch().await.unwrap();
    assert_eq!(mirror.head("stable").await, Some(second_commit));
    assert_eq!(mirror.promote_candidate().await, Some(third_commit));
}

#[tokio::test]
async fn promote_candidate_none_when_equal() {
    let origin = Origin::new();
    origin.commit("one", "stable");
    origin.commit("two", "unstable");
    git(&origin.work, &["push", "origin", "HEAD:refs/heads/stable"]);
    let (mirror, _state_dir) = mirror_of(&origin).await;
    assert_eq!(mirror.promote_candidate().await, None);
}

#[tokio::test]
async fn fetch_error_is_err() {
    let state = tempfile::tempdir().unwrap();
    let bogus = state.path().join("does-not-exist.git");
    let server_config = config(state.path(), bogus.to_str().unwrap());
    // open_or_init tolerates a failing first fetch; fetch() reports it.
    let mirror = Mirror::open_or_init(&server_config).await.unwrap();
    assert!(mirror.fetch().await.is_err());
    assert_eq!(mirror.head("unstable").await, None);
}

#[tokio::test]
async fn promote_uses_the_configured_channels() {
    let origin = Origin::new();
    origin.commit("one", "release");
    git(&origin.work, &["push", "origin", "HEAD:refs/heads/main"]);
    let second_commit = origin.commit("two", "main");
    let state = tempfile::tempdir().unwrap();
    let mut server_config = config(state.path(), origin.bare.to_str().unwrap());
    server_config.promote = Some(lodestar_proto::PromoteChannels {
        from: "main".into(),
        to: "release".into(),
    });
    let mirror = Mirror::open_or_init(&server_config).await.unwrap();
    assert_eq!(
        mirror.promote_candidate().await,
        Some(second_commit.clone())
    );
    mirror.promote(&second_commit).await.unwrap();
    assert_eq!(origin.bare_ref("release"), second_commit);
}

#[tokio::test]
async fn promote_disabled() {
    let origin = Origin::new();
    origin.commit("one", "stable");
    git(
        &origin.work,
        &["push", "origin", "HEAD:refs/heads/unstable"],
    );
    let second_commit = origin.commit("two", "unstable");
    let state = tempfile::tempdir().unwrap();
    let mut server_config = config(state.path(), origin.bare.to_str().unwrap());
    server_config.promote = None;
    let mirror = Mirror::open_or_init(&server_config).await.unwrap();
    assert_eq!(mirror.promote_candidate().await, None);
    assert!(mirror.promote(&second_commit).await.is_err());
    assert_ne!(origin.bare_ref("stable"), second_commit);
}

fn write_lock_file(dir: &Path, content: &str) {
    std::fs::write(dir.join("flake.lock"), content).unwrap();
}

/// Origin with a first commit that has a `flake.lock`.
fn origin_with_lock() -> (Origin, String) {
    let origin = Origin::new();
    write_lock_file(&origin.work, "{}\n");
    git(&origin.work, &["add", "flake.lock"]);
    let base = origin.commit("lock", "unstable");
    (origin, base)
}

#[tokio::test]
async fn worktree_checks_out_channel_head() {
    let (origin, base) = origin_with_lock();
    let (mirror, _state) = mirror_of(&origin).await;
    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path().join("wt");
    assert_eq!(mirror.worktree("unstable", &dir).await.unwrap(), base);
    assert_eq!(
        std::fs::read_to_string(dir.join("flake.lock")).unwrap(),
        "{}\n"
    );
    // Again over the existing directory.
    assert_eq!(mirror.worktree("unstable", &dir).await.unwrap(), base);
    mirror.remove_worktree(&dir).await;
    assert!(!dir.exists());
    mirror.remove_worktree(&dir).await;
    assert!(mirror.worktree("../x", &dir).await.is_err());
    assert!(mirror.worktree("missing", &dir).await.is_err());
}

#[tokio::test]
async fn worktree_at_checks_out_a_commit() {
    let (origin, base) = origin_with_lock();
    let (mirror, _state) = mirror_of(&origin).await;
    write_lock_file(&origin.work, "{\"next\":true}\n");
    git(&origin.work, &["add", "flake.lock"]);
    origin.commit("next", "unstable");
    mirror.fetch().await.unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path().join("wt");
    mirror.worktree_at(&base, &dir).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("flake.lock")).unwrap(),
        "{}\n"
    );
    assert_eq!(git(&dir, &["rev-parse", "HEAD"]), base);
    // Again over the existing (stale) worktree.
    mirror.worktree_at(&base, &dir).await.unwrap();
    mirror.remove_worktree(&dir).await;
    assert!(!dir.exists());
    assert!(mirror.worktree_at("--detach", &dir).await.is_err());
    assert!(mirror.worktree_at("unstable", &dir).await.is_err());
    let unknown = "0".repeat(40);
    assert!(mirror.worktree_at(&unknown, &dir).await.is_err());
    assert!(!dir.exists());
}

#[tokio::test]
async fn push_lock_fast_forwards_with_lodestar_identity() {
    let (origin, base) = origin_with_lock();
    let (mirror, _state) = mirror_of(&origin).await;
    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path().join("wt");
    mirror.worktree("unstable", &dir).await.unwrap();
    write_lock_file(&dir, "{\"nodes\":1}\n");
    let commit = mirror
        .push_lock(&dir, "unstable", &base, "chore(x): bump")
        .await
        .unwrap();
    assert_eq!(origin.bare_ref("unstable"), commit);
    assert_eq!(
        git(&origin.bare, &["rev-parse", &format!("{commit}^")]),
        base
    );
    assert_eq!(
        git(
            &origin.bare,
            &["log", "-1", "--format=%an <%ae>|%cn <%ce>|%s", &commit]
        ),
        "Lodestar <lodestar@vanwaaij.com>|Lodestar <lodestar@vanwaaij.com>|chore(x): bump"
    );
    assert_eq!(
        git(&origin.bare, &["diff", "--name-only", &base, &commit]),
        "flake.lock"
    );
    assert_eq!(mirror.head("unstable").await, Some(commit));
    mirror.remove_worktree(&dir).await;
}

#[tokio::test]
async fn push_lock_reports_moved_channel_and_pushes_nothing() {
    let (origin, base) = origin_with_lock();
    let (mirror, _state) = mirror_of(&origin).await;
    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path().join("wt");
    mirror.worktree("unstable", &dir).await.unwrap();
    write_lock_file(&dir, "{\"nodes\":1}\n");
    let moved = origin.commit("someone else", "unstable");
    match mirror
        .push_lock(&dir, "unstable", &base, "chore: bump")
        .await
    {
        Err(lodestar_server::mirror::PushError::ChannelMoved { expected, actual }) => {
            assert_eq!(expected, base);
            assert_eq!(actual, moved);
        }
        other => panic!("expected ChannelMoved, got {other:?}"),
    }
    assert_eq!(origin.bare_ref("unstable"), moved);
    mirror.remove_worktree(&dir).await;
}

#[tokio::test]
async fn push_lock_rejects_bad_input_and_foreign_changes() {
    use lodestar_server::mirror::PushError;
    let (origin, base) = origin_with_lock();
    let (mirror, _state) = mirror_of(&origin).await;
    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path().join("wt");
    mirror.worktree("unstable", &dir).await.unwrap();
    // Nothing changed.
    assert!(matches!(
        mirror.push_lock(&dir, "unstable", &base, "m").await,
        Err(PushError::Rejected(_))
    ));
    write_lock_file(&dir, "{\"nodes\":1}\n");
    for (channel, hash, message) in [
        ("-bad", base.as_str(), "m"),
        ("unstable", "--force", "m"),
        ("unstable", base.as_str(), "two\nlines"),
        ("unstable", base.as_str(), "nul\0"),
        ("unstable", base.as_str(), ""),
    ] {
        assert!(matches!(
            mirror.push_lock(&dir, channel, hash, message).await,
            Err(PushError::Rejected(_))
        ));
    }
    // Another file changed too.
    std::fs::write(dir.join("other.txt"), "x").unwrap();
    assert!(matches!(
        mirror.push_lock(&dir, "unstable", &base, "m").await,
        Err(PushError::Rejected(_))
    ));
    assert_eq!(origin.bare_ref("unstable"), base);
    mirror.remove_worktree(&dir).await;
}

#[tokio::test]
async fn push_lock_rejects_a_deleted_lock() {
    use lodestar_server::mirror::PushError;
    let (origin, base) = origin_with_lock();
    let (mirror, _state) = mirror_of(&origin).await;
    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path().join("wt");
    mirror.worktree("unstable", &dir).await.unwrap();
    std::fs::remove_file(dir.join("flake.lock")).unwrap();
    assert!(matches!(
        mirror.push_lock(&dir, "unstable", &base, "m").await,
        Err(PushError::Rejected(_))
    ));
    assert_eq!(origin.bare_ref("unstable"), base);
    mirror.remove_worktree(&dir).await;
}

#[tokio::test]
async fn push_lock_rejects_an_untracked_new_lock() {
    use lodestar_server::mirror::PushError;
    let origin = Origin::new();
    let base = origin.commit("no lock", "unstable");
    let (mirror, _state) = mirror_of(&origin).await;
    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path().join("wt");
    mirror.worktree("unstable", &dir).await.unwrap();
    write_lock_file(&dir, "{}\n");
    assert!(matches!(
        mirror.push_lock(&dir, "unstable", &base, "m").await,
        Err(PushError::Rejected(_))
    ));
    assert_eq!(origin.bare_ref("unstable"), base);
    mirror.remove_worktree(&dir).await;
}

#[tokio::test]
async fn push_lock_rejects_the_promote_target() {
    use lodestar_server::mirror::PushError;
    let (origin, _base) = origin_with_lock();
    // Default promote pair: unstable -> stable.
    origin.commit("lock on stable", "stable");
    let stable = origin.bare_ref("stable");
    let (mirror, _state) = mirror_of(&origin).await;
    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path().join("wt");
    mirror.worktree("stable", &dir).await.unwrap();
    write_lock_file(&dir, "{\"nodes\":1}\n");
    assert!(matches!(
        mirror.push_lock(&dir, "stable", &stable, "m").await,
        Err(PushError::Rejected(_))
    ));
    assert_eq!(origin.bare_ref("stable"), stable);
    mirror.remove_worktree(&dir).await;

    // A custom target, and "stable" when promote is disabled.
    for (promote, target) in [
        (
            Some(lodestar_proto::PromoteChannels {
                from: "unstable".into(),
                to: "release".into(),
            }),
            "release",
        ),
        (None, "stable"),
    ] {
        let (origin, _base) = origin_with_lock();
        origin.commit("target", target);
        let head = origin.bare_ref(target);
        let state = tempfile::tempdir().unwrap();
        let mut settings = config(state.path(), origin.bare.to_str().unwrap());
        settings.promote = promote;
        let mirror = Mirror::open_or_init(&settings).await.unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let dir = scratch.path().join("wt");
        mirror.worktree(target, &dir).await.unwrap();
        write_lock_file(&dir, "{\"nodes\":1}\n");
        assert!(matches!(
            mirror.push_lock(&dir, target, &head, "m").await,
            Err(PushError::Rejected(_))
        ));
        assert_eq!(origin.bare_ref(target), head);
        mirror.remove_worktree(&dir).await;
    }
}
