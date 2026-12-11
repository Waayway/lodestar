use std::collections::HashMap;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::Context;

use super::{Identity, OnlineProvider, PeerInfo, match_peers, parse_status, parse_whois};
use crate::config::ManagedHost;

const STATUS_TTL: Duration = Duration::from_secs(30);
const WHOIS_TTL: Duration = Duration::from_secs(60);
const CLI_TIMEOUT: Duration = Duration::from_secs(10);

/// Shells out to the `tailscale` binary; its parsed nodes are cached 30 s, whois 60 s. Reports
/// each host it is asked about by its configured identity (see `match_peers`), matched against
/// the hosts given to `peers()` on every call, never a list from construction time.
pub struct TailscaleCli {
    bin: PathBuf,
    /// The last problems logged, so an unchanged problem is not logged at every refresh.
    logged: Mutex<Vec<String>>,
    status: Mutex<Option<(Instant, Vec<PeerInfo>)>>,
    whois: Mutex<HashMap<IpAddr, (Instant, Identity)>>,
}

impl TailscaleCli {
    pub fn new(bin: PathBuf) -> Self {
        Self {
            bin,
            logged: Mutex::new(Vec::new()),
            status: Mutex::new(None),
            whois: Mutex::new(HashMap::new()),
        }
    }

    async fn run(&self, args: &[&str]) -> anyhow::Result<String> {
        let mut command = tokio::process::Command::new(&self.bin);
        command.args(args).kill_on_drop(true);
        let output = tokio::time::timeout(CLI_TIMEOUT, command.output())
            .await
            .context("tailscale timed out")?
            .context("running tailscale")?;
        anyhow::ensure!(
            output.status.success(),
            "tailscale exited with {}",
            output.status
        );
        Ok(String::from_utf8(output.stdout)?)
    }

    fn log_problems(&self, problems: Vec<String>) {
        let mut logged = self.logged.lock().unwrap();
        if *logged != problems {
            for problem in &problems {
                eprintln!("lodestar-server: tailscale: {problem}");
            }
            *logged = problems;
        }
    }

    /// The tailnet's nodes (`tailscale status --json`), cached for `STATUS_TTL`.
    async fn nodes(&self) -> Vec<PeerInfo> {
        let cached = self.status.lock().unwrap().clone();
        if let Some((fetched_at, nodes)) = &cached
            && fetched_at.elapsed() < STATUS_TTL
        {
            return nodes.clone();
        }
        let fresh = match self
            .run(&["status", "--json"])
            .await
            .and_then(|json| parse_status(&json))
        {
            Ok(nodes) => nodes,
            Err(_) => return cached.map(|(_, nodes)| nodes).unwrap_or_default(),
        };
        *self.status.lock().unwrap() = Some((Instant::now(), fresh.clone()));
        fresh
    }
}

#[async_trait::async_trait]
impl OnlineProvider for TailscaleCli {
    async fn peers(&self, hosts: &[ManagedHost]) -> HashMap<String, PeerInfo> {
        let nodes = self.nodes().await;
        let matched = match_peers(hosts, &nodes);
        self.log_problems(matched.problems);
        matched.peers
    }

    async fn whois(&self, ip: IpAddr) -> Option<Identity> {
        if let Some((fetched_at, identity)) = self.whois.lock().unwrap().get(&ip)
            && fetched_at.elapsed() < WHOIS_TTL
        {
            return Some(identity.clone());
        }
        let ip_text = ip.to_string();
        let identity = self
            .run(&["whois", "--json", &ip_text])
            .await
            .and_then(|json| parse_whois(&json))
            .ok()?;
        let mut cache = self.whois.lock().unwrap();
        cache.retain(|_, (fetched_at, _)| fetched_at.elapsed() < WHOIS_TTL);
        cache.insert(ip, (Instant::now(), identity.clone()));
        Some(identity)
    }
}
