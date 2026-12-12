use uuid::Uuid;

use super::{
    DeliveryError, DeliveryStore, Mount, MountSpace, Tx, access_err, cached, db, fingerprint,
    read_err, remember,
};
use crate::domain::{self, ReleasedPage};

pub struct RemoveMount {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub actor_id: Uuid,
    pub site_id: Uuid,
    pub mount_id: Uuid,
}

pub trait MountRows {
    async fn list_mounts(&self, tx: &mut Tx, site_id: Uuid) -> Result<Vec<Mount>, DeliveryError>;

    async fn find_mount_on_site(
        &self,
        tx: &mut Tx,
        site_id: Uuid,
        mount_id: Uuid,
    ) -> Result<Option<Mount>, DeliveryError>;

    async fn delete_mount(
        &self,
        tx: &mut Tx,
        site_id: Uuid,
        mount_id: Uuid,
    ) -> Result<bool, DeliveryError>;
}

pub async fn attach(
    pool: &db::PgPool,
    store: &(impl DeliveryStore + MountRows + super::project::ProjectionStore),
    cmd: MountSpace,
) -> Result<Mount, DeliveryError> {
    store
        .load_space(pool, cmd.tenant_id, cmd.space_id)
        .await
        .map_err(read_err)?;
    let actor = member(cmd.tenant_id, cmd.actor_id);
    store
        .authorize_space(pool, actor, cmd.tenant_id, cmd.space_id)
        .await
        .map_err(access_err)?;
    store
        .authorize_site(pool, actor, cmd.tenant_id, cmd.site_id)
        .await
        .map_err(access_err)?;
    let fingerprint = fingerprint(&serde_json::json!({
        "op": "mount_space",
        "site_id": cmd.site_id,
        "space_id": cmd.space_id,
    }));
    let mut tx = db::begin(pool, cmd.tenant_id).await.map_err(db)?;
    DeliveryStore::lock(
        store,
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
    let mounts = store.list_mounts(&mut tx, cmd.site_id).await?;
    let same_space = mounts.iter().any(|mount| mount.space_id == cmd.space_id);
    let mounted_spaces: Vec<Uuid> = mounts.iter().map(|mount| mount.space_id).collect();
    let existing_paths = if same_space {
        Vec::new()
    } else {
        paths_of(pool, store, cmd.tenant_id, mounted_spaces).await?
    };
    let incoming_paths = if same_space {
        Vec::new()
    } else {
        paths_of(pool, store, cmd.tenant_id, [cmd.space_id]).await?
    };
    domain::admit_mount(same_space, &existing_paths, &incoming_paths).map_err(refused)?;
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
    super::project::project_current(pool, store, cmd.tenant_id, cmd.space_id).await?;
    Ok(mount)
}

pub async fn remove(
    pool: &db::PgPool,
    store: &(impl DeliveryStore + MountRows),
    cmd: RemoveMount,
) -> Result<(), DeliveryError> {
    let actor = member(cmd.tenant_id, cmd.actor_id);
    store
        .authorize_site(pool, actor, cmd.tenant_id, cmd.site_id)
        .await
        .map_err(access_err)?;
    let fingerprint = fingerprint(&serde_json::json!({
        "op": "remove_mount",
        "site_id": cmd.site_id,
        "mount_id": cmd.mount_id,
    }));
    let mut tx = db::begin(pool, cmd.tenant_id).await.map_err(db)?;
    store
        .lock(
            &mut tx,
            &format!("site-unmount\n{}\n{}", cmd.tenant_id, cmd.idempotency_key),
        )
        .await?;
    if cached::<Mount>(&mut tx, &cmd.idempotency_key, &fingerprint)
        .await?
        .is_some()
    {
        tx.commit().await.map_err(db)?;
        return Ok(());
    }
    let Some(_) = store.lock_site(&mut tx, cmd.site_id).await? else {
        return Err(DeliveryError::NotFound);
    };
    let Some(mount) = store
        .find_mount_on_site(&mut tx, cmd.site_id, cmd.mount_id)
        .await?
    else {
        return Err(DeliveryError::NotFound);
    };
    store
        .authorize_space(pool, actor, cmd.tenant_id, mount.space_id)
        .await
        .map_err(access_err)?;
    if !store
        .delete_mount(&mut tx, cmd.site_id, cmd.mount_id)
        .await?
    {
        return Err(DeliveryError::NotFound);
    }
    remember(&mut tx, &cmd.idempotency_key, &fingerprint, &mount).await?;
    tx.commit().await.map_err(db)?;
    Ok(())
}

pub async fn indexed_releases(
    pool: &db::PgPool,
    store: &(impl MountRows + super::project::ProjectionStore),
    tenant_id: Uuid,
    site_id: Uuid,
) -> Result<Vec<(Uuid, Vec<ReleasedPage>)>, DeliveryError> {
    let mut tx = db::begin(pool, tenant_id).await.map_err(db)?;
    let mounts = store.list_mounts(&mut tx, site_id).await?;
    tx.commit().await.map_err(db)?;
    let mut releases = Vec::new();
    for mount in mounts {
        let mut tx = db::begin(pool, tenant_id).await.map_err(db)?;
        let release_id = store
            .served_release_id(&mut tx, site_id, mount.space_id)
            .await?;
        tx.commit().await.map_err(db)?;
        let Some(release_id) = release_id else {
            continue;
        };
        let pages =
            super::project::served_pages(pool, store, tenant_id, site_id, mount.space_id).await?;
        releases.push((release_id, pages));
    }
    Ok(releases)
}

pub async fn pages_for_site(
    pool: &db::PgPool,
    store: &(impl super::DeliveryStore + MountRows + super::project::ProjectionStore),
    tenant_id: Uuid,
    site_id: Uuid,
) -> Result<Vec<ReleasedPage>, DeliveryError> {
    let mut tx = db::begin(pool, tenant_id).await.map_err(db)?;
    let mounts = store.list_mounts(&mut tx, site_id).await?;
    tx.commit().await.map_err(db)?;
    let mut pages = Vec::new();
    for mount in mounts {
        pages.extend(
            super::project::served_pages(pool, store, tenant_id, site_id, mount.space_id).await?,
        );
    }
    Ok(domain::visible(pages))
}

async fn paths_of(
    pool: &db::PgPool,
    store: &impl crate::ports::BusinessGateway,
    tenant_id: Uuid,
    space_ids: impl IntoIterator<Item = Uuid>,
) -> Result<Vec<String>, DeliveryError> {
    let mut paths = Vec::new();
    for space_id in space_ids {
        for page in current_pages(pool, store, tenant_id, space_id).await? {
            if !page.trashed {
                paths.push(page.path);
            }
        }
    }
    Ok(paths)
}

struct SpaceRelease {
    pages: Vec<ReleasedPage>,
}

async fn current_pages(
    pool: &db::PgPool,
    store: &impl crate::ports::BusinessGateway,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<Vec<ReleasedPage>, DeliveryError> {
    Ok(space_release(pool, store, tenant_id, space_id).await?.pages)
}

async fn space_release(
    pool: &db::PgPool,
    store: &impl crate::ports::BusinessGateway,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<SpaceRelease, DeliveryError> {
    let current = store
        .current_release(pool, tenant_id, space_id)
        .await
        .map_err(|err| DeliveryError::Database(err.to_string()))?;
    let Some(release) = current else {
        return Ok(SpaceRelease { pages: Vec::new() });
    };
    let pages = release
        .pages
        .into_iter()
        .map(|page| ReleasedPage {
            path: page.path,
            format: page.format,
            revision: page.revision,
            content_hash: page.content_hash,
            trashed: page.trashed,
        })
        .collect();
    Ok(SpaceRelease { pages })
}

fn member(tenant_id: Uuid, user_id: Uuid) -> access::Subject {
    access::Subject {
        kind: access::SubjectKind::Member,
        tenant_id: Some(tenant_id),
        user_id: Some(user_id),
        space_id: None,
    }
}

fn refused(refusal: domain::MountRefusal) -> DeliveryError {
    match refusal {
        domain::MountRefusal::AlreadyMounted => DeliveryError::AlreadyMounted,
        domain::MountRefusal::PathPrefix => DeliveryError::PathPrefix,
    }
}
