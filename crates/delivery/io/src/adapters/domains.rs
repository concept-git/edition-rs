use uuid::Uuid;

use super::postgres::PgStore;
use crate::usecase::{DeliveryError, DomainName, DomainStore, Tx};

impl DomainStore for PgStore {
    async fn name_in_use(&self, tx: &mut Tx, hostname: &str) -> Result<bool, DeliveryError> {
        let taken: bool = sqlx::query_scalar(
            "SELECT EXISTS (
                 SELECT 1 FROM delivery.sites
                 WHERE hostname = $1 OR platform_hostname = $1
             )",
        )
        .bind(hostname)
        .fetch_one(&mut **tx)
        .await
        .map_err(db)?;
        Ok(taken)
    }

    async fn insert_domain(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
        domain: &DomainName,
    ) -> Result<(), DeliveryError> {
        sqlx::query(
            "INSERT INTO delivery.domains
                (domain_id, tenant_id, site_id, hostname, dns, certificate, is_primary)
             VALUES ($1, $2, $3, $4, 'pending', 'pending', false)",
        )
        .bind(domain.domain_id)
        .bind(tenant_id)
        .bind(domain.site_id)
        .bind(&domain.hostname)
        .execute(&mut **tx)
        .await
        .map_err(unique_or_db)?;
        Ok(())
    }

    async fn lock_domain(
        &self,
        tx: &mut Tx,
        site_id: Uuid,
        domain_id: Uuid,
    ) -> Result<Option<DomainName>, DeliveryError> {
        let row: Option<(Uuid, Uuid, String, bool)> = sqlx::query_as(
            "SELECT domain_id, site_id, hostname, is_primary
             FROM delivery.domains
             WHERE domain_id = $1 AND site_id = $2
             FOR UPDATE",
        )
        .bind(domain_id)
        .bind(site_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        Ok(row.map(|row| DomainName {
            domain_id: row.0,
            site_id: row.1,
            hostname: row.2,
            primary: row.3,
        }))
    }

    async fn platform_hostname(
        &self,
        tx: &mut Tx,
        site_id: Uuid,
    ) -> Result<Option<String>, DeliveryError> {
        let hostname: Option<String> =
            sqlx::query_scalar("SELECT platform_hostname FROM delivery.sites WHERE site_id = $1")
                .bind(site_id)
                .fetch_optional(&mut **tx)
                .await
                .map_err(db)?;
        Ok(hostname)
    }

    async fn record_checks(
        &self,
        tx: &mut Tx,
        site_id: Uuid,
        domain_id: Uuid,
        dns_passed: bool,
        certificate_passed: bool,
    ) -> Result<(), DeliveryError> {
        sqlx::query(
            "UPDATE delivery.domains
             SET dns = $3, certificate = $4
             WHERE domain_id = $1 AND site_id = $2 AND is_primary = false",
        )
        .bind(domain_id)
        .bind(site_id)
        .bind(mark(dns_passed))
        .bind(mark(certificate_passed))
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn promote(
        &self,
        tx: &mut Tx,
        site_id: Uuid,
        domain_id: Uuid,
        hostname: &str,
    ) -> Result<(), DeliveryError> {
        sqlx::query(
            "UPDATE delivery.domains
             SET is_primary = false
             WHERE site_id = $1 AND domain_id <> $2 AND is_primary",
        )
        .bind(site_id)
        .bind(domain_id)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        sqlx::query(
            "UPDATE delivery.domains
             SET dns = 'passed', certificate = 'passed', is_primary = true
             WHERE domain_id = $1 AND site_id = $2",
        )
        .bind(domain_id)
        .bind(site_id)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        sqlx::query("UPDATE delivery.sites SET hostname = $1 WHERE site_id = $2")
            .bind(hostname)
            .bind(site_id)
            .execute(&mut **tx)
            .await
            .map_err(unique_or_db)?;
        Ok(())
    }
}

fn mark(passed: bool) -> &'static str {
    if passed { "passed" } else { "failed" }
}

fn unique_or_db(err: sqlx::Error) -> DeliveryError {
    if let Some(db_err) = err.as_database_error() {
        if db_err.code().as_deref() == Some("23505") {
            return DeliveryError::HostnameTaken;
        }
    }
    db(err)
}

fn db(err: impl ToString) -> DeliveryError {
    DeliveryError::Database(err.to_string())
}
