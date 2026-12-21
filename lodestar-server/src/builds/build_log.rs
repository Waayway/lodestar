//! Append-only log file of one commit's build attempts (`<state>/builds/logs/<commit>.log`),
//! written from a dedicated blocking task so a slow disk never stalls the async runtime.

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use tokio::sync::mpsc;

/// The most bytes one `read_chunk` answers; the caller continues at the returned offset.
const MAX_CHUNK_BYTES: u64 = 1024 * 1024;

/// The most bytes a commit's log file is allowed to hold: once reached, new lines go into a
/// bounded tail buffer instead of the file, and the file ends with a `… N bytes omitted …`
/// marker and that tail when the writer closes.
pub const MAX_LOG_BYTES: u64 = 16 * 1024 * 1024;

/// How much of `MAX_LOG_BYTES` is kept as the head (written to the file as it arrives); the
/// rest is kept as the latest tail (buffered in memory until the writer closes).
const HEAD_CAP: u64 = 12 * 1024 * 1024;
const TAIL_CAP: usize = (MAX_LOG_BYTES - HEAD_CAP) as usize;

/// One line, written to the log file through [`BuildLogWriter`].
enum Message {
    Line(String),
    Finalize,
}

/// A handle to the background task appending to one commit's log file. Cloning shares the same
/// file and the same channel; dropping every clone lets the background task finish and exit.
#[derive(Clone)]
pub struct BuildLogWriter {
    sender: mpsc::UnboundedSender<Message>,
}

impl BuildLogWriter {
    /// Opens (creating if needed) `path` for append, counting existing `── build run …` headers
    /// to continue the attempt count, and starts the background writer task.
    pub fn open(path: &Path) -> anyhow::Result<(Self, u32)> {
        Self::open_with_caps(path, HEAD_CAP, TAIL_CAP)
    }

    /// `open`, with the head/tail split made explicit (tests use tiny caps so they do not need
    /// megabytes of output to exercise truncation).
    fn open_with_caps(path: &Path, head_cap: u64, tail_cap: usize) -> anyhow::Result<(Self, u32)> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let previous_attempts = count_run_headers(path);
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        let size = file.metadata().map(|metadata| metadata.len()).unwrap_or(0);
        let (sender, receiver) = mpsc::unbounded_channel();
        tokio::task::spawn_blocking(move || write_loop(file, size, head_cap, tail_cap, receiver));
        Ok((Self { sender }, previous_attempts + 1))
    }

    /// Appends one line (a `\n` is added); never blocks the caller, never panics.
    pub fn line(&self, text: &str) {
        let _ = self.sender.send(Message::Line(text.to_string()));
    }

    /// Writes the omitted-bytes marker and the buffered tail, when the cap was reached. Call
    /// once, when the run that opened this writer is done; further lines after this are not
    /// written.
    pub fn finalize(&self) {
        let _ = self.sender.send(Message::Finalize);
    }
}

fn write_loop(
    mut file: File,
    mut size: u64,
    head_cap: u64,
    tail_cap: usize,
    mut receiver: mpsc::UnboundedReceiver<Message>,
) {
    let mut tail: Vec<u8> = Vec::new();
    let mut omitted: u64 = 0;
    let mut capped = size >= head_cap;
    while let Some(message) = receiver.blocking_recv() {
        match message {
            Message::Line(text) => {
                let mut bytes = sanitize(&text).into_bytes();
                bytes.push(b'\n');
                if !capped && size + bytes.len() as u64 > head_cap {
                    capped = true;
                }
                if capped {
                    omitted += bytes.len() as u64;
                    tail.extend_from_slice(&bytes);
                    if tail.len() > tail_cap {
                        let drop = tail.len() - tail_cap;
                        tail.drain(..drop);
                    }
                } else {
                    size += bytes.len() as u64;
                    let _ = file.write_all(&bytes);
                }
            }
            Message::Finalize => {
                if capped {
                    let _ = writeln!(file, "\n… {omitted} bytes omitted …");
                    let _ = file.write_all(&tail);
                }
                let _ = file.flush();
            }
        }
    }
}

/// The text written for one marker line (phase transitions, run headers): one format, so a
/// reader (human or the web log panel) can always tell a marker from ordinary build output.
pub fn marker_line(text: &str) -> String {
    format!("── {text}")
}

/// The header marker for the `attempt`-th run of `channel`'s build of this commit.
pub fn run_header(channel: &str, attempt: u32) -> String {
    marker_line(&format!("build run: channel={channel} attempt={attempt}"))
}

/// How many run headers `path` already holds (0 when it does not exist or cannot be read).
fn count_run_headers(path: &Path) -> u32 {
    let Ok(mut file) = File::open(path) else {
        return 0;
    };
    let mut text = String::new();
    if file.read_to_string(&mut text).is_err() {
        return 0;
    }
    let prefix = marker_line("build run: channel=");
    text.lines()
        .filter(|line| line.starts_with(&prefix))
        .count() as u32
}

/// Strips ANSI escape sequences and control characters other than `\n` and `\t` from untrusted
/// build output before it is written to disk: a hostile flake can print anything (cursor
/// movement, terminal title changes, raw bytes), and the log is read back as plain text.
pub(crate) fn sanitize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(character) = chars.next() {
        if character == '\u{1b}' {
            match chars.peek() {
                Some('[') => {
                    chars.next();
                    for next in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&next) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    for next in chars.by_ref() {
                        if next == '\u{07}' || next == '\u{1b}' {
                            break;
                        }
                    }
                }
                _ => {
                    chars.next();
                }
            }
            continue;
        }
        if character == '\n' || character == '\t' || !character.is_control() {
            out.push(character);
        }
    }
    out
}

/// Where a commit's build log lives.
pub fn log_path(builds_dir: &Path, commit: &str) -> PathBuf {
    builds_dir.join("logs").join(format!("{commit}.log"))
}

/// Log text from `offset` on, at most `MAX_CHUNK_BYTES` of it (text, the next offset to ask
/// for, and whether this reached the end of the file as it is right now); `None` when the file
/// does not exist. Mirrors the agent's own `read_log` (same offset semantics as `LogChunk`).
pub fn read_chunk(path: &Path, offset: u64) -> Option<(String, u64, bool)> {
    let mut file = File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    let mut buffer = Vec::new();
    if offset < length {
        file.seek(SeekFrom::Start(offset)).ok()?;
        (&mut file)
            .take(MAX_CHUNK_BYTES)
            .read_to_end(&mut buffer)
            .ok()?;
    }
    let at_end = offset + buffer.len() as u64 >= length;
    let (data, consumed) = match std::str::from_utf8(&buffer) {
        Ok(text) => (text.to_string(), buffer.len()),
        Err(error) if !at_end && error.error_len().is_none() => {
            let valid = error.valid_up_to();
            (
                String::from_utf8_lossy(&buffer[..valid]).into_owned(),
                valid,
            )
        }
        Err(_) => (String::from_utf8_lossy(&buffer).into_owned(), buffer.len()),
    };
    Some((data, offset + consumed as u64, at_end))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn markers_share_one_format() {
        assert_eq!(marker_line("evaluate cache"), "── evaluate cache");
        assert_eq!(
            run_header("stable", 2),
            "── build run: channel=stable attempt=2"
        );
    }

    #[test]
    fn ansi_and_control_characters_are_stripped_but_newlines_and_tabs_stay() {
        // The lone `\x07` is a stray control byte (stripped); "bell" is ordinary text (kept).
        // The second `\x1b]0;title\x07` is a whole OSC sequence (a terminal title change),
        // stripped together with its own terminating `\x07`.
        let input = "\x1b[32mgreen\x1b[0m\ttabbed\x07bell\x1b]0;title\x07done\n";
        assert_eq!(sanitize(input), "green\ttabbedbelldone\n");
    }

    #[tokio::test]
    async fn lines_over_the_cap_become_a_tail_with_an_omitted_marker() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.log");
        // Small caps so the test does not need megabytes of output: a build with a wall of
        // output past the cap keeps only the head and the latest tail, never growing without
        // bound.
        let (writer, attempt) = BuildLogWriter::open_with_caps(&path, 100, 50).unwrap();
        assert_eq!(attempt, 1);
        for index in 0..5000 {
            writer.line(&format!("line {index}"));
        }
        writer.finalize();
        drop(writer);
        let text = wait_for_file(&path).await;
        assert!(text.starts_with("line 0\nline 1\n"), "{text}");
        assert!(text.contains("bytes omitted"), "{text}");
        assert!(text.trim_end().ends_with("line 4999"), "{text}");
        assert!(
            text.len() < 300,
            "log grew unbounded: {} bytes: {text}",
            text.len()
        );
    }

    #[tokio::test]
    async fn a_second_run_counts_the_first_run_headers_already_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.log");
        let (writer, attempt) = BuildLogWriter::open(&path).unwrap();
        assert_eq!(attempt, 1);
        writer.line(&run_header("stable", attempt));
        writer.finalize();
        drop(writer);
        wait_for_file(&path).await;
        let (writer, attempt) = BuildLogWriter::open(&path).unwrap();
        assert_eq!(attempt, 2);
        writer.finalize();
        drop(writer);
    }

    #[tokio::test]
    async fn read_chunk_continues_at_the_offset_it_returns() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.log");
        let (writer, _attempt) = BuildLogWriter::open(&path).unwrap();
        writer.line("first");
        writer.line("second");
        writer.finalize();
        drop(writer);
        wait_for_file(&path).await;
        let (first, next, at_end) = read_chunk(&path, 0).unwrap();
        assert_eq!(first, "first\nsecond\n");
        assert!(at_end);
        let (more, next2, _) = read_chunk(&path, next).unwrap();
        assert_eq!(more, "");
        assert_eq!(next2, next);
        assert!(read_chunk(dir.path().join("missing.log").as_path(), 0).is_none());
    }

    /// Background writes land asynchronously; poll until the file stops growing (two reads in
    /// a row agree) instead of sleeping a fixed amount or returning as soon as it is non-empty
    /// (which can race a still-draining channel of thousands of lines).
    async fn wait_for_file(path: &Path) -> String {
        let mut previous = String::new();
        for attempt in 0..500 {
            let text = std::fs::read_to_string(path).unwrap_or_default();
            if attempt > 0 && text == previous && !text.is_empty() {
                return text;
            }
            previous = text;
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        previous
    }
}
