//! Immutable content release: one current version per space, with rollback.

pub struct Release;

impl Release {
    pub fn boot() -> Self {
        Self
    }
}
