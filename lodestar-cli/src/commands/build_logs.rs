//! `lodestar build logs`.

use std::io::Write;
use std::time::Duration;

use anyhow::{Result, anyhow};
use lodestar_proto::{BuildLogChunk, BuildsView, ChannelView};

use crate::client::Client;

/// How often `--follow` polls for new log bytes (the REST offset endpoint; no WebSocket here).
const FOLLOW_POLL: Duration = Duration::from_secs(1);

/// Prints `commit`'s build log (or the one `channel`/the running build resolves to); `follow`
/// keeps polling until the build ends, then the exit code is 0 for ok, 1 for failed.
pub(super) async fn logs(
    client: &Client,
    commit: Option<String>,
    channel: Option<String>,
    repo: Option<String>,
    follow: bool,
    out: &mut impl Write,
) -> Result<i32> {
    let commit = match commit {
        Some(commit) => commit,
        None => resolve_commit(client, channel.as_deref(), repo.as_deref()).await?,
    };
    let mut offset = 0;
    loop {
        let chunk: BuildLogChunk = client
            .get(&format!("/api/builds/{commit}/log?offset={offset}"))
            .await?;
        write!(out, "{}", chunk.data)?;
        offset = chunk.next;
        if chunk.eof {
            return Ok(if follow {
                exit_code(client, &commit).await
            } else {
                0
            });
        }
        if !follow {
            return Ok(0);
        }
        tokio::time::sleep(FOLLOW_POLL).await;
    }
}

/// `channel`'s current build (building now, or its head's recorded build); with neither a
/// commit nor a channel, whichever channel is building right now (the oldest by name, for a
/// deterministic pick when several are).
async fn resolve_commit(
    client: &Client,
    channel: Option<&str>,
    repo: Option<&str>,
) -> Result<String> {
    let channels: Vec<ChannelView> = client.get("/api/builds").await?;
    let in_scope = |view: &&ChannelView| {
        channel.is_none_or(|name| view.name == name)
            && (repo.is_none() || view.repo.as_deref() == repo)
    };
    match channel {
        Some(name) => channels
            .iter()
            .filter(in_scope)
            .find_map(|view| {
                view.build
                    .as_ref()
                    .map(|build| build.commit.clone())
                    .or_else(|| view.head.clone())
            })
            .ok_or_else(|| anyhow!("no channel named {name} (or it has no head yet)")),
        None => channels
            .iter()
            .filter(|view| {
                view.build
                    .as_ref()
                    .is_some_and(|build| build.state == "building")
            })
            .min_by(|a, b| a.name.cmp(&b.name))
            .map(|view| view.build.as_ref().unwrap().commit.clone())
            .ok_or_else(|| anyhow!("no build is running now; pass a commit or --channel")),
    }
}

/// 1 when `commit`'s recorded build has a failed host, 0 otherwise (including when the result
/// cannot be read: the log itself already printed what happened).
async fn exit_code(client: &Client, commit: &str) -> i32 {
    let Ok(recent) = client.get::<BuildsView>("/api/builds/recent").await else {
        return 0;
    };
    let failed = recent
        .builds
        .iter()
        .find(|build| build.commit == commit)
        .is_some_and(|build| build.hosts.iter().any(|host| !host.ok));
    i32::from(failed)
}
