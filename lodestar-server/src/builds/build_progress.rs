//! What a running build is doing right now: kept in memory only (`AppState::build_progress`),
//! one entry per commit currently building, so the dashboard can show where it is stuck without
//! reading the whole log.

use std::collections::BTreeMap;

use lodestar_proto::{BuildCounters, BuildProgressView, HostProgressView};

use crate::clock::now;

/// The phase a build is in; also the marker Lodestar writes to the log at each transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildPhase {
    Evaluate,
    Copy,
    Build,
    Verify,
    Publish,
    Index,
}

impl BuildPhase {
    pub fn label(self) -> &'static str {
        match self {
            BuildPhase::Evaluate => "evaluate",
            BuildPhase::Copy => "copy",
            BuildPhase::Build => "build",
            BuildPhase::Verify => "verify",
            BuildPhase::Publish => "publish",
            BuildPhase::Index => "index",
        }
    }
}

/// One host's place in the current phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostPhase {
    Queued,
    Evaluating,
    Copying,
    Building,
    Built,
    Failed,
}

impl HostPhase {
    fn label(self) -> &'static str {
        match self {
            HostPhase::Queued => "queued",
            HostPhase::Evaluating => "evaluating",
            HostPhase::Copying => "copying",
            HostPhase::Building => "building",
            HostPhase::Built => "built",
            HostPhase::Failed => "failed",
        }
    }
}

/// The live state of one commit's build, from the gate starting it to it finishing.
#[derive(Clone, Debug)]
pub struct BuildProgress {
    phase: BuildPhase,
    started_at: i64,
    phase_started_at: i64,
    last_output_at: i64,
    hosts: BTreeMap<String, HostPhase>,
    activity: Option<String>,
    counters: Option<(u64, u64)>,
}

impl BuildProgress {
    pub fn new(hosts: impl IntoIterator<Item = String>) -> Self {
        let started_at = now();
        Self {
            phase: BuildPhase::Evaluate,
            started_at,
            phase_started_at: started_at,
            last_output_at: started_at,
            hosts: hosts
                .into_iter()
                .map(|host| (host, HostPhase::Queued))
                .collect(),
            activity: None,
            counters: None,
        }
    }

    pub fn set_phase(&mut self, phase: BuildPhase) {
        self.phase = phase;
        self.phase_started_at = now();
    }

    pub fn set_host_phase(&mut self, host: &str, phase: HostPhase) {
        self.hosts.insert(host.to_string(), phase);
    }

    /// Records a line of build output: moves `last_output_at` and keeps it as the current
    /// activity (trimmed, so a very long line does not blow up the snapshot).
    pub fn saw_output(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        self.last_output_at = now();
        self.activity = Some(text.chars().take(200).collect());
    }

    pub fn set_counters(&mut self, done: u64, expected: u64) {
        self.counters = Some((done, expected));
    }

    pub fn last_output_at(&self) -> i64 {
        self.last_output_at
    }

    pub fn to_view(&self, commit: &str) -> BuildProgressView {
        BuildProgressView {
            commit: commit.to_string(),
            phase: self.phase.label().to_string(),
            started_at: self.started_at,
            phase_started_at: self.phase_started_at,
            last_output_at: self.last_output_at,
            activity: self.activity.clone(),
            counters: self
                .counters
                .map(|(done, expected)| BuildCounters { done, expected }),
            hosts: self
                .hosts
                .iter()
                .map(|(name, phase)| HostProgressView {
                    name: name.clone(),
                    state: phase.label().to_string(),
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_progress_queues_every_host_in_the_evaluate_phase() {
        let progress = BuildProgress::new(["a".to_string(), "b".to_string()]);
        let view = progress.to_view("abc123");
        assert_eq!(view.phase, "evaluate");
        assert_eq!(view.hosts.len(), 2);
        assert!(view.hosts.iter().all(|host| host.state == "queued"));
        assert!(view.activity.is_none());
    }

    #[test]
    fn output_updates_activity_and_last_output_at() {
        let mut progress = BuildProgress::new(["a".to_string()]);
        let before = progress.last_output_at();
        progress.saw_output("  building '/nix/store/x.drv'  ");
        assert_eq!(
            progress.to_view("abc123").activity.as_deref(),
            Some("building '/nix/store/x.drv'")
        );
        assert!(progress.last_output_at() >= before);
    }

    #[test]
    fn blank_output_does_not_overwrite_activity() {
        let mut progress = BuildProgress::new(["a".to_string()]);
        progress.saw_output("building");
        progress.saw_output("   ");
        assert_eq!(
            progress.to_view("abc123").activity.as_deref(),
            Some("building")
        );
    }
}
