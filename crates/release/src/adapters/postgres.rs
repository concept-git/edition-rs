use sqlx::types::Json;
use uuid::Uuid;

use crate::usecase::{ReleaseError, ReleaseRecord, ReleaseStore, Tx};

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
    sqlx::query("SELECT pg_advisory_lock(hashtextextended('release.migrate', 2))")
        .fetch_one(&mut *conn)
        .await
        .map_err(sqlx::migrate::MigrateError::from)?;
    sqlx::query("CREATE SCHEMA IF NOT EXISTS release")
        .execute(&mut *conn)
        .await
        .map_err(sqlx::migrate::MigrateError::from)?;
    sqlx::query("SET search_path TO release, public")
        .execute(&mut *conn)
        .await
        .map_err(sqlx::migrate::MigrateError::from)?;
    sqlx::migrate!("./migrations").run_direct(&mut *conn).await
}

impl ReleaseStore for PgStore {
    async fn lock(&self, tx: &mut Tx, scope: &str) -> Result<(), ReleaseError> {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 2))")
            .bind(scope)
            .fetch_one(&mut **tx)
            .await
            .map_err(db)?;
        Ok(())
    }

    async fn max_sequence(&self, tx: &mut Tx, space_id: Uuid) -> Result<Option<i64>, ReleaseError> {
        let max: Option<i64> =
            sqlx::query_scalar("SELECT MAX(sequence) FROM release.releases WHERE space_id = $1")
                .bind(space_id)
                .fetch_one(&mut **tx)
                .await
                .map_err(db)?;
        Ok(max)
    }

    async fn insert(&self, tx: &mut Tx, record: &ReleaseRecord) -> Result<(), ReleaseError> {
        sqlx::query(
            "INSERT INTO release.releases
                (release_id, tenant_id, space_id, sequence, pages, toc)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(record.release_id)
        .bind(record.tenant_id)
        .bind(record.space_id)
        .bind(record.sequence)
        .bind(Json(&record.pages))
        .bind(Json(&record.toc))
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn find(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        release_id: Uuid,
    ) -> Result<Option<ReleaseRecord>, ReleaseError> {
        let row: Option<Row> = sqlx::query_as(
            "SELECT release_id, tenant_id, space_id, sequence, pages, toc
             FROM release.releases
             WHERE space_id = $1 AND release_id = $2",
        )
        .bind(space_id)
        .bind(release_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        Ok(row.map(record))
    }

    async fn list(&self, tx: &mut Tx, space_id: Uuid) -> Result<Vec<ReleaseRecord>, ReleaseError> {
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT release_id, tenant_id, space_id, sequence, pages, toc
             FROM release.releases
             WHERE space_id = $1
             ORDER BY sequence ASC, release_id ASC",
        )
        .bind(space_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db)?;
        Ok(rows.into_iter().map(record).collect())
    }

    async fn current(&self, tx: &mut Tx, space_id: Uuid) -> Result<Option<Uuid>, ReleaseError> {
        let id: Option<Uuid> = sqlx::query_scalar(
            "SELECT release_id FROM release.current_releases WHERE space_id = $1",
        )
        .bind(space_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        Ok(id)
    }

    async fn set_current(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
        space_id: Uuid,
        release_id: Uuid,
    ) -> Result<(), ReleaseError> {
        let updated = sqlx::query(
            "UPDATE release.current_releases
             SET release_id = $3
             WHERE space_id = $1 AND tenant_id = $2",
        )
        .bind(space_id)
        .bind(tenant_id)
        .bind(release_id)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        if updated.rows_affected() == 1 {
            return Ok(());
        }
        sqlx::query(
            "INSERT INTO release.current_releases (space_id, tenant_id, release_id)
             VALUES ($1, $2, $3)",
        )
        .bind(space_id)
        .bind(tenant_id)
        .bind(release_id)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn delete_sequences(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        sequences: &[i64],
        keep: Uuid,
    ) -> Result<(), ReleaseError> {
        sqlx::query(
            "DELETE FROM release.releases
             WHERE space_id = $1 AND sequence = ANY($2::bigint[]) AND release_id <> $3",
        )
        .bind(space_id)
        .bind(sequences)
        .bind(keep)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn delete_release(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        release_id: Uuid,
    ) -> Result<bool, ReleaseError> {
        let deleted =
            sqlx::query("DELETE FROM release.releases WHERE space_id = $1 AND release_id = $2")
                .bind(space_id)
                .bind(release_id)
                .execute(&mut **tx)
                .await
                .map_err(db)?;
        Ok(deleted.rows_affected() == 1)
    }
}

type Row = (
    Uuid,
    Uuid,
    Uuid,
    i64,
    Json<serde_json::Value>,
    Json<serde_json::Value>,
);

fn record(row: Row) -> ReleaseRecord {
    ReleaseRecord {
        release_id: row.0,
        tenant_id: row.1,
        space_id: row.2,
        sequence: row.3,
        pages: row.4.0,
        toc: row.5.0,
    }
}

fn db(err: sqlx::Error) -> ReleaseError {
    ReleaseError::Database(err.to_string())
}
