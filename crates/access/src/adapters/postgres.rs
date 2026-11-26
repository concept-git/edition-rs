use uuid::Uuid;

use crate::usecase::{AccessError, AccessStore, Grant, Tx};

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
}

fn db(err: sqlx::Error) -> AccessError {
    AccessError::Database(err.to_string())
}
