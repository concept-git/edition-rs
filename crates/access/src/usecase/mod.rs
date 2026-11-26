use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::domain::{Decision, SubjectKind};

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
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
pub struct Grant {
    pub grant_id: Uuid,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub user_id: Uuid,
}

pub struct GrantCommand {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub actor_id: Uuid,
    pub space_id: Uuid,
    pub user_id: Uuid,
}

pub trait AccessStore {
    async fn lock(&self, tx: &mut Tx, scope: &str) -> Result<(), AccessError>;

    async fn has_grant(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        user_id: Uuid,
    ) -> Result<bool, AccessError>;

    async fn insert_grant(&self, tx: &mut Tx, grant: Grant) -> Result<Grant, AccessError>;
}

pub async fn authorize_space(
    pool: &chassis::PgPool,
    store: &impl AccessStore,
    subject: Subject,
    path_tenant: Uuid,
    space_id: Uuid,
) -> Result<(), AccessError> {
    let tenant_matches =
        subject.kind == SubjectKind::Member && subject.tenant_id == Some(path_tenant);
    let member_grant = if tenant_matches {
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
    match crate::domain::decide(subject.kind, tenant_matches, member_grant) {
        Decision::Allow => Ok(()),
        Decision::Deny => deny(),
    }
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

async fn cached(tx: &mut Tx, key: &str, fingerprint: &[u8]) -> Result<Option<Grant>, AccessError> {
    match chassis::lookup_idempotency(tx, key, fingerprint)
        .await
        .map_err(idem)?
    {
        chassis::Idempotency::New => Ok(None),
        chassis::Idempotency::Replay(body) => Ok(Some(serde_json::from_slice(&body).map_err(db)?)),
    }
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
