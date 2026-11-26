//! Technical adapters shared by outbound ports: database, queue, object storage,
//! cryptography, and search. This crate has no product aggregates.

pub struct Platform;

impl Platform {
    pub fn boot() -> Self {
        Self
    }
}
