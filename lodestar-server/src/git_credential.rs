//! Answers git's own credential request (design 3.2): only `get`, from the first line of a
//! token file; everything else — another operation, or a file that cannot be read — is
//! silence, so git falls through with no prompt (`GIT_TERMINAL_PROMPT=0` in `mirror/`) and no
//! partial credential. The token only ever reaches `out`; it is never part of argv, a log
//! line or an error.

use std::io::Write;
use std::path::Path;

/// Writes the `get` answer for `token_file` to `out`; writes nothing for any other
/// operation, or when the file cannot be read.
pub fn answer(operation: &str, token_file: &Path, out: &mut impl Write) -> std::io::Result<()> {
    if operation != "get" {
        return Ok(());
    }
    let Ok(contents) = std::fs::read_to_string(token_file) else {
        return Ok(());
    };
    let Some(token) = contents.lines().next() else {
        return Ok(());
    };
    writeln!(out, "username=x-access-token")?;
    writeln!(out, "password={token}")
}
