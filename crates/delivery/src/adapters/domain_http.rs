use axum::Extension;
use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use super::http::{failed, idempotency_key, manager, problem};
use super::postgres::PgStore;
use crate::usecase::{
    AddDomain, CertificateCheck, DeliveryError, DnsLookup, DomainName, PromoteDomain,
};

const STORE: PgStore = PgStore;

#[derive(Clone)]
struct DomainPorts<D, C> {
    dns: D,
    certificates: C,
}

pub(super) fn routes<D, C>(dns: D, certificates: C) -> Router<chassis::PgPool>
where
    D: DnsLookup + Clone + Send + Sync + 'static,
    C: CertificateCheck + Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/tenants/{tenant}/sites/{site}/domains", post(add_domain))
        .route(
            "/tenants/{tenant}/sites/{site}/domains/{domain}/primary",
            post(promote_domain::<D, C>),
        )
        .layer(Extension(DomainPorts { dns, certificates }))
}

pub(super) fn openapi() -> utoipa::openapi::OpenApi {
    DomainApi::openapi()
}

#[derive(OpenApi)]
#[openapi(
    paths(add_domain, promote_domain),
    components(schemas(AddDomainBody, DomainBody, DomainProblem)),
    tags((name = "delivery", description = "Custom domains on a site"))
)]
struct DomainApi;

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct AddDomainBody {
    hostname: String,
}

#[derive(Serialize, ToSchema)]
struct DomainBody {
    domain_id: Uuid,
    site_id: Uuid,
    hostname: String,
    primary: bool,
}

#[derive(Serialize, ToSchema)]
struct DomainProblem {
    #[serde(rename = "type")]
    r#type: &'static str,
    title: &'static str,
    status: u16,
    detail: &'static str,
    code: &'static str,
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/sites/{site}/domains",
    tag = "delivery",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("site" = Uuid, Path, description = "Site id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this site"),
        ("Idempotency-Key" = String, Header, description = "Same key and same hostname returns the first domain")
    ),
    request_body = AddDomainBody,
    responses(
        (status = 201, description = "Custom domain that is not the primary hostname", body = DomainBody),
        (status = 400, description = "Rejected input", body = DomainProblem, content_type = "application/problem+json"),
        (status = 401, description = "Missing bearer token", body = DomainProblem, content_type = "application/problem+json"),
        (status = 403, description = "Caller cannot manage this site", body = DomainProblem, content_type = "application/problem+json"),
        (status = 404, description = "Site was not found", body = DomainProblem, content_type = "application/problem+json"),
        (status = 409, description = "Hostname is taken, or the key was reused", body = DomainProblem, content_type = "application/problem+json")
    )
)]
async fn add_domain(
    State(pool): State<chassis::PgPool>,
    Path((tenant, site)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (tenant_id, user_id) = match manager(&pool, &headers, &tenant).await {
        Ok(ids) => ids,
        Err(response) => return response,
    };
    let Ok(site_id) = parse_id(&site, "site id must be a uuid") else {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "site id must be a uuid",
        );
    };
    let key = match idempotency_key(&headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    let parsed: AddDomainBody = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "validation_error",
                "request body is invalid",
            );
        }
    };
    match crate::usecase::add_domain(
        &pool,
        &STORE,
        AddDomain {
            idempotency_key: key,
            tenant_id,
            actor_id: user_id,
            site_id,
            hostname: parsed.hostname,
        },
    )
    .await
    {
        Ok(domain) => (StatusCode::CREATED, Json(domain_body(domain))).into_response(),
        Err(err) => domain_failed(err),
    }
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/sites/{site}/domains/{domain}/primary",
    tag = "delivery",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("site" = Uuid, Path, description = "Site id"),
        ("domain" = Uuid, Path, description = "Domain id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this site"),
        ("Idempotency-Key" = String, Header, description = "Same key returns the first promotion")
    ),
    responses(
        (status = 200, description = "The domain is the primary hostname", body = DomainBody),
        (status = 401, description = "Missing bearer token", body = DomainProblem, content_type = "application/problem+json"),
        (status = 403, description = "Caller cannot manage this site", body = DomainProblem, content_type = "application/problem+json"),
        (status = 404, description = "Site or domain was not found", body = DomainProblem, content_type = "application/problem+json"),
        (status = 409, description = "DNS or the certificate has not passed, or the key was reused", body = DomainProblem, content_type = "application/problem+json"),
        (status = 503, description = "The DNS or certificate check did not answer", body = DomainProblem, content_type = "application/problem+json")
    )
)]
async fn promote_domain<D, C>(
    State(pool): State<chassis::PgPool>,
    Extension(ports): Extension<DomainPorts<D, C>>,
    Path((tenant, site, domain)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response
where
    D: DnsLookup + Clone + Send + Sync + 'static,
    C: CertificateCheck + Clone + Send + Sync + 'static,
{
    let (tenant_id, user_id) = match manager(&pool, &headers, &tenant).await {
        Ok(ids) => ids,
        Err(response) => return response,
    };
    let Ok(site_id) = parse_id(&site, "site id must be a uuid") else {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "site id must be a uuid",
        );
    };
    let Ok(domain_id) = parse_id(&domain, "domain id must be a uuid") else {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "domain id must be a uuid",
        );
    };
    let key = match idempotency_key(&headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    match crate::usecase::promote_domain(
        &pool,
        &STORE,
        &ports.dns,
        &ports.certificates,
        PromoteDomain {
            idempotency_key: key,
            tenant_id,
            actor_id: user_id,
            site_id,
            domain_id,
        },
    )
    .await
    {
        Ok(domain) => Json(domain_body(domain)).into_response(),
        Err(err) => domain_failed(err),
    }
}

fn parse_id(raw: &str, _detail: &'static str) -> Result<Uuid, ()> {
    Uuid::parse_str(raw.trim()).map_err(|_| ())
}

fn domain_body(domain: DomainName) -> DomainBody {
    DomainBody {
        domain_id: domain.domain_id,
        site_id: domain.site_id,
        hostname: domain.hostname,
        primary: domain.primary,
    }
}

fn domain_failed(err: DeliveryError) -> Response {
    match err {
        DeliveryError::Forbidden => problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "the caller is not allowed to manage this site",
        ),
        DeliveryError::DomainNotVerified => problem(
            StatusCode::CONFLICT,
            "domain_not_verified",
            "dns or the certificate has not passed",
        ),
        DeliveryError::HostnameTaken => problem(
            StatusCode::CONFLICT,
            "hostname_taken",
            "hostname is already used",
        ),
        DeliveryError::Unavailable(message) => {
            tracing::warn!(error = %message, "domain check did not answer");
            problem(
                StatusCode::SERVICE_UNAVAILABLE,
                "verification_unavailable",
                "dns or the certificate check did not answer",
            )
        }
        other => failed(other, "site was not found"),
    }
}
