use uuid::Uuid;

use crate::domain::project::Copy;
use crate::usecase::project::ProjectionStore;
use crate::usecase::{DeliveryError, Tx};

use super::postgres::PgStore;

impl ProjectionStore for PgStore {
    async fn lock(&self, tx: &mut Tx, scope: &str) -> Result<(), DeliveryError> {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 2))")
            .bind(scope)
            .fetch_one(&mut **tx)
            .await
            .map_err(db)?;
        Ok(())
    }

    async fn mounted_sites(&self, tx: &mut Tx, space_id: Uuid) -> Result<Vec<Uuid>, DeliveryError> {
        let rows: Vec<(Uuid,)> = sqlx::query_as(
            "SELECT site_id FROM delivery.mounts WHERE space_id = $1 ORDER BY site_id",
        )
        .bind(space_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db)?;
        Ok(rows.into_iter().map(|row| row.0).collect())
    }

    async fn write_documents(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
        site_id: Uuid,
        space_id: Uuid,
        release_id: Uuid,
        pages: &[Copy],
    ) -> Result<usize, DeliveryError> {
        sqlx::query(
            "DELETE FROM delivery.documents
             WHERE site_id = $1 AND space_id = $2 AND release_id = $3",
        )
        .bind(site_id)
        .bind(space_id)
        .bind(release_id)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        let mut written = 0usize;
        for page in pages {
            let inserted = sqlx::query(
                "INSERT INTO delivery.documents (
                    document_id, tenant_id, site_id, space_id, release_id,
                    path, format, revision, content_hash, trashed
                 )
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
            )
            .bind(Uuid::now_v7())
            .bind(tenant_id)
            .bind(site_id)
            .bind(space_id)
            .bind(release_id)
            .bind(&page.path)
            .bind(&page.format)
            .bind(page.revision)
            .bind(&page.content_hash)
            .bind(page.trashed)
            .execute(&mut **tx)
            .await
            .map_err(db)?;
            if inserted.rows_affected() != 1 {
                return Err(DeliveryError::Database(
                    "document was not stored".to_string(),
                ));
            }
            written += 1;
        }
        Ok(written)
    }

    async fn point(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
        site_id: Uuid,
        space_id: Uuid,
        release_id: Uuid,
    ) -> Result<(), DeliveryError> {
        sqlx::query(
            "INSERT INTO delivery.projections (site_id, tenant_id, space_id, release_id)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (site_id, space_id) DO UPDATE
             SET tenant_id = EXCLUDED.tenant_id,
                 release_id = EXCLUDED.release_id",
        )
        .bind(site_id)
        .bind(tenant_id)
        .bind(space_id)
        .bind(release_id)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn drop_other(
        &self,
        tx: &mut Tx,
        site_id: Uuid,
        space_id: Uuid,
        release_id: Uuid,
    ) -> Result<(), DeliveryError> {
        sqlx::query(
            "DELETE FROM delivery.documents
             WHERE site_id = $1 AND space_id = $2 AND release_id <> $3",
        )
        .bind(site_id)
        .bind(space_id)
        .bind(release_id)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn served(
        &self,
        tx: &mut Tx,
        site_id: Uuid,
        space_id: Uuid,
    ) -> Result<Vec<Copy>, DeliveryError> {
        let rows: Vec<(String, String, i64, String, bool)> = sqlx::query_as(
            "SELECT d.path, d.format, d.revision, d.content_hash, d.trashed
             FROM delivery.projections p
             JOIN delivery.documents d
               ON d.site_id = p.site_id
              AND d.space_id = p.space_id
              AND d.release_id = p.release_id
             WHERE p.site_id = $1 AND p.space_id = $2",
        )
        .bind(site_id)
        .bind(space_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db)?;
        Ok(rows
            .into_iter()
            .map(|row| Copy {
                path: row.0,
                format: row.1,
                revision: row.2,
                content_hash: row.3,
                trashed: row.4,
            })
            .collect())
    }

    async fn served_release_id(
        &self,
        tx: &mut Tx,
        site_id: Uuid,
        space_id: Uuid,
    ) -> Result<Option<Uuid>, DeliveryError> {
        let row: Option<(Uuid,)> = sqlx::query_as(
            "SELECT release_id FROM delivery.projections WHERE site_id = $1 AND space_id = $2",
        )
        .bind(site_id)
        .bind(space_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        Ok(row.map(|row| row.0))
    }
}

fn db(err: impl ToString) -> DeliveryError {
    DeliveryError::Database(err.to_string())
}
