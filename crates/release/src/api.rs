use std::future::Future;
use std::pin::Pin;

use axum::Router;
use uuid::Uuid;

pub use crate::adapters::BundleObjects;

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

/// After an authored page save commits, copy that snapshot and make it current.
pub struct AuthoredFollow;

impl authoring::PageSaveFollow for AuthoredFollow {
    fn follow<'a>(
        &'a self,
        pool: &'a chassis::PgPool,
        tenant_id: Uuid,
        space_id: Uuid,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            if let Err(err) = crate::usecase::publish_authored(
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
                    "page save did not promote a release"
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
