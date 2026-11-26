use axum::Router;

pub use crate::follow::ProjectCurrent;

pub struct Delivery;

impl Delivery {
    pub fn boot() -> Self {
        Self
    }
}

pub use crate::adapters::{HickoryDns, RustlsCertificates};
pub use crate::usecase::{CertificateCheck, DnsLookup};

pub fn routes() -> Router<chassis::PgPool> {
    crate::adapters::routes()
}

pub use crate::adapters::Search;

pub fn routes_with<D, C>(dns: D, certificates: C) -> Router<chassis::PgPool>
where
    D: DnsLookup + Clone + Send + Sync + 'static,
    C: CertificateCheck + Clone + Send + Sync + 'static,
{
    crate::adapters::routes_with(dns, certificates)
}

pub fn openapi_json() -> String {
    crate::adapters::openapi_json()
}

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
            "run UPDATE_OPENAPI=1 cargo test -p delivery openapi_is_checked_in"
        );
    }
}
