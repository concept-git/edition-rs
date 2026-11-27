use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Extension, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use super::postgres::PgStore;
use crate::after::AfterCurrentHook;
use crate::usecase::{
    BuildRelease, Discarded, PageView, ReleaseCommand, ReleaseError, ReleaseView, TocView,
};

const STORE: PgStore = PgStore;

pub fn routes() -> Router<chassis::PgPool> {
    Router::new()
        .route(
            "/tenants/{tenant}/spaces/{space}/releases",
            get(list_releases).post(build_release),
        )
        .route(
            "/tenants/{tenant}/spaces/{space}/releases/{release}",
            get(read_release).put(rewrite_release),
        )
        .route(
            "/tenants/{tenant}/spaces/{space}/releases/{release}/promote",
            post(promote_release),
        )
        .route(
            "/tenants/{tenant}/spaces/{space}/releases/{release}/rollback",
            post(rollback_release),
        )
        .route(
            "/tenants/{tenant}/spaces/{space}/releases/{release}/discard",
            post(discard_release),
        )
}

pub(super) fn openapi() -> utoipa::openapi::OpenApi {
    let mut spec = ApiDoc::openapi();
    spec.info.description = Some(
        "Build an immutable release, promote it, roll it back, or discard it. Import a bundle into a synced space and export a space as that same bundle."
            .into(),
    );
    spec
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Release",
        version = "0.1.0",
        description = "Build an immutable release, promote it, roll it back, or discard it."
    ),
    paths(
        list_releases,
        build_release,
        read_release,
        rewrite_release,
        promote_release,
        rollback_release,
        discard_release
    ),
    components(schemas(
        BuildBody,
        ReleaseBody,
        ReleasePage,
        ReleaseToc,
        ReleaseList,
        RewriteBody,
        RewritePage,
        RewriteToc,
        DiscardBody,
        Problem
    )),
    tags((name = "release", description = "Immutable releases"))
)]
struct ApiDoc;

#[derive(Deserialize, ToSchema)]
struct BuildBody {}

#[derive(Serialize, ToSchema)]
struct ReleaseList {
    releases: Vec<ReleaseBody>,
}

#[derive(Serialize, ToSchema)]
struct ReleaseBody {
    release_id: Uuid,
    tenant_id: Uuid,
    space_id: Uuid,
    sequence: i64,
    current: bool,
    pages: Vec<ReleasePage>,
    toc: Vec<ReleaseToc>,
}

#[derive(Serialize, ToSchema)]
struct ReleasePage {
    page_id: Uuid,
    path: String,
    format: String,
    revision: i64,
    content_hash: String,
    trashed: bool,
}

#[derive(Serialize, ToSchema)]
struct ReleaseToc {
    page_id: Uuid,
    #[schema(no_recursion)]
    children: Vec<ReleaseToc>,
}

#[derive(Deserialize, ToSchema)]
struct RewriteBody {
    pages: Vec<RewritePage>,
    toc: Vec<RewriteToc>,
}

#[derive(Deserialize, ToSchema)]
struct RewritePage {
    page_id: Uuid,
    path: String,
    format: String,
    revision: i64,
    content_hash: String,
    trashed: bool,
}

#[derive(Deserialize, ToSchema)]
struct RewriteToc {
    page_id: Uuid,
    #[schema(no_recursion)]
    children: Vec<RewriteToc>,
}

#[derive(Serialize, ToSchema)]
struct DiscardBody {
    release_id: Uuid,
    space_id: Uuid,
    discarded: bool,
}

#[derive(Serialize, ToSchema)]
struct Problem {
    #[serde(rename = "type")]
    r#type: &'static str,
    title: &'static str,
    status: u16,
    detail: &'static str,
    code: &'static str,
}

#[derive(Serialize, ToSchema)]
pub(super) struct DriftConflict {
    #[serde(rename = "type")]
    r#type: &'static str,
    title: &'static str,
    status: u16,
    detail: &'static str,
    code: &'static str,
    drift_id: Uuid,
}

#[utoipa::path(
    get,
    path = "/tenants/{tenant}/spaces/{space}/releases",
    tag = "release",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space")
    ),
    responses(
        (status = 200, description = "Retained releases", body = ReleaseList),
        (status = 401, description = "Missing bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller cannot use this space", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Space was not found", body = Problem, content_type = "application/problem+json")
    )
)]
async fn list_releases(
    State(pool): State<chassis::PgPool>,
    Path((tenant, space)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let (tenant_id, space_id) = match prepare(&pool, &headers, &tenant, &space, false).await {
        Ok(ids) => ids,
        Err(response) => return response,
    };
    match crate::usecase::list_releases(&pool, &STORE, tenant_id, space_id).await {
        Ok(releases) => Json(ReleaseList {
            releases: releases.into_iter().map(release_body).collect(),
        })
        .into_response(),
        Err(err) => failed(err),
    }
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/spaces/{space}/releases",
    tag = "release",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Same key and same committed snapshot returns the first release")
    ),
    request_body = BuildBody,
    responses(
        (status = 201, description = "Release copied from the committed space", body = ReleaseBody),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller cannot use this space, or the tenant is frozen", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Space was not found", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key already used for a different snapshot", body = Problem, content_type = "application/problem+json")
    )
)]
async fn build_release(
    State(pool): State<chassis::PgPool>,
    Path((tenant, space)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (tenant_id, space_id) = match prepare(&pool, &headers, &tenant, &space, true).await {
        Ok(ids) => ids,
        Err(response) => return response,
    };
    let key = match idempotency_key(&headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    if let Err(response) = plain_build_body(&body) {
        return response;
    }
    let snapshot = match authoring::read_committed(&pool, tenant_id, space_id).await {
        Ok(snapshot) => snapshot,
        Err(err) => return read_failed(err),
    };
    match crate::usecase::build_release(
        &pool,
        &STORE,
        &snapshot,
        BuildRelease {
            idempotency_key: key,
            tenant_id,
            space_id,
        },
    )
    .await
    {
        Ok(release) => (StatusCode::CREATED, Json(release_body(release))).into_response(),
        Err(err) => failed(err),
    }
}

#[utoipa::path(
    get,
    path = "/tenants/{tenant}/spaces/{space}/releases/{release}",
    tag = "release",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("release" = Uuid, Path, description = "Release id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space")
    ),
    responses(
        (status = 200, description = "Retained release", body = ReleaseBody),
        (status = 401, description = "Missing bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller cannot use this space", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Space or release was not found", body = Problem, content_type = "application/problem+json")
    )
)]
async fn read_release(
    State(pool): State<chassis::PgPool>,
    Path((tenant, space, release)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    let caller = match addressed(&pool, &headers, &tenant, &space, &release, false).await {
        Ok(caller) => caller,
        Err(response) => return response,
    };
    match crate::usecase::read_release(
        &pool,
        &STORE,
        caller.tenant_id,
        caller.space_id,
        caller.release_id,
    )
    .await
    {
        Ok(release) => Json(release_body(release)).into_response(),
        Err(err) => failed(err),
    }
}

#[utoipa::path(
    put,
    path = "/tenants/{tenant}/spaces/{space}/releases/{release}",
    tag = "release",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("release" = Uuid, Path, description = "Release id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Required for the write")
    ),
    request_body = RewriteBody,
    responses(
        (status = 409, description = "A built release cannot be changed", body = Problem, content_type = "application/problem+json"),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller cannot use this space, or the tenant is frozen", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Space or release was not found", body = Problem, content_type = "application/problem+json")
    )
)]
async fn rewrite_release(
    State(pool): State<chassis::PgPool>,
    Path((tenant, space, release)): Path<(String, String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let caller = match addressed(&pool, &headers, &tenant, &space, &release, true).await {
        Ok(caller) => caller,
        Err(response) => return response,
    };
    if let Err(response) = idempotency_key(&headers) {
        return response;
    }
    let parsed: RewriteBody = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "validation_error",
                "request body is invalid",
            );
        }
    };
    match crate::usecase::reject_rewrite(
        &pool,
        &STORE,
        caller.tenant_id,
        caller.space_id,
        caller.release_id,
        parsed.pages.into_iter().map(page_view).collect(),
        map_toc(parsed.toc),
    )
    .await
    {
        Ok(()) => failed(ReleaseError::Immutable),
        Err(err) => failed(err),
    }
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/spaces/{space}/releases/{release}/promote",
    tag = "release",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("release" = Uuid, Path, description = "Release id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Same key returns the first promotion")
    ),
    responses(
        (status = 200, description = "Release is the space's only current version", body = ReleaseBody),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller cannot use this space, or the tenant is frozen", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Space or release was not found", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key already used for a different request", body = Problem, content_type = "application/problem+json")
    )
)]
async fn promote_release(
    State(pool): State<chassis::PgPool>,
    Extension(after): Extension<AfterCurrentHook>,
    Path((tenant, space, release)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    pointer(&pool, &after, &headers, &tenant, &space, &release, true).await
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/spaces/{space}/releases/{release}/rollback",
    tag = "release",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("release" = Uuid, Path, description = "Release id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Same key returns the first rollback")
    ),
    responses(
        (status = 200, description = "Current pointer moved to the older release", body = ReleaseBody),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller cannot use this space, or the tenant is frozen", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Space or release was not found", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Release is not older, or the key was reused", body = Problem, content_type = "application/problem+json")
    )
)]
async fn rollback_release(
    State(pool): State<chassis::PgPool>,
    Extension(after): Extension<AfterCurrentHook>,
    Path((tenant, space, release)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    pointer(&pool, &after, &headers, &tenant, &space, &release, false).await
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/spaces/{space}/releases/{release}/discard",
    tag = "release",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("release" = Uuid, Path, description = "Release id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Same key returns the first discard")
    ),
    responses(
        (status = 200, description = "Release was discarded", body = DiscardBody),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller cannot use this space, or the tenant is frozen", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Space or release was not found", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Current release cannot be discarded, or the key was reused", body = Problem, content_type = "application/problem+json")
    )
)]
async fn discard_release(
    State(pool): State<chassis::PgPool>,
    Path((tenant, space, release)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    let caller = match addressed(&pool, &headers, &tenant, &space, &release, true).await {
        Ok(caller) => caller,
        Err(response) => return response,
    };
    let key = match idempotency_key(&headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    match crate::usecase::discard_release(&pool, &STORE, command(&caller, key)).await {
        Ok(discarded) => Json(discard_body(discarded)).into_response(),
        Err(err) => failed(err),
    }
}

async fn pointer(
    pool: &chassis::PgPool,
    after: &AfterCurrentHook,
    headers: &HeaderMap,
    tenant: &str,
    space: &str,
    release: &str,
    promote: bool,
) -> Response {
    let caller = match addressed(pool, headers, tenant, space, release, true).await {
        Ok(caller) => caller,
        Err(response) => return response,
    };
    let key = match idempotency_key(headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    let cmd = command(&caller, key);
    let result = if promote {
        crate::usecase::promote_release(pool, &STORE, cmd).await
    } else {
        crate::usecase::rollback_release(pool, &STORE, cmd).await
    };
    match result {
        Ok(release) => {
            if let Err(err) = after.run(pool, release.tenant_id, release.space_id).await {
                return projection_problem(err);
            }
            Json(release_body(release)).into_response()
        }
        Err(err) => failed(err),
    }
}

struct Caller {
    tenant_id: Uuid,
    space_id: Uuid,
    release_id: Uuid,
}

async fn addressed(
    pool: &chassis::PgPool,
    headers: &HeaderMap,
    tenant: &str,
    space: &str,
    release: &str,
    write: bool,
) -> Result<Caller, Response> {
    let (tenant_id, space_id) = prepare(pool, headers, tenant, space, write).await?;
    let release_id = parse_id(release, "release id must be a uuid")?;
    Ok(Caller {
        tenant_id,
        space_id,
        release_id,
    })
}

pub(super) async fn prepare(
    pool: &chassis::PgPool,
    headers: &HeaderMap,
    tenant: &str,
    space: &str,
    write: bool,
) -> Result<(Uuid, Uuid), Response> {
    let (tenant_id, principal) = principal(pool, headers, tenant).await?;
    let space_id = parse_id(space, "space id must be a uuid")?;
    match authoring::load_space(pool, tenant_id, space_id).await {
        Ok(_) => {}
        Err(err) => return Err(read_failed(err)),
    }
    if let Some(pinned) = principal.api_space() {
        let subject = access::Subject {
            kind: access::SubjectKind::Api,
            tenant_id: Some(tenant_id),
            user_id: None,
            space_id: Some(pinned),
        };
        if let Err(err) = access::authorize_space(pool, subject, tenant_id, space_id).await {
            return Err(access_failed(err));
        }
        if let Err(err) = principal.permit_publish(space_id) {
            return Err(match err {
                identity::ApiDenial::OtherSpace => problem(
                    StatusCode::FORBIDDEN,
                    "forbidden",
                    "the caller is not allowed to use this space",
                ),
                identity::ApiDenial::MissingScope => problem(
                    StatusCode::FORBIDDEN,
                    "scope_denied",
                    "this token cannot publish this space",
                ),
            });
        }
        if write {
            open_tenant(pool, tenant_id).await?;
        }
        return Ok((tenant_id, space_id));
    }
    let Some(user_id) = principal.user_id else {
        return Err(problem(
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
            "bearer token is missing or no longer valid",
        ));
    };
    let subject = access::Subject {
        kind: access::SubjectKind::Member,
        tenant_id: Some(tenant_id),
        user_id: Some(user_id),
        space_id: None,
    };
    if let Err(err) = access::authorize_space(pool, subject, tenant_id, space_id).await {
        return Err(access_failed(err));
    }
    if write {
        open_tenant(pool, tenant_id).await?;
    }
    Ok((tenant_id, space_id))
}

fn command(caller: &Caller, key: String) -> ReleaseCommand {
    ReleaseCommand {
        idempotency_key: key,
        tenant_id: caller.tenant_id,
        space_id: caller.space_id,
        release_id: caller.release_id,
    }
}

fn plain_build_body(bytes: &[u8]) -> Result<(), Response> {
    if bytes.is_empty() {
        return Ok(());
    }
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| {
        problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "request body is invalid",
        )
    })?;
    if value.get("pages").is_some() || value.get("toc").is_some() {
        return Err(problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "release content is copied from the committed space",
        ));
    }
    if !value.is_object() {
        return Err(problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "request body is invalid",
        ));
    }
    Ok(())
}

fn page_view(page: RewritePage) -> PageView {
    PageView {
        page_id: page.page_id,
        path: page.path,
        format: page.format,
        revision: page.revision,
        content_hash: page.content_hash,
        trashed: page.trashed,
    }
}

fn map_toc(nodes: Vec<RewriteToc>) -> Vec<TocView> {
    nodes
        .into_iter()
        .map(|node| TocView {
            page_id: node.page_id,
            children: map_toc(node.children),
        })
        .collect()
}

fn release_body(view: ReleaseView) -> ReleaseBody {
    ReleaseBody {
        release_id: view.release_id,
        tenant_id: view.tenant_id,
        space_id: view.space_id,
        sequence: view.sequence,
        current: view.current,
        pages: view
            .pages
            .into_iter()
            .map(|page| ReleasePage {
                page_id: page.page_id,
                path: page.path,
                format: page.format,
                revision: page.revision,
                content_hash: page.content_hash,
                trashed: page.trashed,
            })
            .collect(),
        toc: view.toc.into_iter().map(toc_body).collect(),
    }
}

fn toc_body(node: TocView) -> ReleaseToc {
    ReleaseToc {
        page_id: node.page_id,
        children: node.children.into_iter().map(toc_body).collect(),
    }
}

fn discard_body(discarded: Discarded) -> DiscardBody {
    DiscardBody {
        release_id: discarded.release_id,
        space_id: discarded.space_id,
        discarded: true,
    }
}

async fn principal(
    pool: &chassis::PgPool,
    headers: &HeaderMap,
    tenant: &str,
) -> Result<(Uuid, identity::Principal), Response> {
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
    Ok((tenant_id, principal))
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

pub(super) fn parse_id(raw: &str, detail: &'static str) -> Result<Uuid, Response> {
    Uuid::parse_str(raw.trim())
        .map_err(|_| problem(StatusCode::BAD_REQUEST, "validation_error", detail))
}

async fn open_tenant(pool: &chassis::PgPool, tenant_id: Uuid) -> Result<(), Response> {
    identity::require_open_tenant(pool, tenant_id)
        .await
        .map_err(identity_failed)
}

fn read_failed(err: authoring::ReadError) -> Response {
    match err {
        authoring::ReadError::NotFound => {
            problem(StatusCode::NOT_FOUND, "not_found", "space was not found")
        }
        authoring::ReadError::Unavailable(message) => {
            tracing::warn!(error = %message, "authoring read failed");
            database_problem()
        }
    }
}

fn access_failed(err: access::AccessError) -> Response {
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

pub(super) fn failed(err: ReleaseError) -> Response {
    match err {
        ReleaseError::NotFound => {
            problem(StatusCode::NOT_FOUND, "not_found", "release was not found")
        }
        ReleaseError::NotOlder => problem(
            StatusCode::CONFLICT,
            "release_not_older",
            "rollback points at an older retained release",
        ),
        ReleaseError::Current => problem(
            StatusCode::CONFLICT,
            "release_is_current",
            "the current release cannot be discarded",
        ),
        ReleaseError::Immutable => problem(
            StatusCode::CONFLICT,
            "release_immutable",
            "a built release cannot be changed",
        ),
        ReleaseError::Invalid(detail) => {
            problem(StatusCode::BAD_REQUEST, "validation_error", detail)
        }
        ReleaseError::IdempotencyMismatch => problem(
            StatusCode::CONFLICT,
            "idempotency_fingerprint_mismatch",
            "idempotency key was already used with a different request",
        ),
        ReleaseError::ImportRejected => problem(
            StatusCode::CONFLICT,
            "import_rejected",
            "an authored space does not accept a bundle",
        ),
        ReleaseError::BundleIncomplete => problem(
            StatusCode::BAD_REQUEST,
            "bundle_incomplete",
            "bundle content is not in object storage",
        ),
        ReleaseError::ObjectStore(message) => {
            tracing::warn!(error = %message, "object store request failed");
            problem(
                StatusCode::SERVICE_UNAVAILABLE,
                "object_store_unavailable",
                "object storage did not answer",
            )
        }
        ReleaseError::Database(message) => {
            tracing::warn!(error = %message, "release request failed");
            database_problem()
        }
        ReleaseError::DriftUnconfirmed(drift_id) => drift_conflict(drift_id),
        ReleaseError::DriftNotSeen => problem(
            StatusCode::CONFLICT,
            "drift_not_seen",
            "confirmation does not cover the drift that was seen",
        ),
    }
}

pub(super) fn drift_conflict(drift_id: Uuid) -> Response {
    let body = DriftConflict {
        r#type: "about:blank",
        title: StatusCode::CONFLICT
            .canonical_reason()
            .unwrap_or("Conflict"),
        status: StatusCode::CONFLICT.as_u16(),
        detail: "a hotfix drifted from the last import",
        code: "drift_unconfirmed",
        drift_id,
    };
    let mut response = (StatusCode::CONFLICT, Json(body)).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("application/problem+json"),
    );
    response
}

fn projection_problem(err: crate::after::AfterCurrentError) -> Response {
    problem(StatusCode::INTERNAL_SERVER_ERROR, err.code, err.detail)
}

fn database_problem() -> Response {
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
