use std::io::Write;
use std::time::Duration;

use anyhow::Result;

use super::{audit, build, log, promote, rebuild, status, updates};
use crate::cli::Command;
use crate::client::Client;

/// Runs a command, writing results to `out`. Returns the process exit code.
pub async fn run(client: &Client, command: Command, out: &mut impl Write) -> Result<i32> {
    match command {
        Command::Status => status::status(client, out).await,
        Command::Rebuild {
            host,
            channel,
            repo,
            wait,
            timeout,
        } => {
            rebuild::rebuild(
                client,
                host,
                channel,
                repo,
                wait,
                Duration::from_secs(timeout),
                out,
            )
            .await
        }
        Command::Log { host, apply_id } => log::log(client, host, apply_id, out).await,
        Command::Promote { repo, yes } => promote::promote(client, repo, yes, out).await,
        Command::Updates { action } => updates::updates(client, action, out).await,
        Command::Build { action } => build::build(client, action, out).await,
        Command::Audit { limit } => audit::audit(client, limit, out).await,
    }
}
