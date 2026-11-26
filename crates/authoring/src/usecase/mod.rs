use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::domain::{SpaceKind, SpaceName};

pub(crate) mod grouping;
mod page;
mod path;
mod revision;
mod snapshot;

pub(crate) use page::StoredPage;
pub use page::{
    CreatePage, DiscardPage, Page, PageObjects, ReadPage, RestorePage, SavePage, create_page,
    discard_page, read_page, restore_page, save_page,
};
pub use path::{ChangePath, PAGE_PATH_CHANGED, PagePathChanged, PathStore, change_path};
pub(crate) use revision::StoredRevision;
pub use revision::{
    ListRevisions, PageRevision, RestoreRevision, list_revisions, restore_revision,
};

mod toc;

pub use snapshot::{CommittedPage, CommittedSnapshot, CommittedToc, read_committed};
pub use toc::{ReplaceToc, Toc, TocError, TocNode, TocRow, TocStore, read_toc, replace_toc};

pub type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

pub const SPACE_CREATED: &str = "space.created";

#[derive(Debug)]
pub enum AuthoringError {
    NotFound,
    IdempotencyMismatch,
    RevisionConflict(Page),
    Trashed(Page),
    PathTaken,
    RevisionNotFound,
    ObjectStore(String),
    Database(String),
}

impl std::fmt::Display for AuthoringError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => f.write_str("not found"),
            Self::IdempotencyMismatch => f.write_str("idempotency fingerprint mismatch"),
            Self::RevisionConflict(_) => f.write_str("revision conflict"),
            Self::Trashed(_) => f.write_str("page is in the trash"),
            Self::PathTaken => f.write_str("page path is taken"),
            Self::RevisionNotFound => f.write_str("revision was not found"),
            Self::ObjectStore(message) | Self::Database(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for AuthoringError {}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct Space {
    pub space_id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub kind: String,
}

#[derive(Serialize, Deserialize)]
pub struct SpaceCreated {
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub user_id: Uuid,
}

pub struct CreateSpace {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub name: SpaceName,
    pub kind: SpaceKind,
}

pub struct ModifySpace {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub name: SpaceName,
}

pub trait AuthoringStore {
    async fn lock(&self, tx: &mut Tx, scope: &str) -> Result<(), AuthoringError>;

    async fn insert_space(&self, tx: &mut Tx, space: &Space) -> Result<(), AuthoringError>;

    async fn find_space(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
    ) -> Result<Option<Space>, AuthoringError>;

    async fn update_name(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        name: &str,
    ) -> Result<Option<Space>, AuthoringError>;

    async fn insert_page(&self, tx: &mut Tx, page: &StoredPage) -> Result<(), AuthoringError>;

    async fn insert_revision(&self, tx: &mut Tx, page: &StoredPage) -> Result<(), AuthoringError>;

    async fn lock_page(
        &self,
        tx: &mut Tx,
        page_id: Uuid,
    ) -> Result<Option<StoredPage>, AuthoringError>;

    async fn update_page(
        &self,
        tx: &mut Tx,
        page: &StoredPage,
        expected_revision: i64,
    ) -> Result<bool, AuthoringError>;

    async fn set_trashed(
        &self,
        tx: &mut Tx,
        page_id: Uuid,
        trashed: bool,
    ) -> Result<Option<StoredPage>, AuthoringError>;

    async fn list_revisions(
        &self,
        tx: &mut Tx,
        page_id: Uuid,
    ) -> Result<Vec<StoredRevision>, AuthoringError>;

    async fn find_revision(
        &self,
        tx: &mut Tx,
        page_id: Uuid,
        revision: i64,
    ) -> Result<Option<StoredRevision>, AuthoringError>;

    async fn list_pages(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
    ) -> Result<Vec<StoredPage>, AuthoringError>;
}

pub async fn create_space(
    pool: &chassis::PgPool,
    store: &impl AuthoringStore,
    cmd: CreateSpace,
) -> Result<Space, AuthoringError> {
    let fingerprint = sha256(
        &serde_json::to_vec(&serde_json::json!({
            "op": "create_space",
            "name": cmd.name.as_str(),
            "kind": cmd.kind.as_str(),
        }))
        .expect("fingerprint json"),
    );
    let mut tx = chassis::begin(pool, cmd.tenant_id).await.map_err(db)?;
    store
        .lock(
            &mut tx,
            &format!("space-create\n{}\n{}", cmd.tenant_id, cmd.idempotency_key),
        )
        .await?;
    if let Some(existing) = cached(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    let space = Space {
        space_id: Uuid::now_v7(),
        tenant_id: cmd.tenant_id,
        name: cmd.name.as_str().to_string(),
        kind: cmd.kind.as_str().to_string(),
    };
    store.insert_space(&mut tx, &space).await?;
    // Access records the member grant in its own transaction after commit.
    let fact = SpaceCreated {
        tenant_id: space.tenant_id,
        space_id: space.space_id,
        user_id: cmd.user_id,
    };
    let payload = serde_json::to_vec(&fact).map_err(db)?;
    chassis::enqueue(&mut tx, SPACE_CREATED, &payload)
        .await
        .map_err(db)?;
    let body = serde_json::to_vec(&space).map_err(db)?;
    chassis::store_idempotency(&mut tx, &cmd.idempotency_key, &fingerprint, &body)
        .await
        .map_err(idem)?;
    tx.commit().await.map_err(db)?;
    Ok(space)
}

pub async fn read_space(
    pool: &chassis::PgPool,
    store: &impl AuthoringStore,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<Space, AuthoringError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    let Some(space) = store.find_space(&mut tx, space_id).await? else {
        return Err(AuthoringError::NotFound);
    };
    tx.commit().await.map_err(db)?;
    Ok(space)
}

pub async fn modify_space(
    pool: &chassis::PgPool,
    store: &impl AuthoringStore,
    cmd: ModifySpace,
) -> Result<Space, AuthoringError> {
    let fingerprint = sha256(
        &serde_json::to_vec(&serde_json::json!({
            "op": "modify_space",
            "space_id": cmd.space_id,
            "name": cmd.name.as_str(),
        }))
        .expect("fingerprint json"),
    );
    let mut tx = chassis::begin(pool, cmd.tenant_id).await.map_err(db)?;
    store
        .lock(
            &mut tx,
            &format!(
                "space-modify\n{}\n{}\n{}",
                cmd.tenant_id, cmd.space_id, cmd.idempotency_key
            ),
        )
        .await?;
    if let Some(existing) = cached(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    let Some(space) = store
        .update_name(&mut tx, cmd.space_id, cmd.name.as_str())
        .await?
    else {
        return Err(AuthoringError::NotFound);
    };
    let body = serde_json::to_vec(&space).map_err(db)?;
    chassis::store_idempotency(&mut tx, &cmd.idempotency_key, &fingerprint, &body)
        .await
        .map_err(idem)?;
    tx.commit().await.map_err(db)?;
    Ok(space)
}

async fn cached(
    tx: &mut Tx,
    key: &str,
    fingerprint: &[u8],
) -> Result<Option<Space>, AuthoringError> {
    match chassis::lookup_idempotency(tx, key, fingerprint)
        .await
        .map_err(idem)?
    {
        chassis::Idempotency::New => Ok(None),
        chassis::Idempotency::Replay(body) => Ok(Some(serde_json::from_slice(&body).map_err(db)?)),
    }
}

pub(super) fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.finalize().into()
}

pub(super) fn db(err: impl ToString) -> AuthoringError {
    AuthoringError::Database(err.to_string())
}

pub(super) fn idem(err: chassis::IdempotencyError) -> AuthoringError {
    match err {
        chassis::IdempotencyError::FingerprintMismatch => AuthoringError::IdempotencyMismatch,
        chassis::IdempotencyError::Database(err) => db(err),
    }
}
