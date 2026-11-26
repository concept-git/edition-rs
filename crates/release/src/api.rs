use std::future::Future;
use std::pin::Pin;

use axum::Router;
use uuid::Uuid;

pub use crate::adapters::BundleObjects;
pub use crate::after::{AfterCurrent, AfterCurrentError, AfterCurrentHook};

pub struct Release;

impl Release {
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishedPage {
    pub page_id: Uuid,
    pub path: String,
    pub format: String,
    pub revision: i64,
    pub content_hash: String,
    pub trashed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishedRelease {
    pub release_id: Uuid,
    pub space_id: Uuid,
    pub sequence: i64,
    pub pages: Vec<PublishedPage>,
}

#[derive(Debug)]
pub enum ReleaseReadError {
    Unavailable(String),
}

impl std::fmt::Display for ReleaseReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ReleaseReadError {}

/// The current release, read and committed inside the release module.
pub async fn current_release(
    pool: &chassis::PgPool,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<Option<PublishedRelease>, ReleaseReadError> {
    match crate::usecase::read_current(pool, &crate::adapters::PgStore, tenant_id, space_id).await {
        Ok(None) => Ok(None),
        Ok(Some(view)) => Ok(Some(PublishedRelease {
            release_id: view.release_id,
            space_id: view.space_id,
            sequence: view.sequence,
            pages: view
                .pages
                .into_iter()
                .map(|page| PublishedPage {
                    page_id: page.page_id,
                    path: page.path,
                    format: page.format,
                    revision: page.revision,
                    content_hash: page.content_hash,
                    trashed: page.trashed,
                })
                .collect(),
        })),
        Err(err) => Err(ReleaseReadError::Unavailable(err.to_string())),
    }
}

/// After an authored page save commits, copy that snapshot and make it current.
pub struct AuthoredFollow {
    after: AfterCurrentHook,
}

impl AuthoredFollow {
    pub fn new(after: AfterCurrentHook) -> Self {
        Self { after }
    }
}

impl authoring::PageSaveFollow for AuthoredFollow {
    fn follow<'a>(
        &'a self,
        pool: &'a chassis::PgPool,
        tenant_id: Uuid,
        space_id: Uuid,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            match crate::usecase::publish_authored(
                pool,
                &crate::adapters::PgStore,
                tenant_id,
                space_id,
            )
            .await
            {
                Ok(true) => {
                    if let Err(err) = self.after.run(pool, tenant_id, space_id).await {
                        tracing::warn!(
                            %tenant_id,
                            %space_id,
                            code = err.code,
                            detail = err.detail,
                            "current release was not projected"
                        );
                    }
                }
                Ok(false) => {}
                Err(err) => {
                    tracing::warn!(
                        %tenant_id,
                        %space_id,
                        error = %err,
                        "page save did not promote a release"
                    );
                }
            }
            if let Err(err) = crate::usecase::note_synced_save(
                pool,
                &crate::adapters::PgStore,
                tenant_id,
                space_id,
            )
            .await
            {
                tracing::warn!(
                    %tenant_id,
                    %space_id,
                    error = %err,
                    "page save did not record import drift"
                );
            }
        })
    }
}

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
            "run UPDATE_OPENAPI=1 cargo test -p release openapi_is_checked_in"
        );
    }
}
