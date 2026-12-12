use uuid::Uuid;

use crate::usecase::{DriftRecord, DriftStore, ReleaseError, Tx};

use super::postgres::PgStore;

impl DriftStore for PgStore {
    async fn lock(&self, tx: &mut Tx, scope: &str) -> Result<(), ReleaseError> {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 2))")
            .bind(scope)
            .fetch_one(&mut **tx)
            .await
            .map_err(db)?;
        Ok(())
    }

    async fn read(&self, tx: &mut Tx, space_id: Uuid) -> Result<Option<DriftRecord>, ReleaseError> {
        let row: Option<(Option<Uuid>, Option<Uuid>)> = sqlx::query_as(
            "SELECT seen_drift, confirmed_drift
             FROM release.import_drift
             WHERE space_id = $1",
        )
        .bind(space_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        Ok(row.map(|(seen, confirmed)| DriftRecord { seen, confirmed }))
    }

    async fn write(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
        space_id: Uuid,
        seen: Option<Uuid>,
        confirmed: Option<Uuid>,
    ) -> Result<(), ReleaseError> {
        sqlx::query(
            "INSERT INTO release.import_drift
                (space_id, tenant_id, seen_drift, confirmed_drift)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (space_id) DO UPDATE
             SET tenant_id = EXCLUDED.tenant_id,
                 seen_drift = EXCLUDED.seen_drift,
                 confirmed_drift = EXCLUDED.confirmed_drift",
        )
        .bind(space_id)
        .bind(tenant_id)
        .bind(seen)
        .bind(confirmed)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }
}

fn db(err: sqlx::Error) -> ReleaseError {
    ReleaseError::Database(err.to_string())
}
