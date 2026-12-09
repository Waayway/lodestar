//! The repo name check (D1).

/// The name Lodestar gives the one repo of today's single-repo config.
pub const DEFAULT_REPO_NAME: &str = "default";

/// D1: `[a-z][a-z0-9-]{0,31}`.
pub fn valid_repo_name(name: &str) -> bool {
    let mut chars = name.chars();
    if !chars.next().is_some_and(|first| first.is_ascii_lowercase()) {
        return false;
    }
    name.len() <= 32 && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_names() {
        assert!(valid_repo_name("default"));
        assert!(valid_repo_name("servers"));
        assert!(valid_repo_name(&"a".repeat(32)));
    }

    #[test]
    fn invalid_names() {
        assert!(!valid_repo_name(""));
        assert!(!valid_repo_name(&"a".repeat(33)));
        assert!(!valid_repo_name("Servers"));
        assert!(!valid_repo_name("1servers"));
        assert!(!valid_repo_name("servers_two"));
    }
}
