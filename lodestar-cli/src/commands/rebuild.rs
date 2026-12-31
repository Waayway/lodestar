//! `lodestar rebuild`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use lodestar_proto::ChannelView;
use serde_json::json;

use crate::client::Client;
use crate::wait::wait_for_applies;

fn agent_note(host: &str, status: &str) -> String {
    match status {
        "202" => format!("{host}: agent started the apply"),
        "200" => format!("{host}: agent had already run this apply"),
        "409" => format!("{host}: agent is busy with another apply; the server will retry"),
        "unreachable" => format!(
            "{host}: agent unreachable; the apply is recorded and the server will re-send it when the host comes online"
        ),
        other => format!("{host}: agent answered {other}"),
    }
}

/// The commit an apply on `channel` (of `host`, when given) will wait for: the channel is
/// building, or the gate is on (some channel has a build) and the channel's head has no result
/// yet. `None` when nothing is known or nothing waits (darwin hosts never wait). `repo` narrows
/// the channel match to that repo's own entry when the channel name is shared (design 6.3); it
/// is ignored for a host whose own repo is unknown (an old server).
async fn awaited_build(
    client: &Client,
    host: Option<&str>,
    channel: Option<&str>,
    repo: Option<&str>,
) -> Option<String> {
    let (channel, repo) = match host {
        Some(host) => {
            let snapshot = client.snapshot().await.ok()?;
            let view = snapshot
                .hosts
                .into_iter()
                .find(|view| view.name.eq_ignore_ascii_case(host))?;
            if view.os == "darwin" {
                return None;
            }
            (view.channel, view.repo)
        }
        None => (channel?.to_string(), repo.map(String::from)),
    };
    let channels: Vec<ChannelView> = client.get("/api/builds").await.ok()?;
    let gate_on = channels.iter().any(|view| view.build.is_some());
    let view = channels
        .into_iter()
        .find(|view| view.name == channel && (repo.is_none() || view.repo == repo))?;
    match view.build {
        Some(build) if build.state == "building" => Some(build.commit),
        None if gate_on => view.head,
        _ => None,
    }
}

/// The repo to scope `--channel <channel>` to: `repo` when given; otherwise `None` when the
/// old, unscoped route already resolves it (an old server, or at most one repo has hosts on
/// this channel); an error when several repos have hosts on it and `repo` was not given
/// (design 6.3).
async fn resolve_channel_repo(
    client: &Client,
    channel: &str,
    repo: Option<String>,
) -> Result<Option<String>> {
    if repo.is_some() {
        return Ok(repo);
    }
    let snapshot = client.snapshot().await?;
    let repos: BTreeSet<&str> = snapshot
        .channels
        .iter()
        .filter(|view| view.name == channel)
        .filter_map(|view| view.repo.as_deref())
        .collect();
    if repos.len() <= 1 {
        return Ok(None);
    }
    bail!(
        "channel {channel} is in repos {}: add --repo",
        repos.into_iter().collect::<Vec<_>>().join(", ")
    );
}

pub(super) async fn rebuild(
    client: &Client,
    host: Option<String>,
    channel: Option<String>,
    repo: Option<String>,
    wait: bool,
    timeout: Duration,
    out: &mut impl Write,
) -> Result<i32> {
    // host name -> apply id
    let mut ids: BTreeMap<String, String> = BTreeMap::new();
    let resolved_repo = match &channel {
        Some(name) => resolve_channel_repo(client, name, repo).await?,
        None => None,
    };
    if host.is_some() != channel.is_some()
        && let Some(commit) = awaited_build(
            client,
            host.as_deref(),
            channel.as_deref(),
            resolved_repo.as_deref(),
        )
        .await
    {
        let short = commit.get(..7).unwrap_or(&commit);
        writeln!(out, "waiting for the build of {short} on the builder…")?;
        out.flush()?;
    }
    match (host, channel) {
        (Some(host), None) => {
            let response = client
                .post_apply(&format!("/api/hosts/{host}/apply"), json!({}))
                .await?;
            let id = response["apply_id"]
                .as_str()
                .context("response has no apply_id")?;
            let agent_status = response["agent_status"].as_str().unwrap_or("?");
            writeln!(
                out,
                "apply_id {id}\nagent_status {agent_status}\n{}",
                agent_note(&host, agent_status)
            )?;
            ids.insert(host, id.to_string());
        }
        (None, Some(channel)) => {
            let path = match &resolved_repo {
                Some(name) => format!("/api/repos/{name}/channels/{channel}/apply"),
                None => format!("/api/channels/{channel}/apply"),
            };
            let response = client.post_apply(&path, json!({})).await?;
            let apply_ids = response["apply_ids"]
                .as_object()
                .context("response has no apply_ids")?;
            if apply_ids.is_empty() {
                writeln!(
                    out,
                    "nothing to apply: every machine on {channel} is up to date"
                )?;
            }
            for (host, id) in apply_ids {
                let agent_status = response["agent_status"][host].as_str().unwrap_or("?");
                writeln!(
                    out,
                    "{host}: apply_id {} agent_status {agent_status}",
                    id.as_str().unwrap_or("?")
                )?;
                if agent_status == "unreachable" {
                    writeln!(out, "{}", agent_note(host, agent_status))?;
                }
                ids.insert(host.clone(), id.as_str().unwrap_or_default().to_string());
            }
        }
        _ => bail!("give either a host or --channel <name>"),
    }
    if !wait {
        return Ok(0);
    }
    wait_for_applies(client, &ids, timeout, out).await
}
