impl delivery_app::ports::BusinessGateway for super::PgStore {
    async fn load_space(
        &self,
        pool: &db::PgPool,
        tenant: uuid::Uuid,
        space: uuid::Uuid,
    ) -> Result<authoring::Space, authoring::ReadError> {
        authoring::load_space(pool, tenant, space).await
    }
    async fn current_release(
        &self,
        pool: &db::PgPool,
        tenant: uuid::Uuid,
        space: uuid::Uuid,
    ) -> Result<Option<release::PublishedRelease>, release::ReleaseReadError> {
        release::current_release(pool, tenant, space).await
    }
    async fn authorize_space(
        &self,
        pool: &db::PgPool,
        subject: access::Subject,
        tenant: uuid::Uuid,
        space: uuid::Uuid,
    ) -> Result<(), access::AccessError> {
        access::authorize_space(pool, subject, tenant, space).await
    }
    async fn authorize_site(
        &self,
        pool: &db::PgPool,
        subject: access::Subject,
        tenant: uuid::Uuid,
        site: uuid::Uuid,
    ) -> Result<(), access::AccessError> {
        access::authorize_site(pool, subject, tenant, site).await
    }
    async fn confirm_member(
        &self,
        pool: &db::PgPool,
        tenant: uuid::Uuid,
        email: &str,
        password: &str,
    ) -> Result<identity::ConfirmedMember, identity::SessionError> {
        identity::confirm_member(pool, tenant, email, password).await
    }
    async fn issue_member_session(
        &self,
        pool: &db::PgPool,
        tenant: uuid::Uuid,
        user: uuid::Uuid,
    ) -> Result<identity::IssuedSession, identity::SessionError> {
        identity::issue_member_session(pool, tenant, user).await
    }
}
