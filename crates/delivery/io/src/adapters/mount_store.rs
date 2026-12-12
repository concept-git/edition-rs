use uuid::Uuid;

use crate::usecase::{DeliveryError, Mount, MountRows, Tx};

use super::postgres::PgStore;

impl MountRows for PgStore {
    async fn list_mounts(&self, tx: &mut Tx, site_id: Uuid) -> Result<Vec<Mount>, DeliveryError> {
        let rows: Vec<(Uuid, Uuid, Uuid, Uuid, String)> = sqlx::query_as(
            "SELECT m.mount_id, m.tenant_id, m.site_id, m.space_id, s.slug
             FROM delivery.mounts m
             JOIN delivery.sites s ON s.site_id = m.site_id
             WHERE m.site_id = $1
             ORDER BY m.created_at, m.mount_id",
        )
        .bind(site_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db)?;
        Ok(rows.into_iter().map(mount_from).collect())
    }

    async fn find_mount_on_site(
        &self,
        tx: &mut Tx,
        site_id: Uuid,
        mount_id: Uuid,
    ) -> Result<Option<Mount>, DeliveryError> {
        let row: Option<(Uuid, Uuid, Uuid, Uuid, String)> = sqlx::query_as(
            "SELECT m.mount_id, m.tenant_id, m.site_id, m.space_id, s.slug
             FROM delivery.mounts m
             JOIN delivery.sites s ON s.site_id = m.site_id
             WHERE m.site_id = $1 AND m.mount_id = $2",
        )
        .bind(site_id)
        .bind(mount_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        Ok(row.map(mount_from))
    }

    async fn delete_mount(
        &self,
        tx: &mut Tx,
        site_id: Uuid,
        mount_id: Uuid,
    ) -> Result<bool, DeliveryError> {
        let removed =
            sqlx::query("DELETE FROM delivery.mounts WHERE site_id = $1 AND mount_id = $2")
                .bind(site_id)
                .bind(mount_id)
                .execute(&mut **tx)
                .await
                .map_err(db)?;
        Ok(removed.rows_affected() == 1)
    }
}

fn mount_from(row: (Uuid, Uuid, Uuid, Uuid, String)) -> Mount {
    Mount {
        mount_id: row.0,
        tenant_id: row.1,
        site_id: row.2,
        space_id: row.3,
        slug: row.4,
    }
}

fn db(err: impl ToString) -> DeliveryError {
    DeliveryError::Database(err.to_string())
}
