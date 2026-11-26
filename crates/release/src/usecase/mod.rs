use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

mod bundle;
mod drift;

pub use bundle::{
    AttemptError, BundleView, ExportCommand, ExportJob, ImportCommand, ImportJob, IncomingEntry,
    JobStore, ObjectBytes, RetryExport, RetryImport, export_space, import_bundle, read_export,
    read_import, retry_export, retry_import,
};
pub use drift::{
    ConfirmDrift, DriftRecord, DriftStore, confirm_drift, note_synced_save, record_baseline,
    reject_unconfirmed, unconfirmed_drift,
};

use crate::domain::{self, Snapshot};

pub type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

#[derive(Debug)]
pub enum ReleaseError {
    NotFound,
    NotOlder,
    Current,
    Immutable,
    Invalid(&'static str),
    IdempotencyMismatch,
    ImportRejected,
    BundleIncomplete,
    ObjectStore(String),
    Database(String),
    DriftUnconfirmed(Uuid),
    DriftNotSeen,
}

impl std::fmt::Display for ReleaseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => f.write_str("release was not found"),
            Self::NotOlder => f.write_str("rollback points at an older retained release"),
            Self::Current => f.write_str("the current release cannot be discarded"),
            Self::Immutable => f.write_str("a built release cannot be changed"),
            Self::Invalid(detail) => f.write_str(detail),
            Self::IdempotencyMismatch => f.write_str("idempotency fingerprint mismatch"),
            Self::ImportRejected => f.write_str("an authored space does not accept a bundle"),
            Self::BundleIncomplete => f.write_str("bundle content is not in object storage"),
            Self::ObjectStore(message) => f.write_str(message),
            Self::Database(message) => f.write_str(message),
            Self::DriftUnconfirmed(_) => f.write_str("a hotfix drifted from the last import"),
            Self::DriftNotSeen => {
                f.write_str("confirmation does not cover the drift that was seen")
            }
        }
    }
}

impl std::error::Error for ReleaseError {}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct ReleaseView {
    pub release_id: Uuid,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub sequence: i64,
    pub current: bool,
    pub pages: Vec<PageView>,
    pub toc: Vec<TocView>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct PageView {
    pub page_id: Uuid,
    pub path: String,
    pub format: String,
    pub revision: i64,
    pub content_hash: String,
    pub trashed: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct TocView {
    pub page_id: Uuid,
    pub children: Vec<TocView>,
}

pub struct ReleaseRecord {
    pub release_id: Uuid,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub sequence: i64,
    pub pages: serde_json::Value,
    pub toc: serde_json::Value,
}

pub struct BuildRelease {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
}

pub struct ReleaseCommand {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub release_id: Uuid,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct Discarded {
    pub release_id: Uuid,
    pub space_id: Uuid,
}

pub trait ReleaseStore {
    async fn lock(&self, tx: &mut Tx, scope: &str) -> Result<(), ReleaseError>;

    async fn max_sequence(&self, tx: &mut Tx, space_id: Uuid) -> Result<Option<i64>, ReleaseError>;

    async fn insert(&self, tx: &mut Tx, record: &ReleaseRecord) -> Result<(), ReleaseError>;

    async fn find(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        release_id: Uuid,
    ) -> Result<Option<ReleaseRecord>, ReleaseError>;

    async fn list(&self, tx: &mut Tx, space_id: Uuid) -> Result<Vec<ReleaseRecord>, ReleaseError>;

    async fn current(&self, tx: &mut Tx, space_id: Uuid) -> Result<Option<Uuid>, ReleaseError>;

    async fn set_current(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
        space_id: Uuid,
        release_id: Uuid,
    ) -> Result<(), ReleaseError>;

    async fn delete_sequences(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        sequences: &[i64],
        keep: Uuid,
    ) -> Result<(), ReleaseError>;

    async fn delete_release(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        release_id: Uuid,
    ) -> Result<bool, ReleaseError>;
}

pub async fn publish_authored(
    pool: &chassis::PgPool,
    store: &impl ReleaseStore,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<bool, ReleaseError> {
    let space = authoring::load_space(pool, tenant_id, space_id)
        .await
        .map_err(read_err)?;
    if space.kind != "authored" {
        return Ok(false);
    }
    let snapshot = authoring::read_committed(pool, tenant_id, space_id)
        .await
        .map_err(read_err)?;
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    lock_space(store, &mut tx, tenant_id, space_id).await?;
    let view = insert_copy(store, &mut tx, tenant_id, space_id, &snapshot).await?;
    point_and_trim(
        store,
        &mut tx,
        tenant_id,
        space_id,
        view.release_id,
        view.sequence,
        true,
    )
    .await?;
    tx.commit().await.map_err(db)?;
    Ok(true)
}

pub async fn build_release(
    pool: &chassis::PgPool,
    store: &impl ReleaseStore,
    snapshot: &authoring::CommittedSnapshot,
    cmd: BuildRelease,
) -> Result<ReleaseView, ReleaseError> {
    if snapshot.space_id != cmd.space_id {
        return Err(ReleaseError::NotFound);
    }
    let pages = pages_from(&snapshot.pages, false)?;
    let toc = toc_from(&snapshot.toc, false)?;
    let fingerprint = fingerprint(&serde_json::json!({
        "op": "build_release",
        "space_id": cmd.space_id,
        "pages": &pages,
        "toc": &toc,
    }));
    let mut tx = chassis::begin(pool, cmd.tenant_id).await.map_err(db)?;
    lock_key(store, &mut tx, cmd.tenant_id, &cmd.idempotency_key).await?;
    lock_space(store, &mut tx, cmd.tenant_id, cmd.space_id).await?;
    if let Some(existing) = cached(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    let view = insert_views(store, &mut tx, cmd.tenant_id, cmd.space_id, pages, toc).await?;
    remember(&mut tx, &cmd.idempotency_key, &fingerprint, &view).await?;
    tx.commit().await.map_err(db)?;
    Ok(view)
}

pub async fn promote_release(
    pool: &chassis::PgPool,
    store: &impl ReleaseStore,
    cmd: ReleaseCommand,
) -> Result<ReleaseView, ReleaseError> {
    move_pointer(pool, store, cmd, "promote_release", true).await
}

pub async fn rollback_release(
    pool: &chassis::PgPool,
    store: &impl ReleaseStore,
    cmd: ReleaseCommand,
) -> Result<ReleaseView, ReleaseError> {
    move_pointer(pool, store, cmd, "rollback_release", false).await
}

pub async fn discard_release(
    pool: &chassis::PgPool,
    store: &impl ReleaseStore,
    cmd: ReleaseCommand,
) -> Result<Discarded, ReleaseError> {
    let fingerprint = fingerprint(&serde_json::json!({
        "op": "discard_release",
        "space_id": cmd.space_id,
        "release_id": cmd.release_id,
    }));
    let mut tx = chassis::begin(pool, cmd.tenant_id).await.map_err(db)?;
    lock_key(store, &mut tx, cmd.tenant_id, &cmd.idempotency_key).await?;
    lock_space(store, &mut tx, cmd.tenant_id, cmd.space_id).await?;
    if let Some(existing) = cached::<Discarded>(&mut tx, &cmd.idempotency_key, &fingerprint).await?
    {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    let record = required(store, &mut tx, cmd.space_id, cmd.release_id).await?;
    let current = pointer(store, &mut tx, cmd.space_id).await?;
    match domain::discard(current.map(|(_, sequence)| sequence), seq(&record)?) {
        domain::Discard::IsCurrent => return Err(ReleaseError::Current),
        domain::Discard::Remove => {}
    }
    if !store
        .delete_release(&mut tx, cmd.space_id, cmd.release_id)
        .await?
    {
        return Err(ReleaseError::NotFound);
    }
    let discarded = Discarded {
        release_id: cmd.release_id,
        space_id: cmd.space_id,
    };
    remember(&mut tx, &cmd.idempotency_key, &fingerprint, &discarded).await?;
    tx.commit().await.map_err(db)?;
    Ok(discarded)
}

pub async fn reject_rewrite(
    pool: &chassis::PgPool,
    store: &impl ReleaseStore,
    tenant_id: Uuid,
    space_id: Uuid,
    release_id: Uuid,
    pages: Vec<PageView>,
    toc: Vec<TocView>,
) -> Result<(), ReleaseError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    lock_space(store, &mut tx, tenant_id, space_id).await?;
    let record = required(store, &mut tx, space_id, release_id).await?;
    let existing = seal_record(&record, false)?;
    let proposed = seal_views(&pages, &toc, true)?;
    tx.commit().await.map_err(db)?;
    domain::refuse_replacement(&existing, &proposed).map_err(|_| ReleaseError::Immutable)
}

pub async fn list_releases(
    pool: &chassis::PgPool,
    store: &impl ReleaseStore,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<Vec<ReleaseView>, ReleaseError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    let current = store.current(&mut tx, space_id).await?;
    let records = store.list(&mut tx, space_id).await?;
    tx.commit().await.map_err(db)?;
    records
        .into_iter()
        .map(|record| present(record, current))
        .collect()
}

/// Reads the current release in this module's transaction and returns it after commit.
pub async fn read_current(
    pool: &chassis::PgPool,
    store: &impl ReleaseStore,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<Option<ReleaseView>, ReleaseError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    let Some(release_id) = store.current(&mut tx, space_id).await? else {
        tx.commit().await.map_err(db)?;
        return Ok(None);
    };
    let Some(record) = store.find(&mut tx, space_id, release_id).await? else {
        return Err(database("current release is missing"));
    };
    tx.commit().await.map_err(db)?;
    Ok(Some(present(record, Some(release_id))?))
}

pub async fn read_release(
    pool: &chassis::PgPool,
    store: &impl ReleaseStore,
    tenant_id: Uuid,
    space_id: Uuid,
    release_id: Uuid,
) -> Result<ReleaseView, ReleaseError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    let current = store.current(&mut tx, space_id).await?;
    let Some(record) = store.find(&mut tx, space_id, release_id).await? else {
        return Err(ReleaseError::NotFound);
    };
    tx.commit().await.map_err(db)?;
    present(record, current)
}

async fn move_pointer(
    pool: &chassis::PgPool,
    store: &impl ReleaseStore,
    cmd: ReleaseCommand,
    op: &str,
    promote: bool,
) -> Result<ReleaseView, ReleaseError> {
    let fingerprint = fingerprint(&serde_json::json!({
        "op": op,
        "space_id": cmd.space_id,
        "release_id": cmd.release_id,
    }));
    let mut tx = chassis::begin(pool, cmd.tenant_id).await.map_err(db)?;
    lock_key(store, &mut tx, cmd.tenant_id, &cmd.idempotency_key).await?;
    lock_space(store, &mut tx, cmd.tenant_id, cmd.space_id).await?;
    if let Some(existing) = cached(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    let record = required(store, &mut tx, cmd.space_id, cmd.release_id).await?;
    if !promote {
        let current = pointer(store, &mut tx, cmd.space_id).await?;
        if let domain::Rollback::NotOlder =
            domain::rollback(current.map(|(_, sequence)| sequence), seq(&record)?)
        {
            return Err(ReleaseError::NotOlder);
        }
    }
    point_and_trim(
        store,
        &mut tx,
        cmd.tenant_id,
        cmd.space_id,
        record.release_id,
        record.sequence,
        promote,
    )
    .await?;
    let view = present(record, Some(cmd.release_id))?;
    remember(&mut tx, &cmd.idempotency_key, &fingerprint, &view).await?;
    tx.commit().await.map_err(db)?;
    Ok(view)
}

async fn insert_copy(
    store: &impl ReleaseStore,
    tx: &mut Tx,
    tenant_id: Uuid,
    space_id: Uuid,
    snapshot: &authoring::CommittedSnapshot,
) -> Result<ReleaseView, ReleaseError> {
    let pages = pages_from(&snapshot.pages, false)?;
    let toc = toc_from(&snapshot.toc, false)?;
    insert_views(store, tx, tenant_id, space_id, pages, toc).await
}

pub(super) async fn insert_views(
    store: &impl ReleaseStore,
    tx: &mut Tx,
    tenant_id: Uuid,
    space_id: Uuid,
    pages: Vec<PageView>,
    toc: Vec<TocView>,
) -> Result<ReleaseView, ReleaseError> {
    let _ = seal_views(&pages, &toc, false)?;
    let max = store.max_sequence(tx, space_id).await?;
    let max = max.map(domain::sequence).transpose().map_err(database)?;
    let sequence =
        domain::next_sequence(max).ok_or_else(|| database("release sequence overflow"))?;
    let sequence_i64 = i64::try_from(sequence).map_err(db)?;
    let record = ReleaseRecord {
        release_id: Uuid::now_v7(),
        tenant_id,
        space_id,
        sequence: sequence_i64,
        pages: serde_json::to_value(&pages).map_err(db)?,
        toc: serde_json::to_value(&toc).map_err(db)?,
    };
    let release_id = record.release_id;
    store.insert(tx, &record).await?;
    Ok(ReleaseView {
        release_id,
        tenant_id,
        space_id,
        sequence: sequence_i64,
        current: false,
        pages,
        toc,
    })
}

async fn point_and_trim(
    store: &impl ReleaseStore,
    tx: &mut Tx,
    tenant_id: Uuid,
    space_id: Uuid,
    release_id: Uuid,
    sequence: i64,
    trim: bool,
) -> Result<(), ReleaseError> {
    let promoted = domain::sequence(sequence).map_err(database)?;
    let dropped = if trim {
        let held = store.list(tx, space_id).await?;
        let mut oldest = Vec::new();
        for record in &held {
            oldest.push(domain::sequence(record.sequence).map_err(database)?);
        }
        domain::drop_oldest(&oldest, promoted)
    } else {
        Vec::new()
    };
    store
        .set_current(tx, tenant_id, space_id, release_id)
        .await?;
    if !dropped.is_empty() {
        let sequences = dropped
            .into_iter()
            .map(i64::try_from)
            .collect::<Result<Vec<_>, _>>()
            .map_err(db)?;
        store
            .delete_sequences(tx, space_id, &sequences, release_id)
            .await?;
    }
    Ok(())
}

async fn pointer(
    store: &impl ReleaseStore,
    tx: &mut Tx,
    space_id: Uuid,
) -> Result<Option<(Uuid, u64)>, ReleaseError> {
    let Some(release_id) = store.current(tx, space_id).await? else {
        return Ok(None);
    };
    let Some(record) = store.find(tx, space_id, release_id).await? else {
        return Err(database("current release is missing"));
    };
    Ok(Some((release_id, seq(&record)?)))
}

async fn required(
    store: &impl ReleaseStore,
    tx: &mut Tx,
    space_id: Uuid,
    release_id: Uuid,
) -> Result<ReleaseRecord, ReleaseError> {
    store
        .find(tx, space_id, release_id)
        .await?
        .ok_or(ReleaseError::NotFound)
}

fn present(record: ReleaseRecord, current: Option<Uuid>) -> Result<ReleaseView, ReleaseError> {
    let current_flag = current == Some(record.release_id);
    let (pages, toc) = decode(&record, false)?;
    Ok(ReleaseView {
        release_id: record.release_id,
        tenant_id: record.tenant_id,
        space_id: record.space_id,
        sequence: record.sequence,
        current: current_flag,
        pages,
        toc,
    })
}

fn decode(
    record: &ReleaseRecord,
    from_request: bool,
) -> Result<(Vec<PageView>, Vec<TocView>), ReleaseError> {
    let pages: Vec<PageView> = serde_json::from_value(record.pages.clone()).map_err(db)?;
    let toc: Vec<TocView> = serde_json::from_value(record.toc.clone()).map_err(db)?;
    seal_views(&pages, &toc, from_request)?;
    Ok((pages, toc))
}

fn seal_record(record: &ReleaseRecord, from_request: bool) -> Result<Snapshot, ReleaseError> {
    let (pages, toc) = decode(record, from_request)?;
    seal_views(&pages, &toc, from_request)
}

fn seal_views(
    pages: &[PageView],
    toc: &[TocView],
    from_request: bool,
) -> Result<Snapshot, ReleaseError> {
    Ok(Snapshot::new(
        pages_from_views(pages, from_request)?,
        toc_snaps(toc, from_request)?,
    ))
}

fn pages_from(
    pages: &[authoring::CommittedPage],
    from_request: bool,
) -> Result<Vec<PageView>, ReleaseError> {
    let mut out = Vec::new();
    for page in pages {
        domain::PageSnap::parse(
            &page.page_id.to_string(),
            &page.path,
            &page.format,
            page.revision,
            &page.content_hash,
            page.trashed,
        )
        .map_err(|detail| invalid(detail, from_request))?;
        out.push(PageView {
            page_id: page.page_id,
            path: page.path.clone(),
            format: page.format.clone(),
            revision: page.revision,
            content_hash: page.content_hash.clone(),
            trashed: page.trashed,
        });
    }
    Ok(out)
}

fn toc_from(
    nodes: &[authoring::CommittedToc],
    from_request: bool,
) -> Result<Vec<TocView>, ReleaseError> {
    let mut out = Vec::new();
    for node in nodes {
        let children = toc_from(&node.children, from_request)?;
        domain::TocSnap::node(&node.page_id.to_string(), Vec::new())
            .map_err(|detail| invalid(detail, from_request))?;
        out.push(TocView {
            page_id: node.page_id,
            children,
        });
    }
    Ok(out)
}

fn pages_from_views(
    pages: &[PageView],
    from_request: bool,
) -> Result<Vec<domain::PageSnap>, ReleaseError> {
    pages
        .iter()
        .map(|page| {
            domain::PageSnap::parse(
                &page.page_id.to_string(),
                &page.path,
                &page.format,
                page.revision,
                &page.content_hash,
                page.trashed,
            )
            .map_err(|detail| invalid(detail, from_request))
        })
        .collect()
}

fn toc_snaps(nodes: &[TocView], from_request: bool) -> Result<Vec<domain::TocSnap>, ReleaseError> {
    nodes
        .iter()
        .map(|node| {
            let children = toc_snaps(&node.children, from_request)?;
            domain::TocSnap::node(&node.page_id.to_string(), children)
                .map_err(|detail| invalid(detail, from_request))
        })
        .collect()
}

fn seq(record: &ReleaseRecord) -> Result<u64, ReleaseError> {
    domain::sequence(record.sequence).map_err(database)
}

fn invalid(detail: &'static str, from_request: bool) -> ReleaseError {
    if from_request {
        ReleaseError::Invalid(detail)
    } else {
        database(detail)
    }
}

fn database(detail: impl ToString) -> ReleaseError {
    ReleaseError::Database(detail.to_string())
}

async fn lock_space(
    store: &impl ReleaseStore,
    tx: &mut Tx,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<(), ReleaseError> {
    store
        .lock(tx, &format!("release\n{tenant_id}\n{space_id}"))
        .await
}

async fn lock_key(
    store: &impl ReleaseStore,
    tx: &mut Tx,
    tenant_id: Uuid,
    key: &str,
) -> Result<(), ReleaseError> {
    store
        .lock(tx, &format!("release-key\n{tenant_id}\n{key}"))
        .await
}

async fn cached<T: for<'de> Deserialize<'de>>(
    tx: &mut Tx,
    key: &str,
    fingerprint: &[u8],
) -> Result<Option<T>, ReleaseError> {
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
) -> Result<(), ReleaseError> {
    let body = serde_json::to_vec(body).map_err(db)?;
    chassis::store_idempotency(tx, key, fingerprint, &body)
        .await
        .map_err(idem)?;
    Ok(())
}

fn fingerprint(value: &serde_json::Value) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(serde_json::to_vec(value).expect("fingerprint json"));
    hasher.finalize().into()
}

fn read_err(err: authoring::ReadError) -> ReleaseError {
    match err {
        authoring::ReadError::NotFound => ReleaseError::NotFound,
        authoring::ReadError::Unavailable(message) => database(message),
    }
}

fn db(err: impl ToString) -> ReleaseError {
    database(err)
}

fn idem(err: chassis::IdempotencyError) -> ReleaseError {
    match err {
        chassis::IdempotencyError::FingerprintMismatch => ReleaseError::IdempotencyMismatch,
        chassis::IdempotencyError::Database(err) => db(err),
    }
}
