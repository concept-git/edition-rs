use axum::Extension;
use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::Objects;
use super::http::{STORE, idempotency_key, problem};
use super::pages::{addressed, page_failed, page_response, readable};
use crate::domain::Revision;
use crate::usecase::{ListRevisions, PageRevision, RestoreRevision};

pub(super) fn routes() -> Router<chassis::PgPool> {
    Router::new()
        .route(
            "/tenants/{tenant}/spaces/{space}/pages/{page}/revisions",
            get(list_revisions),
        )
        .route(
            "/tenants/{tenant}/spaces/{space}/pages/{page}/revisions/{revision}/restore",
            post(restore_revision),
        )
}

#[derive(Deserialize, ToSchema)]
pub(super) struct RestoreRevisionBody {
    revision: i64,
}

#[derive(Serialize, ToSchema)]
pub(super) struct RevisionResponse {
    revision: i64,
    format: String,
    content_hash: String,
    body: String,
}

#[utoipa::path(
    get,
    path = "/tenants/{tenant}/spaces/{space}/pages/{page}/revisions",
    tag = "authoring",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("page" = Uuid, Path, description = "Page id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space and kept by any page restriction")
    ),
    responses(
        (status = 200, description = "Historical revisions, oldest first", body = Vec<RevisionResponse>),
        (status = 401, description = "Missing or revoked bearer token", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no space grant, is left out of a page restriction, or is an operator", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 404, description = "Page was not found in this space", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 503, description = "Object storage is unavailable", body = crate::adapters::http::Problem, content_type = "application/problem+json")
    )
)]
pub(super) async fn list_revisions(
    State(pool): State<chassis::PgPool>,
    Extension(objects): Extension<Objects>,
    Path((tenant, space, page)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    let (tenant_id, _, space_id, page_id) =
        match readable(&pool, &headers, &tenant, &space, &page).await {
            Ok(ids) => ids,
            Err(response) => return response,
        };
    if let Err(response) = require_store(&objects).await {
        return response;
    }
    match crate::usecase::list_revisions(
        &pool,
        &STORE,
        &objects,
        ListRevisions {
            tenant_id,
            space_id,
            page_id,
        },
    )
    .await
    {
        Ok(revisions) => Json(
            revisions
                .into_iter()
                .map(revision_response)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(err) => page_failed(err),
    }
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/spaces/{space}/pages/{page}/revisions/{revision}/restore",
    tag = "authoring",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("page" = Uuid, Path, description = "Page id"),
        ("revision" = i64, Path, description = "Historical revision whose body becomes current"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Same key and same baseline returns the first restore")
    ),
    request_body = RestoreRevisionBody,
    responses(
        (status = 200, description = "Page now has that revision's body and a new revision number", body = super::pages::PageResponse),
        (status = 400, description = "Rejected input", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no grant, is an operator, or the tenant is frozen", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 404, description = "Page or historical revision was not found", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 409, description = "Stale baseline returns the current page, or the key was used for a different request", body = super::pages::PageProblem, content_type = "application/problem+json"),
        (status = 503, description = "Object storage is unavailable", body = crate::adapters::http::Problem, content_type = "application/problem+json")
    )
)]
pub(super) async fn restore_revision(
    State(pool): State<chassis::PgPool>,
    Extension(objects): Extension<Objects>,
    Path((tenant, space, page, revision)): Path<(String, String, String, String)>,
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
    let source = match revision_number(&revision) {
        Ok(source) => source,
        Err(response) => return response,
    };
    let parsed: RestoreRevisionBody = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "validation_error",
                "request body is invalid",
            );
        }
    };
    let base = match Revision::parse(parsed.revision) {
        Ok(base) => base,
        Err(detail) => return problem(StatusCode::BAD_REQUEST, "validation_error", detail),
    };
    if let Err(response) = require_store(&objects).await {
        return response;
    }
    match crate::usecase::restore_revision(
        &pool,
        &STORE,
        &objects,
        RestoreRevision {
            idempotency_key: key,
            tenant_id,
            space_id,
            page_id,
            base,
            source,
        },
    )
    .await
    {
        Ok(page) => Json(page_response(page)).into_response(),
        Err(err) => page_failed(err),
    }
}

fn revision_number(raw: &str) -> Result<Revision, Response> {
    let parsed = raw.trim().parse::<i64>().map_err(|_| {
        problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "revision is invalid",
        )
    })?;
    Revision::parse(parsed)
        .map_err(|detail| problem(StatusCode::BAD_REQUEST, "validation_error", detail))
}

async fn require_store(objects: &Objects) -> Result<(), Response> {
    if objects.ready().await {
        Ok(())
    } else {
        Err(problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "object_store_unavailable",
            "object storage did not answer",
        ))
    }
}

fn revision_response(revision: PageRevision) -> RevisionResponse {
    RevisionResponse {
        revision: revision.revision,
        format: revision.format,
        content_hash: revision.content_hash,
        body: revision.body,
    }
}
