use std::future::Future;
use uuid::Uuid;
pub trait BusinessGateway: Sync {
    fn load_space(
        &self,
        pool: &db::PgPool,
        tenant: Uuid,
        space: Uuid,
    ) -> impl Future<Output = Result<authoring::Space, authoring::ReadError>> + Send;
    fn current_release(
        &self,
        pool: &db::PgPool,
        tenant: Uuid,
        space: Uuid,
    ) -> impl Future<Output = Result<Option<release::PublishedRelease>, release::ReleaseReadError>> + Send;
    fn authorize_space(
        &self,
        pool: &db::PgPool,
        subject: access::Subject,
        tenant: Uuid,
        space: Uuid,
    ) -> impl Future<Output = Result<(), access::AccessError>> + Send;
    fn authorize_site(
        &self,
        pool: &db::PgPool,
        subject: access::Subject,
        tenant: Uuid,
        site: Uuid,
    ) -> impl Future<Output = Result<(), access::AccessError>> + Send;
    fn confirm_member(
        &self,
        pool: &db::PgPool,
        tenant: Uuid,
        email: &str,
        password: &str,
    ) -> impl Future<Output = Result<identity::ConfirmedMember, identity::SessionError>> + Send;
    fn issue_member_session(
        &self,
        pool: &db::PgPool,
        tenant: Uuid,
        user: Uuid,
    ) -> impl Future<Output = Result<identity::IssuedSession, identity::SessionError>> + Send;
}
