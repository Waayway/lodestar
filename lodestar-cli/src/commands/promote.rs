//! `lodestar promote`.

use std::io::Write;

use anyhow::{Result, anyhow, bail};
use lodestar_proto::{PromoteChannels, RepoView, Snapshot};
use serde_json::json;

use crate::client::Client;
use crate::display::short;

pub(super) async fn promote(
    client: &Client,
    repo: Option<String>,
    yes: bool,
    out: &mut impl Write,
) -> Result<i32> {
    let snapshot = client.snapshot().await?;
    if snapshot.repos.is_empty() {
        // An old server (design 6.3): there is only ever the one configured pair.
        let Some(pair) = snapshot.promote.clone() else {
            bail!("promote is disabled on this server");
        };
        let candidate = snapshot.promote_candidate.clone();
        return finish(&snapshot, client, None, &pair, candidate, yes, out).await;
    }
    let repo_view = select_repo(&snapshot, repo.as_deref())?;
    let Some(pair) = repo_view.promote.clone() else {
        bail!("promote is disabled for repo {}", repo_view.name);
    };
    let name = repo_view.name.clone();
    let candidate = repo_view.promote_candidate.clone();
    finish(&snapshot, client, Some(&name), &pair, candidate, yes, out).await
}

/// The repo to promote: `repo` when given (error if unknown), else the only configured repo
/// with promote on (error if none or several, design 6.3).
fn select_repo<'a>(snapshot: &'a Snapshot, repo: Option<&str>) -> Result<&'a RepoView> {
    if let Some(name) = repo {
        return snapshot
            .repos
            .iter()
            .find(|view| view.name == name)
            .ok_or_else(|| unknown_repo(snapshot, name));
    }
    let on: Vec<&RepoView> = snapshot
        .repos
        .iter()
        .filter(|view| view.promote.is_some())
        .collect();
    match on.len() {
        0 => bail!("promote is disabled on this server"),
        1 => Ok(on[0]),
        _ => {
            let names: Vec<&str> = on.iter().map(|view| view.name.as_str()).collect();
            bail!(
                "promote is on in repos {}: add --repo <name>",
                names.join(", ")
            );
        }
    }
}

fn unknown_repo(snapshot: &Snapshot, name: &str) -> anyhow::Error {
    let names: Vec<&str> = snapshot
        .repos
        .iter()
        .map(|view| view.name.as_str())
        .collect();
    anyhow!("unknown repo {name} (known: {})", names.join(", "))
}

/// Shows the candidate (and, with `--yes`, promotes it); `repo_name` is `None` only for an old
/// server (`snapshot.repos` empty: the old, unscoped route), `Some` once a repo was resolved
/// from `snapshot.repos` - always, once the server sends any (the new
/// `/api/repos/{repo}/promote` route, even with just one configured repo).
async fn finish(
    snapshot: &Snapshot,
    client: &Client,
    repo_name: Option<&str>,
    pair: &PromoteChannels,
    candidate: Option<String>,
    yes: bool,
    out: &mut impl Write,
) -> Result<i32> {
    let Some(commit) = candidate else {
        writeln!(out, "nothing to promote: {} is up to date", pair.to)?;
        return Ok(0);
    };
    let subject = snapshot
        .channels
        .iter()
        .find(|channel| channel.name == pair.from && channel.repo.as_deref() == repo_name)
        .and_then(|channel| {
            (channel.head.as_deref() == Some(&commit))
                .then(|| channel.head_subject.clone())
                .flatten()
        });
    writeln!(
        out,
        "promote candidate ({} -> {}): {} {}",
        pair.from,
        pair.to,
        short(&commit),
        subject.unwrap_or_default()
    )?;
    if !yes {
        writeln!(out, "re-run with --yes to move {} to this commit", pair.to)?;
        return Ok(1);
    }
    let path = match repo_name {
        Some(name) => format!("/api/repos/{name}/promote"),
        None => "/api/promote".to_string(),
    };
    client.post(&path, json!({ "commit": commit })).await?;
    writeln!(out, "{} promoted to {}", pair.to, short(&commit))?;
    Ok(0)
}
