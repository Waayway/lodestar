use std::collections::HashMap;

use lodestar_proto::{ActivationEvent, HostView, OnlineState};

use super::{AppState, repo_for_host};
use crate::config::ManagedHost;
use crate::db;
use crate::tailscale::PeerInfo;

pub async fn host_view(state: &AppState, host: &ManagedHost) -> HostView {
    let peers = state.online.peers(&state.hosts()).await;
    host_view_with(state, host, &peers).await
}

/// `host_view` with a `peers()` result the caller already has.
pub(crate) async fn host_view_with(
    state: &AppState,
    host: &ManagedHost,
    peers: &HashMap<String, PeerInfo>,
) -> HostView {
    let peer = peers.get(&host.name.to_lowercase());
    let online = online_state(state, &host.name, peers);
    let stored = db::load_status(&state.db, &host.name)
        .await
        .unwrap_or_else(|error| {
            eprintln!(
                "lodestar-server: loading status of {}: {error:#}",
                host.name
            );
            None
        });
    let (status, last_ok_at) = match stored {
        Some((status, received_at)) => (Some(status), received_at),
        None => (None, None),
    };
    let repo = repo_for_host(state, &host.name).await;
    let behind = match &status {
        Some(status) => {
            repo.mirror
                .behind_count(&status.running, &host.channel)
                .await
        }
        None => None,
    };
    let desired_apply_id = db::desired(&state.db, &host.name)
        .await
        .ok()
        .flatten()
        .map(|desired| desired.apply_id);
    let last_activation = db::last_audit(&state.db, &host.name, "activation")
        .await
        .ok()
        .flatten()
        .and_then(|event| serde_json::from_value::<ActivationEvent>(event.details).ok());
    HostView {
        name: host.name.clone(),
        repo: Some(repo.name.clone()),
        os: host.os.clone(),
        role: host.role.clone(),
        location: host.location.clone(),
        channel: host.channel.clone(),
        online,
        last_seen: peer.and_then(|peer| peer.last_seen).or(last_ok_at),
        running_dirty: status
            .as_ref()
            .is_some_and(|status| status.running.ends_with("-dirty")),
        running: status.as_ref().map(|status| status.running.clone()),
        behind,
        checkout: status.as_ref().map(|status| status.checkout.clone()),
        last_apply: status.and_then(|status| status.apply),
        desired_apply_id,
        last_activation,
        versions: state
            .versions
            .lock()
            .unwrap()
            .get(&host.name)
            .cloned()
            .unwrap_or_default(),
    }
}

/// Whether host `name` is on, off, or online with an unreachable agent.
pub(crate) fn online_state(
    state: &AppState,
    name: &str,
    peers: &HashMap<String, PeerInfo>,
) -> OnlineState {
    match peers.get(&name.to_lowercase()) {
        Some(peer) if peer.online => {
            let reachable = state.reachable.lock().unwrap().get(name).copied();
            if reachable == Some(true) {
                OnlineState::On
            } else {
                OnlineState::AgentUnreachable
            }
        }
        _ => OnlineState::Off,
    }
}
