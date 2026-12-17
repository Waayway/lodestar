//! Ties one build attempt's log file ([`BuildLogWriter`]) and in-memory [`BuildProgress`]
//! together: every line of builder output and every phase marker goes through here, which
//! writes it to the log and pushes it to connected dashboards without flooding them.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use lodestar_proto::{BuildLogChunk, WsMessage};
use tokio::sync::broadcast;

use super::build_log::{BuildLogWriter, marker_line, sanitize};
use super::build_progress::{BuildPhase, BuildProgress, HostPhase};

/// At most this many log pushes a second, per build (brief: "at most ~4 pushes per second").
const LOG_PUSH_INTERVAL: Duration = Duration::from_millis(250);
/// At most this many progress pushes a second, besides phase changes (which always push).
const PROGRESS_PUSH_INTERVAL: Duration = Duration::from_secs(1);

struct Pending {
    position: u64,
    buffered: String,
    last_log_push: Instant,
    last_progress_push: Instant,
}

pub struct BuildLogSink {
    commit: String,
    writer: BuildLogWriter,
    progress: std::sync::Arc<Mutex<BTreeMap<String, BuildProgress>>>,
    tx: broadcast::Sender<WsMessage>,
    pending: Mutex<Pending>,
}

impl BuildLogSink {
    pub fn new(
        commit: String,
        writer: BuildLogWriter,
        initial_size: u64,
        hosts: impl IntoIterator<Item = String>,
        progress: std::sync::Arc<Mutex<BTreeMap<String, BuildProgress>>>,
        tx: broadcast::Sender<WsMessage>,
    ) -> Self {
        progress
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(commit.clone(), BuildProgress::new(hosts));
        let now = Instant::now();
        Self {
            commit,
            writer,
            progress,
            tx,
            pending: Mutex::new(Pending {
                position: initial_size,
                buffered: String::new(),
                last_log_push: now,
                last_progress_push: now,
            }),
        }
    }

    /// One line of raw builder output, as it arrives; `is_stderr` is not distinguished in the
    /// log (both streams interleave in arrival order, like a terminal would show them).
    pub fn line(&self, _is_stderr: bool, text: &str) {
        self.writer.line(text);
        let sanitized = sanitize(text);
        self.with_progress(|progress| progress.saw_output(&sanitized));
        let mut pending = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        pending.buffered.push_str(&sanitized);
        pending.buffered.push('\n');
        self.flush_log(&mut pending, false);
    }

    /// Writes a marker line (a phase transition or the run header) and, when `phase` is some,
    /// moves the in-memory progress to it; markers always push the log and progress at once
    /// (brief: "a progress update on every phase change").
    pub fn marker(&self, phase: Option<BuildPhase>, text: &str) {
        let line = marker_line(text);
        self.writer.line(&line);
        if let Some(phase) = phase {
            self.with_progress(|progress| progress.set_phase(phase));
        }
        {
            let mut pending = self
                .pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            pending.buffered.push_str(&line);
            pending.buffered.push('\n');
            self.flush_log(&mut pending, true);
        }
        self.push_progress(true);
    }

    pub fn set_host_phase(&self, host: &str, phase: HostPhase) {
        self.with_progress(|progress| progress.set_host_phase(host, phase));
        self.push_progress(false);
    }

    /// Flushes any buffered log text and progress, writes the cap's omitted-tail marker if the
    /// log went over size, and drops this commit from the live progress map: call exactly once,
    /// when the build attempt that opened this sink is over (ok, failed, or could not run).
    pub fn finalize(&self) {
        {
            let mut pending = self
                .pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            self.flush_log(&mut pending, true);
        }
        self.writer.finalize();
        self.progress
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&self.commit);
    }

    fn with_progress(&self, update: impl FnOnce(&mut BuildProgress)) {
        if let Some(progress) = self
            .progress
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get_mut(&self.commit)
        {
            update(progress);
        }
    }

    fn flush_log(&self, pending: &mut Pending, force: bool) {
        if pending.buffered.is_empty() {
            return;
        }
        if !force && pending.last_log_push.elapsed() < LOG_PUSH_INTERVAL {
            return;
        }
        let data = std::mem::take(&mut pending.buffered);
        let next = pending.position + data.len() as u64;
        let _ = self.tx.send(WsMessage::BuildLog(BuildLogChunk {
            commit: self.commit.clone(),
            offset: pending.position,
            data,
            next,
            eof: false,
        }));
        pending.position = next;
        pending.last_log_push = Instant::now();
    }

    fn push_progress(&self, force: bool) {
        let mut pending = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !force && pending.last_progress_push.elapsed() < PROGRESS_PUSH_INTERVAL {
            return;
        }
        pending.last_progress_push = Instant::now();
        drop(pending);
        let view = self
            .progress
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&self.commit)
            .map(|progress| progress.to_view(&self.commit));
        if let Some(view) = view {
            let _ = self.tx.send(WsMessage::BuildProgress(view));
        }
    }
}
