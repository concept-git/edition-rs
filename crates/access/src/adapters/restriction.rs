use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::put;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::PgStore;
use super::http::{access_failed, bearer, idempotency_key, identity_failed, member_of, problem};
use crate::usecase::{ClearPageRestriction, PageRestriction, RestrictPage};

const STORE: PgStore = PgStore;

pub(super) fn routes() -> Router<chassis::PgPool> {
    Router::new().route(
        "/tenants/{tenant}/spaces/{space}/pages/{page}/restriction",
        put(restrict_page).delete(clear_page_restriction),
    )
}

#[derive(Deserialize, ToSchema)]
pub(super) struct RestrictionBody {
    user_ids: Vec<String>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct RestrictionResponse {
    tenant_id: Uuid,
    space_id: Uuid,
    page_id: Uuid,
    user_ids: Vec<Uuid>,
}

#[utoipa::path(
    put,
    path = "/tenants/{tenant}/spaces/{space}/pages/{page}/restriction",
    tag = "access",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("page" = Uuid, Path, description = "Page id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Same key and same members returns the first restriction")
    ),
    request_body = RestrictionBody,
    responses(
        (status = 200, description = "Members who keep read access, still inside the space grant", body = RestrictionResponse),
        (status = 400, description = "Rejected input", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no grant on this space, or the token lacks the identity scope", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 404, description = "A named member was not found in the tenant", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key already used for a different body", body = super::http::Problem, content_type = "application/problem+json")
    )
)]
pub(super) async fn restrict_page(
    State(pool): State<chassis::PgPool>,
    Path((tenant, space, page)): Path<(String, String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (tenant_id, actor_id, space_id, page_id) =
        match writer(&pool, &headers, &tenant, &space, &page).await {
            Ok(ids) => ids,
            Err(response) => return response,
        };
    let key = match require_key(&headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    let parsed: RestrictionBody = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "validation_error",
                "request body is invalid",
            );
        }
    };
    let user_ids = match named_members(&parsed.user_ids) {
        Ok(user_ids) => user_ids,
        Err(response) => return response,
    };
    if let Err(response) = members_exist(&pool, tenant_id, &user_ids).await {
        return response;
    }
    match crate::usecase::restrict_page(
        &pool,
        &STORE,
        RestrictPage {
            idempotency_key: key,
            tenant_id,
            actor_id,
            space_id,
            page_id,
            user_ids,
        },
    )
    .await
    {
        Ok(restriction) => Json(restriction_body(restriction)).into_response(),
        Err(err) => access_failed(err),
    }
}

#[utoipa::path(
    delete,
    path = "/tenants/{tenant}/spaces/{space}/pages/{page}/restriction",
    tag = "access",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("page" = Uuid, Path, description = "Page id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Same key returns the first removal")
    ),
    responses(
        (status = 200, description = "Space grant covers the page again", body = RestrictionResponse),
        (status = 400, description = "Rejected input", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no grant on this space, or the token lacks the identity scope", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key already used for a different body", body = super::http::Problem, content_type = "application/problem+json")
    )
)]
pub(super) async fn clear_page_restriction(
    State(pool): State<chassis::PgPool>,
    Path((tenant, space, page)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    let (tenant_id, actor_id, space_id, page_id) =
        match writer(&pool, &headers, &tenant, &space, &page).await {
            Ok(ids) => ids,
            Err(response) => return response,
        };
    let key = match require_key(&headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    match crate::usecase::clear_page_restriction(
        &pool,
        &STORE,
        ClearPageRestriction {
            idempotency_key: key,
            tenant_id,
            actor_id,
            space_id,
            page_id,
        },
    )
    .await
    {
        Ok(restriction) => Json(restriction_body(restriction)).into_response(),
        Err(err) => access_failed(err),
    }
}

async fn writer(
    pool: &chassis::PgPool,
    headers: &HeaderMap,
    tenant: &str,
    space: &str,
    page: &str,
) -> Result<(Uuid, Uuid, Uuid, Uuid), Response> {
    let Some(token) = bearer(headers) else {
        return Err(problem(
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
            "bearer token is missing or no longer valid",
        ));
    };
    let principal = match identity::authenticate(pool, &token).await {
        Ok(principal) => principal,
        Err(err) => return Err(identity_failed(err)),
    };
    let Ok(tenant_id) = Uuid::parse_str(tenant.trim()) else {
        return Err(problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "tenant id must be a uuid",
        ));
    };
    let Some(actor_id) = member_of(&principal, tenant_id) else {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "the caller is not allowed to use this space",
        ));
    };
    if !principal
        .credential
        .allows(identity::CommandScope::Identity)
    {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "insufficient_scope",
            "this token cannot call identity commands",
        ));
    }
    if let Err(err) = identity::require_open_tenant(pool, tenant_id).await {
        return Err(identity_failed(err));
    }
    let space_id = parse_id(space, "space id must be a uuid")?;
    let page_id = parse_id(page, "page id must be a uuid")?;
    Ok((tenant_id, actor_id, space_id, page_id))
}

fn named_members(raw_ids: &[String]) -> Result<Vec<Uuid>, Response> {
    let mut user_ids = Vec::new();
    for raw in raw_ids {
        let Ok(user_id) = Uuid::parse_str(raw.trim()) else {
            return Err(problem(
                StatusCode::BAD_REQUEST,
                "validation_error",
                "user id must be a uuid",
            ));
        };
        if !user_ids.contains(&user_id) {
            user_ids.push(user_id);
        }
    }
    if user_ids.is_empty() {
        return Err(problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "page restriction needs at least one member",
        ));
    }
    Ok(user_ids)
}

async fn members_exist(
    pool: &chassis::PgPool,
    tenant_id: Uuid,
    user_ids: &[Uuid],
) -> Result<(), Response> {
    for user_id in user_ids {
        match identity::member_exists(pool, tenant_id, *user_id).await {
            Ok(true) => {}
            Ok(false) => {
                return Err(problem(
                    StatusCode::NOT_FOUND,
                    "not_found",
                    "member was not found",
                ));
            }
            Err(err) => return Err(identity_failed(err)),
        }
    }
    Ok(())
}

fn require_key(headers: &HeaderMap) -> Result<String, Response> {
    match idempotency_key(headers) {
        Ok(key) => Ok(key),
        Err(()) => Err(problem(
            StatusCode::BAD_REQUEST,
            "idempotency_key_required",
            "idempotency key is required",
        )),
    }
}

fn parse_id(raw: &str, detail: &'static str) -> Result<Uuid, Response> {
    Uuid::parse_str(raw.trim())
        .map_err(|_| problem(StatusCode::BAD_REQUEST, "validation_error", detail))
}

fn restriction_body(restriction: PageRestriction) -> RestrictionResponse {
    RestrictionResponse {
        tenant_id: restriction.tenant_id,
        space_id: restriction.space_id,
        page_id: restriction.page_id,
        user_ids: restriction.user_ids,
    }
}
