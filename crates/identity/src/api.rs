use axum::Router;

pub struct Identity;

impl Identity {
    pub fn boot() -> Self {
        Self
    }
}

pub fn routes() -> Router<chassis::PgPool> {
    crate::adapters::routes()
}

pub use crate::domain::{CommandScope, Credential, PrincipalKind};
pub use crate::usecase::{
    ApiDenial, ConfirmedMember, IssuedSession, Principal, SessionError, USER_ERASED,
};

pub async fn authenticate(pool: &chassis::PgPool, token: &str) -> Result<Principal, SessionError> {
    crate::usecase::authenticate(pool, &crate::adapters::PgStore, token).await
}

pub async fn confirm_member(
    pool: &chassis::PgPool,
    tenant_id: uuid::Uuid,
    email: &str,
    password: &str,
) -> Result<ConfirmedMember, SessionError> {
    crate::usecase::confirm_member(pool, &crate::adapters::PgStore, tenant_id, email, password)
        .await
}

pub async fn issue_member_session(
    pool: &chassis::PgPool,
    tenant_id: uuid::Uuid,
    user_id: uuid::Uuid,
) -> Result<IssuedSession, SessionError> {
    crate::usecase::issue_member_session(pool, &crate::adapters::PgStore, tenant_id, user_id).await
}

pub async fn require_open_tenant(
    pool: &chassis::PgPool,
    tenant_id: uuid::Uuid,
) -> Result<(), SessionError> {
    crate::usecase::require_open_tenant(pool, &crate::adapters::PgStore, tenant_id).await
}

pub async fn member_exists(
    pool: &chassis::PgPool,
    tenant_id: uuid::Uuid,
    user_id: uuid::Uuid,
) -> Result<bool, SessionError> {
    crate::usecase::member_exists(pool, &crate::adapters::PgStore, tenant_id, user_id).await
}

pub fn openapi_json() -> String {
    crate::adapters::openapi_json()
}

/// A message kept in this process when `SMTP_URL` is unset.
#[derive(Clone, Debug)]
pub struct RecordedMail {
    pub to: String,
    pub subject: String,
    pub body: String,
}

/// Messages recorded in this process because `SMTP_URL` is unset.
pub fn recorded_mail() -> Vec<RecordedMail> {
    crate::adapters::recorded_mail()
        .into_iter()
        .map(|message| RecordedMail {
            to: message.to,
            subject: message.subject,
            body: message.body,
        })
        .collect()
}

/// Apply identity tables. The sqlx table lives in the identity schema so it
/// does not collide with chassis migrations in `public._sqlx_migrations`.
pub async fn migrate(pool: &chassis::PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    crate::adapters::migrate(pool).await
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
            "run UPDATE_OPENAPI=1 cargo test -p identity openapi_is_checked_in"
        );
    }
}
