use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

mod domain;

pub(crate) use domain::{
    AddDomain, DomainName, DomainStore, PromoteDomain, add_domain, promote_domain,
};
pub use domain::{CertificateCheck, DnsLookup};

use crate::domain::{Hostname, ReleasedPage, Slug, Visibility};

mod mounts;
pub(crate) mod project;
pub(crate) mod redirect;

pub use mounts::{MountRows, RemoveMount};
pub use redirect::Served;

pub type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

pub const SITE_CREATED: &str = "site.created";

#[derive(Debug)]
pub enum DeliveryError {
    NotFound,
    SiteNotFound,
    AlreadyMounted,
    PathPrefix,
    SlugTaken,
    Forbidden,
    Invalid(&'static str),
    InvalidCredentials,
    AccountLocked,
    TenantFrozen,
    IdempotencyMismatch,
    DomainNotVerified,
    HostnameTaken,
    Unavailable(String),
    Database(String),
    ObjectStore(String),
    Search(String),
}

impl std::fmt::Display for DeliveryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => f.write_str("not found"),
            Self::SiteNotFound => f.write_str("site was not found"),
            Self::AlreadyMounted => f.write_str("this space is already mounted on this site"),
            Self::PathPrefix => f.write_str("page paths on this site are prefixes of each other"),
            Self::SlugTaken => f.write_str("slug is already used"),
            Self::Forbidden => f.write_str("forbidden"),
            Self::Invalid(detail) => f.write_str(detail),
            Self::InvalidCredentials => f.write_str("invalid credentials"),
            Self::AccountLocked => f.write_str("account locked"),
            Self::TenantFrozen => f.write_str("tenant frozen"),
            Self::IdempotencyMismatch => f.write_str("idempotency fingerprint mismatch"),
            Self::DomainNotVerified => f.write_str("dns or the certificate has not passed"),
            Self::HostnameTaken => f.write_str("hostname is already used"),
            Self::Unavailable(message)
            | Self::Database(message)
            | Self::ObjectStore(message)
            | Self::Search(message) => f.write_str(message),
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
    store: &(impl DeliveryStore + mounts::MountRows + project::ProjectionStore),
    cmd: MountSpace,
) -> Result<Mount, DeliveryError> {
    mounts::attach(pool, store, cmd).await
}

pub async fn remove_mount(
    pool: &chassis::PgPool,
    store: &(impl DeliveryStore + mounts::MountRows),
    cmd: RemoveMount,
) -> Result<(), DeliveryError> {
    mounts::remove(pool, store, cmd).await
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
        space_id: None,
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
    store: &(impl DeliveryStore + mounts::MountRows + project::ProjectionStore),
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
    store: &(impl DeliveryStore + mounts::MountRows + project::ProjectionStore),
    redirects: &impl redirect::RedirectStore,
    bytes: &impl PageBytes,
    subject: access::Subject,
    hostname: &str,
    path: &str,
) -> Result<Served, DeliveryError> {
    let (site, pages) = published(pool, store, subject, hostname).await?;
    // Authoring already committed the path. This transaction only records the redirect.
    let mut tx = chassis::begin(pool, site.tenant_id).await.map_err(db)?;
    let mounts = store.list_mounts(&mut tx, site.site_id).await?;
    for mount in &mounts {
        redirect::project(pool, &mut tx, redirects, site.tenant_id, mount.space_id).await?;
    }
    let mut recorded = Vec::new();
    for mount in &mounts {
        recorded.extend(redirects.list(&mut tx, mount.space_id).await?);
    }
    tx.commit().await.map_err(db)?;
    let Some(hit) = crate::domain::redirect::resolve(&pages, &redirect::hops(&recorded), path)
    else {
        return Err(DeliveryError::NotFound);
    };
    match hit {
        crate::domain::redirect::Hit::Moved { to_path } => Ok(Served::Moved { to_path }),
        crate::domain::redirect::Hit::Page { page, path } => {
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

pub(crate) struct CurrentPages {
    pub release_id: Option<Uuid>,
    pub releases: Vec<(Uuid, Vec<ReleasedPage>)>,
}

pub(crate) async fn current_pages(
    pool: &chassis::PgPool,
    store: &(impl DeliveryStore + mounts::MountRows + project::ProjectionStore),
    subject: access::Subject,
    hostname: &str,
) -> Result<CurrentPages, DeliveryError> {
    let site = hosted(store, pool, hostname).await?;
    access::authorize_site(pool, subject, site.tenant_id, site.site_id)
        .await
        .map_err(access_err)?;
    let releases = mounts::indexed_releases(pool, store, site.tenant_id, site.site_id).await?;
    let release_id = if releases.len() == 1 {
        Some(releases[0].0)
    } else {
        None
    };
    Ok(CurrentPages {
        release_id,
        releases,
    })
}

async fn published(
    pool: &chassis::PgPool,
    store: &(impl DeliveryStore + mounts::MountRows + project::ProjectionStore),
    subject: access::Subject,
    hostname: &str,
) -> Result<(Site, Vec<ReleasedPage>), DeliveryError> {
    let site = hosted(store, pool, hostname).await?;
    access::authorize_site(pool, subject, site.tenant_id, site.site_id)
        .await
        .map_err(access_err)?;
    let pages = mounts::pages_for_site(pool, store, site.tenant_id, site.site_id).await?;
    Ok((site, pages))
}

async fn hosted(
    store: &impl DeliveryStore,
    pool: &chassis::PgPool,
    hostname: &str,
) -> Result<Site, DeliveryError> {
    let Some(hostname) = crate::domain::lookup_host(hostname) else {
        return Err(DeliveryError::SiteNotFound);
    };
    store
        .find_by_hostname(pool, &hostname)
        .await?
        .ok_or(DeliveryError::SiteNotFound)
}

pub(crate) async fn cached<T: serde::de::DeserializeOwned>(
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

pub(crate) async fn remember(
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

pub(crate) fn fingerprint(value: &serde_json::Value) -> [u8; 32] {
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

pub(crate) fn access_err(err: access::AccessError) -> DeliveryError {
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

pub(crate) fn db(err: impl ToString) -> DeliveryError {
    DeliveryError::Database(err.to_string())
}

fn idem(err: chassis::IdempotencyError) -> DeliveryError {
    match err {
        chassis::IdempotencyError::FingerprintMismatch => DeliveryError::IdempotencyMismatch,
        chassis::IdempotencyError::Database(err) => db(err),
    }
}
