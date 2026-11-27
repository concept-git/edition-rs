use std::time::Duration;

use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use super::PgStore;
use crate::domain::{SpaceKind, SpaceName};
use crate::usecase::{CreateSpace, ModifySpace, SPACE_CREATED, Space, SpaceCreated};

pub(super) const STORE: PgStore = PgStore;

pub fn routes() -> Router<chassis::PgPool> {
    Router::new()
        .route("/tenants/{tenant}/spaces", post(create_space))
        .route(
            "/tenants/{tenant}/spaces/{space}",
            get(read_space).patch(modify_space),
        )
        .merge(super::pages::routes())
        .merge(super::path::routes())
        .merge(super::revisions::routes())
        .merge(super::toc::routes())
        .merge(super::grouping::routes())
}

pub fn openapi_json() -> String {
    let mut spec = ApiDoc::openapi();
    spec.merge(super::toc::openapi());
    spec.merge(super::grouping::openapi());
    spec.merge(super::path::openapi());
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
        title = "Authoring",
        version = "0.1.0",
        description = "Create a space, save its pages, restore a historical revision, and arrange its table of contents."
    ),
    paths(
        create_space,
        read_space,
        modify_space,
        super::pages::create_page,
        super::pages::read_page,
        super::pages::save_page,
        super::pages::discard_page,
        super::pages::restore_page,
        super::revisions::list_revisions,
        super::revisions::restore_revision
    ),
    components(schemas(
        CreateSpaceBody,
        ModifySpaceBody,
        SpaceBody,
        Problem,
        super::pages::CreatePageBody,
        super::pages::SavePageBody,
        super::pages::PageResponse,
        super::pages::PageProblem,
        super::revisions::RestoreRevisionBody,
        super::revisions::RevisionResponse
    )),
    tags((name = "authoring", description = "Spaces, pages, revisions, and the table of contents"))
)]
struct ApiDoc;

#[derive(Deserialize, ToSchema)]
struct CreateSpaceBody {
    name: String,
    kind: String,
}

#[derive(Deserialize, ToSchema)]
struct ModifySpaceBody {
    name: String,
}

#[derive(Serialize, ToSchema)]
struct SpaceBody {
    space_id: Uuid,
    tenant_id: Uuid,
    name: String,
    kind: String,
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
    path = "/tenants/{tenant}/spaces",
    tag = "authoring",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("Authorization" = String, Header, description = "Bearer session of a tenant member"),
        ("Idempotency-Key" = String, Header, description = "Same key and same body returns the first space")
    ),
    request_body = CreateSpaceBody,
    responses(
        (status = 201, description = "Space the caller can read", body = SpaceBody),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller cannot create a space here", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key already used for a different body", body = Problem, content_type = "application/problem+json")
    )
)]
async fn create_space(
    State(pool): State<chassis::PgPool>,
    Path(tenant): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (tenant_id, user_id) = match caller(&pool, &headers, &tenant).await {
        Ok(caller) => caller,
        Err(response) => return response,
    };
    if let Err(response) = open_tenant(&pool, tenant_id).await {
        return response;
    }
    let key = match idempotency_key(&headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    let parsed: CreateSpaceBody = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "validation_error",
                "request body is invalid",
            );
        }
    };
    let name = match SpaceName::parse(&parsed.name) {
        Ok(name) => name,
        Err(detail) => return problem(StatusCode::BAD_REQUEST, "validation_error", detail),
    };
    let kind = match SpaceKind::parse(&parsed.kind) {
        Ok(kind) => kind,
        Err(detail) => return problem(StatusCode::BAD_REQUEST, "validation_error", detail),
    };
    let space = match crate::usecase::create_space(
        &pool,
        &STORE,
        CreateSpace {
            idempotency_key: key,
            tenant_id,
            user_id,
            name,
            kind,
        },
    )
    .await
    {
        Ok(space) => space,
        Err(err) => return authoring_failed(err),
    };
    if let Err(response) = ensure_creator_grant(&pool, tenant_id, space.space_id, user_id).await {
        return response;
    }
    (StatusCode::CREATED, Json(space_body(space))).into_response()
}

#[utoipa::path(
    get,
    path = "/tenants/{tenant}/spaces/{space}",
    tag = "authoring",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space")
    ),
    responses(
        (status = 200, description = "Space", body = SpaceBody),
        (status = 401, description = "Missing or revoked bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no grant, or is an operator", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Space was not found in this tenant", body = Problem, content_type = "application/problem+json")
    )
)]
async fn read_space(
    State(pool): State<chassis::PgPool>,
    Path((tenant, space)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let (tenant_id, user_id) = match caller(&pool, &headers, &tenant).await {
        Ok(caller) => caller,
        Err(response) => return response,
    };
    let Ok(space_id) = Uuid::parse_str(space.trim()) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "space id must be a uuid",
        );
    };
    let space = match load_granted(&pool, tenant_id, user_id, space_id).await {
        Ok(space) => space,
        Err(response) => return response,
    };
    Json(space_body(space)).into_response()
}

#[utoipa::path(
    patch,
    path = "/tenants/{tenant}/spaces/{space}",
    tag = "authoring",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Same key and same body returns the first rename")
    ),
    request_body = ModifySpaceBody,
    responses(
        (status = 200, description = "Renamed space", body = SpaceBody),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no grant, or is an operator", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Space was not found in this tenant", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key already used for a different body", body = Problem, content_type = "application/problem+json")
    )
)]
async fn modify_space(
    State(pool): State<chassis::PgPool>,
    Path((tenant, space)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (tenant_id, user_id) = match caller(&pool, &headers, &tenant).await {
        Ok(caller) => caller,
        Err(response) => return response,
    };
    if let Err(response) = open_tenant(&pool, tenant_id).await {
        return response;
    }
    let key = match idempotency_key(&headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    let Ok(space_id) = Uuid::parse_str(space.trim()) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "space id must be a uuid",
        );
    };
    if let Err(response) = load_granted(&pool, tenant_id, user_id, space_id).await {
        return response;
    }
    let parsed: ModifySpaceBody = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "validation_error",
                "request body is invalid",
            );
        }
    };
    let name = match SpaceName::parse(&parsed.name) {
        Ok(name) => name,
        Err(detail) => return problem(StatusCode::BAD_REQUEST, "validation_error", detail),
    };
    match crate::usecase::modify_space(
        &pool,
        &STORE,
        ModifySpace {
            idempotency_key: key,
            tenant_id,
            space_id,
            name,
        },
    )
    .await
    {
        Ok(space) => Json(space_body(space)).into_response(),
        Err(err) => authoring_failed(err),
    }
}

pub(super) struct TenantCaller {
    pub tenant_id: Uuid,
    pub principal: identity::Principal,
}

pub(super) async fn authenticate_tenant(
    pool: &chassis::PgPool,
    headers: &HeaderMap,
    tenant: &str,
) -> Result<TenantCaller, Response> {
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
    if principal.kind != identity::PrincipalKind::Member || principal.tenant_id != Some(tenant_id) {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "the caller is not allowed to use this space",
        ));
    }
    Ok(TenantCaller {
        tenant_id,
        principal,
    })
}

pub(super) fn api_subject(tenant_id: Uuid, pinned: Uuid) -> access::Subject {
    access::Subject {
        kind: access::SubjectKind::Api,
        tenant_id: Some(tenant_id),
        user_id: None,
        space_id: Some(pinned),
    }
}

pub(super) fn api_denied(err: identity::ApiDenial, detail: &'static str) -> Response {
    match err {
        identity::ApiDenial::OtherSpace => problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "the caller is not allowed to use this space",
        ),
        identity::ApiDenial::MissingScope => problem(StatusCode::FORBIDDEN, "scope_denied", detail),
    }
}

pub(super) async fn caller(
    pool: &chassis::PgPool,
    headers: &HeaderMap,
    tenant: &str,
) -> Result<(Uuid, Uuid), Response> {
    let caller = authenticate_tenant(pool, headers, tenant).await?;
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
    Ok((caller.tenant_id, user_id))
}

pub(super) async fn load_granted(
    pool: &chassis::PgPool,
    tenant_id: Uuid,
    user_id: Uuid,
    space_id: Uuid,
) -> Result<Space, Response> {
    let space = match crate::usecase::read_space(pool, &STORE, tenant_id, space_id).await {
        Ok(space) => space,
        Err(err) => return Err(authoring_failed(err)),
    };
    let subject = access::Subject {
        kind: access::SubjectKind::Member,
        tenant_id: Some(tenant_id),
        user_id: Some(user_id),
        space_id: None,
    };
    match access::authorize_space(pool, subject, tenant_id, space_id).await {
        Ok(()) => Ok(space),
        Err(err) => Err(access_failed(err)),
    }
}

async fn ensure_creator_grant(
    pool: &chassis::PgPool,
    tenant_id: Uuid,
    space_id: Uuid,
    user_id: Uuid,
) -> Result<(), Response> {
    for _ in 0..8 {
        let claimed = chassis::claim(pool, tenant_id, Duration::from_secs(30))
            .await
            .map_err(|err| {
                tracing::warn!(error = %err, "outbox claim failed");
                database_problem()
            })?;
        let Some(claimed) = claimed else {
            break;
        };
        if claimed.topic != SPACE_CREATED {
            break;
        }
        let fact: SpaceCreated = serde_json::from_slice(&claimed.payload).map_err(|err| {
            tracing::warn!(error = %err, "space.created payload was not readable");
            database_problem()
        })?;
        access::record_member_grant(pool, fact.tenant_id, fact.space_id, fact.user_id)
            .await
            .map_err(access_failed)?;
        let finished = chassis::finish(pool, tenant_id, claimed.id, claimed.token)
            .await
            .map_err(|err| {
                tracing::warn!(error = %err, "outbox finish failed");
                database_problem()
            })?;
        if !finished {
            return Err(database_problem());
        }
        if fact.space_id == space_id {
            return Ok(());
        }
    }
    access::record_member_grant(pool, tenant_id, space_id, user_id)
        .await
        .map_err(access_failed)
}

fn space_body(space: Space) -> SpaceBody {
    SpaceBody {
        space_id: space.space_id,
        tenant_id: space.tenant_id,
        name: space.name,
        kind: space.kind,
    }
}

pub(super) fn idempotency_key(headers: &HeaderMap) -> Result<String, Response> {
    let Some(value) = headers.get("idempotency-key") else {
        return Err(problem(
            StatusCode::BAD_REQUEST,
            "idempotency_key_required",
            "idempotency key is required",
        ));
    };
    let Ok(key) = value.to_str() else {
        return Err(problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "idempotency key is invalid",
        ));
    };
    let key = key.trim();
    if key.is_empty() {
        return Err(problem(
            StatusCode::BAD_REQUEST,
            "idempotency_key_required",
            "idempotency key is required",
        ));
    }
    if key.len() > 200 || key.chars().any(|c| c.is_control()) {
        return Err(problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "idempotency key is invalid",
        ));
    }
    Ok(key.to_string())
}

fn bearer(headers: &HeaderMap) -> Option<String> {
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

pub(super) fn authoring_failed(err: crate::usecase::AuthoringError) -> Response {
    match err {
        crate::usecase::AuthoringError::NotFound => {
            problem(StatusCode::NOT_FOUND, "not_found", "space was not found")
        }
        crate::usecase::AuthoringError::IdempotencyMismatch => problem(
            StatusCode::CONFLICT,
            "idempotency_fingerprint_mismatch",
            "idempotency key was already used with a different request",
        ),
        crate::usecase::AuthoringError::Database(message) => {
            tracing::warn!(error = %message, "authoring request failed");
            database_problem()
        }
        other => super::pages::page_failed(other),
    }
}

pub(super) fn access_failed(err: access::AccessError) -> Response {
    match err {
        access::AccessError::Forbidden => problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "the caller is not allowed to use this space",
        ),
        access::AccessError::IdempotencyMismatch => problem(
            StatusCode::CONFLICT,
            "idempotency_fingerprint_mismatch",
            "idempotency key was already used with a different request",
        ),
        access::AccessError::Database(message) => {
            tracing::warn!(error = %message, "access request failed");
            database_problem()
        }
    }
}

pub(super) async fn open_tenant(pool: &chassis::PgPool, tenant_id: Uuid) -> Result<(), Response> {
    identity::require_open_tenant(pool, tenant_id)
        .await
        .map_err(identity_failed)
}

fn identity_failed(err: identity::SessionError) -> Response {
    match err {
        identity::SessionError::TenantFrozen => problem(
            StatusCode::FORBIDDEN,
            "tenant_frozen",
            "this tenant is frozen",
        ),
        identity::SessionError::Database(message) => {
            tracing::warn!(error = %message, "identity request failed");
            database_problem()
        }
        _ => problem(
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
            "bearer token is missing or no longer valid",
        ),
    }
}

pub(super) fn database_problem() -> Response {
    problem(
        StatusCode::INTERNAL_SERVER_ERROR,
        "database_error",
        "the database could not complete the request",
    )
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
