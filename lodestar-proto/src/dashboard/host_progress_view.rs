use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// One host's place in the current phase of a running build: `queued`, `evaluating`,
/// `copying`, `building`, `built` or `failed`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub struct HostProgressView {
    pub name: String,
    pub state: String,
}
