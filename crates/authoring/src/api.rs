use axum::Router;
use uuid::Uuid;

pub use crate::follow::{PageSaveFollow, PageSaveHook};
pub use crate::usecase::{
    CommittedPage, CommittedSnapshot, CommittedToc, PAGE_PATH_CHANGED, PagePathChanged, Space,
};

pub struct Authoring;

impl Authoring {
    pub fn boot() -> Self {
        Self
    }
}

pub fn routes() -> Router<chassis::PgPool> {
    crate::adapters::routes()
}

pub fn openapi_json() -> String {
    crate::adapters::openapi_json()
}

pub async fn migrate(pool: &chassis::PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    crate::adapters::migrate(pool).await
}

#[derive(Debug)]
pub enum ReadError {
    NotFound,
    Unavailable(String),
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => f.write_str("not found"),
            Self::Unavailable(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ReadError {}

pub async fn load_space(
    pool: &chassis::PgPool,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<Space, ReadError> {
    match crate::usecase::read_space(pool, &crate::adapters::PgStore, tenant_id, space_id).await {
        Ok(space) => Ok(space),
        Err(err) => Err(read_err(err)),
    }
}

/// Reads the committed pages and table of contents in authoring's own transaction.
pub async fn read_committed(
    pool: &chassis::PgPool,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<CommittedSnapshot, ReadError> {
    match crate::usecase::read_committed(
        pool,
        &crate::adapters::PgStore,
        &crate::adapters::PgStore,
        tenant_id,
        space_id,
    )
    .await
    {
        Ok(snapshot) => Ok(snapshot),
        Err(err) => Err(read_err(err)),
    }
}

fn read_err(err: crate::usecase::AuthoringError) -> ReadError {
    match err {
        crate::usecase::AuthoringError::NotFound => ReadError::NotFound,
        other => ReadError::Unavailable(other.to_string()),
    }
}

pub use crate::adapters::Objects;

#[cfg(test)]
mod tests {
    #[test]
    fn openapi_is_checked_in() {
        let generated = super::openapi_json();
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/openapi.json");
        if std::env::var_os("UPDATE_OPENAPI").is_some() {
            std::fs::write(path, &generated).expect("write openapi");
        }
        let checked = std::fs::read_to_string(path).unwrap_or_default();
        assert_eq!(
            checked, generated,
            "run UPDATE_OPENAPI=1 cargo test -p authoring openapi_is_checked_in"
        );
    }
}
