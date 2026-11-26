use uuid::Uuid;

use super::toc::{TocNode, tree};
use super::{AuthoringError, AuthoringStore, TocError, TocStore, db};

/// Pages and table of contents as they were committed. Callers receive this
/// after the read transaction commits, so they cannot keep authoring's transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommittedSnapshot {
    pub space_id: Uuid,
    pub kind: String,
    pub pages: Vec<CommittedPage>,
    pub toc: Vec<CommittedToc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommittedPage {
    pub page_id: Uuid,
    pub path: String,
    pub format: String,
    pub revision: i64,
    pub content_hash: String,
    pub trashed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommittedToc {
    pub page_id: Uuid,
    pub children: Vec<CommittedToc>,
}

pub async fn read_committed(
    pool: &chassis::PgPool,
    store: &impl AuthoringStore,
    toc: &impl TocStore,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<CommittedSnapshot, AuthoringError> {
    let mut tx = pool.begin().await.map_err(db)?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant_id.to_string())
        .fetch_one(&mut *tx)
        .await
        .map_err(db)?;
    let Some(space) = store.find_space(&mut tx, space_id).await? else {
        return Err(AuthoringError::NotFound);
    };
    let pages = store.list_pages(&mut tx, space_id).await?;
    let nodes = toc.list_nodes(&mut tx, space_id).await.map_err(toc_err)?;
    tx.commit().await.map_err(db)?;
    Ok(CommittedSnapshot {
        space_id: space.space_id,
        kind: space.kind,
        pages: pages
            .into_iter()
            .map(|page| CommittedPage {
                page_id: page.page_id,
                path: page.path,
                format: page.format,
                revision: page.revision,
                content_hash: page.content_hash,
                trashed: page.trashed,
            })
            .collect(),
        toc: map_toc(&tree(&nodes)),
    })
}

fn map_toc(nodes: &[TocNode]) -> Vec<CommittedToc> {
    nodes
        .iter()
        .map(|node| CommittedToc {
            page_id: node.page_id,
            children: map_toc(&node.children),
        })
        .collect()
}

fn toc_err(err: TocError) -> AuthoringError {
    match err {
        TocError::Database(message) => AuthoringError::Database(message),
        other => AuthoringError::Database(other.to_string()),
    }
}
