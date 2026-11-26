use axum::Router;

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
