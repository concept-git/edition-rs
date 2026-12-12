use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::domain::Drift;

use super::{ReleaseError, Tx, database, read_err};

pub struct DriftRecord {
    pub seen: Option<Uuid>,
    pub confirmed: Option<Uuid>,
}

pub struct ConfirmDrift {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub drift_id: Uuid,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct Confirmed {
    pub drift_id: Uuid,
    pub space_id: Uuid,
}

pub trait DriftStore: crate::ports::AuthoringReader {
    async fn lock(&self, tx: &mut Tx, scope: &str) -> Result<(), ReleaseError>;

    async fn read(&self, tx: &mut Tx, space_id: Uuid) -> Result<Option<DriftRecord>, ReleaseError>;

    async fn write(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
        space_id: Uuid,
        seen: Option<Uuid>,
        confirmed: Option<Uuid>,
    ) -> Result<(), ReleaseError>;
}

pub async fn note_synced_save(
    pool: &db::PgPool,
    drift: &impl DriftStore,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<(), ReleaseError> {
    let space = drift
        .load_space(pool, tenant_id, space_id)
        .await
        .map_err(read_err)?;
    if space.kind != "synced" {
        return Ok(());
    }
    let mut tx = db::begin(pool, tenant_id).await.map_err(database)?;
    drift.lock(&mut tx, &scope(tenant_id, space_id)).await?;
    let Some(record) = drift.read(&mut tx, space_id).await? else {
        tx.commit().await.map_err(database)?;
        return Ok(());
    };
    let next_id = Uuid::now_v7();
    let next = Drift::recorded(record.seen, record.confirmed).note_hotfix(next_id);
    let (seen, confirmed) = next.as_pair();
    drift
        .write(&mut tx, tenant_id, space_id, seen, confirmed)
        .await?;
    tx.commit().await.map_err(database)?;
    Ok(())
}

pub async fn confirm_drift(
    pool: &db::PgPool,
    drift: &impl DriftStore,
    cmd: ConfirmDrift,
) -> Result<Confirmed, ReleaseError> {
    let fingerprint = super::fingerprint(&serde_json::json!({
        "op": "confirm_drift",
        "space_id": cmd.space_id,
        "drift_id": cmd.drift_id,
    }));
    let mut tx = db::begin(pool, cmd.tenant_id)
        .await
        .map_err(database)?;
    drift
        .lock(
            &mut tx,
            &format!("release-key\n{}\n{}", cmd.tenant_id, cmd.idempotency_key),
        )
        .await?;
    drift
        .lock(&mut tx, &scope(cmd.tenant_id, cmd.space_id))
        .await?;
    if let Some(existing) = super::cached(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(database)?;
        return Ok(existing);
    }
    let Some(record) = drift.read(&mut tx, cmd.space_id).await? else {
        return Err(ReleaseError::DriftNotSeen);
    };
    let next = Drift::recorded(record.seen, record.confirmed)
        .confirm_seen(cmd.drift_id)
        .map_err(|_| ReleaseError::DriftNotSeen)?;
    let (seen, confirmed) = next.as_pair();
    drift
        .write(&mut tx, cmd.tenant_id, cmd.space_id, seen, confirmed)
        .await?;
    let body = Confirmed {
        drift_id: cmd.drift_id,
        space_id: cmd.space_id,
    };
    super::remember(&mut tx, &cmd.idempotency_key, &fingerprint, &body).await?;
    tx.commit().await.map_err(database)?;
    Ok(body)
}

pub async fn unconfirmed_drift(
    pool: &db::PgPool,
    drift: &impl DriftStore,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<Option<Uuid>, ReleaseError> {
    let mut tx = db::begin(pool, tenant_id).await.map_err(database)?;
    drift.lock(&mut tx, &scope(tenant_id, space_id)).await?;
    let blocked = drift
        .read(&mut tx, space_id)
        .await?
        .and_then(|record| Drift::recorded(record.seen, record.confirmed).blocking_id());
    tx.commit().await.map_err(database)?;
    Ok(blocked)
}

pub async fn reject_unconfirmed(
    drift: &impl DriftStore,
    tx: &mut Tx,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<(), ReleaseError> {
    drift.lock(tx, &scope(tenant_id, space_id)).await?;
    if let Some(drift_id) = drift
        .read(tx, space_id)
        .await?
        .and_then(|record| Drift::recorded(record.seen, record.confirmed).blocking_id())
    {
        return Err(ReleaseError::DriftUnconfirmed(drift_id));
    }
    Ok(())
}

pub async fn record_baseline(
    drift: &impl DriftStore,
    tx: &mut Tx,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<(), ReleaseError> {
    drift.lock(tx, &scope(tenant_id, space_id)).await?;
    drift.write(tx, tenant_id, space_id, None, None).await
}

fn scope(tenant_id: Uuid, space_id: Uuid) -> String {
    format!("release\n{tenant_id}\n{space_id}")
}
