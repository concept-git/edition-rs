use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use super::http::{
    STORE, caller, database_problem, idempotency_key, load_granted, open_tenant, problem,
};
use crate::usecase::{ReplaceToc, Toc, TocError, TocNode, read_toc, replace_toc};

pub(super) fn routes() -> Router<chassis::PgPool> {
    Router::new().route(
        "/tenants/{tenant}/spaces/{space}/toc",
        get(read_toc_route).put(replace_toc_route),
    )
}

pub(super) fn openapi() -> utoipa::openapi::OpenApi {
    TocDoc::openapi()
}

#[derive(OpenApi)]
#[openapi(
    paths(read_toc_route, replace_toc_route),
    components(schemas(TocBody, TocEntryBody, TocResponse))
)]
struct TocDoc;

#[derive(Deserialize, ToSchema)]
pub(super) struct TocBody {
    nodes: Vec<TocEntryBody>,
}

#[derive(Deserialize, Serialize, ToSchema)]
pub(super) struct TocEntryBody {
    page_id: Uuid,
    #[serde(default)]
    #[schema(no_recursion)]
    children: Vec<TocEntryBody>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct TocResponse {
    space_id: Uuid,
    nodes: Vec<TocEntryBody>,
}

#[utoipa::path(
    put,
    path = "/tenants/{tenant}/spaces/{space}/toc",
    tag = "authoring",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Same key and same tree returns the first placement")
    ),
    request_body = TocBody,
    responses(
        (status = 200, description = "Table of contents for this space", body = TocResponse),
        (status = 400, description = "The tree is deeper than 7, a page is outside the space, or the body is invalid", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no grant, is an operator, or the tenant is frozen", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 404, description = "Space was not found in this tenant", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key already used for a different tree", body = super::http::Problem, content_type = "application/problem+json")
    )
)]
async fn replace_toc_route(
    State(pool): State<chassis::PgPool>,
    Path((tenant, space)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (tenant_id, _, space_id) = match granted(&pool, &headers, &tenant, &space).await {
        Ok(ids) => ids,
        Err(response) => return response,
    };
    let key = match idempotency_key(&headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    if let Err(response) = open_tenant(&pool, tenant_id).await {
        return response;
    }
    let parsed: TocBody = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "validation_error",
                "request body is invalid",
            );
        }
    };
    match replace_toc(
        &pool,
        &STORE,
        ReplaceToc {
            idempotency_key: key,
            tenant_id,
            space_id,
            nodes: nodes_from(parsed.nodes),
        },
    )
    .await
    {
        Ok(toc) => Json(response_from(toc)).into_response(),
        Err(err) => toc_failed(err),
    }
}

#[utoipa::path(
    get,
    path = "/tenants/{tenant}/spaces/{space}/toc",
    tag = "authoring",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space")
    ),
    responses(
        (status = 200, description = "Table of contents for this space", body = TocResponse),
        (status = 401, description = "Missing or revoked bearer token", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no grant, or is an operator", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 404, description = "Space was not found in this tenant", body = super::http::Problem, content_type = "application/problem+json")
    )
)]
async fn read_toc_route(
    State(pool): State<chassis::PgPool>,
    Path((tenant, space)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let (tenant_id, _, space_id) = match granted(&pool, &headers, &tenant, &space).await {
        Ok(ids) => ids,
        Err(response) => return response,
    };
    match read_toc(&pool, &STORE, tenant_id, space_id).await {
        Ok(toc) => Json(response_from(toc)).into_response(),
        Err(err) => toc_failed(err),
    }
}

async fn granted(
    pool: &chassis::PgPool,
    headers: &HeaderMap,
    tenant: &str,
    space: &str,
) -> Result<(Uuid, Uuid, Uuid), Response> {
    let (tenant_id, user_id) = caller(pool, headers, tenant).await?;
    let space_id = Uuid::parse_str(space.trim()).map_err(|_| {
        problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "space id must be a uuid",
        )
    })?;
    load_granted(pool, tenant_id, user_id, space_id).await?;
    Ok((tenant_id, user_id, space_id))
}

fn nodes_from(entries: Vec<TocEntryBody>) -> Vec<TocNode> {
    entries
        .into_iter()
        .map(|entry| TocNode {
            page_id: entry.page_id,
            children: nodes_from(entry.children),
        })
        .collect()
}

fn response_from(toc: Toc) -> TocResponse {
    TocResponse {
        space_id: toc.space_id,
        nodes: entries_from(toc.nodes),
    }
}

fn entries_from(nodes: Vec<TocNode>) -> Vec<TocEntryBody> {
    nodes
        .into_iter()
        .map(|node| TocEntryBody {
            page_id: node.page_id,
            children: entries_from(node.children),
        })
        .collect()
}

fn toc_failed(err: TocError) -> Response {
    match err {
        TocError::TooDeep => problem(
            StatusCode::BAD_REQUEST,
            "toc_too_deep",
            "table of contents is deeper than 7",
        ),
        TocError::PageNotInSpace => problem(
            StatusCode::BAD_REQUEST,
            "page_not_in_space",
            "a toc entry page must belong to this space",
        ),
        TocError::IdempotencyMismatch => problem(
            StatusCode::CONFLICT,
            "idempotency_fingerprint_mismatch",
            "idempotency key was already used with a different request",
        ),
        TocError::Database(message) => {
            tracing::warn!(error = %message, "authoring request failed");
            database_problem()
        }
    }
}
