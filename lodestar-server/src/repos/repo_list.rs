//! The repos Lodestar manages, in config order. Today's single config is read as one repo named
//! `default` (D1).

use std::sync::Arc;

use crate::mirror::Mirror;

use super::repo::Repo;
use super::repo_name::DEFAULT_REPO_NAME;

#[derive(Clone)]
pub struct Repos {
    repos: Vec<Repo>,
}

impl Repos {
    /// Today's single config, read as the one repo `default`.
    pub fn single(mirror: Arc<Mirror>) -> Self {
        Self {
            repos: vec![Repo::new(DEFAULT_REPO_NAME, mirror)],
        }
    }

    /// The repo of a single-repo config.
    pub fn default_repo(&self) -> &Repo {
        &self.repos[0]
    }

    pub fn get(&self, name: &str) -> Option<&Repo> {
        self.repos.iter().find(|repo| repo.name == name)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Repo> {
        self.repos.iter()
    }
}
