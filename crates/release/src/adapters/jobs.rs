use uuid::Uuid;

use crate::usecase::{JobStore, ReleaseError, Tx};

use super::postgres::PgStore;

struct ImportRow {
    status: String,
    manifest_hash: String,
    release_id: Option<Uuid>,
}

struct ExportRow {
    status: String,
    manifest_hash: String,
}

impl JobStore for PgStore {
    async fn lock(&self, tx: &mut Tx, scope: &str) -> Result<(), ReleaseError> {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 2))")
            .bind(scope)
            .fetch_one(&mut **tx)
            .await
            .map_err(db)?;
        Ok(())
    }

    async fn insert_import(
        &self,
        tx: &mut Tx,
        import_id: Uuid,
        tenant_id: Uuid,
        space_id: Uuid,
        manifest_hash: &str,
    ) -> Result<(), ReleaseError> {
        sqlx::query(
            "INSERT INTO release.import_jobs
                (import_id, tenant_id, space_id, status, manifest_hash)
             VALUES ($1, $2, $3, 'pending', $4)",
        )
        .bind(import_id)
        .bind(tenant_id)
        .bind(space_id)
        .bind(manifest_hash)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn import_job(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        import_id: Uuid,
    ) -> Result<Option<crate::usecase::ImportJob>, ReleaseError> {
        let row: Option<(String, String, Option<Uuid>)> = sqlx::query_as(
            "SELECT status, manifest_hash, release_id
             FROM release.import_jobs
             WHERE space_id = $1 AND import_id = $2",
        )
        .bind(space_id)
        .bind(import_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        Ok(row.map(|row| {
            let row = ImportRow {
                status: row.0,
                manifest_hash: row.1,
                release_id: row.2,
            };
            crate::usecase::ImportJob {
                status: row.status,
                manifest_hash: row.manifest_hash,
                release_id: row.release_id,
            }
        }))
    }

    async fn set_import_release(
        &self,
        tx: &mut Tx,
        import_id: Uuid,
        release_id: Uuid,
    ) -> Result<(), ReleaseError> {
        let updated = sqlx::query(
            "UPDATE release.import_jobs
             SET release_id = $2
             WHERE import_id = $1 AND release_id IS NULL",
        )
        .bind(import_id)
        .bind(release_id)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        if updated.rows_affected() != 1 {
            return Err(ReleaseError::Database(
                "import release was already recorded".into(),
            ));
        }
        Ok(())
    }

    async fn set_import_status(
        &self,
        tx: &mut Tx,
        import_id: Uuid,
        status: &str,
    ) -> Result<(), ReleaseError> {
        sqlx::query("UPDATE release.import_jobs SET status = $2 WHERE import_id = $1")
            .bind(import_id)
            .bind(status)
            .execute(&mut **tx)
            .await
            .map_err(db)?;
        Ok(())
    }

    async fn insert_export(
        &self,
        tx: &mut Tx,
        export_id: Uuid,
        tenant_id: Uuid,
        space_id: Uuid,
        manifest_hash: &str,
    ) -> Result<(), ReleaseError> {
        sqlx::query(
            "INSERT INTO release.export_jobs
                (export_id, tenant_id, space_id, status, manifest_hash)
             VALUES ($1, $2, $3, 'pending', $4)",
        )
        .bind(export_id)
        .bind(tenant_id)
        .bind(space_id)
        .bind(manifest_hash)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn export_job(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        export_id: Uuid,
    ) -> Result<Option<crate::usecase::ExportJob>, ReleaseError> {
        let row: Option<(String, String)> = sqlx::query_as(
            "SELECT status, manifest_hash
             FROM release.export_jobs
             WHERE space_id = $1 AND export_id = $2",
        )
        .bind(space_id)
        .bind(export_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        Ok(row.map(|row| {
            let row = ExportRow {
                status: row.0,
                manifest_hash: row.1,
            };
            crate::usecase::ExportJob {
                status: row.status,
                manifest_hash: row.manifest_hash,
            }
        }))
    }

    async fn set_export_status(
        &self,
        tx: &mut Tx,
        export_id: Uuid,
        status: &str,
    ) -> Result<(), ReleaseError> {
        sqlx::query("UPDATE release.export_jobs SET status = $2 WHERE export_id = $1")
            .bind(export_id)
            .bind(status)
            .execute(&mut **tx)
            .await
            .map_err(db)?;
        Ok(())
    }
}

fn db(err: sqlx::Error) -> ReleaseError {
    ReleaseError::Database(err.to_string())
}
