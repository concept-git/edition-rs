use std::future::Future;
use uuid::Uuid;
pub trait AuthoringReader: Sync {
    fn load_space(
        &self,
        pool: &db::PgPool,
        tenant: Uuid,
        space: Uuid,
    ) -> impl Future<Output = Result<authoring::Space, authoring::ReadError>> + Send;
    fn read_committed(
        &self,
        pool: &db::PgPool,
        tenant: Uuid,
        space: Uuid,
    ) -> impl Future<Output = Result<authoring::CommittedSnapshot, authoring::ReadError>> + Send;
}
