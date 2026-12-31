//! Building every Linux host's system on the builder and publishing it to the cache.

mod build_backoff;
mod build_log;
mod build_log_sink;
mod build_metric;
mod build_progress;
mod builder;
mod building_guard;
mod channel_build;
mod channel_gate;
mod channel_heads;
mod gate;
mod prebuild;
mod promote_gate;
mod result_file;

pub use build_backoff::BuildBackoff;
pub use build_log::{BuildLogWriter, log_path, read_chunk, run_header};
pub use build_log_sink::BuildLogSink;
pub use build_metric::BuildMetric;
pub use build_progress::{BuildPhase, BuildProgress, HostPhase};
pub use builder::{Builder, HostBuild, RemoteBuilder};
pub use channel_build::{build_metrics, channel_build};
pub use channel_gate::{build_channel, build_channel_for, known_failures, skips_gate};
pub use channel_heads::ChannelHeads;
pub use gate::BuildGate;
pub use prebuild::{PrebuildQueue, prebuild_new_heads, spawn_prebuild, spawn_prebuild_for};
pub(crate) use promote_gate::promote_blocked;
pub(crate) use result_file::is_built_here;
pub use result_file::{BuildResult, HostResult};
