use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::domain::{PageBody, PageFormat, PagePath, Revision};

use super::{AuthoringError, AuthoringStore, Tx, db, idem, sha256};

pub const PAGE_SAVED: &str = "page.saved";

#[derive(Debug, Clone)]
pub struct StoredPage {
    pub page_id: Uuid,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub path: String,
    pub format: String,
    pub revision: i64,
    pub content_hash: String,
    pub trashed: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct Page {
    pub page_id: Uuid,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub path: String,
    pub format: String,
    pub revision: i64,
    pub body: String,
    pub content_hash: String,
    pub trashed: bool,
}

#[derive(Serialize)]
struct PageSaved {
    tenant_id: Uuid,
    space_id: Uuid,
    page_id: Uuid,
    path: String,
    revision: i64,
    format: String,
    content_hash: String,
}

pub struct CreatePage {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub path: PagePath,
    pub format: PageFormat,
    pub body: PageBody,
}

pub struct SaveOutcome {
    pub page: Page,
    pub fresh: bool,
}

pub struct SavePage {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub page_id: Uuid,
    pub revision: Revision,
    pub format: PageFormat,
    pub body: PageBody,
}

pub struct ReadPage {
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub page_id: Uuid,
}

pub struct DiscardPage {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub page_id: Uuid,
}

pub struct RestorePage {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub page_id: Uuid,
}

pub trait PageObjects {
    async fn put(&self, hash: &str, bytes: &[u8]) -> Result<(), AuthoringError>;
    async fn get(&self, hash: &str) -> Result<Vec<u8>, AuthoringError>;
}

pub async fn create_page(
    pool: &chassis::PgPool,
    store: &impl AuthoringStore,
    objects: &impl PageObjects,
    cmd: CreatePage,
) -> Result<Page, AuthoringError> {
    let fingerprint = fingerprint(&serde_json::json!({
        "op": "create_page",
        "space_id": cmd.space_id,
        "path": cmd.path.as_str(),
        "format": cmd.format.as_str(),
        "body": cmd.body.as_str(),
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
            &format!(
                "page-path\n{}\n{}\n{}",
                cmd.tenant_id,
                cmd.space_id,
                cmd.path.as_str()
            ),
        )
        .await?;
    if let Some(existing) = cached(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    if store.find_space(&mut tx, cmd.space_id).await?.is_none() {
        return Err(AuthoringError::NotFound);
    }
    let hash = content_hash(cmd.body.as_bytes());
    let stored = StoredPage {
        page_id: Uuid::now_v7(),
        tenant_id: cmd.tenant_id,
        space_id: cmd.space_id,
        path: cmd.path.as_str().to_string(),
        format: cmd.format.as_str().to_string(),
        revision: Revision::first().get(),
        content_hash: hash,
        trashed: false,
    };
    let page = assemble(&stored, cmd.body.as_str());
    store.insert_page(&mut tx, &stored).await?;
    store.insert_revision(&mut tx, &stored).await?;
    enqueue(&mut tx, &stored).await?;
    remember(&mut tx, &cmd.idempotency_key, &fingerprint, &page).await?;
    objects
        .put(&stored.content_hash, cmd.body.as_bytes())
        .await?;
    tx.commit().await.map_err(db)?;
    Ok(page)
}

pub async fn save_page(
    pool: &chassis::PgPool,
    store: &impl AuthoringStore,
    objects: &impl PageObjects,
    cmd: SavePage,
) -> Result<SaveOutcome, AuthoringError> {
    let fingerprint = fingerprint(&serde_json::json!({
        "op": "save_page",
        "page_id": cmd.page_id,
        "revision": cmd.revision.get(),
        "format": cmd.format.as_str(),
        "body": cmd.body.as_str(),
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
        return Ok(SaveOutcome {
            page: existing,
            fresh: false,
        });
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
    let Some(next) = cmd.revision.next() else {
        return Err(AuthoringError::Database("revision overflow".into()));
    };
    let expected = current.revision;
    let stored = StoredPage {
        format: cmd.format.as_str().to_string(),
        revision: next.get(),
        content_hash: content_hash(cmd.body.as_bytes()),
        trashed: false,
        ..current
    };
    if !store.update_page(&mut tx, &stored, expected).await? {
        let Some(raced) = store.lock_page(&mut tx, cmd.page_id).await? else {
            return Err(AuthoringError::NotFound);
        };
        return Err(reject(objects, &raced).await);
    }
    let page = assemble(&stored, cmd.body.as_str());
    store.insert_revision(&mut tx, &stored).await?;
    enqueue(&mut tx, &stored).await?;
    remember(&mut tx, &cmd.idempotency_key, &fingerprint, &page).await?;
    objects
        .put(&stored.content_hash, cmd.body.as_bytes())
        .await?;
    tx.commit().await.map_err(db)?;
    Ok(SaveOutcome { page, fresh: true })
}

pub async fn read_page(
    pool: &chassis::PgPool,
    store: &impl AuthoringStore,
    objects: &impl PageObjects,
    cmd: ReadPage,
) -> Result<Page, AuthoringError> {
    let mut tx = chassis::begin(pool, cmd.tenant_id).await.map_err(db)?;
    let Some(stored) = store.lock_page(&mut tx, cmd.page_id).await? else {
        return Err(AuthoringError::NotFound);
    };
    if stored.space_id != cmd.space_id {
        return Err(AuthoringError::NotFound);
    }
    tx.commit().await.map_err(db)?;
    hydrate(objects, &stored).await
}

pub async fn discard_page(
    pool: &chassis::PgPool,
    store: &impl AuthoringStore,
    objects: &impl PageObjects,
    cmd: DiscardPage,
) -> Result<Page, AuthoringError> {
    set_life(
        pool,
        store,
        objects,
        cmd.tenant_id,
        cmd.space_id,
        cmd.page_id,
        &cmd.idempotency_key,
        "discard_page",
        true,
    )
    .await
}

pub async fn restore_page(
    pool: &chassis::PgPool,
    store: &impl AuthoringStore,
    objects: &impl PageObjects,
    cmd: RestorePage,
) -> Result<Page, AuthoringError> {
    set_life(
        pool,
        store,
        objects,
        cmd.tenant_id,
        cmd.space_id,
        cmd.page_id,
        &cmd.idempotency_key,
        "restore_page",
        false,
    )
    .await
}

async fn set_life(
    pool: &chassis::PgPool,
    store: &impl AuthoringStore,
    objects: &impl PageObjects,
    tenant_id: Uuid,
    space_id: Uuid,
    page_id: Uuid,
    idempotency_key: &str,
    op: &str,
    trashed: bool,
) -> Result<Page, AuthoringError> {
    let fingerprint = fingerprint(&serde_json::json!({
        "op": op,
        "page_id": page_id,
    }));
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    store
        .lock(
            &mut tx,
            &format!("page-key\n{tenant_id}\n{idempotency_key}"),
        )
        .await?;
    store
        .lock(&mut tx, &format!("page\n{tenant_id}\n{page_id}"))
        .await?;
    if let Some(existing) = cached(&mut tx, idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    let Some(current) = store.lock_page(&mut tx, page_id).await? else {
        return Err(AuthoringError::NotFound);
    };
    if current.space_id != space_id {
        return Err(AuthoringError::NotFound);
    }
    let stored = store
        .set_trashed(&mut tx, page_id, trashed)
        .await?
        .ok_or(AuthoringError::NotFound)?;
    let page = hydrate(objects, &stored).await?;
    remember(&mut tx, idempotency_key, &fingerprint, &page).await?;
    tx.commit().await.map_err(db)?;
    Ok(page)
}

pub(crate) async fn reject(objects: &impl PageObjects, stored: &StoredPage) -> AuthoringError {
    match hydrate(objects, stored).await {
        Ok(page) if stored.trashed => AuthoringError::Trashed(page),
        Ok(page) => AuthoringError::RevisionConflict(page),
        Err(err) => err,
    }
}

pub(crate) async fn hydrate(
    objects: &impl PageObjects,
    stored: &StoredPage,
) -> Result<Page, AuthoringError> {
    let bytes = objects.get(&stored.content_hash).await?;
    let body = String::from_utf8(bytes).map_err(db)?;
    Ok(assemble(stored, &body))
}

pub(super) fn assemble(stored: &StoredPage, body: &str) -> Page {
    Page {
        page_id: stored.page_id,
        tenant_id: stored.tenant_id,
        space_id: stored.space_id,
        path: stored.path.clone(),
        format: stored.format.clone(),
        revision: stored.revision,
        body: body.to_string(),
        content_hash: stored.content_hash.clone(),
        trashed: stored.trashed,
    }
}

pub(super) async fn enqueue(tx: &mut Tx, stored: &StoredPage) -> Result<(), AuthoringError> {
    let fact = PageSaved {
        tenant_id: stored.tenant_id,
        space_id: stored.space_id,
        page_id: stored.page_id,
        path: stored.path.clone(),
        revision: stored.revision,
        format: stored.format.clone(),
        content_hash: stored.content_hash.clone(),
    };
    let payload = serde_json::to_vec(&fact).map_err(db)?;
    chassis::enqueue(tx, PAGE_SAVED, &payload)
        .await
        .map_err(db)?;
    Ok(())
}

pub(crate) async fn remember(
    tx: &mut Tx,
    key: &str,
    fingerprint: &[u8],
    page: &Page,
) -> Result<(), AuthoringError> {
    let body = serde_json::to_vec(page).map_err(db)?;
    chassis::store_idempotency(tx, key, fingerprint, &body)
        .await
        .map_err(idem)?;
    Ok(())
}

pub(crate) async fn cached(
    tx: &mut Tx,
    key: &str,
    fingerprint: &[u8],
) -> Result<Option<Page>, AuthoringError> {
    match chassis::lookup_idempotency(tx, key, fingerprint)
        .await
        .map_err(idem)?
    {
        chassis::Idempotency::New => Ok(None),
        chassis::Idempotency::Replay(body) => Ok(Some(serde_json::from_slice(&body).map_err(db)?)),
    }
}

fn fingerprint(value: &serde_json::Value) -> [u8; 32] {
    sha256(&serde_json::to_vec(value).expect("fingerprint json"))
}

fn content_hash(bytes: &[u8]) -> String {
    let digest = sha256(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push(char::from(b"0123456789abcdef"[(byte >> 4) as usize]));
        out.push(char::from(b"0123456789abcdef"[(byte & 0xf) as usize]));
    }
    out
}
