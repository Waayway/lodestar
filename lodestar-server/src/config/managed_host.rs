use std::path::Path;

use anyhow::Context;
use lodestar_proto::HostRole;
use serde::{Deserialize, Serialize};

/// One host of the fleet, as listed in `hosts.json`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ManagedHost {
    pub name: String,
    pub system: String,
    pub user: String,
    pub channel: String,
    pub os: String,
    /// What the machine is for. Optional: a host list written before this existed still loads.
    #[serde(default)]
    pub role: Option<HostRole>,
    /// Where the machine stands ("home", "hetzner", ...). Free-form and optional.
    #[serde(default)]
    pub location: Option<String>,
}

pub fn load_hosts(path: &Path) -> anyhow::Result<Vec<ManagedHost>> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading hosts file {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parsing hosts file {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(name: &str, json: &str) -> Vec<ManagedHost> {
        let dir =
            std::env::temp_dir().join(format!("lodestar-hosts-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hosts.json");
        std::fs::write(&path, json).unwrap();
        let hosts = load_hosts(&path).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        hosts
    }

    #[test]
    fn hosts_load() {
        let hosts = load(
            "plain",
            r#"[{"name":"a","system":"x86_64-linux","user":"u","channel":"main","os":"nixos"}]"#,
        );
        assert_eq!(hosts[0].name, "a");
    }

    /// A host list written before `role` and `location` existed still loads: both are unset.
    #[test]
    fn role_and_location_are_optional() {
        let hosts = load(
            "optional",
            r#"[{"name":"a","system":"x86_64-linux","user":"u","channel":"main","os":"nixos"},
                {"name":"b","system":"x86_64-linux","user":"u","channel":"main","os":"nixos","role":null,"location":null}]"#,
        );
        assert_eq!(hosts[0].role, None);
        assert_eq!(hosts[0].location, None);
        assert_eq!(hosts[1].role, None);
        assert_eq!(hosts[1].location, None);
    }

    #[test]
    fn role_and_location_are_read() {
        let hosts = load(
            "set",
            r#"[{"name":"a","system":"aarch64-darwin","user":"u","channel":"main","os":"darwin",
                 "role":"workstation","location":"home"},
                {"name":"b","system":"x86_64-linux","user":"u","channel":"main","os":"nixos",
                 "role":"server","location":"hetzner"}]"#,
        );
        assert_eq!(hosts[0].role, Some(HostRole::Workstation));
        assert_eq!(hosts[0].location.as_deref(), Some("home"));
        assert_eq!(hosts[1].role, Some(HostRole::Server));
        assert_eq!(hosts[1].location.as_deref(), Some("hetzner"));
    }
}
