use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::domain::{TocShape, within_seven};

use super::{Tx, sha256};

#[derive(Debug)]
pub enum TocError {
    TooDeep,
    PageNotInSpace,
    IdempotencyMismatch,
    Database(String),
}

impl std::fmt::Display for TocError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooDeep => f.write_str("table of contents is deeper than 7"),
            Self::PageNotInSpace => f.write_str("a toc entry page must belong to this space"),
            Self::IdempotencyMismatch => f.write_str("idempotency fingerprint mismatch"),
            Self::Database(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for TocError {}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct TocNode {
    pub page_id: Uuid,
    pub children: Vec<TocNode>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct Toc {
    pub space_id: Uuid,
    pub nodes: Vec<TocNode>,
}

pub struct TocRow {
    pub node_id: Uuid,
    pub page_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub position: i32,
}

pub struct ReplaceToc {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub nodes: Vec<TocNode>,
}

pub trait TocStore {
    async fn lock(&self, tx: &mut Tx, scope: &str) -> Result<(), TocError>;

    async fn pages_in_space(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        page_ids: &[Uuid],
    ) -> Result<bool, TocError>;

    async fn write_nodes(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
        space_id: Uuid,
        rows: &[TocRow],
    ) -> Result<(), TocError>;

    async fn list_nodes(&self, tx: &mut Tx, space_id: Uuid) -> Result<Vec<TocRow>, TocError>;
}

pub async fn replace_toc(
    pool: &chassis::PgPool,
    store: &impl TocStore,
    cmd: ReplaceToc,
) -> Result<Toc, TocError> {
    if !within_seven(&shapes(&cmd.nodes)) {
        return Err(TocError::TooDeep);
    }
    let fingerprint = sha256(
        &serde_json::to_vec(&serde_json::json!({
            "op": "replace_toc",
            "space_id": cmd.space_id,
            "nodes": &cmd.nodes,
        }))
        .expect("fingerprint json"),
    );
    let mut tx = chassis::begin(pool, cmd.tenant_id).await.map_err(db)?;
    store
        .lock(
            &mut tx,
            &format!("toc-key\n{}\n{}", cmd.tenant_id, cmd.idempotency_key),
        )
        .await?;
    store
        .lock(
            &mut tx,
            &format!("toc\n{}\n{}", cmd.tenant_id, cmd.space_id),
        )
        .await?;
    if let Some(existing) = cached(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    let mut page_ids = Vec::new();
    collect(&cmd.nodes, &mut page_ids);
    if !store
        .pages_in_space(&mut tx, cmd.space_id, &page_ids)
        .await?
    {
        return Err(TocError::PageNotInSpace);
    }
    let mut rows = Vec::new();
    flatten(&cmd.nodes, None, &mut rows);
    store
        .write_nodes(&mut tx, cmd.tenant_id, cmd.space_id, &rows)
        .await?;
    let toc = Toc {
        space_id: cmd.space_id,
        nodes: cmd.nodes,
    };
    remember(&mut tx, &cmd.idempotency_key, &fingerprint, &toc).await?;
    tx.commit().await.map_err(db)?;
    Ok(toc)
}

pub async fn read_toc(
    pool: &chassis::PgPool,
    store: &impl TocStore,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<Toc, TocError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    let rows = store.list_nodes(&mut tx, space_id).await?;
    tx.commit().await.map_err(db)?;
    Ok(Toc {
        space_id,
        nodes: tree(&rows),
    })
}

fn shapes(nodes: &[TocNode]) -> Vec<TocShape> {
    nodes
        .iter()
        .map(|node| TocShape {
            children: shapes(&node.children),
        })
        .collect()
}

fn collect(nodes: &[TocNode], page_ids: &mut Vec<Uuid>) {
    for node in nodes {
        page_ids.push(node.page_id);
        collect(&node.children, page_ids);
    }
}

fn flatten(nodes: &[TocNode], parent: Option<Uuid>, rows: &mut Vec<TocRow>) {
    for (position, node) in nodes.iter().enumerate() {
        let node_id = Uuid::now_v7();
        rows.push(TocRow {
            node_id,
            page_id: node.page_id,
            parent_id: parent,
            position: i32::try_from(position).expect("toc sibling position"),
        });
        flatten(&node.children, Some(node_id), rows);
    }
}

pub(crate) fn tree(rows: &[TocRow]) -> Vec<TocNode> {
    let mut by_parent: HashMap<Option<Uuid>, Vec<&TocRow>> = HashMap::new();
    for row in rows {
        by_parent.entry(row.parent_id).or_default().push(row);
    }
    for children in by_parent.values_mut() {
        children.sort_by_key(|row| (row.position, row.node_id));
    }
    build(None, &by_parent)
}

fn build(parent: Option<Uuid>, by_parent: &HashMap<Option<Uuid>, Vec<&TocRow>>) -> Vec<TocNode> {
    by_parent
        .get(&parent)
        .map(|children| {
            children
                .iter()
                .map(|row| TocNode {
                    page_id: row.page_id,
                    children: build(Some(row.node_id), by_parent),
                })
                .collect()
        })
        .unwrap_or_default()
}

async fn remember(tx: &mut Tx, key: &str, fingerprint: &[u8], toc: &Toc) -> Result<(), TocError> {
    let body = serde_json::to_vec(toc).map_err(db)?;
    chassis::store_idempotency(tx, key, fingerprint, &body)
        .await
        .map_err(idem)?;
    Ok(())
}

async fn cached(tx: &mut Tx, key: &str, fingerprint: &[u8]) -> Result<Option<Toc>, TocError> {
    match chassis::lookup_idempotency(tx, key, fingerprint)
        .await
        .map_err(idem)?
    {
        chassis::Idempotency::New => Ok(None),
        chassis::Idempotency::Replay(body) => Ok(Some(serde_json::from_slice(&body).map_err(db)?)),
    }
}

fn db(err: impl ToString) -> TocError {
    TocError::Database(err.to_string())
}

fn idem(err: chassis::IdempotencyError) -> TocError {
    match err {
        chassis::IdempotencyError::FingerprintMismatch => TocError::IdempotencyMismatch,
        chassis::IdempotencyError::Database(err) => db(err),
    }
}
