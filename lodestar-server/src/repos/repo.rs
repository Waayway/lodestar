//! One repo Lodestar manages: its name and its mirror.

use std::sync::Arc;

use crate::mirror::Mirror;

#[derive(Clone)]
pub struct Repo {
    pub name: String,
    pub mirror: Arc<Mirror>,
}

impl Repo {
    pub fn new(name: impl Into<String>, mirror: Arc<Mirror>) -> Self {
        Self {
            name: name.into(),
            mirror,
        }
    }
}
