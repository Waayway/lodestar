use std::time::Duration;

use lodestar_proto::WsMessage;
use tokio::time::MissedTickBehavior;

use super::host_poll::poll_once;
use super::service_check::{CHECK_INTERVAL, Probers, check_round};
use crate::builds::prebuild_new_heads;
use crate::repos::{HOSTS_EVAL_TIMEOUT, refresh_hosts};
use crate::state::{AppState, channels};

/// Calls `refresh_hosts` for every configured repo concurrently, after a mirror fetch (design
/// 5); a no-op for a `{kind: file}` repo.
async fn refresh_all_repo_hosts(state: &AppState) {
    futures::future::join_all(state.repos.iter().map(|repo| {
        refresh_hosts(
            repo,
            state.nix.as_ref(),
            &state.config.state_dir,
            HOSTS_EVAL_TIMEOUT,
            &state.config.online,
        )
    }))
    .await;
}

/// Fetches every configured repo's mirror concurrently (design 5): one repo's fetch failing is
/// logged and does not stop or delay the others. Records each repo's outcome
/// (`lodestar_repo_fetch_ok`).
pub async fn fetch_all_repos(state: &AppState) {
    use std::sync::atomic::Ordering;

    futures::future::join_all(state.repos.iter().map(|repo| async move {
        match repo.mirror.fetch().await {
            Ok(()) => repo.fetch_ok.store(true, Ordering::Relaxed),
            Err(error) => {
                eprintln!("lodestar-server: mirror fetch ({}): {error:#}", repo.name);
                repo.fetch_ok.store(false, Ordering::Relaxed);
            }
        }
    }))
    .await;
}

/// Background loops: mirror fetch every `mirror_fetch_secs` (then prebuilds of moved channel
/// heads, the first round of every head, and `ChannelsUpdated`) and
/// agent polling every `poll_secs`, and service link checks every `CHECK_INTERVAL`. All run
/// once immediately; the checks never wait for the host poller.
pub fn spawn(state: AppState) -> Vec<tokio::task::JoinHandle<()>> {
    let mirror_state = state.clone();
    let mirror = tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(
            mirror_state.config.mirror_fetch_secs.max(1),
        ));
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            fetch_all_repos(&mirror_state).await;
            refresh_all_repo_hosts(&mirror_state).await;
            prebuild_new_heads(&mirror_state).await;
            mirror_state.broadcast(WsMessage::ChannelsUpdated(channels(&mirror_state).await));
        }
    });
    let mut tasks = vec![mirror];
    match Probers::new() {
        Ok(probers) => {
            let check_state = state.clone();
            tasks.push(tokio::spawn(async move {
                let mut tick = tokio::time::interval(CHECK_INTERVAL);
                tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
                loop {
                    tick.tick().await;
                    check_round(&check_state, &probers).await;
                }
            }));
        }
        Err(error) => eprintln!("lodestar-server: service checks disabled: {error:#}"),
    }
    if !state.config.updates.software.is_empty() {
        tasks.push(crate::updates::upstream_loop::spawn(state.clone()));
        tasks.push(crate::updates::updater_loop::spawn(state.clone()));
    }
    let agents = tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(state.config.poll_secs.max(1)));
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            poll_once(&state).await;
        }
    });
    tasks.push(agents);
    tasks
}
