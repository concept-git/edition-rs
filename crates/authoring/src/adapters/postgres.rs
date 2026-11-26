use uuid::Uuid;

use crate::usecase::{AuthoringError, AuthoringStore, Space, StoredPage, StoredRevision, Tx};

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

    async fn insert_page(&self, tx: &mut Tx, page: &StoredPage) -> Result<(), AuthoringError> {
        sqlx::query(
            "INSERT INTO authoring.pages
                (page_id, tenant_id, space_id, path, format, revision, content_hash)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(page.page_id)
        .bind(page.tenant_id)
        .bind(page.space_id)
        .bind(&page.path)
        .bind(&page.format)
        .bind(page.revision)
        .bind(&page.content_hash)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn insert_revision(&self, tx: &mut Tx, page: &StoredPage) -> Result<(), AuthoringError> {
        sqlx::query(
            "INSERT INTO authoring.revisions
                (revision_id, tenant_id, space_id, page_id, revision, format, content_hash)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(Uuid::now_v7())
        .bind(page.tenant_id)
        .bind(page.space_id)
        .bind(page.page_id)
        .bind(page.revision)
        .bind(&page.format)
        .bind(&page.content_hash)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn lock_page(
        &self,
        tx: &mut Tx,
        page_id: Uuid,
    ) -> Result<Option<StoredPage>, AuthoringError> {
        let row: Option<PageRow> = sqlx::query_as(
            "SELECT page_id, tenant_id, space_id, path, format, revision, content_hash,
                    trashed_at IS NOT NULL
             FROM authoring.pages
             WHERE page_id = $1
             FOR UPDATE",
        )
        .bind(page_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        Ok(row.map(page_from_row))
    }

    async fn update_page(
        &self,
        tx: &mut Tx,
        page: &StoredPage,
        expected_revision: i64,
    ) -> Result<bool, AuthoringError> {
        let row: Option<(Uuid,)> = sqlx::query_as(
            "UPDATE authoring.pages
             SET format = $2, revision = $3, content_hash = $4
             WHERE page_id = $1 AND revision = $5 AND trashed_at IS NULL
             RETURNING page_id",
        )
        .bind(page.page_id)
        .bind(&page.format)
        .bind(page.revision)
        .bind(&page.content_hash)
        .bind(expected_revision)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        Ok(row.is_some())
    }

    async fn set_trashed(
        &self,
        tx: &mut Tx,
        page_id: Uuid,
        trashed: bool,
    ) -> Result<Option<StoredPage>, AuthoringError> {
        let row: Option<PageRow> = sqlx::query_as(
            "UPDATE authoring.pages
             SET trashed_at = CASE
                 WHEN $2 THEN COALESCE(trashed_at, clock_timestamp())
                 ELSE NULL
             END
             WHERE page_id = $1
             RETURNING page_id, tenant_id, space_id, path, format, revision, content_hash,
                       trashed_at IS NOT NULL",
        )
        .bind(page_id)
        .bind(trashed)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        Ok(row.map(page_from_row))
    }

    async fn list_revisions(
        &self,
        tx: &mut Tx,
        page_id: Uuid,
    ) -> Result<Vec<StoredRevision>, AuthoringError> {
        let rows: Vec<RevisionRow> = sqlx::query_as(
            "SELECT revision, format, content_hash
             FROM authoring.revisions
             WHERE page_id = $1
             ORDER BY revision ASC",
        )
        .bind(page_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db)?;
        Ok(rows.into_iter().map(revision_from_row).collect())
    }

    async fn find_revision(
        &self,
        tx: &mut Tx,
        page_id: Uuid,
        revision: i64,
    ) -> Result<Option<StoredRevision>, AuthoringError> {
        let row: Option<RevisionRow> = sqlx::query_as(
            "SELECT revision, format, content_hash
             FROM authoring.revisions
             WHERE page_id = $1 AND revision = $2",
        )
        .bind(page_id)
        .bind(revision)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        Ok(row.map(revision_from_row))
    }

    async fn list_pages(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
    ) -> Result<Vec<StoredPage>, AuthoringError> {
        let rows: Vec<PageRow> = sqlx::query_as(
            "SELECT page_id, tenant_id, space_id, path, format, revision, content_hash,
                    trashed_at IS NOT NULL
             FROM authoring.pages
             WHERE space_id = $1
             ORDER BY path ASC, page_id ASC",
        )
        .bind(space_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db)?;
        Ok(rows.into_iter().map(page_from_row).collect())
    }
}

type PageRow = (Uuid, Uuid, Uuid, String, String, i64, String, bool);

type RevisionRow = (i64, String, String);

fn revision_from_row(row: RevisionRow) -> StoredRevision {
    StoredRevision {
        revision: row.0,
        format: row.1,
        content_hash: row.2,
    }
}

fn page_from_row(row: PageRow) -> StoredPage {
    StoredPage {
        page_id: row.0,
        tenant_id: row.1,
        space_id: row.2,
        path: row.3,
        format: row.4,
        revision: row.5,
        content_hash: row.6,
        trashed: row.7,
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
    if let sqlx::Error::Database(inner) = &err {
        if inner.constraint() == Some("pages_path_unique") {
            return AuthoringError::PathTaken;
        }
    }
    AuthoringError::Database(err.to_string())
}
