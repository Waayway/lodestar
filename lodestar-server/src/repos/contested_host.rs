//! D3: which repo a host listed by more than one repo belongs to.

/// The repo host belongs to, among those that list it (`listing`, in config order): the one
/// whose mirror holds its running commit, else the first. `listing` must not be empty; the
/// caller resolves what "holds the running commit" means (PR 7 wires this with the real
/// mirrors, see `crate::state::repo_for_host` for this PR's wiring).
pub fn resolve_contested_host<'a>(
    listing: &[&'a str],
    holds_running_commit: impl Fn(&str) -> bool,
) -> &'a str {
    listing
        .iter()
        .copied()
        .find(|repo| holds_running_commit(repo))
        .unwrap_or(listing[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_repo_that_holds_the_running_commit() {
        let listing = ["default", "servers"];
        assert_eq!(
            resolve_contested_host(&listing, |repo| repo == "servers"),
            "servers"
        );
    }

    #[test]
    fn falls_back_to_the_first_repo_in_config_order() {
        let listing = ["default", "servers"];
        assert_eq!(resolve_contested_host(&listing, |_| false), "default");
    }

    #[test]
    fn a_single_listing_repo_is_picked_without_checking() {
        let listing = ["servers"];
        assert_eq!(resolve_contested_host(&listing, |_| false), "servers");
    }
}
