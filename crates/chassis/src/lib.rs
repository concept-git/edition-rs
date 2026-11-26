//! Glue for the process: a tenant-scoped transaction, idempotency, the
//! outbox claim loop, and sealing a password. Call `sqlx`, `tokio`, `argon2`,
//! and `aes-gcm` directly. This crate has no product aggregates.

mod idempotency;
mod outbox;
mod secret;
mod tenant;

pub use idempotency::{Idempotency, IdempotencyError, lookup_idempotency, store_idempotency};
pub use outbox::{Claimed, claim, enqueue, finish, spawn_claim_loop};
pub use secret::{PasswordError, SealError, hash_password, open, seal, verify_password};
pub use sqlx::PgPool;
pub use tenant::begin;

pub async fn migrate(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    sqlx::migrate!("./migrations").run(pool).await
}

pub struct Chassis;

impl Chassis {
    pub fn boot() -> Self {
        Self
    }
}

pub async fn connect(database_url: &str) -> Result<PgPool, sqlx::Error> {
    sqlx::postgres::PgPoolOptions::new()
        .max_connections(8)
        .acquire_timeout(std::time::Duration::from_secs(5))
        .connect(database_url)
        .await
}

pub fn connect_lazy(database_url: &str) -> Result<PgPool, sqlx::Error> {
    sqlx::postgres::PgPoolOptions::new()
        .acquire_timeout(std::time::Duration::from_secs(2))
        .connect_lazy(database_url)
}

pub async fn postgres_answers(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(pool)
        .await?;
    Ok(())
}
