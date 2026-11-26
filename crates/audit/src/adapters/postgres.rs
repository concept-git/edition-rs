use time::OffsetDateTime;
use uuid::Uuid;

use crate::usecase::{
    AuditError, AuditStore, NewEvent, OutboxFact, StoredEvent, StoredExport, Tombstone, Tx,
};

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
    sqlx::query("SELECT pg_advisory_lock(hashtextextended('audit.migrate', 2))")
        .fetch_one(&mut *conn)
        .await
        .map_err(sqlx::migrate::MigrateError::from)?;
    sqlx::query("CREATE SCHEMA IF NOT EXISTS audit")
        .execute(&mut *conn)
        .await
        .map_err(sqlx::migrate::MigrateError::from)?;
    sqlx::query("SET search_path TO audit, public")
        .execute(&mut *conn)
        .await
        .map_err(sqlx::migrate::MigrateError::from)?;
    sqlx::migrate!("./migrations").run_direct(&mut *conn).await
}

impl AuditStore for PgStore {
    async fn lock(&self, tx: &mut Tx, scope: &str) -> Result<(), AuditError> {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 2))")
            .bind(scope)
            .fetch_one(&mut **tx)
            .await
            .map_err(db)?;
        Ok(())
    }

    async fn tombstones(&self, tx: &mut Tx) -> Result<Vec<Tombstone>, AuditError> {
        let rows: Vec<(Uuid, String)> =
            sqlx::query_as("SELECT user_id, email_hash FROM audit.tombstones")
                .fetch_all(&mut **tx)
                .await
                .map_err(db)?;
        Ok(rows
            .into_iter()
            .map(|(user_id, email_hash)| Tombstone {
                user_id: user_id.to_string(),
                email_hash,
            })
            .collect())
    }

    async fn remember_erasure(
        &self,
        tx: &mut Tx,
        user_id: Uuid,
        email_hash: &str,
    ) -> Result<(), AuditError> {
        sqlx::query(
            "INSERT INTO audit.tombstones (tenant_id, user_id, email_hash)
             VALUES (current_setting('app.tenant_id', true)::uuid, $1, $2)
             ON CONFLICT DO NOTHING",
        )
        .bind(user_id)
        .bind(email_hash)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn outbox(&self, tx: &mut Tx) -> Result<Vec<OutboxFact>, AuditError> {
        let rows: Vec<(Uuid, String, Vec<u8>, OffsetDateTime)> = sqlx::query_as(
            "SELECT id, topic, payload, created_at
             FROM chassis.outbox
             ORDER BY created_at, id",
        )
        .fetch_all(&mut **tx)
        .await
        .map_err(db)?;
        Ok(rows
            .into_iter()
            .map(|(id, topic, payload, occurred_at)| OutboxFact {
                id,
                topic,
                payload,
                occurred_at,
            })
            .collect())
    }

    async fn sources(&self, tx: &mut Tx) -> Result<Vec<Uuid>, AuditError> {
        sqlx::query_scalar("SELECT source_id FROM audit.events")
            .fetch_all(&mut **tx)
            .await
            .map_err(db)
    }

    async fn facts(&self, tx: &mut Tx) -> Result<Vec<(Uuid, String)>, AuditError> {
        sqlx::query_as("SELECT event_id, fact FROM audit.events")
            .fetch_all(&mut **tx)
            .await
            .map_err(db)
    }

    async fn update_fact(&self, tx: &mut Tx, event_id: Uuid, fact: &str) -> Result<(), AuditError> {
        sqlx::query("UPDATE audit.events SET fact = $2 WHERE event_id = $1")
            .bind(event_id)
            .bind(fact)
            .execute(&mut **tx)
            .await
            .map_err(db)?;
        Ok(())
    }

    async fn insert_event(&self, tx: &mut Tx, event: NewEvent) -> Result<(), AuditError> {
        sqlx::query(
            "INSERT INTO audit.events (event_id, tenant_id, source_id, topic, fact, occurred_at)
             VALUES ($1, current_setting('app.tenant_id', true)::uuid, $2, $3, $4, $5)
             ON CONFLICT (tenant_id, source_id) DO NOTHING",
        )
        .bind(event.event_id)
        .bind(event.source_id)
        .bind(event.topic)
        .bind(event.fact)
        .bind(event.occurred_at)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn list(&self, tx: &mut Tx) -> Result<Vec<StoredEvent>, AuditError> {
        let rows: Vec<(Uuid, String, String, OffsetDateTime)> = sqlx::query_as(
            "SELECT event_id, topic, fact, occurred_at
             FROM audit.events
             ORDER BY occurred_at, event_id",
        )
        .fetch_all(&mut **tx)
        .await
        .map_err(db)?;
        Ok(rows
            .into_iter()
            .map(|(event_id, topic, fact, occurred_at)| StoredEvent {
                event_id,
                topic,
                fact,
                occurred_at,
            })
            .collect())
    }

    async fn insert_pending(&self, tx: &mut Tx, export_id: Uuid) -> Result<(), AuditError> {
        sqlx::query(
            "INSERT INTO audit.exports (export_id, tenant_id, status)
             VALUES ($1, current_setting('app.tenant_id', true)::uuid, 'pending')",
        )
        .bind(export_id)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn export(
        &self,
        tx: &mut Tx,
        export_id: Uuid,
    ) -> Result<Option<StoredExport>, AuditError> {
        let row: Option<(String, Option<String>)> =
            sqlx::query_as("SELECT status, body FROM audit.exports WHERE export_id = $1")
                .bind(export_id)
                .fetch_optional(&mut **tx)
                .await
                .map_err(db)?;
        Ok(row.map(|(status, body)| StoredExport { status, body }))
    }

    async fn mark_complete(
        &self,
        tx: &mut Tx,
        export_id: Uuid,
        body: &str,
    ) -> Result<(), AuditError> {
        let updated = sqlx::query(
            "UPDATE audit.exports
             SET status = 'complete', body = $2, finished_at = clock_timestamp()
             WHERE export_id = $1 AND status = 'pending'",
        )
        .bind(export_id)
        .bind(body)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        if updated.rows_affected() == 1 {
            Ok(())
        } else {
            Err(AuditError::NotFound)
        }
    }
}

fn db(err: sqlx::Error) -> AuditError {
    AuditError::Database(err.to_string())
}
