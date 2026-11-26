use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use super::PgStore;
use crate::usecase::{Grant, GrantCommand, SiteGrant, SiteGrantCommand};

const STORE: PgStore = PgStore;

pub fn routes() -> Router<chassis::PgPool> {
    Router::new()
        .route("/tenants/{tenant}/grants", post(grant_member))
        .route("/tenants/{tenant}/site-grants", post(grant_site))
        .merge(super::restriction::routes())
}

pub fn openapi_json() -> String {
    let mut spec = ApiDoc::openapi();
    spec.info.license = None;
    let mut json = spec.to_pretty_json().expect("openapi json");
    if !json.ends_with('\n') {
        json.push('\n');
    }
    json
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Access",
        version = "0.1.0",
        description = "Grant a member access to a space or a site, and narrow a page without widening that grant."
    ),
    paths(
        grant_member,
        grant_site,
        super::restriction::restrict_page,
        super::restriction::clear_page_restriction
    ),
    components(schemas(
        GrantBody,
        GrantResponse,
        SiteGrantBody,
        SiteGrantResponse,
        Problem,
        super::restriction::RestrictionBody,
        super::restriction::RestrictionResponse
    )),
    tags((name = "access", description = "Space grants and page restrictions"))
)]
struct ApiDoc;

#[derive(Deserialize, ToSchema)]
struct GrantBody {
    #[schema(format = Uuid)]
    space_id: String,
    #[schema(format = Uuid)]
    user_id: String,
}

#[derive(Deserialize, ToSchema)]
struct SiteGrantBody {
    #[schema(format = Uuid)]
    site_id: String,
    #[schema(format = Uuid)]
    user_id: String,
}

#[derive(Serialize, ToSchema)]
struct SiteGrantResponse {
    grant_id: Uuid,
    tenant_id: Uuid,
    site_id: Uuid,
    user_id: Uuid,
}

#[derive(Serialize, ToSchema)]
struct GrantResponse {
    grant_id: Uuid,
    tenant_id: Uuid,
    space_id: Uuid,
    user_id: Uuid,
}

#[derive(Serialize, ToSchema)]
pub(super) struct Problem {
    #[serde(rename = "type")]
    r#type: &'static str,
    title: &'static str,
    status: u16,
    detail: &'static str,
    code: &'static str,
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/grants",
    tag = "access",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("Authorization" = String, Header, description = "Bearer session of a member who already has the space"),
        ("Idempotency-Key" = String, Header, description = "Same key and same body returns the first grant")
    ),
    request_body = GrantBody,
    responses(
        (status = 201, description = "Member grant", body = GrantResponse),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller cannot grant this space", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Member was not found in the tenant", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key already used for a different body", body = Problem, content_type = "application/problem+json")
    )
)]
async fn grant_member(
    State(pool): State<chassis::PgPool>,
    Path(tenant): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(token) = bearer(&headers) else {
        return problem(
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
            "bearer token is missing or no longer valid",
        );
    };
    let principal = match identity::authenticate(&pool, &token).await {
        Ok(principal) => principal,
        Err(err) => return identity_failed(err),
    };
    let Ok(tenant_id) = Uuid::parse_str(tenant.trim()) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "tenant id must be a uuid",
        );
    };
    let Some(actor_id) = member_of(&principal, tenant_id) else {
        return problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "the caller is not allowed to use this space",
        );
    };
    if !principal
        .credential
        .allows(identity::CommandScope::Identity)
    {
        return problem(
            StatusCode::FORBIDDEN,
            "insufficient_scope",
            "this token cannot call identity commands",
        );
    }
    if let Err(err) = identity::require_open_tenant(&pool, tenant_id).await {
        return identity_failed(err);
    }
    let Ok(key) = idempotency_key(&headers) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "idempotency_key_required",
            "idempotency key is required",
        );
    };
    let parsed: GrantBody = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "validation_error",
                "request body is invalid",
            );
        }
    };
    let Ok(space_id) = Uuid::parse_str(parsed.space_id.trim()) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "space id must be a uuid",
        );
    };
    let Ok(user_id) = Uuid::parse_str(parsed.user_id.trim()) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "user id must be a uuid",
        );
    };
    match identity::member_exists(&pool, tenant_id, user_id).await {
        Ok(true) => {}
        Ok(false) => {
            return problem(StatusCode::NOT_FOUND, "not_found", "member was not found");
        }
        Err(err) => return identity_failed(err),
    }
    match crate::usecase::grant_member(
        &pool,
        &STORE,
        GrantCommand {
            idempotency_key: key,
            tenant_id,
            actor_id,
            space_id,
            user_id,
        },
    )
    .await
    {
        Ok(grant) => (StatusCode::CREATED, Json(grant_body(grant))).into_response(),
        Err(err) => access_failed(err),
    }
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/site-grants",
    tag = "access",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("Authorization" = String, Header, description = "Bearer session of a member who already has the site"),
        ("Idempotency-Key" = String, Header, description = "Same key and same body returns the first grant")
    ),
    request_body = SiteGrantBody,
    responses(
        (status = 201, description = "Site grant", body = SiteGrantResponse),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller cannot grant this site", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Member was not found in the tenant", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key already used for a different body", body = Problem, content_type = "application/problem+json")
    )
)]
async fn grant_site(
    State(pool): State<chassis::PgPool>,
    Path(tenant): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(token) = bearer(&headers) else {
        return problem(
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
            "bearer token is missing or no longer valid",
        );
    };
    let principal = match identity::authenticate(&pool, &token).await {
        Ok(principal) => principal,
        Err(err) => return identity_failed(err),
    };
    let Ok(tenant_id) = Uuid::parse_str(tenant.trim()) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "tenant id must be a uuid",
        );
    };
    let Some(actor_id) = member_of(&principal, tenant_id) else {
        return problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "the caller is not allowed to use this site",
        );
    };
    if !principal
        .credential
        .allows(identity::CommandScope::Identity)
    {
        return problem(
            StatusCode::FORBIDDEN,
            "insufficient_scope",
            "this token cannot call identity commands",
        );
    }
    if let Err(err) = identity::require_open_tenant(&pool, tenant_id).await {
        return identity_failed(err);
    }
    let Ok(key) = idempotency_key(&headers) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "idempotency_key_required",
            "idempotency key is required",
        );
    };
    let parsed: SiteGrantBody = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "validation_error",
                "request body is invalid",
            );
        }
    };
    let Ok(site_id) = Uuid::parse_str(parsed.site_id.trim()) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "site id must be a uuid",
        );
    };
    let Ok(user_id) = Uuid::parse_str(parsed.user_id.trim()) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "user id must be a uuid",
        );
    };
    match identity::member_exists(&pool, tenant_id, user_id).await {
        Ok(true) => {}
        Ok(false) => {
            return problem(StatusCode::NOT_FOUND, "not_found", "member was not found");
        }
        Err(err) => return identity_failed(err),
    }
    match crate::usecase::grant_site(
        &pool,
        &STORE,
        SiteGrantCommand {
            idempotency_key: key,
            tenant_id,
            actor_id,
            site_id,
            user_id,
        },
    )
    .await
    {
        Ok(grant) => (StatusCode::CREATED, Json(site_grant_body(grant))).into_response(),
        Err(err) => site_grant_failed(err),
    }
}

fn site_grant_body(grant: SiteGrant) -> SiteGrantResponse {
    SiteGrantResponse {
        grant_id: grant.grant_id,
        tenant_id: grant.tenant_id,
        site_id: grant.site_id,
        user_id: grant.user_id,
    }
}

fn site_grant_failed(err: crate::usecase::AccessError) -> Response {
    match err {
        crate::usecase::AccessError::Forbidden => problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "the caller is not allowed to use this site",
        ),
        other => access_failed(other),
    }
}

pub(super) fn member_of(principal: &identity::Principal, tenant_id: Uuid) -> Option<Uuid> {
    if principal.kind == identity::PrincipalKind::Member && principal.tenant_id == Some(tenant_id) {
        principal.user_id
    } else {
        None
    }
}

fn grant_body(grant: Grant) -> GrantResponse {
    GrantResponse {
        grant_id: grant.grant_id,
        tenant_id: grant.tenant_id,
        space_id: grant.space_id,
        user_id: grant.user_id,
    }
}

pub(super) fn idempotency_key(headers: &HeaderMap) -> Result<String, ()> {
    let value = headers.get("idempotency-key").ok_or(())?;
    let key = value.to_str().map_err(|_| ())?.trim();
    if key.is_empty() || key.len() > 200 || key.chars().any(|c| c.is_control()) {
        return Err(());
    }
    Ok(key.to_string())
}

pub(super) fn bearer(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = token.trim();
    if token.is_empty() {
        None
    } else {
        Some(token.to_string())
    }
}

pub(super) fn identity_failed(err: identity::SessionError) -> Response {
    match err {
        identity::SessionError::Unauthenticated => problem(
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
            "bearer token is missing or no longer valid",
        ),
        identity::SessionError::TenantFrozen => problem(
            StatusCode::FORBIDDEN,
            "tenant_frozen",
            "this tenant is frozen",
        ),
        identity::SessionError::Database(message) => {
            tracing::warn!(error = %message, "identity request failed");
            problem(
                StatusCode::INTERNAL_SERVER_ERROR,
                "database_error",
                "the database could not complete the request",
            )
        }
        _ => problem(
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
            "bearer token is missing or no longer valid",
        ),
    }
}

pub(super) fn access_failed(err: crate::usecase::AccessError) -> Response {
    match err {
        crate::usecase::AccessError::Forbidden => problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "the caller is not allowed to use this space",
        ),
        crate::usecase::AccessError::IdempotencyMismatch => problem(
            StatusCode::CONFLICT,
            "idempotency_fingerprint_mismatch",
            "idempotency key was already used with a different request",
        ),
        crate::usecase::AccessError::Database(message) => {
            tracing::warn!(error = %message, "access request failed");
            problem(
                StatusCode::INTERNAL_SERVER_ERROR,
                "database_error",
                "the database could not complete the request",
            )
        }
    }
}

pub(super) fn problem(status: StatusCode, code: &'static str, detail: &'static str) -> Response {
    let body = Problem {
        r#type: "about:blank",
        title: status.canonical_reason().unwrap_or("Error"),
        status: status.as_u16(),
        detail,
        code,
    };
    let mut response = (status, Json(body)).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("application/problem+json"),
    );
    response
}
