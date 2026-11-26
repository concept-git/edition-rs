use axum::Router;
use uuid::Uuid;

pub use crate::domain::SubjectKind;
pub use crate::usecase::{AccessError, Grant, Subject};

pub struct Access;

impl Access {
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

pub async fn authorize_space(
    pool: &chassis::PgPool,
    subject: Subject,
    path_tenant: Uuid,
    space_id: Uuid,
) -> Result<(), AccessError> {
    crate::usecase::authorize_space(
        pool,
        &crate::adapters::PgStore,
        subject,
        path_tenant,
        space_id,
    )
    .await
}

pub async fn authorize_page(
    pool: &chassis::PgPool,
    subject: Subject,
    path_tenant: Uuid,
    space_id: Uuid,
    page_id: Uuid,
) -> Result<(), AccessError> {
    crate::usecase::authorize_page(
        pool,
        &crate::adapters::PgStore,
        subject,
        path_tenant,
        space_id,
        page_id,
    )
    .await
}

pub async fn authorize_site(
    pool: &chassis::PgPool,
    subject: Subject,
    path_tenant: Uuid,
    site_id: Uuid,
) -> Result<(), AccessError> {
    crate::usecase::authorize_site(
        pool,
        &crate::adapters::PgStore,
        subject,
        path_tenant,
        site_id,
    )
    .await
}

pub async fn record_site_grant(
    pool: &chassis::PgPool,
    tenant_id: Uuid,
    site_id: Uuid,
    user_id: Uuid,
) -> Result<(), AccessError> {
    crate::usecase::record_site_grant(pool, &crate::adapters::PgStore, tenant_id, site_id, user_id)
        .await
}

pub async fn record_member_grant(
    pool: &chassis::PgPool,
    tenant_id: Uuid,
    space_id: Uuid,
    user_id: Uuid,
) -> Result<(), AccessError> {
    crate::usecase::record_member_grant(
        pool,
        &crate::adapters::PgStore,
        tenant_id,
        space_id,
        user_id,
    )
    .await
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
            "run UPDATE_OPENAPI=1 cargo test -p access openapi_is_checked_in"
        );
    }
}
