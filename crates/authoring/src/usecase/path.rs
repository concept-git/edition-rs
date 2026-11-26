use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::domain::{PagePath, Revision};

use super::page::{PageObjects, StoredPage, cached, hydrate, reject, remember};
use super::{AuthoringError, AuthoringStore, Page, Tx, db};

pub const PAGE_PATH_CHANGED: &str = "page.path_changed";

#[derive(Debug, Serialize, Deserialize)]
pub struct PagePathChanged {
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub page_id: Uuid,
    pub from_path: String,
    pub to_path: String,
}

pub struct ChangePath {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub page_id: Uuid,
    pub revision: Revision,
    pub path: PagePath,
}

pub trait PathStore {
    async fn move_path(
        &self,
        tx: &mut Tx,
        page_id: Uuid,
        path: &str,
        expected_revision: i64,
    ) -> Result<Option<StoredPage>, AuthoringError>;
}

/// Moves a page path and records that fact. Delivery writes the redirect later.
pub async fn change_path(
    pool: &chassis::PgPool,
    store: &impl AuthoringStore,
    paths: &impl PathStore,
    objects: &impl PageObjects,
    cmd: ChangePath,
) -> Result<Page, AuthoringError> {
    let fingerprint = fingerprint(&serde_json::json!({
        "op": "change_path",
        "page_id": cmd.page_id,
        "revision": cmd.revision.get(),
        "path": cmd.path.as_str(),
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
    if current.trashed || !cmd.revision.matches(current.revision) {
        return Err(reject(objects, &current).await);
    }
    if current.path == cmd.path.as_str() {
        let page = hydrate(objects, &current).await?;
        remember(&mut tx, &cmd.idempotency_key, &fingerprint, &page).await?;
        tx.commit().await.map_err(db)?;
        return Ok(page);
    }
    store
        .lock(
            &mut tx,
            &format!(
                "page-path\n{}\n{}\n{}",
                cmd.tenant_id,
                cmd.space_id,
                cmd.path.as_str()
            ),
        )
        .await?;
    let from_path = current.path.clone();
    let Some(stored) = paths
        .move_path(
            &mut tx,
            current.page_id,
            cmd.path.as_str(),
            current.revision,
        )
        .await?
    else {
        let Some(raced) = store.lock_page(&mut tx, cmd.page_id).await? else {
            return Err(AuthoringError::NotFound);
        };
        return Err(reject(objects, &raced).await);
    };
    let page = hydrate(objects, &stored).await?;
    enqueue(&mut tx, &stored, &from_path).await?;
    remember(&mut tx, &cmd.idempotency_key, &fingerprint, &page).await?;
    tx.commit().await.map_err(db)?;
    Ok(page)
}

async fn enqueue(tx: &mut Tx, stored: &StoredPage, from_path: &str) -> Result<(), AuthoringError> {
    let fact = PagePathChanged {
        tenant_id: stored.tenant_id,
        space_id: stored.space_id,
        page_id: stored.page_id,
        from_path: from_path.to_string(),
        to_path: stored.path.clone(),
    };
    let payload = serde_json::to_vec(&fact).map_err(db)?;
    chassis::enqueue(tx, PAGE_PATH_CHANGED, &payload)
        .await
        .map_err(db)?;
    Ok(())
}

fn fingerprint(value: &serde_json::Value) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(serde_json::to_vec(value).expect("fingerprint json"));
    hasher.finalize().into()
}
