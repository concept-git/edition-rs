use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::domain::{self, Hostname, ReleasedPage, Slug, Visibility};

pub(crate) mod redirect;

pub use redirect::Served;

pub type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

pub const SITE_CREATED: &str = "site.created";

#[derive(Debug)]
pub enum DeliveryError {
    NotFound,
    SiteNotFound,
    AlreadyMounted,
    SlugTaken,
    Forbidden,
    Invalid(&'static str),
    InvalidCredentials,
    AccountLocked,
    TenantFrozen,
    IdempotencyMismatch,
    Database(String),
    ObjectStore(String),
}

impl std::fmt::Display for DeliveryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => f.write_str("not found"),
            Self::SiteNotFound => f.write_str("site was not found"),
            Self::AlreadyMounted => f.write_str("this site already has a mount"),
            Self::SlugTaken => f.write_str("slug is already used"),
            Self::Forbidden => f.write_str("forbidden"),
            Self::Invalid(detail) => f.write_str(detail),
            Self::InvalidCredentials => f.write_str("invalid credentials"),
            Self::AccountLocked => f.write_str("account locked"),
            Self::TenantFrozen => f.write_str("tenant frozen"),
            Self::IdempotencyMismatch => f.write_str("idempotency fingerprint mismatch"),
            Self::Database(message) | Self::ObjectStore(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for DeliveryError {}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Site {
    pub site_id: Uuid,
    pub tenant_id: Uuid,
    pub slug: String,
    pub hostname: String,
    pub visibility: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Mount {
    pub mount_id: Uuid,
    pub tenant_id: Uuid,
    pub site_id: Uuid,
    pub space_id: Uuid,
    pub slug: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SiteCreated {
    pub tenant_id: Uuid,
    pub site_id: Uuid,
    pub user_id: Uuid,
}

pub struct CreateSite {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub slug: String,
}

pub struct MountSpace {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub actor_id: Uuid,
    pub site_id: Uuid,
    pub space_id: Uuid,
}

#[derive(Clone)]
pub struct ListedPage {
    pub path: String,
    pub format: String,
    pub revision: i64,
}

pub struct ReaderSite {
    pub site_id: Uuid,
    pub tenant_id: Uuid,
    pub slug: String,
    pub hostname: String,
    pub visibility: String,
    pub pages: Vec<ListedPage>,
}

pub struct ReaderPage {
    pub path: String,
    pub format: String,
    pub revision: i64,
    pub body: String,
}

pub trait DeliveryStore {
    async fn lock(&self, tx: &mut Tx, scope: &str) -> Result<(), DeliveryError>;

    async fn insert_site(&self, tx: &mut Tx, site: &Site) -> Result<(), DeliveryError>;

    async fn lock_site(&self, tx: &mut Tx, site_id: Uuid) -> Result<Option<Site>, DeliveryError>;

    async fn find_mount(&self, tx: &mut Tx, site_id: Uuid) -> Result<Option<Mount>, DeliveryError>;

    async fn insert_mount(&self, tx: &mut Tx, mount: &Mount) -> Result<(), DeliveryError>;

    async fn find_by_hostname(
        &self,
        pool: &chassis::PgPool,
        hostname: &str,
    ) -> Result<Option<Site>, DeliveryError>;
}

pub trait PageBytes {
    async fn read(&self, hash: &str) -> Result<Vec<u8>, DeliveryError>;
}

pub async fn create_site(
    pool: &chassis::PgPool,
    store: &impl DeliveryStore,
    cmd: CreateSite,
) -> Result<Site, DeliveryError> {
    let slug = Slug::parse(&cmd.slug).map_err(DeliveryError::Invalid)?;
    let hostname = Hostname::for_slug(&slug);
    let fingerprint = fingerprint(&serde_json::json!({
        "op": "create_site",
        "slug": slug.as_str(),
    }));
    let mut tx = chassis::begin(pool, cmd.tenant_id).await.map_err(db)?;
    store
        .lock(
            &mut tx,
            &format!("site-create\n{}\n{}", cmd.tenant_id, cmd.idempotency_key),
        )
        .await?;
    if let Some(existing) = cached(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    let site = Site {
        site_id: Uuid::now_v7(),
        tenant_id: cmd.tenant_id,
        slug: slug.as_str().to_string(),
        hostname: hostname.as_str().to_string(),
        visibility: Visibility::Private.as_str().to_string(),
    };
    store.insert_site(&mut tx, &site).await?;
    let fact = SiteCreated {
        tenant_id: site.tenant_id,
        site_id: site.site_id,
        user_id: cmd.user_id,
    };
    let payload = serde_json::to_vec(&fact).map_err(db)?;
    chassis::enqueue(&mut tx, SITE_CREATED, &payload)
        .await
        .map_err(db)?;
    remember(&mut tx, &cmd.idempotency_key, &fingerprint, &site).await?;
    tx.commit().await.map_err(db)?;
    Ok(site)
}

pub async fn mount_space(
    pool: &chassis::PgPool,
    store: &impl DeliveryStore,
    cmd: MountSpace,
) -> Result<Mount, DeliveryError> {
    authoring::load_space(pool, cmd.tenant_id, cmd.space_id)
        .await
        .map_err(read_err)?;
    let actor = access::Subject {
        kind: access::SubjectKind::Member,
        tenant_id: Some(cmd.tenant_id),
        user_id: Some(cmd.actor_id),
    };
    access::authorize_space(pool, actor, cmd.tenant_id, cmd.space_id)
        .await
        .map_err(access_err)?;
    access::authorize_site(pool, actor, cmd.tenant_id, cmd.site_id)
        .await
        .map_err(access_err)?;
    let fingerprint = fingerprint(&serde_json::json!({
        "op": "mount_space",
        "site_id": cmd.site_id,
        "space_id": cmd.space_id,
    }));
    let mut tx = chassis::begin(pool, cmd.tenant_id).await.map_err(db)?;
    store
        .lock(
            &mut tx,
            &format!("site-mount\n{}\n{}", cmd.tenant_id, cmd.idempotency_key),
        )
        .await?;
    if let Some(existing) = cached(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    let Some(site) = store.lock_site(&mut tx, cmd.site_id).await? else {
        return Err(DeliveryError::NotFound);
    };
    let mounted = store.find_mount(&mut tx, cmd.site_id).await?.is_some();
    domain::admit_mount(mounted).map_err(|_| DeliveryError::AlreadyMounted)?;
    let mount = Mount {
        mount_id: Uuid::now_v7(),
        tenant_id: cmd.tenant_id,
        site_id: site.site_id,
        space_id: cmd.space_id,
        slug: site.slug,
    };
    store.insert_mount(&mut tx, &mount).await?;
    remember(&mut tx, &cmd.idempotency_key, &fingerprint, &mount).await?;
    tx.commit().await.map_err(db)?;
    Ok(mount)
}

pub async fn open_reader_session(
    pool: &chassis::PgPool,
    store: &impl DeliveryStore,
    hostname: &str,
    email: &str,
    password: &str,
) -> Result<String, DeliveryError> {
    let site = hosted(store, pool, hostname).await?;
    let member = identity::confirm_member(pool, site.tenant_id, email, password)
        .await
        .map_err(session_err)?;
    let subject = access::Subject {
        kind: access::SubjectKind::Member,
        tenant_id: Some(site.tenant_id),
        user_id: Some(member.user_id),
    };
    access::authorize_site(pool, subject, site.tenant_id, site.site_id)
        .await
        .map_err(access_err)?;
    let issued = identity::issue_member_session(pool, site.tenant_id, member.user_id)
        .await
        .map_err(session_err)?;
    Ok(issued.token)
}

pub async fn read_site(
    pool: &chassis::PgPool,
    store: &impl DeliveryStore,
    subject: access::Subject,
    hostname: &str,
) -> Result<ReaderSite, DeliveryError> {
    let (site, pages) = published(pool, store, subject, hostname).await?;
    Ok(ReaderSite {
        site_id: site.site_id,
        tenant_id: site.tenant_id,
        slug: site.slug,
        hostname: site.hostname,
        visibility: site.visibility,
        pages: pages
            .into_iter()
            .map(|page| ListedPage {
                path: page.path,
                format: page.format,
                revision: page.revision,
            })
            .collect(),
    })
}

pub async fn read_page(
    pool: &chassis::PgPool,
    store: &impl DeliveryStore,
    redirects: &impl redirect::RedirectStore,
    bytes: &impl PageBytes,
    subject: access::Subject,
    hostname: &str,
    path: &str,
) -> Result<Served, DeliveryError> {
    let (site, pages) = published(pool, store, subject, hostname).await?;
    // Authoring already committed the path. This transaction only records the redirect.
    let mut tx = chassis::begin(pool, site.tenant_id).await.map_err(db)?;
    let mount = store.find_mount(&mut tx, site.site_id).await?;
    if let Some(mount) = &mount {
        redirect::project(pool, &mut tx, redirects, site.tenant_id, mount.space_id).await?;
    }
    let recorded = match &mount {
        Some(mount) => redirects.list(&mut tx, mount.space_id).await?,
        None => Vec::new(),
    };
    tx.commit().await.map_err(db)?;
    let Some(hit) = domain::redirect::resolve(&pages, &redirect::hops(&recorded), path) else {
        return Err(DeliveryError::NotFound);
    };
    match hit {
        domain::redirect::Hit::Moved { to_path } => Ok(Served::Moved { to_path }),
        domain::redirect::Hit::Page { page, path } => {
            let raw = bytes.read(&page.content_hash).await?;
            let body = String::from_utf8(raw).map_err(|_| {
                DeliveryError::ObjectStore("published page is not text".to_string())
            })?;
            Ok(Served::Page(ReaderPage {
                path,
                format: page.format.clone(),
                revision: page.revision,
                body,
            }))
        }
    }
}

async fn published(
    pool: &chassis::PgPool,
    store: &impl DeliveryStore,
    subject: access::Subject,
    hostname: &str,
) -> Result<(Site, Vec<ReleasedPage>), DeliveryError> {
    let site = hosted(store, pool, hostname).await?;
    access::authorize_site(pool, subject, site.tenant_id, site.site_id)
        .await
        .map_err(access_err)?;
    let mut tx = chassis::begin(pool, site.tenant_id).await.map_err(db)?;
    let mount = store.find_mount(&mut tx, site.site_id).await?;
    tx.commit().await.map_err(db)?;
    let Some(mount) = mount else {
        return Ok((site, Vec::new()));
    };
    let current = release::current_release(pool, site.tenant_id, mount.space_id)
        .await
        .map_err(|err| DeliveryError::Database(err.to_string()))?;
    let pages = current
        .map(|release| {
            release
                .pages
                .into_iter()
                .map(|page| ReleasedPage {
                    path: page.path,
                    format: page.format,
                    revision: page.revision,
                    content_hash: page.content_hash,
                    trashed: page.trashed,
                })
                .collect()
        })
        .unwrap_or_default();
    Ok((site, domain::visible(pages)))
}

async fn hosted(
    store: &impl DeliveryStore,
    pool: &chassis::PgPool,
    hostname: &str,
) -> Result<Site, DeliveryError> {
    let Some(hostname) = domain::lookup_host(hostname) else {
        return Err(DeliveryError::SiteNotFound);
    };
    store
        .find_by_hostname(pool, &hostname)
        .await?
        .ok_or(DeliveryError::SiteNotFound)
}

async fn cached<T: serde::de::DeserializeOwned>(
    tx: &mut Tx,
    key: &str,
    fingerprint: &[u8],
) -> Result<Option<T>, DeliveryError> {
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
) -> Result<(), DeliveryError> {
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

fn read_err(err: authoring::ReadError) -> DeliveryError {
    match err {
        authoring::ReadError::NotFound => DeliveryError::NotFound,
        authoring::ReadError::Unavailable(message) => DeliveryError::Database(message),
    }
}

fn access_err(err: access::AccessError) -> DeliveryError {
    match err {
        access::AccessError::Forbidden => DeliveryError::Forbidden,
        access::AccessError::IdempotencyMismatch => DeliveryError::IdempotencyMismatch,
        access::AccessError::Database(message) => DeliveryError::Database(message),
    }
}

fn session_err(err: identity::SessionError) -> DeliveryError {
    match err {
        identity::SessionError::InvalidCredentials => DeliveryError::InvalidCredentials,
        identity::SessionError::AccountLocked => DeliveryError::AccountLocked,
        identity::SessionError::TenantFrozen => DeliveryError::TenantFrozen,
        identity::SessionError::Password => {
            DeliveryError::Database("password hash failed".to_string())
        }
        identity::SessionError::Database(message) => DeliveryError::Database(message),
        other => DeliveryError::Database(other.to_string()),
    }
}

fn db(err: impl ToString) -> DeliveryError {
    DeliveryError::Database(err.to_string())
}

fn idem(err: chassis::IdempotencyError) -> DeliveryError {
    match err {
        chassis::IdempotencyError::FingerprintMismatch => DeliveryError::IdempotencyMismatch,
        chassis::IdempotencyError::Database(err) => db(err),
    }
}
