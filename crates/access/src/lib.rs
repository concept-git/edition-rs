//! Authorization decisions. Other modules ask here and keep their own aggregates.

pub struct Access;

impl Access {
    pub fn boot() -> Self {
        Self
    }
}
