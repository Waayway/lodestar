//! Evaluating a repo's `lodestar.hosts` flake output (design 4): running the same confined,
//! lock-checked `nix eval` the updater already uses (`updates::nix_runner`, which wraps
//! `nix_sandbox.rs` and `flake_lock.rs`) against a worktree of the repo's mirror at a channel's
//! head, validating what it prints, and caching the raw result by commit so an unchanged head
//! costs nothing. `host_rule::resolve_channels` then turns the per-channel raw lists into the
//! repo's new host list (4.3).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

use lodestar_proto::{HostRole, PromoteChannels};
use serde::Deserialize;

use crate::config::{
    HostsSource, ManagedHost, OnlineSource, check_tailscale_identities, valid_host_name,
};
use crate::mirror::valid_channel;
use crate::updates::nix_runner::NixRunner;

use super::host_rule::{ChannelHosts, resolve_channels};
use super::repo::Repo;

/// Design 4.2: a bigger output, or more hosts than this, is refused rather than parsed.
const MAX_HOSTS_JSON_BYTES: usize = 1024 * 1024;
const MAX_HOSTS: usize = 500;
/// Design 4.2: the promote pair plus every channel a listed host names, at most this many.
const MAX_CHANNELS: usize = 8;
/// Design 4.4's default; not yet wired to a config option (the NixOS module option,
/// `hostsEval.timeoutSecs`, is PR 10's scope - see the PR 7 report).
pub const HOSTS_EVAL_TIMEOUT: Duration = Duration::from_secs(300);

/// One entry of the flake's `{<host>: {channel, user, os, system, ...}}` output, before the
/// per-entry checks of design 4.2. Nix's own attribute names are camelCase
/// (`nix/lib/hostsFrom.nix`), unlike `hosts.json`'s snake case.
#[derive(Deserialize)]
struct FlakeHost {
    channel: String,
    user: String,
    os: String,
    system: String,
    #[serde(default)]
    role: Option<HostRole>,
    #[serde(default)]
    location: Option<String>,
    #[serde(default, rename = "dnsName")]
    dns_name: Option<String>,
    #[serde(default, rename = "nodeId")]
    node_id: Option<String>,
}

/// Design 4.2: name as `valid_host_name`, channel a valid branch name, os `linux` or `darwin`,
/// system `[a-z0-9_]+-[a-z]+`, user set.
fn validate_entry(name: &str, raw: FlakeHost) -> Result<ManagedHost, String> {
    if !valid_host_name(name) {
        return Err(format!("invalid host name {name:?}"));
    }
    if !valid_channel(&raw.channel) {
        return Err(format!("invalid channel {:?}", raw.channel));
    }
    if raw.os != "linux" && raw.os != "darwin" {
        return Err(format!(
            "os must be \"linux\" or \"darwin\", got {:?}",
            raw.os
        ));
    }
    if !valid_system(&raw.system) {
        return Err(format!("invalid system {:?}", raw.system));
    }
    if raw.user.is_empty() {
        return Err("user must be set".into());
    }
    Ok(ManagedHost {
        name: name.to_string(),
        system: raw.system,
        user: raw.user,
        channel: raw.channel,
        os: raw.os,
        node_id: raw.node_id,
        dns_name: raw.dns_name,
        role: raw.role,
        location: raw.location,
    })
}

/// `[a-z0-9_]+-[a-z]+` (design 4.2), e.g. `x86_64-linux`, `aarch64-darwin`.
fn valid_system(system: &str) -> bool {
    let Some((arch, os)) = system.split_once('-') else {
        return false;
    };
    !arch.is_empty()
        && arch
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && !os.is_empty()
        && os.chars().all(|c| c.is_ascii_lowercase())
}

/// Parses and validates the flake's JSON output. A bad entry is dropped and named in
/// `repo_name`'s log line (design 4.2); the call fails only when the whole output (or the
/// evaluation itself) is unusable.
fn parse_hosts(json: &str, repo_name: &str) -> Result<Vec<ManagedHost>, String> {
    if json.len() > MAX_HOSTS_JSON_BYTES {
        return Err(format!(
            "hosts output is larger than {MAX_HOSTS_JSON_BYTES} bytes"
        ));
    }
    let raw: BTreeMap<String, serde_json::Value> = serde_json::from_str(json)
        .map_err(|error| format!("hosts output is not a JSON object of hosts: {error}"))?;
    if raw.len() > MAX_HOSTS {
        return Err(format!("hosts output names more than {MAX_HOSTS} hosts"));
    }
    let mut hosts = Vec::with_capacity(raw.len());
    for (name, value) in raw {
        let parsed = serde_json::from_value::<FlakeHost>(value)
            .map_err(|error| error.to_string())
            .and_then(|raw_host| validate_entry(&name, raw_host));
        match parsed {
            Ok(host) => hosts.push(host),
            Err(reason) => eprintln!(
                "lodestar-server: repo {repo_name:?}: dropped host {name:?} from its flake's hosts: {reason}"
            ),
        }
    }
    Ok(hosts)
}

/// The raw host list `attr` prints at `commit` in `repo`'s mirror, from `repo`'s cache when
/// already known there, otherwise evaluated in a fresh worktree at `eval_dir`, confined and
/// timed out like every other evaluation of a channel's flake.
async fn hosts_at_commit(
    nix: &dyn NixRunner,
    repo: &Repo,
    eval_dir: &Path,
    commit: &str,
    attr: &str,
    timeout: Duration,
) -> Result<Vec<ManagedHost>, String> {
    if let Some(hosts) = repo.hosts_cache.lock().await.get(commit) {
        return Ok(hosts.clone());
    }
    repo.mirror
        .worktree_at(commit, eval_dir)
        .await
        .map_err(|error| format!("preparing the worktree: {error:#}"))?;
    let evaluated = nix.eval_hosts(eval_dir, attr, timeout).await;
    repo.mirror.remove_worktree(eval_dir).await;
    let hosts = parse_hosts(&evaluated?, &repo.name)?;
    repo.hosts_cache
        .lock()
        .await
        .insert(commit.to_string(), hosts.clone());
    Ok(hosts)
}

/// Which channels to evaluate this round (design 4.2): the promote pair, then every channel the
/// repo's current hosts name, capped at `MAX_CHANNELS`. The order is also 4.3's tie-break
/// precedence: the promote `from` before `to`, then every other channel by name.
fn channels_to_evaluate(
    promote: Option<&PromoteChannels>,
    previous: &[ManagedHost],
) -> Vec<String> {
    let mut channels = Vec::new();
    if let Some(promote) = promote {
        channels.push(promote.from.clone());
        channels.push(promote.to.clone());
    }
    let mut others: BTreeSet<String> = previous.iter().map(|host| host.channel.clone()).collect();
    for channel in &channels {
        others.remove(channel);
    }
    channels.extend(others);
    channels.truncate(MAX_CHANNELS);
    channels
}

/// Refreshes `repo`'s runtime host list from its flake (design 4), called after a mirror fetch:
/// a no-op for a `{kind: file}` repo. Evaluates the channels `channels_to_evaluate` names,
/// applies 4.3's channel rule, and swaps the new list in only when every evaluation this round
/// succeeded (or was already cached) and, with `online: Tailscale`, every resolved host's
/// Tailscale identity checks out (`check_tailscale_identities`, the same check a `{kind: file}`
/// repo's hosts file gets at load) - a duplicate or missing identity fails this round like any
/// other evaluation error: the repo's last good list is kept (4.5) and the problem is logged,
/// never mixed with a partial result.
pub async fn refresh_hosts(
    repo: &Repo,
    nix: &dyn NixRunner,
    state_dir: &Path,
    timeout: Duration,
    online: &OnlineSource,
) {
    let HostsSource::Flake { attr } = &repo.hosts_source else {
        return;
    };
    let previous = repo.hosts();
    let promote = repo.mirror.promote_channels();
    let channels = channels_to_evaluate(promote, &previous);
    if channels.is_empty() {
        return;
    }
    let eval_dir = state_dir.join("repos").join(&repo.name).join("eval");
    let mut lists: Vec<Vec<ManagedHost>> = Vec::with_capacity(channels.len());
    let mut evaluated_channels: Vec<String> = Vec::with_capacity(channels.len());
    for channel in &channels {
        let Some(commit) = repo.mirror.head(channel).await else {
            continue;
        };
        match hosts_at_commit(nix, repo, &eval_dir.join(channel), &commit, attr, timeout).await {
            Ok(hosts) => {
                lists.push(hosts);
                evaluated_channels.push(channel.clone());
            }
            Err(error) => {
                let message = format!("evaluating hosts at {channel} ({commit}): {error}");
                eprintln!("lodestar-server: repo {:?}: {message}", repo.name);
                repo.set_hosts_eval_error(Some(message));
                return;
            }
        }
    }
    let evaluated: Vec<ChannelHosts<'_>> = evaluated_channels
        .iter()
        .zip(&lists)
        .map(|(channel, hosts)| ChannelHosts { channel, hosts })
        .collect();
    let precedence: Vec<&str> = channels.iter().map(String::as_str).collect();
    let resolved = resolve_channels(&evaluated, &precedence, &previous);
    if matches!(online, OnlineSource::Tailscale)
        && let Err(error) = check_tailscale_identities(&resolved)
    {
        let message = format!("{error:#}");
        eprintln!("lodestar-server: repo {:?}: {message}", repo.name);
        repo.set_hosts_eval_error(Some(message));
        return;
    }
    repo.set_hosts(resolved);
    repo.set_hosts_eval_error(None);
}
