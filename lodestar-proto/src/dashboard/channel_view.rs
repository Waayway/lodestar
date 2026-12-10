use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::ChannelBuildView;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub struct ChannelView {
    pub name: String,
    /// The repo this channel belongs to; always set (`"default"` with one repo). `Option` with
    /// `#[ts(optional)]` only so old fixtures that predate repos keep typechecking - the server
    /// always sends it.
    #[serde(default)]
    #[ts(optional)]
    pub repo: Option<String>,
    pub head: Option<String>,
    pub head_subject: Option<String>,
    /// The head's build on the builder; none while builds are off or the head has no result yet.
    pub build: Option<ChannelBuildView>,
}
