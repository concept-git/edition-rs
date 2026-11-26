use uuid::Uuid;

use crate::usecase::{TocError, TocRow, TocStore, Tx};

use super::PgStore;

impl TocStore for PgStore {
    async fn lock(&self, tx: &mut Tx, scope: &str) -> Result<(), TocError> {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 2))")
            .bind(scope)
            .fetch_one(&mut **tx)
            .await
            .map_err(db)?;
        Ok(())
    }

    async fn pages_in_space(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        page_ids: &[Uuid],
    ) -> Result<bool, TocError> {
        if page_ids.is_empty() {
            return Ok(true);
        }
        let mut wanted = page_ids.to_vec();
        wanted.sort();
        wanted.dedup();
        let mut found: Vec<Uuid> = sqlx::query_scalar(
            "SELECT page_id
             FROM authoring.pages
             WHERE space_id = $1 AND page_id = ANY($2)",
        )
        .bind(space_id)
        .bind(&wanted)
        .fetch_all(&mut **tx)
        .await
        .map_err(db)?;
        found.sort();
        found.dedup();
        Ok(found == wanted)
    }

    async fn write_nodes(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
        space_id: Uuid,
        rows: &[TocRow],
    ) -> Result<(), TocError> {
        sqlx::query("DELETE FROM authoring.toc_nodes WHERE space_id = $1")
            .bind(space_id)
            .execute(&mut **tx)
            .await
            .map_err(db)?;
        for row in rows {
            sqlx::query(
                "INSERT INTO authoring.toc_nodes
                    (node_id, tenant_id, space_id, page_id, parent_id, position)
                 VALUES ($1, $2, $3, $4, $5, $6)",
            )
            .bind(row.node_id)
            .bind(tenant_id)
            .bind(space_id)
            .bind(row.page_id)
            .bind(row.parent_id)
            .bind(row.position)
            .execute(&mut **tx)
            .await
            .map_err(db)?;
        }
        Ok(())
    }

    async fn list_nodes(&self, tx: &mut Tx, space_id: Uuid) -> Result<Vec<TocRow>, TocError> {
        let rows: Vec<(Uuid, Uuid, Option<Uuid>, i32)> = sqlx::query_as(
            "SELECT node_id, page_id, parent_id, position
             FROM authoring.toc_nodes
             WHERE space_id = $1
             ORDER BY position ASC, node_id ASC",
        )
        .bind(space_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db)?;
        Ok(rows
            .into_iter()
            .map(|row| TocRow {
                node_id: row.0,
                page_id: row.1,
                parent_id: row.2,
                position: row.3,
            })
            .collect())
    }
}

fn db(err: sqlx::Error) -> TocError {
    TocError::Database(err.to_string())
}
