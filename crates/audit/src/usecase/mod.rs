use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::domain;

pub type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

#[derive(Debug)]
pub enum AuditError {
    NotFound,
    IdempotencyMismatch,
    Database(String),
}

impl std::fmt::Display for AuditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => f.write_str("not found"),
            Self::IdempotencyMismatch => f.write_str("idempotency fingerprint mismatch"),
            Self::Database(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for AuditError {}

#[derive(Clone)]
pub struct Tombstone {
    pub user_id: String,
    pub email_hash: String,
}

pub struct OutboxFact {
    pub id: Uuid,
    pub topic: String,
    pub payload: Vec<u8>,
    pub occurred_at: OffsetDateTime,
}

pub struct NewEvent {
    pub event_id: Uuid,
    pub source_id: Uuid,
    pub topic: String,
    pub fact: String,
    pub occurred_at: OffsetDateTime,
}

pub struct StoredEvent {
    pub event_id: Uuid,
    pub topic: String,
    pub fact: String,
    pub occurred_at: OffsetDateTime,
}

pub struct StoredExport {
    pub status: String,
    pub body: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Opened {
    pub export_id: Uuid,
    pub status: String,
}

pub trait AuditStore {
    async fn lock(&self, tx: &mut Tx, scope: &str) -> Result<(), AuditError>;

    async fn tombstones(&self, tx: &mut Tx) -> Result<Vec<Tombstone>, AuditError>;

    async fn remember_erasure(
        &self,
        tx: &mut Tx,
        user_id: Uuid,
        email_hash: &str,
    ) -> Result<(), AuditError>;

    async fn outbox(&self, tx: &mut Tx) -> Result<Vec<OutboxFact>, AuditError>;

    async fn sources(&self, tx: &mut Tx) -> Result<Vec<Uuid>, AuditError>;

    async fn facts(&self, tx: &mut Tx) -> Result<Vec<(Uuid, String)>, AuditError>;

    async fn update_fact(&self, tx: &mut Tx, event_id: Uuid, fact: &str) -> Result<(), AuditError>;

    async fn insert_event(&self, tx: &mut Tx, event: NewEvent) -> Result<(), AuditError>;

    async fn list(&self, tx: &mut Tx) -> Result<Vec<StoredEvent>, AuditError>;

    async fn insert_pending(&self, tx: &mut Tx, export_id: Uuid) -> Result<(), AuditError>;

    async fn export(
        &self,
        tx: &mut Tx,
        export_id: Uuid,
    ) -> Result<Option<StoredExport>, AuditError>;

    async fn mark_complete(
        &self,
        tx: &mut Tx,
        export_id: Uuid,
        body: &str,
    ) -> Result<(), AuditError>;
}

pub async fn list_events(
    pool: &chassis::PgPool,
    store: &impl AuditStore,
    tenant_id: Uuid,
) -> Result<Vec<StoredEvent>, AuditError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    project_in(&mut tx, store).await?;
    let events = store.list(&mut tx).await?;
    tx.commit().await.map_err(db)?;
    Ok(events)
}

pub async fn open_export(
    pool: &chassis::PgPool,
    store: &impl AuditStore,
    tenant_id: Uuid,
    key: &str,
    body: &[u8],
) -> Result<Opened, AuditError> {
    let fingerprint = digest_bytes(b"open_export\n", body);
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    store
        .lock(&mut tx, &format!("audit-export\n{tenant_id}\n{key}"))
        .await?;
    match chassis::lookup_idempotency(&mut tx, key, &fingerprint)
        .await
        .map_err(idem)?
    {
        chassis::Idempotency::Replay(saved) => {
            let opened = serde_json::from_slice(&saved).map_err(db)?;
            tx.commit().await.map_err(db)?;
            Ok(opened)
        }
        chassis::Idempotency::New => {
            let opened = Opened {
                export_id: Uuid::now_v7(),
                status: "pending".to_string(),
            };
            store.insert_pending(&mut tx, opened.export_id).await?;
            let saved = serde_json::to_vec(&opened).map_err(db)?;
            chassis::store_idempotency(&mut tx, key, &fingerprint, &saved)
                .await
                .map_err(idem)?;
            tx.commit().await.map_err(db)?;
            Ok(opened)
        }
    }
}

pub async fn read_export(
    pool: &chassis::PgPool,
    store: &impl AuditStore,
    tenant_id: Uuid,
    export_id: Uuid,
) -> Result<StoredExport, AuditError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    let export = store
        .export(&mut tx, export_id)
        .await?
        .ok_or(AuditError::NotFound)?;
    tx.commit().await.map_err(db)?;
    Ok(export)
}

pub async fn seal_export(
    pool: &chassis::PgPool,
    store: &impl AuditStore,
    tenant_id: Uuid,
    export_id: Uuid,
) -> Result<String, AuditError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    let Some(export) = store.export(&mut tx, export_id).await? else {
        return Err(AuditError::NotFound);
    };
    if let Some(body) = domain::file_body(&export.status, export.body.as_deref()) {
        let body = body.to_string();
        tx.commit().await.map_err(db)?;
        return Ok(body);
    }
    project_in(&mut tx, store).await?;
    let events = store.list(&mut tx).await?;
    let body = serde_json::to_string(&export_json(&events)).map_err(db)?;
    store.mark_complete(&mut tx, export_id, &body).await?;
    tx.commit().await.map_err(db)?;
    Ok(body)
}

pub fn event_json(event: &StoredEvent) -> Value {
    serde_json::json!({
        "event_id": event.event_id,
        "topic": event.topic,
        "occurred_at": event.occurred_at.format(&Rfc3339).unwrap_or_default(),
        "fact": serde_json::from_str::<Value>(&event.fact).unwrap_or(Value::Null),
    })
}

async fn project_in(tx: &mut Tx, store: &impl AuditStore) -> Result<(), AuditError> {
    let mut tombstones = store.tombstones(tx).await?;
    let facts = store.outbox(tx).await?;
    let mut known: HashSet<Uuid> = store.sources(tx).await?.into_iter().collect();
    let mut added = false;
    for fact in &facts {
        if fact.topic != identity::USER_ERASED || known.contains(&fact.id) {
            continue;
        }
        let Some((user_id, email_hash)) = erasure(&fact.payload) else {
            continue;
        };
        let rendered = user_id.to_string();
        if tombstones.iter().any(|tomb| tomb.user_id == rendered) {
            continue;
        }
        store.remember_erasure(tx, user_id, &email_hash).await?;
        tombstones.push(Tombstone {
            user_id: rendered,
            email_hash,
        });
        added = true;
    }
    if added {
        for (event_id, fact) in store.facts(tx).await? {
            let scrubbed = scrub(fact.as_bytes(), &tombstones);
            if scrubbed != fact {
                store.update_fact(tx, event_id, &scrubbed).await?;
            }
        }
    }
    for fact in facts {
        if !known.insert(fact.id) {
            continue;
        }
        store
            .insert_event(
                tx,
                NewEvent {
                    event_id: Uuid::now_v7(),
                    source_id: fact.id,
                    topic: fact.topic,
                    fact: scrub(&fact.payload, &tombstones),
                    occurred_at: fact.occurred_at,
                },
            )
            .await?;
    }
    Ok(())
}

fn export_json(events: &[StoredEvent]) -> Value {
    serde_json::json!({
        "status": "complete",
        "events": events.iter().map(event_json).collect::<Vec<_>>(),
    })
}

fn erasure(payload: &[u8]) -> Option<(Uuid, String)> {
    let value: Value = serde_json::from_slice(payload).ok()?;
    let user_id = Uuid::parse_str(value.get("user_id")?.as_str()?).ok()?;
    let email = value.get("email").and_then(Value::as_str).unwrap_or("");
    let email_hash = if email.is_empty() {
        String::new()
    } else {
        digest(email.as_bytes())
    };
    Some((user_id, email_hash))
}

fn scrub(payload: &[u8], tombstones: &[Tombstone]) -> String {
    let value = serde_json::from_slice::<Value>(payload).unwrap_or(Value::Null);
    serde_json::to_string(&scrub_value(value, tombstones)).unwrap_or_else(|_| "null".to_string())
}

fn scrub_value(value: Value, tombstones: &[Tombstone]) -> Value {
    match value {
        Value::String(token) => {
            let hash = digest(token.as_bytes());
            if tombstones.iter().any(|tomb| {
                domain::identifier_erased(&token, &tomb.user_id, &tomb.email_hash, &hash)
            }) {
                Value::Null
            } else {
                Value::String(token)
            }
        }
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|item| scrub_value(item, tombstones))
                .collect(),
        ),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, item)| (key, scrub_value(item, tombstones)))
                .collect(),
        ),
        other => other,
    }
}

fn digest_bytes(prefix: &[u8], bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(prefix);
    hasher.update(bytes);
    hasher.finalize().into()
}

fn digest(bytes: &[u8]) -> String {
    hex(&digest_bytes(b"", bytes))
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(HEX[(byte >> 4) as usize]));
        out.push(char::from(HEX[(byte & 0xf) as usize]));
    }
    out
}

fn db(err: impl ToString) -> AuditError {
    AuditError::Database(err.to_string())
}

fn idem(err: chassis::IdempotencyError) -> AuditError {
    match err {
        chassis::IdempotencyError::FingerprintMismatch => AuditError::IdempotencyMismatch,
        chassis::IdempotencyError::Database(err) => db(err),
    }
}
