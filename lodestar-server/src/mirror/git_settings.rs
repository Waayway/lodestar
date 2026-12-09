//! The git config a repo's token file adds to every git call (design 3.2): resets the
//! credential helper list, then points it at this server's own `git-credential` subcommand,
//! scoped to the repo url's scheme and host, instead of the system helper (already off, see
//! `git_command.rs`). The same settings, as `GIT_CONFIG_COUNT`/`GIT_CONFIG_KEY_n`/
//! `GIT_CONFIG_VALUE_n` pairs, are for the `nix` runs of that repo; wiring them into those
//! runs is not done here.

use std::path::{Path, PathBuf};

use super::Mirror;

pub(super) struct GitSettings {
    /// `scheme://host` the helper is scoped to.
    url_context: String,
    /// `<server binary> git-credential <token file>`.
    helper_command: String,
}

impl GitSettings {
    /// `None` when `url` has no `scheme://host`.
    fn new(url: &str, token_file: &Path, server_binary: &Path) -> Option<GitSettings> {
        let url_context = scheme_and_host(url)?;
        Some(GitSettings {
            url_context,
            helper_command: format!(
                "{} git-credential {}",
                server_binary.display(),
                token_file.display()
            ),
        })
    }

    /// `-c` flags for the git argv.
    fn config_args(&self) -> Vec<String> {
        vec![
            "-c".into(),
            "credential.helper=".into(),
            "-c".into(),
            format!(
                "credential.{}.helper={}",
                self.url_context, self.helper_command
            ),
        ]
    }

    /// The same two settings as `GIT_CONFIG_COUNT`/`GIT_CONFIG_KEY_n`/`GIT_CONFIG_VALUE_n`.
    fn env_pairs(&self) -> Vec<(String, String)> {
        vec![
            ("GIT_CONFIG_COUNT".into(), "2".into()),
            ("GIT_CONFIG_KEY_0".into(), "credential.helper".into()),
            ("GIT_CONFIG_VALUE_0".into(), String::new()),
            (
                "GIT_CONFIG_KEY_1".into(),
                format!("credential.{}.helper", self.url_context),
            ),
            ("GIT_CONFIG_VALUE_1".into(), self.helper_command.clone()),
        ]
    }
}

/// `scheme://host` (port kept, userinfo and path dropped), matching git's own credential
/// context (`gitcredentials(7)`).
fn scheme_and_host(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme.is_empty() {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    if host.is_empty() {
        return None;
    }
    Some(format!("{scheme}://{host}"))
}

impl Mirror {
    /// Sets the read-only token file for this mirror's `repo_url` (design 3.2): every later
    /// git call gets a credential helper scoped to the url's scheme and host.
    pub fn with_fetch_token_file(mut self, path: PathBuf) -> Mirror {
        self.fetch_token_file = Some(path);
        self
    }

    /// Overrides the binary the credential helper execs; `None` (the default) means this
    /// process's own (`std::env::current_exe`). Tests point it at the built
    /// `lodestar-server` binary, since the test binary itself cannot answer `git-credential`.
    pub fn with_server_binary(mut self, path: PathBuf) -> Mirror {
        self.server_binary = Some(path);
        self
    }

    fn git_settings(&self) -> Option<GitSettings> {
        let token_file = self.fetch_token_file.as_ref()?;
        let server_binary = match &self.server_binary {
            Some(path) => path.clone(),
            None => std::env::current_exe().ok()?,
        };
        GitSettings::new(&self.repo_url, token_file, &server_binary)
    }

    /// The `-c` flags a token file adds to every git call (design 3.2); empty without one, so
    /// a repo without `fetch_token_file` sees today's argv unchanged.
    pub fn git_credential_args(&self) -> Vec<String> {
        self.git_settings()
            .map(|settings| settings.config_args())
            .unwrap_or_default()
    }

    /// The same settings as `GIT_CONFIG_COUNT`/`GIT_CONFIG_KEY_n`/`GIT_CONFIG_VALUE_n` pairs,
    /// for the `nix` runs of this repo (design 3.2); empty without a token file. Not wired
    /// into any `nix` invocation by this change.
    pub fn git_credential_env(&self) -> Vec<(String, String)> {
        self.git_settings()
            .map(|settings| settings.env_pairs())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheme_and_host_drops_path_and_userinfo() {
        assert_eq!(
            scheme_and_host("https://github.com/org/repo.git"),
            Some("https://github.com".into())
        );
        assert_eq!(
            scheme_and_host("https://x-access-token@github.com/org/repo"),
            Some("https://github.com".into())
        );
        assert_eq!(
            scheme_and_host("https://127.0.0.1:4443/repo.git"),
            Some("https://127.0.0.1:4443".into())
        );
        assert_eq!(scheme_and_host("not-a-url"), None);
    }
}
