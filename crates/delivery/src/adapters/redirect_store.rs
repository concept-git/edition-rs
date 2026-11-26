use uuid::Uuid;

use crate::usecase::redirect::{NewRedirect, Recorded, RedirectStore};
use crate::usecase::{DeliveryError, Tx};

use super::postgres::PgStore;

impl RedirectStore for PgStore {
    async fn pending(&self, tx: &mut Tx) -> Result<Vec<(Uuid, Vec<u8>)>, DeliveryError> {
        let rows = sqlx::query_as(
            "SELECT id, payload
             FROM chassis.outbox
             WHERE topic = 'page.path_changed'
               AND NOT EXISTS (
                   SELECT 1 FROM delivery.redirects WHERE source_id = chassis.outbox.id
               )
             ORDER BY created_at, id",
        )
        .fetch_all(&mut **tx)
        .await
        .map_err(db)?;
        Ok(rows)
    }

    async fn insert(&self, tx: &mut Tx, redirect: &NewRedirect) -> Result<(), DeliveryError> {
        sqlx::query(
            "INSERT INTO delivery.redirects
                (redirect_id, tenant_id, space_id, page_id, from_path, to_path, source_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7)
             ON CONFLICT (source_id) DO NOTHING",
        )
        .bind(redirect.redirect_id)
        .bind(redirect.tenant_id)
        .bind(redirect.space_id)
        .bind(redirect.page_id)
        .bind(&redirect.from_path)
        .bind(&redirect.to_path)
        .bind(redirect.source_id)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn list(&self, tx: &mut Tx, space_id: Uuid) -> Result<Vec<Recorded>, DeliveryError> {
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT from_path, to_path
             FROM delivery.redirects
             WHERE space_id = $1
             ORDER BY created_at, redirect_id",
        )
        .bind(space_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db)?;
        Ok(rows
            .into_iter()
            .map(|row| Recorded {
                from_path: row.0,
                to_path: row.1,
            })
            .collect())
    }
}

fn db(err: sqlx::Error) -> DeliveryError {
    DeliveryError::Database(err.to_string())
}
