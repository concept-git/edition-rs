use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::domain::{self, DraftEntry, TocPlace};

use super::{
    DriftStore, PageView, ReleaseError, ReleaseStore, TocView, Tx, database, insert_views,
    read_err, record_baseline, reject_unconfirmed, unconfirmed_drift,
};

pub struct ImportCommand {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub entries: Vec<IncomingEntry>,
}

pub struct IncomingEntry {
    pub path: String,
    pub format: String,
    pub content_hash: String,
    pub toc_position: Option<Vec<usize>>,
}

pub struct ExportCommand {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
}

pub struct RetryImport {
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub import_id: Uuid,
}

pub struct RetryExport {
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub export_id: Uuid,
}

pub struct BundleView {
    pub job_id: Uuid,
    pub space_id: Uuid,
    pub status: String,
    pub manifest_hash: String,
    pub manifest: Value,
    pub release_id: Option<Uuid>,
}

pub struct AttemptError {
    pub import_id: Option<Uuid>,
    pub export_id: Option<Uuid>,
    pub release_id: Option<Uuid>,
    pub error: ReleaseError,
}

pub struct ImportJob {
    pub status: String,
    pub manifest_hash: String,
    pub release_id: Option<Uuid>,
}

pub struct ExportJob {
    pub status: String,
    pub manifest_hash: String,
}

pub trait ObjectBytes {
    async fn ready(&self) -> bool;
    async fn put(&self, hash: &str, bytes: &[u8]) -> Result<(), ReleaseError>;
    async fn get(&self, hash: &str) -> Result<Vec<u8>, ReleaseError>;
    async fn exists(&self, hash: &str) -> Result<bool, ReleaseError>;
}

pub trait JobStore {
    async fn lock(&self, tx: &mut Tx, scope: &str) -> Result<(), ReleaseError>;

    async fn insert_import(
        &self,
        tx: &mut Tx,
        import_id: Uuid,
        tenant_id: Uuid,
        space_id: Uuid,
        manifest_hash: &str,
    ) -> Result<(), ReleaseError>;

    async fn import_job(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        import_id: Uuid,
    ) -> Result<Option<ImportJob>, ReleaseError>;

    async fn set_import_release(
        &self,
        tx: &mut Tx,
        import_id: Uuid,
        release_id: Uuid,
    ) -> Result<(), ReleaseError>;

    async fn set_import_status(
        &self,
        tx: &mut Tx,
        import_id: Uuid,
        status: &str,
    ) -> Result<(), ReleaseError>;

    async fn insert_export(
        &self,
        tx: &mut Tx,
        export_id: Uuid,
        tenant_id: Uuid,
        space_id: Uuid,
        manifest_hash: &str,
    ) -> Result<(), ReleaseError>;

    async fn export_job(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        export_id: Uuid,
    ) -> Result<Option<ExportJob>, ReleaseError>;

    async fn set_export_status(
        &self,
        tx: &mut Tx,
        export_id: Uuid,
        status: &str,
    ) -> Result<(), ReleaseError>;
}

#[derive(Serialize)]
struct ManifestDoc {
    entries: Vec<ManifestEntryDoc>,
}

#[derive(Serialize)]
struct ManifestEntryDoc {
    path: String,
    format: String,
    content_hash: String,
    toc_position: Option<Vec<usize>>,
}

#[derive(Serialize, Deserialize)]
struct Ticket {
    job_id: Uuid,
}

pub async fn import_bundle(
    pool: &chassis::PgPool,
    releases: &impl ReleaseStore,
    jobs: &impl JobStore,
    drift: &impl DriftStore,
    objects: &impl ObjectBytes,
    cmd: ImportCommand,
) -> Result<BundleView, AttemptError> {
    let bundle = domain::manifest(drafts(&cmd.entries)).map_err(invalid)?;
    require_synced(pool, cmd.tenant_id, cmd.space_id).await?;
    if let Some(drift_id) = unconfirmed_drift(pool, drift, cmd.tenant_id, cmd.space_id)
        .await
        .map_err(|error| attempt(None, None, None, error))?
    {
        return Err(attempt(
            None,
            None,
            None,
            ReleaseError::DriftUnconfirmed(drift_id),
        ));
    }
    require_bytes(objects, &bundle).await?;
    let hash = store_manifest(objects, &bundle).await?;
    let import_id = open_import(pool, jobs, &cmd, &hash).await?;
    finish_import(
        pool,
        releases,
        jobs,
        drift,
        objects,
        cmd.tenant_id,
        cmd.space_id,
        import_id,
        &bundle,
    )
    .await
}

pub async fn retry_import(
    pool: &chassis::PgPool,
    releases: &impl ReleaseStore,
    jobs: &impl JobStore,
    drift: &impl DriftStore,
    objects: &impl ObjectBytes,
    cmd: RetryImport,
) -> Result<BundleView, AttemptError> {
    let Some(job) = load_import(pool, jobs, cmd.tenant_id, cmd.space_id, cmd.import_id)
        .await
        .map_err(|error| attempt(None, None, None, error))?
    else {
        return Err(attempt(None, None, None, ReleaseError::NotFound));
    };
    require_synced(pool, cmd.tenant_id, cmd.space_id)
        .await
        .map_err(|error| attempt(Some(cmd.import_id), None, job.release_id, error.error))?;
    let bundle = bundle_from_store(objects, &job.manifest_hash)
        .await
        .map_err(|error| attempt(Some(cmd.import_id), None, job.release_id, error))?;
    finish_import(
        pool,
        releases,
        jobs,
        drift,
        objects,
        cmd.tenant_id,
        cmd.space_id,
        cmd.import_id,
        &bundle,
    )
    .await
}

pub async fn read_import(
    pool: &chassis::PgPool,
    jobs: &impl JobStore,
    objects: &impl ObjectBytes,
    tenant_id: Uuid,
    space_id: Uuid,
    import_id: Uuid,
) -> Result<BundleView, ReleaseError> {
    let Some(job) = load_import(pool, jobs, tenant_id, space_id, import_id).await? else {
        return Err(ReleaseError::NotFound);
    };
    view_from_hash(
        objects,
        import_id,
        space_id,
        &job.status,
        &job.manifest_hash,
        job.release_id,
    )
    .await
}

pub async fn export_space(
    pool: &chassis::PgPool,
    jobs: &impl JobStore,
    objects: &impl ObjectBytes,
    cmd: ExportCommand,
) -> Result<BundleView, AttemptError> {
    let bundle = listing(pool, cmd.tenant_id, cmd.space_id).await?;
    require_bytes(objects, &bundle).await?;
    let hash = store_manifest(objects, &bundle).await?;
    let export_id = open_export(pool, jobs, &cmd, &hash).await?;
    finish_export(pool, jobs, objects, cmd.tenant_id, cmd.space_id, export_id).await
}

pub async fn retry_export(
    pool: &chassis::PgPool,
    jobs: &impl JobStore,
    objects: &impl ObjectBytes,
    cmd: RetryExport,
) -> Result<BundleView, AttemptError> {
    let found = load_export(pool, jobs, cmd.tenant_id, cmd.space_id, cmd.export_id)
        .await
        .map_err(|error| attempt(None, None, None, error))?;
    if found.is_none() {
        return Err(attempt(None, None, None, ReleaseError::NotFound));
    }
    finish_export(
        pool,
        jobs,
        objects,
        cmd.tenant_id,
        cmd.space_id,
        cmd.export_id,
    )
    .await
}

pub async fn read_export(
    pool: &chassis::PgPool,
    jobs: &impl JobStore,
    objects: &impl ObjectBytes,
    tenant_id: Uuid,
    space_id: Uuid,
    export_id: Uuid,
) -> Result<BundleView, ReleaseError> {
    let Some(job) = load_export(pool, jobs, tenant_id, space_id, export_id).await? else {
        return Err(ReleaseError::NotFound);
    };
    view_from_hash(
        objects,
        export_id,
        space_id,
        &job.status,
        &job.manifest_hash,
        None,
    )
    .await
}

async fn finish_import(
    pool: &chassis::PgPool,
    releases: &impl ReleaseStore,
    jobs: &impl JobStore,
    drift: &impl DriftStore,
    objects: &impl ObjectBytes,
    tenant_id: Uuid,
    space_id: Uuid,
    import_id: Uuid,
    bundle: &domain::Bundle,
) -> Result<BundleView, AttemptError> {
    let release_id = match ensure_release(
        pool, releases, jobs, drift, objects, tenant_id, space_id, import_id, bundle,
    )
    .await
    {
        Ok(release_id) => release_id,
        Err(error) => {
            let _ = mark_import(pool, jobs, tenant_id, space_id, import_id, "failed").await;
            return Err(attempt(Some(import_id), None, None, error));
        }
    };
    if let Err(error) = mark_import(pool, jobs, tenant_id, space_id, import_id, "succeeded").await {
        let _ = mark_import(pool, jobs, tenant_id, space_id, import_id, "failed").await;
        return Err(attempt(Some(import_id), None, Some(release_id), error));
    }
    read_import(pool, jobs, objects, tenant_id, space_id, import_id)
        .await
        .map_err(|error| attempt(Some(import_id), None, Some(release_id), error))
}

async fn finish_export(
    pool: &chassis::PgPool,
    jobs: &impl JobStore,
    objects: &impl ObjectBytes,
    tenant_id: Uuid,
    space_id: Uuid,
    export_id: Uuid,
) -> Result<BundleView, AttemptError> {
    if let Err(error) = mark_export(pool, jobs, tenant_id, space_id, export_id, "succeeded").await {
        let _ = mark_export(pool, jobs, tenant_id, space_id, export_id, "failed").await;
        return Err(attempt(None, Some(export_id), None, error));
    }
    read_export(pool, jobs, objects, tenant_id, space_id, export_id)
        .await
        .map_err(|error| attempt(None, Some(export_id), None, error))
}

async fn ensure_release(
    pool: &chassis::PgPool,
    releases: &impl ReleaseStore,
    jobs: &impl JobStore,
    drift: &impl DriftStore,
    objects: &impl ObjectBytes,
    tenant_id: Uuid,
    space_id: Uuid,
    import_id: Uuid,
    bundle: &domain::Bundle,
) -> Result<Uuid, ReleaseError> {
    if let Some(release_id) = recorded_release(pool, jobs, tenant_id, space_id, import_id).await? {
        return Ok(release_id);
    }
    require_bytes(objects, bundle)
        .await
        .map_err(|error| error.error)?;
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(database)?;
    jobs.lock(&mut tx, &format!("bundle-import\n{import_id}"))
        .await?;
    releases
        .lock(&mut tx, &format!("release\n{tenant_id}\n{space_id}"))
        .await?;
    let job = jobs
        .import_job(&mut tx, space_id, import_id)
        .await?
        .ok_or(ReleaseError::NotFound)?;
    if let Some(release_id) = job.release_id {
        tx.commit().await.map_err(database)?;
        return Ok(release_id);
    }
    reject_unconfirmed(drift, &mut tx, tenant_id, space_id).await?;
    let (pages, toc) = materialize(bundle)?;
    let view = insert_views(releases, &mut tx, tenant_id, space_id, pages, toc).await?;
    jobs.set_import_release(&mut tx, import_id, view.release_id)
        .await?;
    record_baseline(drift, &mut tx, tenant_id, space_id).await?;
    tx.commit().await.map_err(database)?;
    Ok(view.release_id)
}

async fn recorded_release(
    pool: &chassis::PgPool,
    jobs: &impl JobStore,
    tenant_id: Uuid,
    space_id: Uuid,
    import_id: Uuid,
) -> Result<Option<Uuid>, ReleaseError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(database)?;
    let job = jobs
        .import_job(&mut tx, space_id, import_id)
        .await?
        .ok_or(ReleaseError::NotFound)?;
    tx.commit().await.map_err(database)?;
    if matches!(
        domain::progress(&job.status).map_err(ReleaseError::Invalid)?,
        domain::JobProgress::Finished
    ) && job.release_id.is_none()
    {
        return Err(database("succeeded import has no release"));
    }
    Ok(job.release_id)
}

async fn open_import(
    pool: &chassis::PgPool,
    jobs: &impl JobStore,
    cmd: &ImportCommand,
    manifest_hash: &str,
) -> Result<Uuid, AttemptError> {
    open_job(
        pool,
        jobs,
        cmd.tenant_id,
        cmd.space_id,
        &cmd.idempotency_key,
        manifest_hash,
        "import_bundle",
        "bundle-import-key",
        true,
    )
    .await
}

async fn open_export(
    pool: &chassis::PgPool,
    jobs: &impl JobStore,
    cmd: &ExportCommand,
    manifest_hash: &str,
) -> Result<Uuid, AttemptError> {
    open_job(
        pool,
        jobs,
        cmd.tenant_id,
        cmd.space_id,
        &cmd.idempotency_key,
        manifest_hash,
        "export_bundle",
        "bundle-export-key",
        false,
    )
    .await
}

async fn open_job(
    pool: &chassis::PgPool,
    jobs: &impl JobStore,
    tenant_id: Uuid,
    space_id: Uuid,
    key: &str,
    manifest_hash: &str,
    op: &str,
    lock_prefix: &str,
    import: bool,
) -> Result<Uuid, AttemptError> {
    let fingerprint = fingerprint(op, space_id, manifest_hash);
    let mut tx = chassis::begin(pool, tenant_id)
        .await
        .map_err(|err| attempt(None, None, None, database(err)))?;
    if let Err(error) = jobs
        .lock(&mut tx, &format!("{lock_prefix}\n{tenant_id}\n{key}"))
        .await
    {
        return Err(attempt(None, None, None, error));
    }
    let replay = match super::cached::<Ticket>(&mut tx, key, &fingerprint).await {
        Ok(replay) => replay,
        Err(error) => return Err(attempt(None, None, None, error)),
    };
    if let Some(ticket) = replay {
        if let Err(err) = tx.commit().await {
            return Err(attempt(None, None, None, database(err)));
        }
        return Ok(ticket.job_id);
    }
    let job_id = Uuid::now_v7();
    let inserted = if import {
        jobs.insert_import(&mut tx, job_id, tenant_id, space_id, manifest_hash)
            .await
    } else {
        jobs.insert_export(&mut tx, job_id, tenant_id, space_id, manifest_hash)
            .await
    };
    if let Err(error) = inserted {
        return Err(attempt(None, None, None, error));
    }
    if let Err(error) = super::remember(&mut tx, key, &fingerprint, &Ticket { job_id }).await {
        return Err(attempt(None, None, None, error));
    }
    if let Err(err) = tx.commit().await {
        return Err(attempt(None, None, None, database(err)));
    }
    Ok(job_id)
}

async fn mark_import(
    pool: &chassis::PgPool,
    jobs: &impl JobStore,
    tenant_id: Uuid,
    space_id: Uuid,
    import_id: Uuid,
    status: &str,
) -> Result<(), ReleaseError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(database)?;
    jobs.lock(&mut tx, &format!("bundle-import\n{import_id}"))
        .await?;
    let job = jobs
        .import_job(&mut tx, space_id, import_id)
        .await?
        .ok_or(ReleaseError::NotFound)?;
    if skip_status(&job.status, status) {
        tx.commit().await.map_err(database)?;
        return Ok(());
    }
    jobs.set_import_status(&mut tx, import_id, status).await?;
    tx.commit().await.map_err(database)?;
    Ok(())
}

async fn mark_export(
    pool: &chassis::PgPool,
    jobs: &impl JobStore,
    tenant_id: Uuid,
    space_id: Uuid,
    export_id: Uuid,
    status: &str,
) -> Result<(), ReleaseError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(database)?;
    jobs.lock(&mut tx, &format!("bundle-export\n{export_id}"))
        .await?;
    let job = jobs
        .export_job(&mut tx, space_id, export_id)
        .await?
        .ok_or(ReleaseError::NotFound)?;
    if skip_status(&job.status, status) {
        tx.commit().await.map_err(database)?;
        return Ok(());
    }
    jobs.set_export_status(&mut tx, export_id, status).await?;
    tx.commit().await.map_err(database)?;
    Ok(())
}

fn skip_status(current: &str, next: &str) -> bool {
    current == "succeeded" || current == next
}

async fn load_import(
    pool: &chassis::PgPool,
    jobs: &impl JobStore,
    tenant_id: Uuid,
    space_id: Uuid,
    import_id: Uuid,
) -> Result<Option<ImportJob>, ReleaseError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(database)?;
    let job = jobs.import_job(&mut tx, space_id, import_id).await?;
    tx.commit().await.map_err(database)?;
    Ok(job)
}

async fn load_export(
    pool: &chassis::PgPool,
    jobs: &impl JobStore,
    tenant_id: Uuid,
    space_id: Uuid,
    export_id: Uuid,
) -> Result<Option<ExportJob>, ReleaseError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(database)?;
    let job = jobs.export_job(&mut tx, space_id, export_id).await?;
    tx.commit().await.map_err(database)?;
    Ok(job)
}

async fn require_synced(
    pool: &chassis::PgPool,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<(), AttemptError> {
    let space = authoring::load_space(pool, tenant_id, space_id)
        .await
        .map_err(|err| attempt(None, None, None, read_err(err)))?;
    if space.space_id != space_id {
        return Err(attempt(None, None, None, ReleaseError::NotFound));
    }
    if space.kind == "authored" {
        return Err(attempt(None, None, None, ReleaseError::ImportRejected));
    }
    if space.kind != "synced" {
        return Err(attempt(
            None,
            None,
            None,
            ReleaseError::Invalid("space kind is invalid"),
        ));
    }
    Ok(())
}

async fn listing(
    pool: &chassis::PgPool,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<domain::Bundle, AttemptError> {
    let snapshot = authoring::read_committed(pool, tenant_id, space_id)
        .await
        .map_err(|err| attempt(None, None, None, read_err(err)))?;
    if snapshot.space_id != space_id {
        return Err(attempt(None, None, None, ReleaseError::NotFound));
    }
    let pages = snapshot
        .pages
        .iter()
        .map(|page| domain::ListedPage {
            page_id: page.page_id.to_string(),
            path: page.path.clone(),
            format: page.format.clone(),
            content_hash: page.content_hash.clone(),
            trashed: page.trashed,
        })
        .collect::<Vec<_>>();
    let toc = listed_nodes(&snapshot.toc);
    domain::from_listing(&pages, &toc).map_err(invalid)
}

fn listed_nodes(nodes: &[authoring::CommittedToc]) -> Vec<domain::ListedNode> {
    nodes
        .iter()
        .map(|node| domain::ListedNode {
            page_id: node.page_id.to_string(),
            children: listed_nodes(&node.children),
        })
        .collect()
}

async fn require_bytes(
    objects: &impl ObjectBytes,
    bundle: &domain::Bundle,
) -> Result<(), AttemptError> {
    if !objects.ready().await {
        return Err(attempt(
            None,
            None,
            None,
            ReleaseError::ObjectStore("object storage is unavailable".into()),
        ));
    }
    for entry in bundle.entries() {
        match objects.exists(entry.content_hash()).await {
            Ok(true) => {}
            Ok(false) => {
                return Err(attempt(None, None, None, ReleaseError::BundleIncomplete));
            }
            Err(error) => return Err(attempt(None, None, None, error)),
        }
    }
    Ok(())
}

async fn store_manifest(
    objects: &impl ObjectBytes,
    bundle: &domain::Bundle,
) -> Result<String, AttemptError> {
    let bytes = canonical(bundle).map_err(|error| attempt(None, None, None, error))?;
    let hash = sha256_hex(&bytes);
    if let Err(error) = objects.put(&hash, &bytes).await {
        return Err(attempt(None, None, None, error));
    }
    Ok(hash)
}

async fn bundle_from_store(
    objects: &impl ObjectBytes,
    manifest_hash: &str,
) -> Result<domain::Bundle, ReleaseError> {
    let bytes = objects.get(manifest_hash).await?;
    let value: Value = serde_json::from_slice(&bytes).map_err(database)?;
    let Some(entries) = value.get("entries").and_then(Value::as_array) else {
        return Err(ReleaseError::Invalid("bundle manifest is invalid"));
    };
    let mut drafts = Vec::with_capacity(entries.len());
    for entry in entries {
        drafts.push(DraftEntry {
            path: entry["path"].as_str().unwrap_or_default().to_string(),
            format: entry["format"].as_str().unwrap_or_default().to_string(),
            content_hash: entry["content_hash"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            toc_position: toc_position(&entry["toc_position"])?,
        });
    }
    domain::manifest(drafts).map_err(ReleaseError::Invalid)
}

fn toc_position(value: &Value) -> Result<Option<Vec<usize>>, ReleaseError> {
    if value.is_null() {
        return Ok(None);
    }
    let Some(items) = value.as_array() else {
        return Err(ReleaseError::Invalid("toc position is invalid"));
    };
    let mut position = Vec::with_capacity(items.len());
    for item in items {
        let Some(index) = item.as_u64() else {
            return Err(ReleaseError::Invalid("toc position is invalid"));
        };
        let Ok(index) = usize::try_from(index) else {
            return Err(ReleaseError::Invalid("toc position is invalid"));
        };
        position.push(index);
    }
    Ok(Some(position))
}

async fn view_from_hash(
    objects: &impl ObjectBytes,
    job_id: Uuid,
    space_id: Uuid,
    status: &str,
    manifest_hash: &str,
    release_id: Option<Uuid>,
) -> Result<BundleView, ReleaseError> {
    let bytes = objects.get(manifest_hash).await?;
    let manifest = serde_json::from_slice(&bytes).map_err(database)?;
    Ok(BundleView {
        job_id,
        space_id,
        status: status.to_string(),
        manifest_hash: manifest_hash.to_string(),
        manifest,
        release_id,
    })
}

fn materialize(bundle: &domain::Bundle) -> Result<(Vec<PageView>, Vec<TocView>), ReleaseError> {
    let places = domain::toc_places(bundle).map_err(ReleaseError::Invalid)?;
    let pages = bundle
        .entries()
        .iter()
        .map(|entry| PageView {
            page_id: Uuid::now_v7(),
            path: entry.path().to_string(),
            format: entry.format().as_str().to_string(),
            revision: 1,
            content_hash: entry.content_hash().to_string(),
            trashed: false,
        })
        .collect::<Vec<_>>();
    let toc = toc_views(&places, &pages);
    Ok((pages, toc))
}

fn toc_views(places: &[TocPlace], pages: &[PageView]) -> Vec<TocView> {
    places
        .iter()
        .map(|place| TocView {
            page_id: pages[place.entry].page_id,
            children: toc_views(&place.children, pages),
        })
        .collect()
}

fn canonical(bundle: &domain::Bundle) -> Result<Vec<u8>, ReleaseError> {
    let mut entries = bundle
        .entries()
        .iter()
        .map(|entry| ManifestEntryDoc {
            path: entry.path().to_string(),
            format: entry.format().as_str().to_string(),
            content_hash: entry.content_hash().to_string(),
            toc_position: entry.toc_position().map(|position| position.to_vec()),
        })
        .collect::<Vec<_>>();
    entries.sort_by(|left, right| left.path.cmp(&right.path));
    serde_json::to_vec(&ManifestDoc { entries }).map_err(database)
}

fn drafts(entries: &[IncomingEntry]) -> Vec<DraftEntry> {
    entries
        .iter()
        .map(|entry| DraftEntry {
            path: entry.path.clone(),
            format: entry.format.clone(),
            content_hash: entry.content_hash.clone(),
            toc_position: entry.toc_position.clone(),
        })
        .collect()
}

fn fingerprint(op: &str, space_id: Uuid, manifest_hash: &str) -> [u8; 32] {
    let value = serde_json::json!({
        "op": op,
        "space_id": space_id,
        "manifest_hash": manifest_hash,
    });
    let mut hasher = Sha256::new();
    hasher.update(serde_json::to_vec(&value).expect("fingerprint json"));
    hasher.finalize().into()
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        out.push(char::from(b"0123456789abcdef"[(byte >> 4) as usize]));
        out.push(char::from(b"0123456789abcdef"[(byte & 0xf) as usize]));
    }
    out
}

fn invalid(detail: &'static str) -> AttemptError {
    attempt(None, None, None, ReleaseError::Invalid(detail))
}

fn attempt(
    import_id: Option<Uuid>,
    export_id: Option<Uuid>,
    release_id: Option<Uuid>,
    error: ReleaseError,
) -> AttemptError {
    AttemptError {
        import_id,
        export_id,
        release_id,
        error,
    }
}
