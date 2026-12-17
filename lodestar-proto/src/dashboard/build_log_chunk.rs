use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// `GET /api/builds/{commit}/log?offset=N`, and pushed over the WebSocket as new lines arrive.
/// Same offset semantics as [`crate::LogChunk`]: `data` may be shorter than the bytes consumed
/// (invalid UTF-8 replaced), so a caller continues at `next`, not `offset + data.len()`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub struct BuildLogChunk {
    pub commit: String,
    #[ts(type = "number")]
    pub offset: u64,
    pub data: String,
    #[ts(type = "number")]
    pub next: u64,
    pub eof: bool,
}
