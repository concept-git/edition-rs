use uuid::Uuid;

use crate::usecase::{AuthoringError, PathStore, StoredPage, Tx};

use super::postgres::PgStore;

impl PathStore for PgStore {
    async fn move_path(
        &self,
        tx: &mut Tx,
        page_id: Uuid,
        path: &str,
        expected_revision: i64,
    ) -> Result<Option<StoredPage>, AuthoringError> {
        let row: Option<PageRow> = sqlx::query_as(
            "UPDATE authoring.pages
             SET path = $2
             WHERE page_id = $1 AND revision = $3 AND trashed_at IS NULL
             RETURNING page_id, tenant_id, space_id, path, format, revision, content_hash,
                       trashed_at IS NOT NULL",
        )
        .bind(page_id)
        .bind(path)
        .bind(expected_revision)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        Ok(row.map(page_from_row))
    }
}

type PageRow = (Uuid, Uuid, Uuid, String, String, i64, String, bool);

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

fn db(err: sqlx::Error) -> AuthoringError {
    if let sqlx::Error::Database(inner) = &err {
        if inner.constraint() == Some("pages_path_unique") {
            return AuthoringError::PathTaken;
        }
    }
    AuthoringError::Database(err.to_string())
}
