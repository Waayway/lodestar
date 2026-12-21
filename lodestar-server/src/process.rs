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
/// trailing `\n` and `\r` stripped, invalid UTF-8 replaced) as it arrives. A lone `\r` (a
/// terminal "overwrite this line" progress update, which `nix build`'s copy/build phases use
/// and which never arrives with a `\n`) ends a line too, so that progress is not held back
/// until the next real newline; `\r\n` is still one line, not an empty one followed by the text.
async fn read_lines(
    stream: impl AsyncRead + Unpin,
    is_stderr: bool,
    on_line: &(dyn Fn(bool, &str) + Send + Sync),
    buffer: &mut Vec<u8>,
) {
    let mut reader = BufReader::new(stream);
    let mut current = Vec::new();
    loop {
        let available = match reader.fill_buf().await {
            Ok([]) => break,
            Ok(bytes) => bytes,
            Err(_) => break,
        };
        match available
            .iter()
            .position(|&byte| byte == b'\n' || byte == b'\r')
        {
            Some(pos) => {
                let mut consumed = pos + 1;
                if available[pos] == b'\r' && available.get(pos + 1) == Some(&b'\n') {
                    consumed += 1;
                }
                current.extend_from_slice(&available[..consumed]);
                buffer.extend_from_slice(&available[..consumed]);
                reader.consume(consumed);
                emit_line(is_stderr, &current, on_line);
                current.clear();
            }
            None => {
                current.extend_from_slice(available);
                buffer.extend_from_slice(available);
                let read = available.len();
                reader.consume(read);
            }
        }
    }
    if !current.is_empty() {
        emit_line(is_stderr, &current, on_line);
    }
}

/// Calls `on_line` with `raw` as text, its trailing `\n` and/or `\r` stripped.
fn emit_line(is_stderr: bool, raw: &[u8], on_line: &(dyn Fn(bool, &str) + Send + Sync)) {
    let text = String::from_utf8_lossy(raw);
    let text = text.strip_suffix('\n').unwrap_or(&text);
    let text = text.strip_suffix('\r').unwrap_or(text);
    on_line(is_stderr, text);
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// `nix build`'s copy/build phases redraw a progress line with `\r` and never send a `\n`
    /// until the phase ends; a reader that only splits on `\n` would coalesce every update into
    /// one ever-growing line and the live view would go stale for the length of that phase.
    #[tokio::test]
    async fn a_lone_carriage_return_ends_a_line_like_a_newline_does() {
        let mut command = Command::new("sh");
        command.arg("-c").arg("printf 'a\\rb\\rc'");
        let lines: Mutex<Vec<(bool, String)>> = Mutex::new(Vec::new());
        let on_line = |is_stderr: bool, text: &str| {
            lines.lock().unwrap().push((is_stderr, text.to_string()));
        };
        let output = run_streaming(&mut command, None, Duration::from_secs(5), &on_line)
            .await
            .unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, b"a\rb\rc");
        let lines = lines.into_inner().unwrap();
        assert_eq!(
            lines,
            vec![
                (false, "a".to_string()),
                (false, "b".to_string()),
                (false, "c".to_string()),
            ]
        );
    }

    /// A `\r\n` pair (a classic Windows-style line ending, which some tools still emit) is one
    /// line, not an empty line from the `\r` followed by the text from the `\n`.
    #[tokio::test]
    async fn a_crlf_pair_is_one_line_not_two() {
        let mut command = Command::new("sh");
        command.arg("-c").arg("printf 'x\\r\\ny\\n'");
        let lines: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let on_line = |_is_stderr: bool, text: &str| {
            lines.lock().unwrap().push(text.to_string());
        };
        run_streaming(&mut command, None, Duration::from_secs(5), &on_line)
            .await
            .unwrap();
        assert_eq!(
            lines.into_inner().unwrap(),
            vec!["x".to_string(), "y".to_string()]
        );
    }

    /// A final line with no trailing separator at all (the process exits mid-update) still
    /// reaches `on_line`, same as a final line with no trailing `\n` already did.
    #[tokio::test]
    async fn a_trailing_carriage_return_with_no_more_output_still_flushes() {
        let mut command = Command::new("sh");
        command.arg("-c").arg("printf 'still going\\r'");
        let lines: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let on_line = |_is_stderr: bool, text: &str| {
            lines.lock().unwrap().push(text.to_string());
        };
        run_streaming(&mut command, None, Duration::from_secs(5), &on_line)
            .await
            .unwrap();
        assert_eq!(lines.into_inner().unwrap(), vec!["still going".to_string()]);
    }
}
