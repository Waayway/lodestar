use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{BuildLogChunk, BuildProgressView, ChannelView, HostView, ServiceView, Snapshot};
use crate::LogChunk;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, TS)]
#[serde(rename_all = "snake_case", tag = "type", content = "data")]
#[ts(export)]
pub enum WsMessage {
    Snapshot(Snapshot),
    HostUpdated(Box<HostView>),
    ChannelsUpdated(Vec<ChannelView>),
    ApplyLog(LogChunk),
    ServicesUpdated(Vec<ServiceView>),
    BuildLog(BuildLogChunk),
    BuildProgress(BuildProgressView),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OnlineState;

    #[test]
    fn ws_message_is_tagged() {
        let host_view = HostView {
            name: "h".into(),
            repo: Some("default".into()),
            os: "nixos".into(),
            role: None,
            location: None,
            channel: "stable".into(),
            online: OnlineState::On,
            last_seen: None,
            running: None,
            running_dirty: false,
            behind: None,
            checkout: None,
            last_apply: None,
            desired_apply_id: None,
            last_activation: None,
            versions: Default::default(),
        };
        let json = serde_json::to_string(&WsMessage::HostUpdated(Box::new(host_view))).unwrap();
        assert!(json.contains("\"type\":\"host_updated\""), "{json}");
        assert!(json.contains("\"data\":{"), "{json}");
    }

    #[test]
    fn services_updated_is_tagged() {
        let json = serde_json::to_string(&WsMessage::ServicesUpdated(vec![])).unwrap();
        assert!(json.contains("\"type\":\"services_updated\""), "{json}");
        assert!(json.contains("\"data\":[]"), "{json}");
    }
}
