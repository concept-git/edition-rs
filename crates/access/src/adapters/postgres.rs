use uuid::Uuid;

use crate::domain::PageLimit;
use crate::usecase::{AccessError, AccessStore, Grant, PageRestriction, SiteGrant, Tx};

#[derive(Clone, Copy)]
pub struct PgStore;

pub async fn migrate(pool: &sqlx::PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    let mut conn = pool
        .acquire()
        .await
        .map_err(sqlx::migrate::MigrateError::from)?;
    conn.close_on_drop();
    let applied = apply(&mut conn).await;
    let closed = conn
        .close()
        .await
        .map_err(sqlx::migrate::MigrateError::from);
    applied.and(closed)
}

async fn apply(conn: &mut sqlx::PgConnection) -> Result<(), sqlx::migrate::MigrateError> {
    sqlx::query("SELECT pg_advisory_lock(hashtextextended('access.migrate', 2))")
        .fetch_one(&mut *conn)
        .await
        .map_err(sqlx::migrate::MigrateError::from)?;
    sqlx::query("CREATE SCHEMA IF NOT EXISTS access")
        .execute(&mut *conn)
        .await
        .map_err(sqlx::migrate::MigrateError::from)?;
    sqlx::query("SET search_path TO access, public")
        .execute(&mut *conn)
        .await
        .map_err(sqlx::migrate::MigrateError::from)?;
    sqlx::migrate!("./migrations").run_direct(&mut *conn).await
}

impl AccessStore for PgStore {
    async fn lock(&self, tx: &mut Tx, scope: &str) -> Result<(), AccessError> {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 2))")
            .bind(scope)
            .fetch_one(&mut **tx)
            .await
            .map_err(db)?;
        Ok(())
    }

    async fn has_site_grant(
        &self,
        tx: &mut Tx,
        site_id: Uuid,
        user_id: Uuid,
    ) -> Result<bool, AccessError> {
        let found: bool = sqlx::query_scalar(
            "SELECT EXISTS(
                SELECT 1 FROM access.site_grants WHERE site_id = $1 AND user_id = $2
            )",
        )
        .bind(site_id)
        .bind(user_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db)?;
        Ok(found)
    }

    async fn insert_site_grant(
        &self,
        tx: &mut Tx,
        grant: SiteGrant,
    ) -> Result<SiteGrant, AccessError> {
        let inserted: Option<(Uuid,)> = sqlx::query_as(
            "INSERT INTO access.site_grants (grant_id, tenant_id, site_id, user_id)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (tenant_id, site_id, user_id) DO NOTHING
             RETURNING grant_id",
        )
        .bind(grant.grant_id)
        .bind(grant.tenant_id)
        .bind(grant.site_id)
        .bind(grant.user_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        let Some((grant_id,)) = inserted else {
            let existing: (Uuid,) = sqlx::query_as(
                "SELECT grant_id FROM access.site_grants WHERE site_id = $1 AND user_id = $2",
            )
            .bind(grant.site_id)
            .bind(grant.user_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(db)?;
            return Ok(SiteGrant {
                grant_id: existing.0,
                ..grant
            });
        };
        Ok(SiteGrant { grant_id, ..grant })
    }

    async fn has_grant(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        user_id: Uuid,
    ) -> Result<bool, AccessError> {
        let found: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM access.grants WHERE space_id = $1 AND user_id = $2)",
        )
        .bind(space_id)
        .bind(user_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db)?;
        Ok(found)
    }

    async fn insert_grant(&self, tx: &mut Tx, grant: Grant) -> Result<Grant, AccessError> {
        let inserted: Option<(Uuid,)> = sqlx::query_as(
            "INSERT INTO access.grants (grant_id, tenant_id, space_id, user_id)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (tenant_id, space_id, user_id) DO NOTHING
             RETURNING grant_id",
        )
        .bind(grant.grant_id)
        .bind(grant.tenant_id)
        .bind(grant.space_id)
        .bind(grant.user_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        let Some((grant_id,)) = inserted else {
            let existing: (Uuid,) = sqlx::query_as(
                "SELECT grant_id FROM access.grants WHERE space_id = $1 AND user_id = $2",
            )
            .bind(grant.space_id)
            .bind(grant.user_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(db)?;
            return Ok(Grant {
                grant_id: existing.0,
                ..grant
            });
        };
        Ok(Grant { grant_id, ..grant })
    }

    async fn page_limit(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        page_id: Uuid,
        user_id: Option<Uuid>,
    ) -> Result<PageLimit, AccessError> {
        let named: Vec<Uuid> = sqlx::query_scalar(
            "SELECT user_id FROM access.page_restrictions WHERE space_id = $1 AND page_id = $2",
        )
        .bind(space_id)
        .bind(page_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db)?;
        if named.is_empty() {
            Ok(PageLimit::Open)
        } else {
            Ok(PageLimit::Named {
                caller_named: user_id.is_some_and(|user_id| named.contains(&user_id)),
            })
        }
    }

    async fn replace_restriction(
        &self,
        tx: &mut Tx,
        restriction: &PageRestriction,
    ) -> Result<(), AccessError> {
        self.clear_restriction(tx, restriction.space_id, restriction.page_id)
            .await?;
        for user_id in &restriction.user_ids {
            sqlx::query(
                "INSERT INTO access.page_restrictions
                    (restriction_id, tenant_id, space_id, page_id, user_id)
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(Uuid::now_v7())
            .bind(restriction.tenant_id)
            .bind(restriction.space_id)
            .bind(restriction.page_id)
            .bind(user_id)
            .execute(&mut **tx)
            .await
            .map_err(db)?;
        }
        Ok(())
    }

    async fn clear_restriction(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        page_id: Uuid,
    ) -> Result<(), AccessError> {
        sqlx::query("DELETE FROM access.page_restrictions WHERE space_id = $1 AND page_id = $2")
            .bind(space_id)
            .bind(page_id)
            .execute(&mut **tx)
            .await
            .map_err(db)?;
        Ok(())
    }
}

fn db(err: sqlx::Error) -> AccessError {
    AccessError::Database(err.to_string())
}
