//! Glue for the process: a tenant-scoped transaction, idempotency, the
//! outbox claim loop, and sealing a password. Call `sqlx`, `tokio`, `argon2`,
//! and `aes-gcm` directly. This crate has no product aggregates.

pub struct Chassis;

impl Chassis {
    pub fn boot() -> Self {
        Self
    }
}
