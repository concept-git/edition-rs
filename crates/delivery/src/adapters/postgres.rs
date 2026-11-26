use uuid::Uuid;

use crate::usecase::{DeliveryError, DeliveryStore, Mount, Site, Tx};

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
    sqlx::query("SELECT pg_advisory_lock(hashtextextended('delivery.migrate', 2))")
        .fetch_one(&mut *conn)
        .await
        .map_err(sqlx::migrate::MigrateError::from)?;
    sqlx::query("CREATE SCHEMA IF NOT EXISTS delivery")
        .execute(&mut *conn)
        .await
        .map_err(sqlx::migrate::MigrateError::from)?;
    sqlx::query("SET search_path TO delivery, public")
        .execute(&mut *conn)
        .await
        .map_err(sqlx::migrate::MigrateError::from)?;
    sqlx::migrate!("./migrations").run_direct(&mut *conn).await
}

impl DeliveryStore for PgStore {
    async fn lock(&self, tx: &mut Tx, scope: &str) -> Result<(), DeliveryError> {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 2))")
            .bind(scope)
            .fetch_one(&mut **tx)
            .await
            .map_err(db)?;
        Ok(())
    }

    async fn insert_site(&self, tx: &mut Tx, site: &Site) -> Result<(), DeliveryError> {
        sqlx::query(
            "INSERT INTO delivery.sites (site_id, tenant_id, slug, hostname, visibility)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(site.site_id)
        .bind(site.tenant_id)
        .bind(&site.slug)
        .bind(&site.hostname)
        .bind(&site.visibility)
        .execute(&mut **tx)
        .await
        .map_err(insert_err)?;
        Ok(())
    }

    async fn lock_site(&self, tx: &mut Tx, site_id: Uuid) -> Result<Option<Site>, DeliveryError> {
        let row: Option<(Uuid, Uuid, String, String, String)> = sqlx::query_as(
            "SELECT site_id, tenant_id, slug, hostname, visibility
             FROM delivery.sites
             WHERE site_id = $1
             FOR UPDATE",
        )
        .bind(site_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        Ok(row.map(site_from))
    }

    async fn find_mount(&self, tx: &mut Tx, site_id: Uuid) -> Result<Option<Mount>, DeliveryError> {
        let row: Option<(Uuid, Uuid, Uuid, Uuid, String)> = sqlx::query_as(
            "SELECT m.mount_id, m.tenant_id, m.site_id, m.space_id, s.slug
             FROM delivery.mounts m
             JOIN delivery.sites s ON s.site_id = m.site_id
             WHERE m.site_id = $1",
        )
        .bind(site_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        Ok(row.map(mount_from))
    }

    async fn insert_mount(&self, tx: &mut Tx, mount: &Mount) -> Result<(), DeliveryError> {
        sqlx::query(
            "INSERT INTO delivery.mounts (mount_id, tenant_id, site_id, space_id)
             VALUES ($1, $2, $3, $4)",
        )
        .bind(mount.mount_id)
        .bind(mount.tenant_id)
        .bind(mount.site_id)
        .bind(mount.space_id)
        .execute(&mut **tx)
        .await
        .map_err(insert_err)?;
        Ok(())
    }

    async fn find_by_hostname(
        &self,
        pool: &chassis::PgPool,
        hostname: &str,
    ) -> Result<Option<Site>, DeliveryError> {
        let mut tx = pool.begin().await.map_err(db)?;
        sqlx::query("SELECT set_config('app.site_host', $1, true)")
            .bind(hostname)
            .fetch_one(&mut *tx)
            .await
            .map_err(db)?;
        let row: Option<(Uuid, Uuid, String, String, String)> = sqlx::query_as(
            "SELECT site_id, tenant_id, slug, hostname, visibility
             FROM delivery.sites
             WHERE hostname = $1",
        )
        .bind(hostname)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db)?;
        tx.commit().await.map_err(db)?;
        Ok(row.map(site_from))
    }
}

fn site_from(row: (Uuid, Uuid, String, String, String)) -> Site {
    Site {
        site_id: row.0,
        tenant_id: row.1,
        slug: row.2,
        hostname: row.3,
        visibility: row.4,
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

fn insert_err(err: sqlx::Error) -> DeliveryError {
    if let Some(db_err) = err.as_database_error() {
        if db_err.code().as_deref() == Some("23505") {
            let constraint = db_err.constraint().unwrap_or("");
            if constraint.contains("mount") {
                return DeliveryError::AlreadyMounted;
            }
            return DeliveryError::SlugTaken;
        }
    }
    db(err)
}

fn db(err: impl ToString) -> DeliveryError {
    DeliveryError::Database(err.to_string())
}
