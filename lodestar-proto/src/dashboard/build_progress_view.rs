use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{BuildCounters, HostProgressView};

/// Where a running build is right now: pushed over the WebSocket on every phase change and at
/// most once a second otherwise, and carried on [`crate::BuildView`] while a commit builds.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub struct BuildProgressView {
    /// Which commit this is the progress of: the `BuildProgress(...)` WebSocket message carries
    /// no other way to tell builds of different commits (several channels can build at once)
    /// apart, unlike `BuildView.progress`, which is already under its own commit.
    pub commit: String,
    /// `evaluate`, `copy`, `build`, `verify`, `publish` or `index`.
    pub phase: String,
    #[ts(type = "number")]
    pub started_at: i64,
    #[ts(type = "number")]
    pub phase_started_at: i64,
    /// Unix seconds of the newest build output line; stale for a while says the build is
    /// stuck, not necessarily dead.
    #[ts(type = "number")]
    pub last_output_at: i64,
    /// The last non-blank output line (building/copying X, or a derivation name).
    pub activity: Option<String>,
    pub counters: Option<BuildCounters>,
    pub hosts: Vec<HostProgressView>,
}
