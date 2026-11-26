use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::domain::{self, Drift};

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

pub trait DriftStore {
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
    pool: &chassis::PgPool,
    drift: &impl DriftStore,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<(), ReleaseError> {
    let space = authoring::load_space(pool, tenant_id, space_id)
        .await
        .map_err(read_err)?;
    if space.kind != "synced" {
        return Ok(());
    }
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(database)?;
    drift.lock(&mut tx, &scope(tenant_id, space_id)).await?;
    let Some(record) = drift.read(&mut tx, space_id).await? else {
        tx.commit().await.map_err(database)?;
        return Ok(());
    };
    let next_id = Uuid::now_v7();
    let next = domain::note_hotfix(&state_from(&record), &next_id.to_string()).map_err(database)?;
    let (seen, confirmed) = pair(&next)?;
    drift
        .write(&mut tx, tenant_id, space_id, seen, confirmed)
        .await?;
    tx.commit().await.map_err(database)?;
    Ok(())
}

pub async fn confirm_drift(
    pool: &chassis::PgPool,
    drift: &impl DriftStore,
    cmd: ConfirmDrift,
) -> Result<Confirmed, ReleaseError> {
    let fingerprint = super::fingerprint(&serde_json::json!({
        "op": "confirm_drift",
        "space_id": cmd.space_id,
        "drift_id": cmd.drift_id,
    }));
    let mut tx = chassis::begin(pool, cmd.tenant_id)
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
    let next = domain::confirm_seen(&state_from(&record), &cmd.drift_id.to_string())
        .map_err(|_| ReleaseError::DriftNotSeen)?;
    let (seen, confirmed) = pair(&next)?;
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
    pool: &chassis::PgPool,
    drift: &impl DriftStore,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<Option<Uuid>, ReleaseError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(database)?;
    drift.lock(&mut tx, &scope(tenant_id, space_id)).await?;
    let blocked = blocked_id(drift.read(&mut tx, space_id).await?)?;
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
    if let Some(drift_id) = blocked_id(drift.read(tx, space_id).await?)? {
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

fn blocked_id(record: Option<DriftRecord>) -> Result<Option<Uuid>, ReleaseError> {
    let Some(record) = record else {
        return Ok(None);
    };
    let state = state_from(&record);
    if !domain::blocks_import(&state) {
        return Ok(None);
    }
    let seen = state
        .seen()
        .ok_or_else(|| database("drift id is invalid"))?;
    Uuid::parse_str(seen)
        .map(Some)
        .map_err(|_| database("drift id is invalid"))
}

fn state_from(record: &DriftRecord) -> Drift {
    let seen = record.seen.map(|id| id.to_string());
    let confirmed = record.confirmed.map(|id| id.to_string());
    Drift::recorded(seen.as_deref(), confirmed.as_deref())
}

fn pair(drift: &Drift) -> Result<(Option<Uuid>, Option<Uuid>), ReleaseError> {
    Ok((optional_id(drift.seen())?, optional_id(drift.confirmed())?))
}

fn optional_id(raw: Option<&str>) -> Result<Option<Uuid>, ReleaseError> {
    match raw {
        None => Ok(None),
        Some(raw) => Uuid::parse_str(raw)
            .map(Some)
            .map_err(|_| database("drift id is invalid")),
    }
}

fn scope(tenant_id: Uuid, space_id: Uuid) -> String {
    format!("release\n{tenant_id}\n{space_id}")
}
