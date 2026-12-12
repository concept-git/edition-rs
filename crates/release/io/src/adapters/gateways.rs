impl release_app::ports::AuthoringReader for super::PgStore {
    async fn load_space(
        &self,
        pool: &db::PgPool,
        tenant: uuid::Uuid,
        space: uuid::Uuid,
    ) -> Result<authoring::Space, authoring::ReadError> {
        authoring::load_space(pool, tenant, space).await
    }
    async fn read_committed(
        &self,
        pool: &db::PgPool,
        tenant: uuid::Uuid,
        space: uuid::Uuid,
    ) -> Result<authoring::CommittedSnapshot, authoring::ReadError> {
        authoring::read_committed(pool, tenant, space).await
    }
}
