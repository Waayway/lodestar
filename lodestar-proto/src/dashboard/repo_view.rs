use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::PromoteChannels;

/// One repo Lodestar manages, for the dashboard (design 6.1, scoped to this PR's own state
/// line rather than every field design 4.5's table lists - see `reports/pr6.md`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub struct RepoView {
    pub name: String,
    /// How many hosts this repo's own list currently names.
    pub hosts: u32,
    /// `ok`, `no host list: <error>` (never evaluated yet) or `eval failed: <error>` (keeping
    /// the last good list); always `ok` for a `{kind: file}` repo (design 4.5).
    pub state: String,
    /// This repo's own channels, each with its mirror's current head (channels with no head
    /// yet are omitted).
    pub heads: BTreeMap<String, String>,
    /// This repo's own promote pair (`from` -> `to`), or `None` when promote is disabled for
    /// it (design 6.1; additive, PR 8 - the CLI needs this per repo once several repos can each
    /// have their own pair, unlike `Snapshot.promote` which goes `None` with several repos).
    #[serde(default)]
    pub promote: Option<PromoteChannels>,
    /// The `from` head ready to promote to `to` for this repo, or `None` (additive, PR 8; same
    /// rule as `Mirror::promote_candidate`).
    #[serde(default)]
    pub promote_candidate: Option<String>,
    /// Why `promote_candidate` cannot be promoted yet (its build is not done and good); unset
    /// when it can.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub promote_blocked: Option<String>,
}
