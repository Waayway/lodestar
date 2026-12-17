//! `lodestar build status` and `lodestar build retry <commit>`.

use std::collections::BTreeSet;
use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use lodestar_proto::ChannelView;
use serde_json::{Value, json};

use super::build_logs;
use crate::cli::BuildAction;
use crate::client::Client;
use crate::display::age;
use crate::table::write_table;

pub(super) async fn build(
    client: &Client,
    action: BuildAction,
    out: &mut impl Write,
) -> Result<i32> {
    match action {
        BuildAction::Status => status(client, out).await,
        BuildAction::Retry { commit } => retry(client, &commit, out).await,
        BuildAction::Logs {
            commit,
            channel,
            repo,
            follow,
        } => build_logs::logs(client, commit, channel, repo, follow, out).await,
    }
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

async fn status(client: &Client, out: &mut impl Write) -> Result<i32> {
    let channels: Vec<ChannelView> = client.get("/api/builds").await?;
    let now = now();
    // Several repos only once the channels themselves name more than one (design 6.3); unlike
    // `status`, this never needs its own `/api/snapshot` round trip.
    let repo_names: BTreeSet<&str> = channels.iter().filter_map(|c| c.repo.as_deref()).collect();
    let several_repos = repo_names.len() > 1;
    let rows: Vec<Vec<String>> = channels
        .iter()
        .map(|channel| {
            let commit = channel
                .build
                .as_ref()
                .map(|build| build.commit.as_str())
                .or(channel.head.as_deref());
            let build = channel.build.as_ref();
            let mut row = vec![channel.name.clone()];
            if several_repos {
                row.push(channel.repo.clone().unwrap_or_default());
            }
            row.extend([
                commit.map_or("-".into(), |commit| {
                    commit[..commit.len().min(7)].to_string()
                }),
                build.map_or("-".into(), |build| build.state.clone()),
                build
                    .filter(|build| !build.failed_hosts.is_empty())
                    .map_or("-".into(), |build| build.failed_hosts.join(", ")),
                build
                    .and_then(|build| build.finished_at)
                    .map_or("-".into(), |at| age(now - at)),
            ]);
            row
        })
        .collect();
    let mut head = vec!["CHANNEL"];
    if several_repos {
        head.push("REPO");
    }
    head.extend(["COMMIT", "STATE", "FAILED HOSTS", "AGE"]);
    write_table(out, &head, &rows)?;
    Ok(0)
}

async fn retry(client: &Client, commit: &str, out: &mut impl Write) -> Result<i32> {
    let answer: Value = client
        .post(&format!("/api/builds/{commit}/retry"), json!({}))
        .await?;
    let hosts: Vec<&str> = answer["retried"]
        .as_array()
        .map(|hosts| hosts.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if hosts.is_empty() {
        writeln!(out, "nothing to retry: no host failed at {commit}")?;
    } else {
        writeln!(out, "retrying {}", hosts.join(", "))?;
    }
    Ok(0)
}
