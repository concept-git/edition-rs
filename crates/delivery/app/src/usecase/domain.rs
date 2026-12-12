use std::future::Future;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{DeliveryError, DeliveryStore, Tx};
use crate::domain::{self, CustomHostname};

/// Asks whether `hostname` has a CNAME at `target`. `Ok(false)` is a failed check.
pub trait DnsLookup: Send + Sync {
    fn points_at<'a>(
        &'a self,
        hostname: &'a str,
        target: &'a str,
    ) -> impl Future<Output = Result<bool, String>> + Send + 'a;
}

/// Asks whether a TLS certificate for `hostname` is currently trusted.
pub trait CertificateCheck: Send + Sync {
    fn trusted<'a>(
        &'a self,
        hostname: &'a str,
    ) -> impl Future<Output = Result<bool, String>> + Send + 'a;
}

pub trait DomainStore {
    async fn name_in_use(&self, tx: &mut Tx, hostname: &str) -> Result<bool, DeliveryError>;

    async fn insert_domain(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
        domain: &DomainName,
    ) -> Result<(), DeliveryError>;

    async fn lock_domain(
        &self,
        tx: &mut Tx,
        site_id: Uuid,
        domain_id: Uuid,
    ) -> Result<Option<DomainName>, DeliveryError>;

    async fn platform_hostname(
        &self,
        tx: &mut Tx,
        site_id: Uuid,
    ) -> Result<Option<String>, DeliveryError>;

    async fn record_checks(
        &self,
        tx: &mut Tx,
        site_id: Uuid,
        domain_id: Uuid,
        dns_passed: bool,
        certificate_passed: bool,
    ) -> Result<(), DeliveryError>;

    async fn promote(
        &self,
        tx: &mut Tx,
        site_id: Uuid,
        domain_id: Uuid,
        hostname: &str,
    ) -> Result<(), DeliveryError>;
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DomainName {
    pub domain_id: Uuid,
    pub site_id: Uuid,
    pub hostname: String,
    pub primary: bool,
}

pub struct AddDomain {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub actor_id: Uuid,
    pub site_id: Uuid,
    pub hostname: String,
}

pub struct PromoteDomain {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub actor_id: Uuid,
    pub site_id: Uuid,
    pub domain_id: Uuid,
}

pub async fn add_domain(
    pool: &db::PgPool,
    store: &(impl DeliveryStore + DomainStore),
    cmd: AddDomain,
) -> Result<DomainName, DeliveryError> {
    let hostname = CustomHostname::parse(&cmd.hostname).map_err(DeliveryError::Invalid)?;
    authorize(pool, store, cmd.tenant_id, cmd.actor_id, cmd.site_id).await?;
    let fingerprint = super::fingerprint(&serde_json::json!({
        "op": "add_domain",
        "site_id": cmd.site_id,
        "hostname": hostname.as_str(),
    }));
    let mut tx = db::begin(pool, cmd.tenant_id)
        .await
        .map_err(super::db)?;
    store
        .lock(
            &mut tx,
            &format!("domain-add\n{}\n{}", cmd.tenant_id, cmd.idempotency_key),
        )
        .await?;
    if let Some(existing) = super::cached(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(super::db)?;
        return Ok(existing);
    }
    let Some(site) = store.lock_site(&mut tx, cmd.site_id).await? else {
        return Err(DeliveryError::NotFound);
    };
    if hostname.as_str() == site.hostname || store.name_in_use(&mut tx, hostname.as_str()).await? {
        return Err(DeliveryError::HostnameTaken);
    }
    let domain = DomainName {
        domain_id: Uuid::now_v7(),
        site_id: site.site_id,
        hostname: hostname.as_str().to_string(),
        primary: false,
    };
    store.insert_domain(&mut tx, cmd.tenant_id, &domain).await?;
    super::remember(&mut tx, &cmd.idempotency_key, &fingerprint, &domain).await?;
    tx.commit().await.map_err(super::db)?;
    Ok(domain)
}

pub async fn promote_domain(
    pool: &db::PgPool,
    store: &(impl DeliveryStore + DomainStore),
    dns: &impl DnsLookup,
    certificates: &impl CertificateCheck,
    cmd: PromoteDomain,
) -> Result<DomainName, DeliveryError> {
    authorize(pool, store, cmd.tenant_id, cmd.actor_id, cmd.site_id).await?;
    let (hostname, target) = {
        let mut tx = db::begin(pool, cmd.tenant_id)
            .await
            .map_err(super::db)?;
        let Some(_) = store.lock_site(&mut tx, cmd.site_id).await? else {
            return Err(DeliveryError::NotFound);
        };
        let Some(domain) = store
            .lock_domain(&mut tx, cmd.site_id, cmd.domain_id)
            .await?
        else {
            return Err(DeliveryError::NotFound);
        };
        let Some(target) = store.platform_hostname(&mut tx, cmd.site_id).await? else {
            return Err(DeliveryError::NotFound);
        };
        tx.commit().await.map_err(super::db)?;
        (domain.hostname, target)
    };
    let dns_passed = dns
        .points_at(&hostname, &target)
        .await
        .map_err(DeliveryError::Unavailable)?;
    let certificate_passed = certificates
        .trusted(&hostname)
        .await
        .map_err(DeliveryError::Unavailable)?;
    let verified = domain::admit_primary(dns_passed, certificate_passed).is_ok();

    let fingerprint = super::fingerprint(&serde_json::json!({
        "op": "promote_domain",
        "site_id": cmd.site_id,
        "domain_id": cmd.domain_id,
    }));
    let mut tx = db::begin(pool, cmd.tenant_id)
        .await
        .map_err(super::db)?;
    store
        .lock(
            &mut tx,
            &format!("domain-primary\n{}\n{}", cmd.tenant_id, cmd.idempotency_key),
        )
        .await?;
    if let Some(existing) = super::cached(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(super::db)?;
        return Ok(existing);
    }
    let Some(_) = store.lock_site(&mut tx, cmd.site_id).await? else {
        return Err(DeliveryError::NotFound);
    };
    let Some(domain) = store
        .lock_domain(&mut tx, cmd.site_id, cmd.domain_id)
        .await?
    else {
        return Err(DeliveryError::NotFound);
    };
    if !verified {
        store
            .record_checks(
                &mut tx,
                cmd.site_id,
                domain.domain_id,
                dns_passed,
                certificate_passed,
            )
            .await?;
        tx.commit().await.map_err(super::db)?;
        return Err(DeliveryError::DomainNotVerified);
    }
    store
        .promote(&mut tx, cmd.site_id, domain.domain_id, &domain.hostname)
        .await?;
    let promoted = DomainName {
        primary: true,
        ..domain
    };
    super::remember(&mut tx, &cmd.idempotency_key, &fingerprint, &promoted).await?;
    tx.commit().await.map_err(super::db)?;
    Ok(promoted)
}

async fn authorize(
    pool: &db::PgPool,
    store: &impl crate::ports::BusinessGateway,
    tenant_id: Uuid,
    actor_id: Uuid,
    site_id: Uuid,
) -> Result<(), DeliveryError> {
    let actor = access::Subject {
        kind: access::SubjectKind::Member,
        tenant_id: Some(tenant_id),
        user_id: Some(actor_id),
        space_id: None,
    };
    store
        .authorize_site(pool, actor, tenant_id, site_id)
        .await
        .map_err(super::access_err)
}
