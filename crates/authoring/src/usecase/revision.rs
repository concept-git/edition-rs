use uuid::Uuid;

use crate::domain::Revision;

use super::page::{assemble, cached, enqueue, reject, remember};
use super::{AuthoringError, AuthoringStore, PageObjects, StoredPage, db, sha256};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredRevision {
    pub revision: i64,
    pub format: String,
    pub content_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageRevision {
    pub revision: i64,
    pub format: String,
    pub content_hash: String,
    pub body: String,
}

pub struct ListRevisions {
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub page_id: Uuid,
}

pub struct RestoreRevision {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub page_id: Uuid,
    pub base: Revision,
    pub source: Revision,
}

pub async fn list_revisions(
    pool: &chassis::PgPool,
    store: &impl AuthoringStore,
    objects: &impl PageObjects,
    cmd: ListRevisions,
) -> Result<Vec<PageRevision>, AuthoringError> {
    let mut tx = chassis::begin(pool, cmd.tenant_id).await.map_err(db)?;
    let Some(page) = store.lock_page(&mut tx, cmd.page_id).await? else {
        return Err(AuthoringError::NotFound);
    };
    if page.space_id != cmd.space_id {
        return Err(AuthoringError::NotFound);
    }
    let rows = store.list_revisions(&mut tx, cmd.page_id).await?;
    tx.commit().await.map_err(db)?;
    let mut revisions = Vec::with_capacity(rows.len());
    for row in rows {
        revisions.push(PageRevision {
            revision: row.revision,
            format: row.format,
            body: read_body(objects, &row.content_hash).await?,
            content_hash: row.content_hash,
        });
    }
    Ok(revisions)
}

pub async fn restore_revision(
    pool: &chassis::PgPool,
    store: &impl AuthoringStore,
    objects: &impl PageObjects,
    cmd: RestoreRevision,
) -> Result<super::Page, AuthoringError> {
    let fingerprint = fingerprint(&serde_json::json!({
        "op": "restore_revision",
        "page_id": cmd.page_id,
        "source": cmd.source.get(),
        "base": cmd.base.get(),
    }));
    let mut tx = chassis::begin(pool, cmd.tenant_id).await.map_err(db)?;
    store
        .lock(
            &mut tx,
            &format!("page-key\n{}\n{}", cmd.tenant_id, cmd.idempotency_key),
        )
        .await?;
    store
        .lock(
            &mut tx,
            &format!("page\n{}\n{}", cmd.tenant_id, cmd.page_id),
        )
        .await?;
    if let Some(existing) = cached(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    let Some(current) = store.lock_page(&mut tx, cmd.page_id).await? else {
        return Err(AuthoringError::NotFound);
    };
    if current.space_id != cmd.space_id {
        return Err(AuthoringError::NotFound);
    }
    if current.trashed || !cmd.base.matches(current.revision) {
        return Err(reject(objects, &current).await);
    }
    let Some(source) = store
        .find_revision(&mut tx, cmd.page_id, cmd.source.get())
        .await?
    else {
        return Err(AuthoringError::RevisionNotFound);
    };
    let Some(next) = cmd.base.next() else {
        return Err(AuthoringError::Database("revision overflow".into()));
    };
    let body = read_body(objects, &source.content_hash).await?;
    let expected = current.revision;
    let stored = StoredPage {
        format: source.format,
        revision: next.get(),
        content_hash: source.content_hash,
        trashed: false,
        ..current
    };
    if !store.update_page(&mut tx, &stored, expected).await? {
        let Some(raced) = store.lock_page(&mut tx, cmd.page_id).await? else {
            return Err(AuthoringError::NotFound);
        };
        return Err(reject(objects, &raced).await);
    }
    let page = assemble(&stored, &body);
    store.insert_revision(&mut tx, &stored).await?;
    enqueue(&mut tx, &stored).await?;
    remember(&mut tx, &cmd.idempotency_key, &fingerprint, &page).await?;
    tx.commit().await.map_err(db)?;
    Ok(page)
}

async fn read_body(objects: &impl PageObjects, hash: &str) -> Result<String, AuthoringError> {
    let bytes = objects.get(hash).await?;
    String::from_utf8(bytes).map_err(db)
}

fn fingerprint(value: &serde_json::Value) -> [u8; 32] {
    sha256(&serde_json::to_vec(value).expect("fingerprint json"))
}
