use uuid::Uuid;

use crate::usecase::{AuthoringError, AuthoringStore, Space, Tx};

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
    sqlx::query("SELECT pg_advisory_lock(hashtextextended('authoring.migrate', 2))")
        .fetch_one(&mut *conn)
        .await
        .map_err(sqlx::migrate::MigrateError::from)?;
    sqlx::query("CREATE SCHEMA IF NOT EXISTS authoring")
        .execute(&mut *conn)
        .await
        .map_err(sqlx::migrate::MigrateError::from)?;
    sqlx::query("SET search_path TO authoring, public")
        .execute(&mut *conn)
        .await
        .map_err(sqlx::migrate::MigrateError::from)?;
    sqlx::migrate!("./migrations").run_direct(&mut *conn).await
}

impl AuthoringStore for PgStore {
    async fn lock(&self, tx: &mut Tx, scope: &str) -> Result<(), AuthoringError> {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 2))")
            .bind(scope)
            .fetch_one(&mut **tx)
            .await
            .map_err(db)?;
        Ok(())
    }

    async fn insert_space(&self, tx: &mut Tx, space: &Space) -> Result<(), AuthoringError> {
        sqlx::query(
            "INSERT INTO authoring.spaces (space_id, tenant_id, name, kind)
             VALUES ($1, $2, $3, $4)",
        )
        .bind(space.space_id)
        .bind(space.tenant_id)
        .bind(&space.name)
        .bind(&space.kind)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn find_space(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
    ) -> Result<Option<Space>, AuthoringError> {
        let row: Option<(Uuid, Uuid, String, String)> = sqlx::query_as(
            "SELECT space_id, tenant_id, name, kind
             FROM authoring.spaces
             WHERE space_id = $1",
        )
        .bind(space_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        Ok(row.map(space_from_row))
    }

    async fn update_name(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        name: &str,
    ) -> Result<Option<Space>, AuthoringError> {
        let row: Option<(Uuid, Uuid, String, String)> = sqlx::query_as(
            "UPDATE authoring.spaces
             SET name = $2
             WHERE space_id = $1
             RETURNING space_id, tenant_id, name, kind",
        )
        .bind(space_id)
        .bind(name)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        Ok(row.map(space_from_row))
    }
}

fn space_from_row(row: (Uuid, Uuid, String, String)) -> Space {
    Space {
        space_id: row.0,
        tenant_id: row.1,
        name: row.2,
        kind: row.3,
    }
}

fn db(err: sqlx::Error) -> AuthoringError {
    AuthoringError::Database(err.to_string())
}
