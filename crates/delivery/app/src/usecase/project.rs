use uuid::Uuid;

use crate::domain::ReleasedPage;
use crate::domain::project::{self, Copy};

use super::{DeliveryError, Tx};

pub trait ProjectionStore: crate::ports::BusinessGateway {
    async fn lock(&self, tx: &mut Tx, scope: &str) -> Result<(), DeliveryError>;

    async fn mounted_sites(&self, tx: &mut Tx, space_id: Uuid) -> Result<Vec<Uuid>, DeliveryError>;

    async fn write_documents(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
        site_id: Uuid,
        space_id: Uuid,
        release_id: Uuid,
        pages: &[Copy],
    ) -> Result<usize, DeliveryError>;

    async fn point(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
        site_id: Uuid,
        space_id: Uuid,
        release_id: Uuid,
    ) -> Result<(), DeliveryError>;

    async fn drop_other(
        &self,
        tx: &mut Tx,
        site_id: Uuid,
        space_id: Uuid,
        release_id: Uuid,
    ) -> Result<(), DeliveryError>;

    async fn served(
        &self,
        tx: &mut Tx,
        site_id: Uuid,
        space_id: Uuid,
    ) -> Result<Vec<Copy>, DeliveryError>;

    async fn served_release_id(
        &self,
        tx: &mut Tx,
        site_id: Uuid,
        space_id: Uuid,
    ) -> Result<Option<Uuid>, DeliveryError>;
}

/// Copies the current release after that release transaction has committed.
/// A failure rolls this transaction back and leaves the release pointer alone.
pub async fn project_current(
    pool: &db::PgPool,
    store: &impl ProjectionStore,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<(), DeliveryError> {
    let mut tx = db::begin(pool, tenant_id).await.map_err(db)?;
    store
        .lock(&mut tx, &format!("project\n{tenant_id}\n{space_id}"))
        .await?;
    let current = store
        .current_release(pool, tenant_id, space_id)
        .await
        .map_err(|err| DeliveryError::Database(err.to_string()))?;
    let Some(current) = current else {
        tx.commit().await.map_err(db)?;
        return Ok(());
    };
    let pages = project::copies(
        current
            .pages
            .into_iter()
            .map(|page| Copy {
                path: page.path,
                format: page.format,
                revision: page.revision,
                content_hash: page.content_hash,
                trashed: page.trashed,
            })
            .collect(),
    )
    .map_err(DeliveryError::Invalid)?;
    let sites = store.mounted_sites(&mut tx, space_id).await?;
    for site_id in sites {
        let written = store
            .write_documents(
                &mut tx,
                tenant_id,
                site_id,
                space_id,
                current.release_id,
                &pages,
            )
            .await?;
        project::serve(written, pages.len()).map_err(DeliveryError::Invalid)?;
        store
            .point(&mut tx, tenant_id, site_id, space_id, current.release_id)
            .await?;
        store
            .drop_other(&mut tx, site_id, space_id, current.release_id)
            .await?;
    }
    tx.commit().await.map_err(db)?;
    Ok(())
}

pub async fn served_pages(
    pool: &db::PgPool,
    store: &impl ProjectionStore,
    tenant_id: Uuid,
    site_id: Uuid,
    space_id: Uuid,
) -> Result<Vec<ReleasedPage>, DeliveryError> {
    let mut tx = db::begin(pool, tenant_id).await.map_err(db)?;
    let pages = store.served(&mut tx, site_id, space_id).await?;
    tx.commit().await.map_err(db)?;
    Ok(pages
        .into_iter()
        .map(|page| ReleasedPage {
            path: page.path,
            format: page.format,
            revision: page.revision,
            content_hash: page.content_hash,
            trashed: page.trashed,
        })
        .collect())
}

fn db(err: impl ToString) -> DeliveryError {
    DeliveryError::Database(err.to_string())
}
