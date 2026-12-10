use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{ActivationEvent, ApplyRecord, CheckoutStatus};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum OnlineState {
    Off,
    AgentUnreachable,
    On,
}

/// What a machine is for: a server that is always on, or someone's workstation.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum HostRole {
    Server,
    Workstation,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub struct HostView {
    pub name: String,
    /// The repo this host belongs to; always set (`"default"` with one repo). `Option` with
    /// `#[ts(optional)]` only so old fixtures that predate repos keep typechecking - the server
    /// always sends it.
    #[serde(default)]
    #[ts(optional)]
    pub repo: Option<String>,
    pub os: String,
    /// What the machine is for; unset when the host does not say.
    pub role: Option<HostRole>,
    /// Where the machine stands ("home", "hetzner", ...): free-form, so a new site needs no
    /// change here. Unset when the host does not say.
    pub location: Option<String>,
    pub channel: String,
    pub online: OnlineState,
    #[ts(type = "number | null")]
    pub last_seen: Option<i64>,
    pub running: Option<String>,
    pub running_dirty: bool,
    pub behind: Option<u32>,
    pub checkout: Option<CheckoutStatus>,
    pub last_apply: Option<ApplyRecord>,
    pub desired_apply_id: Option<String>,
    pub last_activation: Option<ActivationEvent>,
    /// Tracked software versions the host last reported.
    pub versions: BTreeMap<String, String>,
}
