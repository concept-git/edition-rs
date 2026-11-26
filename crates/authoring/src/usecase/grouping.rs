use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::domain::grouping::{CollectionDepth, CollectionName, TagName};

use super::Tx;

pub struct CreateTag {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub name: TagName,
}

pub struct AttachTag {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub page_id: Uuid,
    pub tag_id: Uuid,
}

pub struct DetachTag {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub page_id: Uuid,
    pub tag_id: Uuid,
}

pub struct ReadPageTags {
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub page_id: Uuid,
}

pub struct CreateCollection {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: CollectionName,
}

pub struct AddCollectionPage {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub collection_id: Uuid,
    pub page_id: Uuid,
}

pub struct ReadCollection {
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub collection_id: Uuid,
}

#[derive(Debug)]
pub enum GroupingError {
    NotFound(&'static str),
    TooDeep(&'static str),
    TagTaken,
    IdempotencyMismatch,
    Database(String),
}

impl std::fmt::Display for GroupingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(detail) | Self::TooDeep(detail) => f.write_str(detail),
            Self::TagTaken => f.write_str("tag name is taken"),
            Self::IdempotencyMismatch => f.write_str("idempotency fingerprint mismatch"),
            Self::Database(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for GroupingError {}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct Tag {
    pub tag_id: Uuid,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct PageTag {
    pub page_id: Uuid,
    pub tag_id: Uuid,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct ListedTag {
    pub tag_id: Uuid,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct PageTagList {
    pub page_id: Uuid,
    pub tags: Vec<ListedTag>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct DetachedTag {
    pub page_id: Uuid,
    pub tag_id: Uuid,
    pub attached: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct CollectionPage {
    pub node_id: Uuid,
    pub page_id: Uuid,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct Collection {
    pub collection_id: Uuid,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: String,
    pub depth: i32,
    pub pages: Vec<CollectionPage>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct AddedPage {
    pub node_id: Uuid,
    pub collection_id: Uuid,
    pub page_id: Uuid,
}

pub trait GroupingStore {
    async fn lock(&self, tx: &mut Tx, scope: &str) -> Result<(), GroupingError>;

    async fn insert_tag(&self, tx: &mut Tx, tag: &Tag) -> Result<(), GroupingError>;

    async fn find_tag(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        tag_id: Uuid,
    ) -> Result<Option<Tag>, GroupingError>;

    async fn page_in_space(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        page_id: Uuid,
    ) -> Result<bool, GroupingError>;

    async fn attach(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
        space_id: Uuid,
        page_id: Uuid,
        tag_id: Uuid,
    ) -> Result<(), GroupingError>;

    async fn detach(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        page_id: Uuid,
        tag_id: Uuid,
    ) -> Result<(), GroupingError>;

    async fn list_tags(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        page_id: Uuid,
    ) -> Result<Vec<ListedTag>, GroupingError>;

    async fn insert_collection(
        &self,
        tx: &mut Tx,
        collection: &Collection,
    ) -> Result<(), GroupingError>;

    async fn lock_collection(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        collection_id: Uuid,
    ) -> Result<Option<Collection>, GroupingError>;

    async fn find_collection(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        collection_id: Uuid,
    ) -> Result<Option<Collection>, GroupingError>;

    async fn insert_member(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
        space_id: Uuid,
        member: &AddedPage,
    ) -> Result<AddedPage, GroupingError>;

    async fn list_members(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        collection_id: Uuid,
    ) -> Result<Vec<CollectionPage>, GroupingError>;
}

pub async fn create_tag(
    pool: &chassis::PgPool,
    store: &impl GroupingStore,
    cmd: CreateTag,
) -> Result<Tag, GroupingError> {
    let fingerprint = fingerprint(&serde_json::json!({
        "op": "create_tag",
        "space_id": cmd.space_id,
        "name": cmd.name.as_str(),
    }));
    let mut tx = begin(pool, cmd.tenant_id).await?;
    lock_key(&mut tx, store, cmd.tenant_id, &cmd.idempotency_key).await?;
    if let Some(existing) = cached(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    store
        .lock(
            &mut tx,
            &format!(
                "tag-name\n{}\n{}\n{}",
                cmd.tenant_id,
                cmd.space_id,
                cmd.name.as_str()
            ),
        )
        .await?;
    let tag = Tag {
        tag_id: Uuid::now_v7(),
        tenant_id: cmd.tenant_id,
        space_id: cmd.space_id,
        name: cmd.name.as_str().to_string(),
    };
    store.insert_tag(&mut tx, &tag).await?;
    remember(&mut tx, &cmd.idempotency_key, &fingerprint, &tag).await?;
    tx.commit().await.map_err(db)?;
    Ok(tag)
}

pub async fn attach_tag(
    pool: &chassis::PgPool,
    store: &impl GroupingStore,
    cmd: AttachTag,
) -> Result<PageTag, GroupingError> {
    let fingerprint = fingerprint(&serde_json::json!({
        "op": "attach_tag",
        "space_id": cmd.space_id,
        "page_id": cmd.page_id,
        "tag_id": cmd.tag_id,
    }));
    let mut tx = begin(pool, cmd.tenant_id).await?;
    lock_key(&mut tx, store, cmd.tenant_id, &cmd.idempotency_key).await?;
    if let Some(existing) = cached(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    store
        .lock(
            &mut tx,
            &format!(
                "page-tag\n{}\n{}\n{}",
                cmd.tenant_id, cmd.page_id, cmd.tag_id
            ),
        )
        .await?;
    let tag = require_page_tag(&mut tx, store, cmd.space_id, cmd.page_id, cmd.tag_id).await?;
    store
        .attach(
            &mut tx,
            cmd.tenant_id,
            cmd.space_id,
            cmd.page_id,
            cmd.tag_id,
        )
        .await?;
    let attached = PageTag {
        page_id: cmd.page_id,
        tag_id: tag.tag_id,
        name: tag.name,
    };
    remember(&mut tx, &cmd.idempotency_key, &fingerprint, &attached).await?;
    tx.commit().await.map_err(db)?;
    Ok(attached)
}

pub async fn detach_tag(
    pool: &chassis::PgPool,
    store: &impl GroupingStore,
    cmd: DetachTag,
) -> Result<DetachedTag, GroupingError> {
    let fingerprint = fingerprint(&serde_json::json!({
        "op": "detach_tag",
        "space_id": cmd.space_id,
        "page_id": cmd.page_id,
        "tag_id": cmd.tag_id,
    }));
    let mut tx = begin(pool, cmd.tenant_id).await?;
    lock_key(&mut tx, store, cmd.tenant_id, &cmd.idempotency_key).await?;
    if let Some(existing) = cached(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    store
        .lock(
            &mut tx,
            &format!(
                "page-tag\n{}\n{}\n{}",
                cmd.tenant_id, cmd.page_id, cmd.tag_id
            ),
        )
        .await?;
    let tag = require_page_tag(&mut tx, store, cmd.space_id, cmd.page_id, cmd.tag_id).await?;
    store
        .detach(&mut tx, cmd.space_id, cmd.page_id, cmd.tag_id)
        .await?;
    let detached = DetachedTag {
        page_id: cmd.page_id,
        tag_id: tag.tag_id,
        attached: false,
    };
    remember(&mut tx, &cmd.idempotency_key, &fingerprint, &detached).await?;
    tx.commit().await.map_err(db)?;
    Ok(detached)
}

pub async fn read_page_tags(
    pool: &chassis::PgPool,
    store: &impl GroupingStore,
    cmd: ReadPageTags,
) -> Result<PageTagList, GroupingError> {
    let mut tx = begin(pool, cmd.tenant_id).await?;
    if !store
        .page_in_space(&mut tx, cmd.space_id, cmd.page_id)
        .await?
    {
        return Err(GroupingError::NotFound("page was not found"));
    }
    let tags = store.list_tags(&mut tx, cmd.space_id, cmd.page_id).await?;
    tx.commit().await.map_err(db)?;
    Ok(PageTagList {
        page_id: cmd.page_id,
        tags,
    })
}

pub async fn create_collection(
    pool: &chassis::PgPool,
    store: &impl GroupingStore,
    cmd: CreateCollection,
) -> Result<Collection, GroupingError> {
    let fingerprint = fingerprint(&serde_json::json!({
        "op": "create_collection",
        "space_id": cmd.space_id,
        "parent_id": cmd.parent_id,
        "name": cmd.name.as_str(),
    }));
    let mut tx = begin(pool, cmd.tenant_id).await?;
    lock_key(&mut tx, store, cmd.tenant_id, &cmd.idempotency_key).await?;
    if let Some(existing) = cached(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    let depth = match cmd.parent_id {
        None => CollectionDepth::root().get(),
        Some(parent_id) => {
            let Some(parent) = store
                .lock_collection(&mut tx, cmd.space_id, parent_id)
                .await?
            else {
                return Err(GroupingError::NotFound("collection was not found"));
            };
            let parent_depth = CollectionDepth::parse(parent.depth)
                .map_err(|detail| GroupingError::Database(detail.to_string()))?;
            parent_depth.child().map_err(GroupingError::TooDeep)?.get()
        }
    };
    let collection = Collection {
        collection_id: Uuid::now_v7(),
        tenant_id: cmd.tenant_id,
        space_id: cmd.space_id,
        parent_id: cmd.parent_id,
        name: cmd.name.as_str().to_string(),
        depth,
        pages: Vec::new(),
    };
    store.insert_collection(&mut tx, &collection).await?;
    remember(&mut tx, &cmd.idempotency_key, &fingerprint, &collection).await?;
    tx.commit().await.map_err(db)?;
    Ok(collection)
}

pub async fn add_collection_page(
    pool: &chassis::PgPool,
    store: &impl GroupingStore,
    cmd: AddCollectionPage,
) -> Result<AddedPage, GroupingError> {
    let fingerprint = fingerprint(&serde_json::json!({
        "op": "add_collection_page",
        "space_id": cmd.space_id,
        "collection_id": cmd.collection_id,
        "page_id": cmd.page_id,
    }));
    let mut tx = begin(pool, cmd.tenant_id).await?;
    lock_key(&mut tx, store, cmd.tenant_id, &cmd.idempotency_key).await?;
    if let Some(existing) = cached(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    if store
        .find_collection(&mut tx, cmd.space_id, cmd.collection_id)
        .await?
        .is_none()
    {
        return Err(GroupingError::NotFound("collection was not found"));
    }
    if !store
        .page_in_space(&mut tx, cmd.space_id, cmd.page_id)
        .await?
    {
        return Err(GroupingError::NotFound("page was not found"));
    }
    let added = store
        .insert_member(
            &mut tx,
            cmd.tenant_id,
            cmd.space_id,
            &AddedPage {
                node_id: Uuid::now_v7(),
                collection_id: cmd.collection_id,
                page_id: cmd.page_id,
            },
        )
        .await?;
    remember(&mut tx, &cmd.idempotency_key, &fingerprint, &added).await?;
    tx.commit().await.map_err(db)?;
    Ok(added)
}

pub async fn read_collection(
    pool: &chassis::PgPool,
    store: &impl GroupingStore,
    cmd: ReadCollection,
) -> Result<Collection, GroupingError> {
    let mut tx = begin(pool, cmd.tenant_id).await?;
    let Some(mut collection) = store
        .find_collection(&mut tx, cmd.space_id, cmd.collection_id)
        .await?
    else {
        return Err(GroupingError::NotFound("collection was not found"));
    };
    collection.pages = store
        .list_members(&mut tx, cmd.space_id, cmd.collection_id)
        .await?;
    tx.commit().await.map_err(db)?;
    Ok(collection)
}

async fn require_page_tag(
    tx: &mut Tx,
    store: &impl GroupingStore,
    space_id: Uuid,
    page_id: Uuid,
    tag_id: Uuid,
) -> Result<Tag, GroupingError> {
    if !store.page_in_space(tx, space_id, page_id).await? {
        return Err(GroupingError::NotFound("page was not found"));
    }
    store
        .find_tag(tx, space_id, tag_id)
        .await?
        .ok_or(GroupingError::NotFound("tag was not found"))
}

async fn begin(pool: &chassis::PgPool, tenant_id: Uuid) -> Result<Tx, GroupingError> {
    chassis::begin(pool, tenant_id).await.map_err(db)
}

async fn lock_key(
    tx: &mut Tx,
    store: &impl GroupingStore,
    tenant_id: Uuid,
    key: &str,
) -> Result<(), GroupingError> {
    store
        .lock(tx, &format!("grouping-key\n{tenant_id}\n{key}"))
        .await
}

async fn cached<T: DeserializeOwned>(
    tx: &mut Tx,
    key: &str,
    fingerprint: &[u8],
) -> Result<Option<T>, GroupingError> {
    match chassis::lookup_idempotency(tx, key, fingerprint)
        .await
        .map_err(idem)?
    {
        chassis::Idempotency::New => Ok(None),
        chassis::Idempotency::Replay(body) => Ok(Some(serde_json::from_slice(&body).map_err(db)?)),
    }
}

async fn remember(
    tx: &mut Tx,
    key: &str,
    fingerprint: &[u8],
    body: &impl Serialize,
) -> Result<(), GroupingError> {
    let bytes = serde_json::to_vec(body).map_err(db)?;
    chassis::store_idempotency(tx, key, fingerprint, &bytes)
        .await
        .map_err(idem)
}

fn fingerprint(value: &serde_json::Value) -> [u8; 32] {
    let bytes = serde_json::to_vec(value).expect("fingerprint json");
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.finalize().into()
}

fn db(err: impl ToString) -> GroupingError {
    GroupingError::Database(err.to_string())
}

fn idem(err: chassis::IdempotencyError) -> GroupingError {
    match err {
        chassis::IdempotencyError::FingerprintMismatch => GroupingError::IdempotencyMismatch,
        chassis::IdempotencyError::Database(err) => db(err),
    }
}
