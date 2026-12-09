use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Where a repo's managed host list comes from (design 3.1).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HostsSource {
    File {
        path: PathBuf,
    },
    Flake {
        #[serde(default = "default_hosts_attr")]
        attr: String,
    },
}

fn default_hosts_attr() -> String {
    "lodestar.hosts".into()
}
