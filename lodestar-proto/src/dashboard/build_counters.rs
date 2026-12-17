use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Derivations done so far out of the number expected, when the builder's output says.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub struct BuildCounters {
    #[ts(type = "number")]
    pub done: u64,
    #[ts(type = "number")]
    pub expected: u64,
}
