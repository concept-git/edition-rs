use axum::Extension;
use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::Objects;
use super::http::{
    STORE, access_failed, api_denied, api_subject, authenticate_tenant, authoring_failed, caller,
    database_problem, idempotency_key, load_granted, open_tenant, problem,
};
use crate::domain::{PageBody, PageFormat, PagePath, Revision};
use crate::follow::PageSaveHook;
use crate::usecase::{
    AuthoringError, CreatePage, DiscardPage, Page, ReadPage, RestorePage, SavePage,
};

const PAGE_HTTP_LIMIT: usize = PageBody::MAX_BYTES + 64 * 1024;

pub(super) fn routes() -> Router<chassis::PgPool> {
    Router::new()
        .route("/tenants/{tenant}/spaces/{space}/pages", post(create_page))
        .route(
            "/tenants/{tenant}/spaces/{space}/pages/{page}",
            get(read_page).put(save_page),
        )
        .route(
            "/tenants/{tenant}/spaces/{space}/pages/{page}/discard",
            post(discard_page),
        )
        .route(
            "/tenants/{tenant}/spaces/{space}/pages/{page}/restore",
            post(restore_page),
        )
        .layer(DefaultBodyLimit::max(PAGE_HTTP_LIMIT))
}

#[derive(Deserialize, ToSchema)]
pub(super) struct CreatePageBody {
    path: String,
    format: String,
    body: String,
}

#[derive(Deserialize, ToSchema)]
pub(super) struct SavePageBody {
    revision: i64,
    format: String,
    body: String,
}

#[derive(Serialize, ToSchema)]
pub(super) struct PageResponse {
    page_id: Uuid,
    tenant_id: Uuid,
    space_id: Uuid,
    path: String,
    format: String,
    revision: i64,
    body: String,
    content_hash: String,
    trashed: bool,
}

#[derive(Serialize, ToSchema)]
pub(super) struct PageProblem {
    #[serde(rename = "type")]
    r#type: &'static str,
    title: &'static str,
    status: u16,
    detail: &'static str,
    code: &'static str,
    page: PageResponse,
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/spaces/{space}/pages",
    tag = "authoring",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Same key and same body returns the first page")
    ),
    request_body = CreatePageBody,
    responses(
        (status = 201, description = "Created page", body = PageResponse),
        (status = 400, description = "Rejected input", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no grant, is an operator, or the tenant is frozen", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 404, description = "Space was not found in this tenant", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 409, description = "Path is taken, or the key was used for a different body", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 413, description = "Body is larger than 2MiB", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 503, description = "Object storage is unavailable", body = crate::adapters::http::Problem, content_type = "application/problem+json")
    )
)]
pub(super) async fn create_page(
    State(pool): State<chassis::PgPool>,
    Extension(objects): Extension<Objects>,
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
    let parsed: CreatePageBody = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "validation_error",
                "request body is invalid",
            );
        }
    };
    let path = match PagePath::parse(&parsed.path) {
        Ok(path) => path,
        Err(detail) => return problem(StatusCode::BAD_REQUEST, "validation_error", detail),
    };
    let format = match PageFormat::parse(&parsed.format) {
        Ok(format) => format,
        Err(detail) => return problem(StatusCode::BAD_REQUEST, "validation_error", detail),
    };
    let page_body = match page_body(&parsed.body) {
        Ok(page_body) => page_body,
        Err(response) => return response,
    };
    if let Err(response) = require_store(&objects).await {
        return response;
    }
    match create_page_usecase(
        &pool,
        &objects,
        CreatePage {
            idempotency_key: key,
            tenant_id,
            space_id,
            path,
            format,
            body: page_body,
        },
    )
    .await
    {
        Ok(page) => (StatusCode::CREATED, Json(page_response(page))).into_response(),
        Err(err) => page_failed(err),
    }
}

#[utoipa::path(
    get,
    path = "/tenants/{tenant}/spaces/{space}/pages/{page}",
    tag = "authoring",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("page" = Uuid, Path, description = "Page id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space and kept by any page restriction")
    ),
    responses(
        (status = 200, description = "Page", body = PageResponse),
        (status = 401, description = "Missing or revoked bearer token", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no space grant, is left out of a page restriction, or is an operator", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 404, description = "Page was not found in this space", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 503, description = "Object storage is unavailable", body = crate::adapters::http::Problem, content_type = "application/problem+json")
    )
)]
pub(super) async fn read_page(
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
    match crate::usecase::read_page(
        &pool,
        &STORE,
        &objects,
        ReadPage {
            tenant_id,
            space_id,
            page_id,
        },
    )
    .await
    {
        Ok(page) => Json(page_response(page)).into_response(),
        Err(err) => page_failed(err),
    }
}

#[utoipa::path(
    put,
    path = "/tenants/{tenant}/spaces/{space}/pages/{page}",
    tag = "authoring",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("page" = Uuid, Path, description = "Page id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Same key and same body returns the first save")
    ),
    request_body = SavePageBody,
    responses(
        (status = 200, description = "Saved page", body = PageResponse),
        (status = 400, description = "Rejected input", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no grant, is an operator, or the tenant is frozen", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 404, description = "Page was not found in this space", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 409, description = "Stale revision returns the current page, the page is in the trash, or the key was used for a different body", body = PageProblem, content_type = "application/problem+json"),
        (status = 413, description = "Body is larger than 2MiB", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 503, description = "Object storage is unavailable", body = crate::adapters::http::Problem, content_type = "application/problem+json")
    )
)]
pub(super) async fn save_page(
    State(pool): State<chassis::PgPool>,
    Extension(objects): Extension<Objects>,
    Extension(hook): Extension<PageSaveHook>,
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
    let parsed: SavePageBody = match serde_json::from_slice(&body) {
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
    let format = match PageFormat::parse(&parsed.format) {
        Ok(format) => format,
        Err(detail) => return problem(StatusCode::BAD_REQUEST, "validation_error", detail),
    };
    let page_body = match page_body(&parsed.body) {
        Ok(page_body) => page_body,
        Err(response) => return response,
    };
    if let Err(response) = require_store(&objects).await {
        return response;
    }
    match crate::usecase::save_page(
        &pool,
        &STORE,
        &objects,
        SavePage {
            idempotency_key: key,
            tenant_id,
            space_id,
            page_id,
            revision,
            format,
            body: page_body,
        },
    )
    .await
    {
        Ok(saved) => {
            // Authoring has committed. A later promotion uses its own transaction.
            if saved.fresh {
                hook.run(&pool, tenant_id, space_id).await;
            }
            Json(page_response(saved.page)).into_response()
        }
        Err(err) => page_failed(err),
    }
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/spaces/{space}/pages/{page}/discard",
    tag = "authoring",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("page" = Uuid, Path, description = "Page id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Same key returns the first discard")
    ),
    responses(
        (status = 200, description = "Page is in the trash", body = PageResponse),
        (status = 401, description = "Missing or revoked bearer token", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no grant, is an operator, or the tenant is frozen", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 404, description = "Page was not found in this space", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key was used for a different request", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 503, description = "Object storage is unavailable", body = crate::adapters::http::Problem, content_type = "application/problem+json")
    )
)]
pub(super) async fn discard_page(
    State(pool): State<chassis::PgPool>,
    Extension(objects): Extension<Objects>,
    Path((tenant, space, page)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    life(&pool, &objects, &headers, &tenant, &space, &page, true).await
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/spaces/{space}/pages/{page}/restore",
    tag = "authoring",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("page" = Uuid, Path, description = "Page id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Same key returns the first restore")
    ),
    responses(
        (status = 200, description = "Page is editable again", body = PageResponse),
        (status = 401, description = "Missing or revoked bearer token", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no grant, is an operator, or the tenant is frozen", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 404, description = "Page was not found in this space", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key was used for a different request", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 503, description = "Object storage is unavailable", body = crate::adapters::http::Problem, content_type = "application/problem+json")
    )
)]
pub(super) async fn restore_page(
    State(pool): State<chassis::PgPool>,
    Extension(objects): Extension<Objects>,
    Path((tenant, space, page)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    life(&pool, &objects, &headers, &tenant, &space, &page, false).await
}

async fn life(
    pool: &chassis::PgPool,
    objects: &Objects,
    headers: &HeaderMap,
    tenant: &str,
    space: &str,
    page: &str,
    discard: bool,
) -> Response {
    let (tenant_id, _, space_id, page_id) =
        match addressed(pool, headers, tenant, space, page, true).await {
            Ok(ids) => ids,
            Err(response) => return response,
        };
    let key = match idempotency_key(headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    if let Err(response) = require_store(objects).await {
        return response;
    }
    let result = if discard {
        crate::usecase::discard_page(
            pool,
            &STORE,
            objects,
            DiscardPage {
                idempotency_key: key,
                tenant_id,
                space_id,
                page_id,
            },
        )
        .await
    } else {
        crate::usecase::restore_page(
            pool,
            &STORE,
            objects,
            RestorePage {
                idempotency_key: key,
                tenant_id,
                space_id,
                page_id,
            },
        )
        .await
    };
    match result {
        Ok(page) => Json(page_response(page)).into_response(),
        Err(err) => page_failed(err),
    }
}

async fn create_page_usecase(
    pool: &chassis::PgPool,
    objects: &Objects,
    cmd: CreatePage,
) -> Result<Page, AuthoringError> {
    crate::usecase::create_page(pool, &STORE, objects, cmd).await
}

async fn granted(
    pool: &chassis::PgPool,
    headers: &HeaderMap,
    tenant: &str,
    space: &str,
) -> Result<(Uuid, Uuid, Uuid), Response> {
    let (tenant_id, user_id) = caller(pool, headers, tenant).await?;
    let space_id = parse_id(space, "space id must be a uuid")?;
    load_granted(pool, tenant_id, user_id, space_id).await?;
    Ok((tenant_id, user_id, space_id))
}

pub(super) async fn readable(
    pool: &chassis::PgPool,
    headers: &HeaderMap,
    tenant: &str,
    space: &str,
    page: &str,
) -> Result<(Uuid, Uuid, Uuid, Uuid), Response> {
    let caller = authenticate_tenant(pool, headers, tenant).await?;
    let space_id = parse_id(space, "space id must be a uuid")?;
    let page_id = parse_id(page, "page id must be a uuid")?;
    if let Some(pinned) = caller.principal.api_space() {
        match crate::usecase::read_space(pool, &STORE, caller.tenant_id, space_id).await {
            Ok(_) => {}
            Err(err) => return Err(authoring_failed(err)),
        }
        let subject = api_subject(caller.tenant_id, pinned);
        if let Err(err) =
            access::authorize_page(pool, subject, caller.tenant_id, space_id, page_id).await
        {
            return Err(match err {
                access::AccessError::Forbidden => problem(
                    StatusCode::FORBIDDEN,
                    "forbidden",
                    "the caller is not allowed to read this page",
                ),
                other => access_failed(other),
            });
        }
        if let Err(err) = caller.principal.permit_read(space_id) {
            return Err(api_denied(err, "this token cannot read this page"));
        }
        return Ok((caller.tenant_id, pinned, space_id, page_id));
    }
    if !caller
        .principal
        .allows_command(identity::CommandScope::Content)
    {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "scope_denied",
            "this token cannot call content commands",
        ));
    }
    let Some(user_id) = caller.principal.user_id else {
        return Err(problem(
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
            "bearer token is missing or no longer valid",
        ));
    };
    match crate::usecase::read_space(pool, &STORE, caller.tenant_id, space_id).await {
        Ok(_) => {}
        Err(err) => return Err(authoring_failed(err)),
    }
    let subject = access::Subject {
        kind: access::SubjectKind::Member,
        tenant_id: Some(caller.tenant_id),
        user_id: Some(user_id),
        space_id: None,
    };
    match access::authorize_page(pool, subject, caller.tenant_id, space_id, page_id).await {
        Ok(()) => Ok((caller.tenant_id, user_id, space_id, page_id)),
        Err(access::AccessError::Forbidden) => Err(problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "the caller is not allowed to read this page",
        )),
        Err(err) => Err(access_failed(err)),
    }
}

pub(super) async fn addressed(
    pool: &chassis::PgPool,
    headers: &HeaderMap,
    tenant: &str,
    space: &str,
    page: &str,
    write: bool,
) -> Result<(Uuid, Uuid, Uuid, Uuid), Response> {
    let caller = authenticate_tenant(pool, headers, tenant).await?;
    let space_id = parse_id(space, "space id must be a uuid")?;
    if let Some(pinned) = caller.principal.api_space() {
        load_space(pool, caller.tenant_id, space_id).await?;
        let subject = api_subject(caller.tenant_id, pinned);
        access::authorize_space(pool, subject, caller.tenant_id, space_id)
            .await
            .map_err(access_failed)?;
        caller
            .principal
            .permit_write(space_id)
            .map_err(|err| api_denied(err, "this token cannot change this page"))?;
        if write {
            open_tenant(pool, caller.tenant_id).await?;
        }
        let page_id = parse_id(page, "page id must be a uuid")?;
        return Ok((caller.tenant_id, pinned, space_id, page_id));
    }
    if !caller
        .principal
        .allows_command(identity::CommandScope::Content)
    {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "scope_denied",
            "this token cannot call content commands",
        ));
    }
    let Some(user_id) = caller.principal.user_id else {
        return Err(problem(
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
            "bearer token is missing or no longer valid",
        ));
    };
    load_granted(pool, caller.tenant_id, user_id, space_id).await?;
    if write {
        open_tenant(pool, caller.tenant_id).await?;
    }
    let page_id = parse_id(page, "page id must be a uuid")?;
    Ok((caller.tenant_id, user_id, space_id, page_id))
}

async fn load_space(
    pool: &chassis::PgPool,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<(), Response> {
    match crate::usecase::read_space(pool, &STORE, tenant_id, space_id).await {
        Ok(_) => Ok(()),
        Err(err) => Err(authoring_failed(err)),
    }
}

fn parse_id(raw: &str, detail: &'static str) -> Result<Uuid, Response> {
    Uuid::parse_str(raw.trim())
        .map_err(|_| problem(StatusCode::BAD_REQUEST, "validation_error", detail))
}

fn page_body(raw: &str) -> Result<PageBody, Response> {
    match PageBody::parse(raw) {
        Ok(body) => Ok(body),
        Err("page body is larger than 2MiB") => Err(problem(
            StatusCode::PAYLOAD_TOO_LARGE,
            "body_too_large",
            "page body is larger than 2MiB",
        )),
        Err(detail) => Err(problem(StatusCode::BAD_REQUEST, "validation_error", detail)),
    }
}

pub(super) async fn require_store(objects: &Objects) -> Result<(), Response> {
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

pub(super) fn page_response(page: Page) -> PageResponse {
    PageResponse {
        page_id: page.page_id,
        tenant_id: page.tenant_id,
        space_id: page.space_id,
        path: page.path,
        format: page.format,
        revision: page.revision,
        body: page.body,
        content_hash: page.content_hash,
        trashed: page.trashed,
    }
}

pub(super) fn page_failed(err: AuthoringError) -> Response {
    match err {
        AuthoringError::NotFound => {
            problem(StatusCode::NOT_FOUND, "not_found", "page was not found")
        }
        AuthoringError::IdempotencyMismatch => problem(
            StatusCode::CONFLICT,
            "idempotency_fingerprint_mismatch",
            "idempotency key was already used with a different request",
        ),
        AuthoringError::RevisionConflict(page) => page_problem(
            StatusCode::CONFLICT,
            "revision_conflict",
            "the page was changed by someone else",
            page,
        ),
        AuthoringError::Trashed(page) => page_problem(
            StatusCode::CONFLICT,
            "page_trashed",
            "the page is in the trash",
            page,
        ),
        AuthoringError::PathTaken => problem(
            StatusCode::CONFLICT,
            "path_taken",
            "a page already uses this path",
        ),
        AuthoringError::RevisionNotFound => problem(
            StatusCode::NOT_FOUND,
            "revision_not_found",
            "revision was not found",
        ),
        AuthoringError::ObjectStore(message) => {
            tracing::warn!(error = %message, "object store request failed");
            problem(
                StatusCode::SERVICE_UNAVAILABLE,
                "object_store_unavailable",
                "object storage did not answer",
            )
        }
        AuthoringError::Database(message) => {
            tracing::warn!(error = %message, "authoring request failed");
            database_problem()
        }
    }
}

fn page_problem(
    status: StatusCode,
    code: &'static str,
    detail: &'static str,
    page: Page,
) -> Response {
    let body = PageProblem {
        r#type: "about:blank",
        title: status.canonical_reason().unwrap_or("Error"),
        status: status.as_u16(),
        detail,
        code,
        page: page_response(page),
    };
    let mut response = (status, Json(body)).into_response();
    response.headers_mut().insert(
        axum::http::header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static("application/problem+json"),
    );
    response
}
