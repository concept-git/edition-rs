use std::collections::HashSet;

use uuid::Uuid;

use crate::domain;

use super::{DeliveryError, Tx};

pub enum Served {
    Page(super::ReaderPage),
    Moved { to_path: String },
}

pub struct Recorded {
    pub from_path: String,
    pub to_path: String,
}

pub struct NewRedirect {
    pub redirect_id: Uuid,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub page_id: Uuid,
    pub from_path: String,
    pub to_path: String,
    pub source_id: Uuid,
}

pub trait RedirectStore: crate::ports::BusinessGateway {
    async fn pending(&self, tx: &mut Tx) -> Result<Vec<(Uuid, Vec<u8>)>, DeliveryError>;

    async fn insert(&self, tx: &mut Tx, redirect: &NewRedirect) -> Result<(), DeliveryError>;

    async fn list(&self, tx: &mut Tx, space_id: Uuid) -> Result<Vec<Recorded>, DeliveryError>;
}

pub fn hops(rows: &[Recorded]) -> Vec<domain::redirect::Hop> {
    rows.iter()
        .map(|row| domain::redirect::Hop {
            from_path: row.from_path.clone(),
            to_path: row.to_path.clone(),
        })
        .collect()
}

/// Writes redirects from path-change facts that authoring already committed.
pub async fn project(
    pool: &db::PgPool,
    tx: &mut Tx,
    store: &impl RedirectStore,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<(), DeliveryError> {
    let current = store
        .current_release(pool, tenant_id, space_id)
        .await
        .map_err(|err| DeliveryError::Database(err.to_string()))?;
    let published: HashSet<Uuid> = current
        .map(|release| {
            release
                .pages
                .into_iter()
                .filter(|page| !page.trashed)
                .map(|page| page.page_id)
                .collect()
        })
        .unwrap_or_default();
    for (source_id, payload) in store.pending(tx).await? {
        let Ok(fact) = serde_json::from_slice::<authoring::PagePathChanged>(&payload) else {
            tracing::warn!(%source_id, "page.path_changed payload was not readable");
            continue;
        };
        if fact.space_id != space_id || fact.from_path == fact.to_path {
            continue;
        }
        if !published.contains(&fact.page_id) {
            continue;
        }
        store
            .insert(
                tx,
                &NewRedirect {
                    redirect_id: Uuid::now_v7(),
                    tenant_id: fact.tenant_id,
                    space_id: fact.space_id,
                    page_id: fact.page_id,
                    from_path: fact.from_path,
                    to_path: fact.to_path,
                    source_id,
                },
            )
            .await?;
    }
    Ok(())
}
