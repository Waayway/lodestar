//! Shared by the host and channel apply routes: record new desired applies and send them
//! to the agents.

use axum::http::StatusCode;
use lodestar_proto::{ApplyRecord, ApplyRequest, ApplyState, WsMessage};
use sea_orm::TransactionTrait;
use serde_json::json;

use super::error::{ApiError, internal};
use crate::builds::{build_channel_for, known_failures, skips_gate};
use crate::clock::now;
use crate::config::ManagedHost;
use crate::db;
use crate::poller::agent_base;
use crate::repos::{ChannelKey, Repo};
use crate::state::{AppState, host_view, repo_for_host};

pub(super) fn find_host(state: &AppState, name: &str) -> Result<ManagedHost, ApiError> {
    state
        .hosts()
        .iter()
        .find(|host| host.name.eq_ignore_ascii_case(name))
        .cloned()
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, format!("unknown host {name}")))
}

pub(super) async fn fetch_mirror(state: &AppState) -> Result<(), ApiError> {
    state.mirror.fetch().await.map_err(|error| {
        eprintln!("lodestar-server: api: mirror fetch: {error:#}");
        ApiError(
            StatusCode::BAD_GATEWAY,
            format!("mirror fetch failed: {error:#}"),
        )
    })
}

/// Creates one new apply of `commit` per host and makes it the host's desired apply, with an
/// `apply_requested` audit row each, all in one transaction. Returns the new ids.
async fn create_applies(
    state: &AppState,
    actor: &str,
    hosts: &[&ManagedHost],
    commit: &str,
    repo_name: &str,
) -> anyhow::Result<Vec<String>> {
    let requested_at = now();
    let transaction = state.db.begin().await?;
    let mut ids = Vec::with_capacity(hosts.len());
    for host in hosts {
        let record = ApplyRecord {
            apply_id: uuid::Uuid::new_v4().to_string(),
            commit: commit.to_string(),
            state: ApplyState::Idle,
            skip_reason: None,
            message: None,
            exit_code: None,
            started_at: None,
            finished_at: None,
        };
        db::insert_apply(&transaction, &host.name, actor, requested_at, &record).await?;
        db::set_desired(&transaction, &host.name, &record.apply_id).await?;
        let details = json!({
            "apply_id": record.apply_id,
            "commit": commit,
            "channel": host.channel,
            "repo": repo_name,
        });
        db::insert_audit(
            &transaction,
            requested_at,
            Some(&host.name),
            "apply_requested",
            actor,
            details,
        )
        .await?;
        ids.push(record.apply_id);
    }
    transaction.commit().await?;
    for host in hosts {
        let view = host_view(state, host).await;
        state.broadcast(WsMessage::HostUpdated(Box::new(view)));
    }
    Ok(ids)
}

/// Sends the apply to the host's agent. Returns the agent's answer: `"202"` (started), `"200"`
/// (already ran), `"409"` (busy), `"unreachable"` (offline or no answer) or `"error"`. The
/// poller re-sends a desired apply the agent never received.
pub(super) async fn send_apply(
    state: &AppState,
    host: &ManagedHost,
    apply_id: &str,
    commit: &str,
) -> String {
    let peers = state.online.peers(&state.hosts()).await;
    let Some(base) = agent_base(&state.config, host, &peers) else {
        return "unreachable".into();
    };
    let request = ApplyRequest {
        apply_id: apply_id.to_string(),
        commit: commit.to_string(),
    };
    match state.client.apply(&base, &request).await {
        Ok(code) if matches!(code.as_u16(), 200 | 202 | 409) => code.as_u16().to_string(),
        Ok(code) => {
            eprintln!(
                "lodestar-server: {}: apply {apply_id}: agent answered {code}",
                host.name
            );
            "error".into()
        }
        Err(error) => {
            eprintln!(
                "lodestar-server: {}: apply {apply_id}: {error:#}",
                host.name
            );
            "unreachable".into()
        }
    }
}

/// How often an apply waits for a build of the head and resolves it again (the head moved while
/// it was built); one more check without a build follows the last round.
const GATE_ROUNDS: usize = 3;

/// `hosts` without those that already run `channel`'s head. A host whose distance is unknown
/// (no status yet, or a commit the mirror does not know) stays.
async fn not_up_to_date<'a>(
    state: &AppState,
    repo: &Repo,
    channel: &str,
    hosts: &[&'a ManagedHost],
) -> anyhow::Result<Vec<&'a ManagedHost>> {
    let mut behind = Vec::with_capacity(hosts.len());
    for &host in hosts {
        let count = match db::load_status(&state.db, &host.name).await? {
            Some((status, _)) => repo.mirror.behind_count(&status.running, channel).await,
            None => None,
        };
        if count != Some(0) {
            behind.push(host);
        }
    }
    Ok(behind)
}

/// Fetches the mirror of the apply's repo (design 4.6: the repo of the first host, which for a
/// channel apply is the repo of the named channel), resolves `channel`'s head there and records
/// a new desired apply of it for each host, once the head's build for the channel is done and
/// good (the build gate; refused with 409 otherwise, recording nothing). Applies of darwin
/// hosts only skip the gate. Records under that repo's action lock, so of two overlapping
/// presses the later one always records the newer head; a build is waited for outside it, then
/// the head is resolved again. With `skip_up_to_date`, hosts already running the head get no
/// apply; when that leaves none, nothing is waited for or recorded. Returns the commit and each
/// applied host with its new apply id.
pub(super) async fn request_applies<'a>(
    state: &AppState,
    actor: &str,
    hosts: &[&'a ManagedHost],
    channel: &str,
    skip_up_to_date: bool,
) -> Result<(String, Vec<(&'a ManagedHost, String)>), ApiError> {
    // A single-host apply is audited on that host.
    let audit_host = match hosts {
        [host] => Some(host.name.as_str()),
        _ => None,
    };
    let gated = !skips_gate(hosts);
    let repo = repo_for_host(state, &hosts[0].name).await;
    let key = ChannelKey::new(repo.name.clone(), channel.to_string());
    for round in 0..=GATE_ROUNDS {
        let commit = {
            let _action = repo.action_lock.lock().await;
            repo.mirror.fetch().await.map_err(|error| {
                eprintln!("lodestar-server: api: mirror fetch: {error:#}");
                ApiError(
                    StatusCode::BAD_GATEWAY,
                    format!("mirror fetch failed: {error:#}"),
                )
            })?;
            let commit = repo.mirror.head(channel).await.ok_or_else(|| {
                ApiError(
                    StatusCode::CONFLICT,
                    format!("channel {channel} has no head in the mirror"),
                )
            })?;
            let targets = if skip_up_to_date {
                not_up_to_date(state, repo, channel, hosts)
                    .await
                    .map_err(internal)?
            } else {
                hosts.to_vec()
            };
            if targets.is_empty() {
                return Ok((commit, Vec::new()));
            }
            let known = if gated {
                known_failures(state, &key, &commit)
            } else {
                Some(Vec::new())
            };
            match known {
                Some(failed) if !failed.is_empty() => {
                    let outcome = Ok(failed);
                    return Err(refuse(state, actor, audit_host, &key, &commit, outcome).await);
                }
                Some(_) => {
                    let ids = create_applies(state, actor, &targets, &commit, &repo.name)
                        .await
                        .map_err(internal)?;
                    return Ok((commit, targets.into_iter().zip(ids).collect()));
                }
                None if round == GATE_ROUNDS => {
                    let message = format!(
                        "channel {channel} kept moving while its head was built; try again"
                    );
                    let details = json!({
                        "commit": commit,
                        "channel": channel,
                        "repo": key.repo,
                        "reason": "channel kept moving",
                    });
                    return Err(audit_refusal(state, actor, audit_host, message, details).await);
                }
                None => commit,
            }
        };
        gate_apply(state, actor, audit_host, &key, &commit).await?;
    }
    unreachable!("the last round always returns")
}

/// The build gate for an apply of `commit` on `channel`: waits for its build (no-op when builds
/// are off or the channel has no Linux host) and refuses with 409 and an `apply-refused` audit
/// row when any host of the channel failed, the build could not run or its result cannot be
/// read back.
pub(super) async fn gate_apply(
    state: &AppState,
    actor: &str,
    host: Option<&str>,
    key: &ChannelKey,
    commit: &str,
) -> Result<(), ApiError> {
    let outcome = match build_channel_for(state, key, commit).await {
        Ok(failed) if failed.is_empty() => {
            if known_failures(state, key, commit).is_some() {
                return Ok(());
            }
            Err(anyhow::anyhow!("result unreadable"))
        }
        outcome => outcome,
    };
    Err(refuse(state, actor, host, key, commit, outcome).await)
}

/// Audits `apply-refused` and returns the 409 for a failed build (`Ok(failed hosts)`) or a gate
/// error.
async fn refuse(
    state: &AppState,
    actor: &str,
    host: Option<&str>,
    key: &ChannelKey,
    commit: &str,
    outcome: anyhow::Result<Vec<String>>,
) -> ApiError {
    let short = commit.get(..7).unwrap_or(commit);
    let channel = &key.channel;
    let (message, details) = match outcome {
        Ok(failed) => (
            format!(
                "build of {short} failed on the builder: {}",
                failed.join(", ")
            ),
            json!({ "commit": commit, "channel": channel, "repo": key.repo, "failed_hosts": failed }),
        ),
        Err(error) => (
            format!("build of {short} failed: {error:#}"),
            json!({ "commit": commit, "channel": channel, "repo": key.repo, "error": format!("{error:#}") }),
        ),
    };
    audit_refusal(state, actor, host, message, details).await
}

/// Records `apply-refused` with `details` and returns the 409 with `message`.
async fn audit_refusal(
    state: &AppState,
    actor: &str,
    host: Option<&str>,
    message: String,
    details: serde_json::Value,
) -> ApiError {
    eprintln!("lodestar-server: api: apply refused: {message}");
    if let Err(error) =
        db::insert_audit(&state.db, now(), host, "apply-refused", actor, details).await
    {
        eprintln!("lodestar-server: api: recording apply-refused: {error:#}");
    }
    ApiError(StatusCode::CONFLICT, message)
}
