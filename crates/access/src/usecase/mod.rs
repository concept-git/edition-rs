use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::domain::{Decision, PageLimit, SubjectKind};

pub type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

#[derive(Debug)]
pub enum AccessError {
    Forbidden,
    IdempotencyMismatch,
    Database(String),
}

impl std::fmt::Display for AccessError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Forbidden => f.write_str("forbidden"),
            Self::IdempotencyMismatch => f.write_str("idempotency fingerprint mismatch"),
            Self::Database(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for AccessError {}

#[derive(Clone, Copy)]
pub struct Subject {
    pub kind: SubjectKind,
    pub tenant_id: Option<Uuid>,
    pub user_id: Option<Uuid>,
    /// Set for an API token. It is the only space that token may use.
    pub space_id: Option<Uuid>,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
pub struct Grant {
    pub grant_id: Uuid,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub user_id: Uuid,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
pub struct SiteGrant {
    pub grant_id: Uuid,
    pub tenant_id: Uuid,
    pub site_id: Uuid,
    pub user_id: Uuid,
}

pub struct GrantCommand {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub actor_id: Uuid,
    pub space_id: Uuid,
    pub user_id: Uuid,
}

pub struct SiteGrantCommand {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub actor_id: Uuid,
    pub site_id: Uuid,
    pub user_id: Uuid,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
pub struct PageRestriction {
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub page_id: Uuid,
    pub user_ids: Vec<Uuid>,
}

pub struct RestrictPage {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub actor_id: Uuid,
    pub space_id: Uuid,
    pub page_id: Uuid,
    pub user_ids: Vec<Uuid>,
}

pub struct ClearPageRestriction {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub actor_id: Uuid,
    pub space_id: Uuid,
    pub page_id: Uuid,
}

pub trait AccessStore {
    async fn lock(&self, tx: &mut Tx, scope: &str) -> Result<(), AccessError>;

    async fn has_grant(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        user_id: Uuid,
    ) -> Result<bool, AccessError>;

    async fn has_site_grant(
        &self,
        tx: &mut Tx,
        site_id: Uuid,
        user_id: Uuid,
    ) -> Result<bool, AccessError>;

    async fn insert_grant(&self, tx: &mut Tx, grant: Grant) -> Result<Grant, AccessError>;

    async fn insert_site_grant(
        &self,
        tx: &mut Tx,
        grant: SiteGrant,
    ) -> Result<SiteGrant, AccessError>;

    async fn page_limit(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        page_id: Uuid,
        user_id: Option<Uuid>,
    ) -> Result<PageLimit, AccessError>;

    async fn replace_restriction(
        &self,
        tx: &mut Tx,
        restriction: &PageRestriction,
    ) -> Result<(), AccessError>;

    async fn clear_restriction(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        page_id: Uuid,
    ) -> Result<(), AccessError>;
}

pub async fn authorize_space(
    pool: &chassis::PgPool,
    store: &impl AccessStore,
    subject: Subject,
    path_tenant: Uuid,
    space_id: Uuid,
) -> Result<(), AccessError> {
    let (tenant_matches, space_allowed) = match subject.kind {
        SubjectKind::Api => {
            let tenant_matches = subject.tenant_id == Some(path_tenant);
            let pinned = subject.user_id.is_none() && subject.space_id == Some(space_id);
            (tenant_matches, pinned)
        }
        SubjectKind::Member => {
            let tenant_matches = subject.tenant_id == Some(path_tenant);
            let granted = if tenant_matches {
                let Some(user_id) = subject.user_id else {
                    return deny();
                };
                let mut tx = chassis::begin(pool, path_tenant).await.map_err(db)?;
                let granted = store.has_grant(&mut tx, space_id, user_id).await?;
                tx.commit().await.map_err(db)?;
                granted
            } else {
                false
            };
            (tenant_matches, granted)
        }
        SubjectKind::Operator => (false, false),
    };
    match crate::domain::decide(subject.kind, tenant_matches, space_allowed) {
        Decision::Allow => Ok(()),
        Decision::Deny => deny(),
    }
}

pub async fn authorize_site(
    pool: &chassis::PgPool,
    store: &impl AccessStore,
    subject: Subject,
    path_tenant: Uuid,
    site_id: Uuid,
) -> Result<(), AccessError> {
    let tenant_matches =
        subject.kind == SubjectKind::Member && subject.tenant_id == Some(path_tenant);
    let site_grant = if tenant_matches {
        let Some(user_id) = subject.user_id else {
            return deny();
        };
        let mut tx = chassis::begin(pool, path_tenant).await.map_err(db)?;
        let granted = store.has_site_grant(&mut tx, site_id, user_id).await?;
        tx.commit().await.map_err(db)?;
        granted
    } else {
        false
    };
    match crate::domain::decide(subject.kind, tenant_matches, site_grant) {
        Decision::Allow => Ok(()),
        Decision::Deny => deny(),
    }
}

pub async fn record_site_grant(
    pool: &chassis::PgPool,
    store: &impl AccessStore,
    tenant_id: Uuid,
    site_id: Uuid,
    user_id: Uuid,
) -> Result<(), AccessError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    store
        .insert_site_grant(
            &mut tx,
            SiteGrant {
                grant_id: Uuid::now_v7(),
                tenant_id,
                site_id,
                user_id,
            },
        )
        .await?;
    tx.commit().await.map_err(db)?;
    Ok(())
}

pub async fn grant_site(
    pool: &chassis::PgPool,
    store: &impl AccessStore,
    cmd: SiteGrantCommand,
) -> Result<SiteGrant, AccessError> {
    let fingerprint = site_fingerprint(&cmd);
    let mut tx = chassis::begin(pool, cmd.tenant_id).await.map_err(db)?;
    store
        .lock(
            &mut tx,
            &format!("site-grant\n{}\n{}", cmd.tenant_id, cmd.idempotency_key),
        )
        .await?;
    let allowed = store
        .has_site_grant(&mut tx, cmd.site_id, cmd.actor_id)
        .await?;
    if crate::domain::decide(SubjectKind::Member, true, allowed) == Decision::Deny {
        return Err(AccessError::Forbidden);
    }
    if let Some(existing) = cached(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    let grant = store
        .insert_site_grant(
            &mut tx,
            SiteGrant {
                grant_id: Uuid::now_v7(),
                tenant_id: cmd.tenant_id,
                site_id: cmd.site_id,
                user_id: cmd.user_id,
            },
        )
        .await?;
    let body = serde_json::to_vec(&grant).map_err(db)?;
    chassis::store_idempotency(&mut tx, &cmd.idempotency_key, &fingerprint, &body)
        .await
        .map_err(idem)?;
    tx.commit().await.map_err(db)?;
    Ok(grant)
}

pub async fn record_member_grant(
    pool: &chassis::PgPool,
    store: &impl AccessStore,
    tenant_id: Uuid,
    space_id: Uuid,
    user_id: Uuid,
) -> Result<(), AccessError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    store
        .insert_grant(
            &mut tx,
            Grant {
                grant_id: Uuid::now_v7(),
                tenant_id,
                space_id,
                user_id,
            },
        )
        .await?;
    tx.commit().await.map_err(db)?;
    Ok(())
}

pub async fn grant_member(
    pool: &chassis::PgPool,
    store: &impl AccessStore,
    cmd: GrantCommand,
) -> Result<Grant, AccessError> {
    let fingerprint = fingerprint(&cmd);
    let mut tx = chassis::begin(pool, cmd.tenant_id).await.map_err(db)?;
    store
        .lock(
            &mut tx,
            &format!("grant\n{}\n{}", cmd.tenant_id, cmd.idempotency_key),
        )
        .await?;
    let allowed = store.has_grant(&mut tx, cmd.space_id, cmd.actor_id).await?;
    if crate::domain::decide(SubjectKind::Member, true, allowed) == Decision::Deny {
        return Err(AccessError::Forbidden);
    }
    if let Some(existing) = cached(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    let grant = store
        .insert_grant(
            &mut tx,
            Grant {
                grant_id: Uuid::now_v7(),
                tenant_id: cmd.tenant_id,
                space_id: cmd.space_id,
                user_id: cmd.user_id,
            },
        )
        .await?;
    let body = serde_json::to_vec(&grant).map_err(db)?;
    chassis::store_idempotency(&mut tx, &cmd.idempotency_key, &fingerprint, &body)
        .await
        .map_err(idem)?;
    tx.commit().await.map_err(db)?;
    Ok(grant)
}

pub async fn authorize_page(
    pool: &chassis::PgPool,
    store: &impl AccessStore,
    subject: Subject,
    path_tenant: Uuid,
    space_id: Uuid,
    page_id: Uuid,
) -> Result<(), AccessError> {
    let (tenant_matches, space_allowed, limit) = match subject.kind {
        SubjectKind::Api => {
            let tenant_matches = subject.tenant_id == Some(path_tenant);
            let pinned = subject.user_id.is_none() && subject.space_id == Some(space_id);
            let limit = if tenant_matches && pinned {
                let mut tx = chassis::begin(pool, path_tenant).await.map_err(db)?;
                let limit = store.page_limit(&mut tx, space_id, page_id, None).await?;
                tx.commit().await.map_err(db)?;
                limit
            } else {
                PageLimit::Open
            };
            (tenant_matches, pinned, limit)
        }
        SubjectKind::Member => {
            let tenant_matches = subject.tenant_id == Some(path_tenant);
            if tenant_matches {
                let Some(user_id) = subject.user_id else {
                    return deny();
                };
                let mut tx = chassis::begin(pool, path_tenant).await.map_err(db)?;
                let member_grant = store.has_grant(&mut tx, space_id, user_id).await?;
                let limit = store
                    .page_limit(&mut tx, space_id, page_id, Some(user_id))
                    .await?;
                tx.commit().await.map_err(db)?;
                (tenant_matches, member_grant, limit)
            } else {
                (false, false, PageLimit::Open)
            }
        }
        SubjectKind::Operator => (false, false, PageLimit::Open),
    };
    match crate::domain::decide_page(subject.kind, tenant_matches, space_allowed, limit) {
        Decision::Allow => Ok(()),
        Decision::Deny => deny(),
    }
}

pub async fn restrict_page(
    pool: &chassis::PgPool,
    store: &impl AccessStore,
    cmd: RestrictPage,
) -> Result<PageRestriction, AccessError> {
    let user_ids = distinct(cmd.user_ids);
    if user_ids.is_empty() {
        return Err(AccessError::Forbidden);
    }
    let fingerprint =
        restriction_fingerprint("restrict_page", cmd.space_id, cmd.page_id, &user_ids);
    let mut tx = begin_page(
        pool,
        store,
        cmd.tenant_id,
        cmd.actor_id,
        cmd.space_id,
        cmd.page_id,
        &cmd.idempotency_key,
    )
    .await?;
    if let Some(existing) = cached(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    let restriction = PageRestriction {
        tenant_id: cmd.tenant_id,
        space_id: cmd.space_id,
        page_id: cmd.page_id,
        user_ids,
    };
    store.replace_restriction(&mut tx, &restriction).await?;
    let body = serde_json::to_vec(&restriction).map_err(db)?;
    chassis::store_idempotency(&mut tx, &cmd.idempotency_key, &fingerprint, &body)
        .await
        .map_err(idem)?;
    tx.commit().await.map_err(db)?;
    Ok(restriction)
}

pub async fn clear_page_restriction(
    pool: &chassis::PgPool,
    store: &impl AccessStore,
    cmd: ClearPageRestriction,
) -> Result<PageRestriction, AccessError> {
    let fingerprint =
        restriction_fingerprint("clear_page_restriction", cmd.space_id, cmd.page_id, &[]);
    let mut tx = begin_page(
        pool,
        store,
        cmd.tenant_id,
        cmd.actor_id,
        cmd.space_id,
        cmd.page_id,
        &cmd.idempotency_key,
    )
    .await?;
    if let Some(existing) = cached(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    store
        .clear_restriction(&mut tx, cmd.space_id, cmd.page_id)
        .await?;
    let restriction = PageRestriction {
        tenant_id: cmd.tenant_id,
        space_id: cmd.space_id,
        page_id: cmd.page_id,
        user_ids: Vec::new(),
    };
    let body = serde_json::to_vec(&restriction).map_err(db)?;
    chassis::store_idempotency(&mut tx, &cmd.idempotency_key, &fingerprint, &body)
        .await
        .map_err(idem)?;
    tx.commit().await.map_err(db)?;
    Ok(restriction)
}

async fn begin_page(
    pool: &chassis::PgPool,
    store: &impl AccessStore,
    tenant_id: Uuid,
    actor_id: Uuid,
    space_id: Uuid,
    page_id: Uuid,
    idempotency_key: &str,
) -> Result<Tx, AccessError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    store
        .lock(
            &mut tx,
            &format!("page-restriction\n{tenant_id}\n{page_id}"),
        )
        .await?;
    store
        .lock(
            &mut tx,
            &format!("page-restriction-key\n{tenant_id}\n{idempotency_key}"),
        )
        .await?;
    let allowed = store.has_grant(&mut tx, space_id, actor_id).await?;
    if crate::domain::decide(SubjectKind::Member, true, allowed) == Decision::Deny {
        return Err(AccessError::Forbidden);
    }
    Ok(tx)
}

fn distinct(mut user_ids: Vec<Uuid>) -> Vec<Uuid> {
    user_ids.sort();
    user_ids.dedup();
    user_ids
}

fn restriction_fingerprint(op: &str, space_id: Uuid, page_id: Uuid, user_ids: &[Uuid]) -> [u8; 32] {
    let body = serde_json::to_vec(&serde_json::json!({
        "op": op,
        "space_id": space_id,
        "page_id": page_id,
        "user_ids": user_ids,
    }))
    .expect("fingerprint json");
    sha256(&body)
}

async fn cached<T: serde::de::DeserializeOwned>(
    tx: &mut Tx,
    key: &str,
    fingerprint: &[u8],
) -> Result<Option<T>, AccessError> {
    match chassis::lookup_idempotency(tx, key, fingerprint)
        .await
        .map_err(idem)?
    {
        chassis::Idempotency::New => Ok(None),
        chassis::Idempotency::Replay(body) => Ok(Some(serde_json::from_slice(&body).map_err(db)?)),
    }
}

fn site_fingerprint(cmd: &SiteGrantCommand) -> [u8; 32] {
    let body = serde_json::to_vec(&serde_json::json!({
        "op": "grant_site",
        "site_id": cmd.site_id,
        "user_id": cmd.user_id,
    }))
    .expect("fingerprint json");
    sha256(&body)
}

fn fingerprint(cmd: &GrantCommand) -> [u8; 32] {
    let body = serde_json::to_vec(&serde_json::json!({
        "op": "grant_space",
        "space_id": cmd.space_id,
        "user_id": cmd.user_id,
    }))
    .expect("fingerprint json");
    sha256(&body)
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.finalize().into()
}

fn deny() -> Result<(), AccessError> {
    Err(AccessError::Forbidden)
}

fn db(err: impl ToString) -> AccessError {
    AccessError::Database(err.to_string())
}

fn idem(err: chassis::IdempotencyError) -> AccessError {
    match err {
        chassis::IdempotencyError::FingerprintMismatch => AccessError::IdempotencyMismatch,
        chassis::IdempotencyError::Database(err) => db(err),
    }
}
