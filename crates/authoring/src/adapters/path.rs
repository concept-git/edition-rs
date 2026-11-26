use axum::Extension;
use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::put;
use serde::Deserialize;
use utoipa::{OpenApi, ToSchema};

use super::Objects;
use super::http::{STORE, idempotency_key, problem};
use super::pages::{addressed, page_failed, page_response, require_store};
use crate::domain::{PagePath, Revision};
use crate::usecase::{ChangePath, change_path};

pub(super) fn routes() -> Router<chassis::PgPool> {
    Router::new().route(
        "/tenants/{tenant}/spaces/{space}/pages/{page}/path",
        put(change_path_route),
    )
}

pub(super) fn openapi() -> utoipa::openapi::OpenApi {
    PathDoc::openapi()
}

#[derive(OpenApi)]
#[openapi(paths(change_path_route), components(schemas(ChangePathBody)))]
struct PathDoc;

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct ChangePathBody {
    revision: i64,
    path: String,
}

#[utoipa::path(
    put,
    path = "/tenants/{tenant}/spaces/{space}/pages/{page}/path",
    tag = "authoring",
    params(
        ("tenant" = uuid::Uuid, Path, description = "Tenant id"),
        ("space" = uuid::Uuid, Path, description = "Space id"),
        ("page" = uuid::Uuid, Path, description = "Page id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Same key and same path returns the first move")
    ),
    request_body = ChangePathBody,
    responses(
        (status = 200, description = "Page now uses the new path", body = super::pages::PageResponse),
        (status = 400, description = "Rejected input", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no space grant, is an operator, or the tenant is frozen", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 404, description = "Page was not found in this space", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 409, description = "Stale revision, the page is in the trash, the path is taken, or the key was reused", body = super::pages::PageProblem, content_type = "application/problem+json"),
        (status = 503, description = "Object storage is unavailable", body = super::http::Problem, content_type = "application/problem+json")
    )
)]
async fn change_path_route(
    State(pool): State<chassis::PgPool>,
    Extension(objects): Extension<Objects>,
    Path((tenant, space, page)): Path<(String, String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (tenant_id, _, space_id, page_id) =
        match addressed(&pool, &headers, &tenant, &space, &page, true).await {
            Ok(ids) => ids,
            Err(response) => return response,
        };
    let key = match idempotency_key(&headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    let parsed: ChangePathBody = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "validation_error",
                "request body is invalid",
            );
        }
    };
    let revision = match Revision::parse(parsed.revision) {
        Ok(revision) => revision,
        Err(detail) => return problem(StatusCode::BAD_REQUEST, "validation_error", detail),
    };
    let path = match PagePath::parse(&parsed.path) {
        Ok(path) => path,
        Err(detail) => return problem(StatusCode::BAD_REQUEST, "validation_error", detail),
    };
    if let Err(response) = require_store(&objects).await {
        return response;
    }
    match change_path(
        &pool,
        &STORE,
        &STORE,
        &objects,
        ChangePath {
            idempotency_key: key,
            tenant_id,
            space_id,
            page_id,
            revision,
            path,
        },
    )
    .await
    {
        Ok(page) => Json(page_response(page)).into_response(),
        Err(err) => page_failed(err),
    }
}
