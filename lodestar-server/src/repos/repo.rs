//! One repo Lodestar manages: its name, its mirror and its hosts.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crate::config::ManagedHost;
use crate::mirror::Mirror;

#[derive(Clone)]
pub struct Repo {
    pub name: String,
    pub mirror: Arc<Mirror>,
    /// The hosts this repo's `hosts` source lists (design 3.1); a host another repo also lists
    /// is not removed here (design 4.6/D3 resolves ownership from this, see `Repos::listing`).
    pub hosts: Vec<ManagedHost>,
    /// Serialises this repo's host and channel applies from mirror fetch to recorded result
    /// (design 5; promote keeps the server-wide action lock, out of this PR's scope).
    pub action_lock: Arc<tokio::sync::Mutex<()>>,
    /// Whether this repo's last mirror fetch succeeded (`lodestar_repo_fetch_ok`); true until
    /// the first fetch after start reports otherwise.
    pub fetch_ok: Arc<AtomicBool>,
}

impl Repo {
    pub fn new(name: impl Into<String>, mirror: Arc<Mirror>, hosts: Vec<ManagedHost>) -> Self {
        Self {
            name: name.into(),
            mirror,
            hosts,
            action_lock: Arc::default(),
            fetch_ok: Arc::new(AtomicBool::new(true)),
        }
    }
}
