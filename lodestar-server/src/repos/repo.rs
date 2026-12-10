//! One repo Lodestar manages: its name, its mirror and its hosts.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::{RwLock, RwLockReadGuard};

use crate::config::{HostsSource, ManagedHost};
use crate::mirror::Mirror;

#[derive(Clone)]
pub struct Repo {
    pub name: String,
    pub mirror: Arc<Mirror>,
    /// Where this repo's hosts come from (design 3.1): a static file, read once, or a flake
    /// output evaluated at runtime (design 4).
    pub hosts_source: HostsSource,
    /// The hosts this repo's `hosts` source lists (design 3.1); a host another repo also lists
    /// is not removed here (design 4.6/D3 resolves ownership from this, see `Repos::listing`).
    /// Swapped wholesale on a successful flake re-evaluation (design 5); a `{kind: file}` repo's
    /// list never changes after load.
    hosts: Arc<RwLock<Arc<Vec<ManagedHost>>>>,
    /// Raw per-commit flake host lists already evaluated (design 4.5), before 4.3's channel
    /// rule; unused for a `{kind: file}` repo.
    pub(super) hosts_cache: Arc<tokio::sync::Mutex<BTreeMap<String, Vec<ManagedHost>>>>,
    /// Serialises this repo's host and channel applies from mirror fetch to recorded result
    /// (design 5; promote keeps the server-wide action lock, out of this PR's scope).
    pub action_lock: Arc<tokio::sync::Mutex<()>>,
    /// Whether this repo's last mirror fetch succeeded (`lodestar_repo_fetch_ok`); true until
    /// the first fetch after start reports otherwise.
    pub fetch_ok: Arc<AtomicBool>,
    /// The error `hosts_eval::refresh_hosts` last hit evaluating this repo's flake (design 4.5,
    /// the dashboard's state line); `None` once a round succeeds, or always for a
    /// `{kind: file}` repo (never evaluated).
    hosts_eval_error: Arc<RwLock<Option<String>>>,
}

impl Repo {
    pub fn new(
        name: impl Into<String>,
        mirror: Arc<Mirror>,
        hosts_source: HostsSource,
        hosts: Vec<ManagedHost>,
    ) -> Self {
        Self {
            name: name.into(),
            mirror,
            hosts_source,
            hosts: Arc::new(RwLock::new(Arc::new(hosts))),
            hosts_cache: Arc::default(),
            action_lock: Arc::default(),
            fetch_ok: Arc::new(AtomicBool::new(true)),
            hosts_eval_error: Arc::default(),
        }
    }

    /// This repo's current host list; cheap (an `Arc` clone), and never stale within one call:
    /// a concurrent `set_hosts` either finished before this read or is not yet visible to it.
    pub fn hosts(&self) -> Arc<Vec<ManagedHost>> {
        self.read_hosts().clone()
    }

    fn read_hosts(&self) -> RwLockReadGuard<'_, Arc<Vec<ManagedHost>>> {
        self.hosts
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Swaps in a freshly resolved host list (design 4/4.3); only a `{kind: flake}` repo's
    /// evaluation calls this (`hosts_eval::refresh_hosts`).
    pub(super) fn set_hosts(&self, hosts: Vec<ManagedHost>) {
        *self
            .hosts
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Arc::new(hosts);
    }

    /// The error of the last evaluation round, if any (design 4.5, the dashboard's state
    /// line); always `None` for a `{kind: file}` repo.
    pub fn hosts_eval_error(&self) -> Option<String> {
        self.hosts_eval_error
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Records this round's evaluation outcome; only `hosts_eval::refresh_hosts` calls this.
    pub(super) fn set_hosts_eval_error(&self, error: Option<String>) {
        *self
            .hosts_eval_error
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = error;
    }
}
