//! Running a child process with captured output, optional stdin and a timeout; shared by the
//! updater's Nix runner and the remote builder.

use std::process::{Output, Stdio};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::process::Command;

const LOG_TAIL_LINES: usize = 40;

/// Why a child produced no exit status.
#[derive(Debug)]
pub enum RunError {
    Start(std::io::Error),
    Wait(std::io::Error),
    Timeout,
}

/// The last 40 lines of `text`.
pub fn log_tail(text: &str) -> String {
    let lines: Vec<&str> = text.trim_end().lines().collect();
    lines[lines.len().saturating_sub(LOG_TAIL_LINES)..].join("\n")
}

/// Runs `command` with stdout and stderr captured and `stdin` (or nothing) as its input. The
/// child is killed when the timeout passes or the future is dropped.
pub async fn run(
    command: &mut Command,
    stdin: Option<&[u8]>,
    timeout: Duration,
) -> Result<Output, RunError> {
    let mut child = command
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(RunError::Start)?;
    let input = child.stdin.take();
    let feed = async move {
        if let (Some(mut pipe), Some(bytes)) = (input, stdin) {
            // A child that exits without reading its input is not an error here; its exit
            // status says what happened.
            let _ = pipe.write_all(bytes).await;
        }
    };
    let finished = async {
        let (_, output) = tokio::join!(feed, child.wait_with_output());
        output
    };
    match tokio::time::timeout(timeout, finished).await {
        Ok(Ok(output)) => Ok(output),
        Ok(Err(error)) => Err(RunError::Wait(error)),
        Err(_) => Err(RunError::Timeout),
    }
}

/// Like [`run`], but calls `on_line` with each line of stdout and stderr (`is_stderr` tells
/// which) as it arrives, before the child exits. The collected `Output` is byte-identical to
/// what [`run`] would have returned: `on_line` only observes the stream, it does not change
/// what is captured. `on_line` runs on this task (no spawning), so it must not block.
pub async fn run_streaming(
    command: &mut Command,
    stdin: Option<&[u8]>,
    timeout: Duration,
    on_line: &(dyn Fn(bool, &str) + Send + Sync),
) -> Result<Output, RunError> {
    let mut child = command
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(RunError::Start)?;
    let input = child.stdin.take();
    let stdout = child.stdout.take().expect("stdout was piped");
    let stderr = child.stderr.take().expect("stderr was piped");
    let feed = async move {
        if let (Some(mut pipe), Some(bytes)) = (input, stdin) {
            let _ = pipe.write_all(bytes).await;
        }
    };
    let mut stdout_buffer = Vec::new();
    let mut stderr_buffer = Vec::new();
    let read_stdout = read_lines(stdout, false, on_line, &mut stdout_buffer);
    let read_stderr = read_lines(stderr, true, on_line, &mut stderr_buffer);
    let finished = async {
        let (_, _, _, status) = tokio::join!(feed, read_stdout, read_stderr, child.wait());
        status
    };
    match tokio::time::timeout(timeout, finished).await {
        Ok(Ok(status)) => Ok(Output {
            status,
            stdout: stdout_buffer,
            stderr: stderr_buffer,
        }),
        Ok(Err(error)) => Err(RunError::Wait(error)),
        Err(_) => Err(RunError::Timeout),
    }
}

/// Reads `stream` to the end, appending every raw byte read to `buffer` (so it ends up exactly
/// what a non-streaming capture would hold) and calling `on_line` with each complete line (its
/// trailing `\n` and `\r` stripped, invalid UTF-8 replaced) as it arrives.
async fn read_lines(
    stream: impl AsyncRead + Unpin,
    is_stderr: bool,
    on_line: &(dyn Fn(bool, &str) + Send + Sync),
    buffer: &mut Vec<u8>,
) {
    let mut reader = BufReader::new(stream);
    loop {
        let mut line = Vec::new();
        match reader.read_until(b'\n', &mut line).await {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                buffer.extend_from_slice(&line);
                let text = String::from_utf8_lossy(&line);
                let text = text.strip_suffix('\n').unwrap_or(&text);
                let text = text.strip_suffix('\r').unwrap_or(text);
                on_line(is_stderr, text);
            }
        }
    }
}
