use std::time::Duration;

use axum::Extension;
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

use super::mount_http::__path_remove_mount;
use super::postgres::PgStore;
use crate::usecase::{
    CreateSite, DeliveryError, Mount, MountSpace, PageBytes, ReaderPage, ReaderSite, SITE_CREATED,
    Site, SiteCreated,
};

const STORE: PgStore = PgStore;

pub fn routes() -> Router<chassis::PgPool> {
    Router::new()
        .route("/tenants/{tenant}/sites", post(create_site))
        .route("/tenants/{tenant}/sites/{site}/mounts", post(mount_space))
        .merge(super::mount_http::routes())
        .route("/auth/session", post(open_session))
        .route("/api/content/site", get(read_site))
        .route("/api/content/pages/{*path}", get(read_page))
        .merge(super::search_http::routes())
}

pub(super) fn openapi() -> utoipa::openapi::OpenApi {
    let mut spec = ApiDoc::openapi();
    spec.merge(super::search_http::openapi());
    spec.info.license = None;
    spec
}

struct ReleasedBytes(authoring::Objects);

impl PageBytes for ReleasedBytes {
    async fn read(&self, hash: &str) -> Result<Vec<u8>, DeliveryError> {
        self.0
            .read_bytes(hash)
            .await
            .map_err(DeliveryError::ObjectStore)
    }
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Delivery",
        version = "0.1.0",
        description = "Create a private site, mount spaces, attach a custom domain, and let a granted reader see each space's current release."
    ),
    paths(create_site, mount_space, remove_mount, open_session, read_site, read_page),
    components(schemas(
        CreateSiteBody,
        SiteBody,
        MountBody,
        MountResponse,
        SessionBody,
        SessionResponse,
        ReaderSiteBody,
        ListedPageBody,
        ReaderPageBody,
        Problem
    )),
    tags(
        (name = "delivery", description = "Sites and mounts"),
        (name = "reader", description = "Reading a site by its hostname")
    )
)]
struct ApiDoc;

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct CreateSiteBody {
    slug: String,
}

#[derive(Serialize, ToSchema)]
struct SiteBody {
    site_id: Uuid,
    tenant_id: Uuid,
    slug: String,
    hostname: String,
    visibility: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct MountBody {
    #[schema(format = Uuid)]
    space_id: String,
}

#[derive(Serialize, ToSchema)]
struct MountResponse {
    mount_id: Uuid,
    tenant_id: Uuid,
    site_id: Uuid,
    space_id: Uuid,
    slug: String,
}

#[derive(Deserialize, ToSchema)]
struct SessionBody {
    email: String,
    password: String,
}

#[derive(Serialize, ToSchema)]
struct SessionResponse {
    token: String,
    token_type: &'static str,
}

#[derive(Serialize, ToSchema)]
struct ListedPageBody {
    path: String,
    format: String,
    revision: i64,
}

#[derive(Serialize, ToSchema)]
struct ReaderSiteBody {
    site_id: Uuid,
    tenant_id: Uuid,
    slug: String,
    hostname: String,
    visibility: String,
    pages: Vec<ListedPageBody>,
}

#[derive(Serialize, ToSchema)]
struct ReaderPageBody {
    path: String,
    format: String,
    revision: i64,
    body: String,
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
    path = "/tenants/{tenant}/sites",
    tag = "delivery",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("Authorization" = String, Header, description = "Bearer session of a tenant member"),
        ("Idempotency-Key" = String, Header, description = "Same key and same slug returns the first site")
    ),
    request_body = CreateSiteBody,
    responses(
        (status = 201, description = "Private site with a platform hostname", body = SiteBody),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller cannot create a site, or the tenant is frozen", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Slug is taken, or the key was reused", body = Problem, content_type = "application/problem+json")
    )
)]
async fn create_site(
    State(pool): State<chassis::PgPool>,
    Path(tenant): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (tenant_id, user_id) = match manager(&pool, &headers, &tenant).await {
        Ok(ids) => ids,
        Err(response) => return response,
    };
    let key = match idempotency_key(&headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    let parsed: CreateSiteBody = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "validation_error",
                "request body is invalid",
            );
        }
    };
    match crate::usecase::create_site(
        &pool,
        &STORE,
        CreateSite {
            idempotency_key: key,
            tenant_id,
            user_id,
            slug: parsed.slug,
        },
    )
    .await
    {
        Ok(site) => {
            if let Err(response) =
                ensure_creator_grant(&pool, tenant_id, site.site_id, user_id).await
            {
                return response;
            }
            (StatusCode::CREATED, Json(site_body(site))).into_response()
        }
        Err(err) => failed(err, "site was not found"),
    }
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/sites/{site}/mounts",
    tag = "delivery",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("site" = Uuid, Path, description = "Site id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted the site and the space"),
        ("Idempotency-Key" = String, Header, description = "Same key and same space returns the first mount")
    ),
    request_body = MountBody,
    responses(
        (status = 201, description = "The space is mounted on this site", body = MountResponse),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller cannot mount this space", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Site or space was not found", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "This space is already mounted, page paths are prefixes, or the key was reused", body = Problem, content_type = "application/problem+json")
    )
)]
async fn mount_space(
    State(pool): State<chassis::PgPool>,
    Path((tenant, site)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (tenant_id, user_id) = match manager(&pool, &headers, &tenant).await {
        Ok(ids) => ids,
        Err(response) => return response,
    };
    let Ok(site_id) = Uuid::parse_str(site.trim()) else {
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
    let parsed: MountBody = match serde_json::from_slice(&body) {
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
    match crate::usecase::mount_space(
        &pool,
        &STORE,
        MountSpace {
            idempotency_key: key,
            tenant_id,
            actor_id: user_id,
            site_id,
            space_id,
        },
    )
    .await
    {
        Ok(mount) => (StatusCode::CREATED, Json(mount_body(mount))).into_response(),
        Err(err) => failed(err, "site or space was not found"),
    }
}

#[utoipa::path(
    post,
    path = "/auth/session",
    tag = "reader",
    params(("Host" = String, Header, description = "Platform hostname of the private site")),
    request_body = SessionBody,
    responses(
        (status = 200, description = "Reader session", body = SessionResponse),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Email or password is wrong", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no site grant, or the tenant is frozen", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Host is not a site", body = Problem, content_type = "application/problem+json")
    )
)]
async fn open_session(
    State(pool): State<chassis::PgPool>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(host) = host_header(&headers) else {
        return problem(
            StatusCode::NOT_FOUND,
            "site_not_found",
            "site was not found",
        );
    };
    let parsed: SessionBody = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "validation_error",
                "request body is invalid",
            );
        }
    };
    match crate::usecase::open_reader_session(&pool, &STORE, &host, &parsed.email, &parsed.password)
        .await
    {
        Ok(token) => Json(SessionResponse {
            token,
            token_type: "Bearer",
        })
        .into_response(),
        Err(err) => failed(err, "site was not found"),
    }
}

#[utoipa::path(
    get,
    path = "/api/content/site",
    tag = "reader",
    params(
        ("Host" = String, Header, description = "Platform hostname of the private site"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this site")
    ),
    responses(
        (status = 200, description = "Site and the pages in its current release", body = ReaderSiteBody),
        (status = 401, description = "Missing bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no site grant", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Host is not a site", body = Problem, content_type = "application/problem+json")
    )
)]
async fn read_site(State(pool): State<chassis::PgPool>, headers: HeaderMap) -> Response {
    let (subject, host) = match reader(&pool, &headers).await {
        Ok(ready) => ready,
        Err(response) => return response,
    };
    match crate::usecase::read_site(&pool, &STORE, subject, &host).await {
        Ok(site) => Json(reader_site(site)).into_response(),
        Err(err) => failed(err, "page was not found"),
    }
}

#[utoipa::path(
    get,
    path = "/api/content/pages/{path}",
    tag = "reader",
    params(
        ("path" = String, Path, description = "Page path owned by the mounted space"),
        ("Host" = String, Header, description = "Platform hostname of the private site"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this site")
    ),
    responses(
        (status = 200, description = "Page from the current release", body = ReaderPageBody),
        (status = 301, description = "Published page now lives at the Location path"),
        (status = 401, description = "Missing bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no site grant", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Page is not in the current release, or the host is not a site", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "Object storage is unavailable", body = Problem, content_type = "application/problem+json")
    )
)]
async fn read_page(
    State(pool): State<chassis::PgPool>,
    Extension(objects): Extension<authoring::Objects>,
    Path(path): Path<String>,
    headers: HeaderMap,
) -> Response {
    let (subject, host) = match reader(&pool, &headers).await {
        Ok(ready) => ready,
        Err(response) => return response,
    };
    match crate::usecase::read_page(
        &pool,
        &STORE,
        &STORE,
        &ReleasedBytes(objects),
        subject,
        &host,
        &path,
    )
    .await
    {
        Ok(crate::usecase::Served::Page(page)) => Json(reader_page(page)).into_response(),
        Ok(crate::usecase::Served::Moved { to_path }) => super::redirect_http::moved(&to_path),
        Err(err) => failed(err, "page was not found"),
    }
}

pub(super) async fn manager(
    pool: &chassis::PgPool,
    headers: &HeaderMap,
    tenant: &str,
) -> Result<(Uuid, Uuid), Response> {
    let Some(token) = bearer(headers) else {
        return Err(problem(
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
            "bearer token is missing or no longer valid",
        ));
    };
    let principal = identity::authenticate(pool, &token)
        .await
        .map_err(identity_failed)?;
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
            "the caller is not allowed to use this site",
        ));
    }
    if !principal
        .credential
        .allows(identity::CommandScope::Delivery)
    {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "insufficient_scope",
            "this token cannot call delivery commands",
        ));
    }
    identity::require_open_tenant(pool, tenant_id)
        .await
        .map_err(identity_failed)?;
    let Some(user_id) = principal.user_id else {
        return Err(problem(
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
            "bearer token is missing or no longer valid",
        ));
    };
    Ok((tenant_id, user_id))
}

pub(crate) async fn reader(
    pool: &chassis::PgPool,
    headers: &HeaderMap,
) -> Result<(access::Subject, String), Response> {
    let Some(token) = bearer(headers) else {
        return Err(problem(
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
            "bearer token is missing or no longer valid",
        ));
    };
    let principal = identity::authenticate(pool, &token)
        .await
        .map_err(identity_failed)?;
    let Some(host) = host_header(headers) else {
        return Err(problem(
            StatusCode::NOT_FOUND,
            "site_not_found",
            "site was not found",
        ));
    };
    let kind = match principal.kind {
        identity::PrincipalKind::Operator => access::SubjectKind::Operator,
        identity::PrincipalKind::Member => access::SubjectKind::Member,
    };
    Ok((
        access::Subject {
            kind,
            tenant_id: principal.tenant_id,
            user_id: principal.user_id,
        },
        host,
    ))
}

async fn ensure_creator_grant(
    pool: &chassis::PgPool,
    tenant_id: Uuid,
    site_id: Uuid,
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
        if claimed.topic != SITE_CREATED {
            break;
        }
        let fact: SiteCreated = serde_json::from_slice(&claimed.payload).map_err(|err| {
            tracing::warn!(error = %err, "site.created payload was not readable");
            database_problem()
        })?;
        access::record_site_grant(pool, fact.tenant_id, fact.site_id, fact.user_id)
            .await
            .map_err(|err| failed(access_into(err), "site was not found"))?;
        let finished = chassis::finish(pool, tenant_id, claimed.id, claimed.token)
            .await
            .map_err(|err| {
                tracing::warn!(error = %err, "outbox finish failed");
                database_problem()
            })?;
        if !finished {
            return Err(database_problem());
        }
        if fact.site_id == site_id {
            return Ok(());
        }
    }
    access::record_site_grant(pool, tenant_id, site_id, user_id)
        .await
        .map_err(|err| failed(access_into(err), "site was not found"))
}

fn access_into(err: access::AccessError) -> DeliveryError {
    match err {
        access::AccessError::Forbidden => DeliveryError::Forbidden,
        access::AccessError::IdempotencyMismatch => DeliveryError::IdempotencyMismatch,
        access::AccessError::Database(message) => DeliveryError::Database(message),
    }
}

fn site_body(site: Site) -> SiteBody {
    SiteBody {
        site_id: site.site_id,
        tenant_id: site.tenant_id,
        slug: site.slug,
        hostname: site.hostname,
        visibility: site.visibility,
    }
}

fn mount_body(mount: Mount) -> MountResponse {
    MountResponse {
        mount_id: mount.mount_id,
        tenant_id: mount.tenant_id,
        site_id: mount.site_id,
        space_id: mount.space_id,
        slug: mount.slug,
    }
}

fn reader_site(site: ReaderSite) -> ReaderSiteBody {
    ReaderSiteBody {
        site_id: site.site_id,
        tenant_id: site.tenant_id,
        slug: site.slug,
        hostname: site.hostname,
        visibility: site.visibility,
        pages: site
            .pages
            .into_iter()
            .map(|page| ListedPageBody {
                path: page.path,
                format: page.format,
                revision: page.revision,
            })
            .collect(),
    }
}

fn reader_page(page: ReaderPage) -> ReaderPageBody {
    ReaderPageBody {
        path: page.path,
        format: page.format,
        revision: page.revision,
        body: page.body,
    }
}

fn host_header(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|host| !host.is_empty())
        .map(str::to_string)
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
    if key.len() > 200 || key.chars().any(|ch| ch.is_control()) {
        return Err(problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "idempotency key is invalid",
        ));
    }
    Ok(key.to_string())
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

pub(super) fn failed(err: DeliveryError, missing: &'static str) -> Response {
    match err {
        DeliveryError::NotFound => problem(StatusCode::NOT_FOUND, "not_found", missing),
        DeliveryError::SiteNotFound => problem(
            StatusCode::NOT_FOUND,
            "site_not_found",
            "site was not found",
        ),
        DeliveryError::AlreadyMounted => problem(
            StatusCode::CONFLICT,
            "site_already_mounted",
            "this space is already mounted on this site",
        ),
        DeliveryError::PathPrefix => problem(
            StatusCode::CONFLICT,
            "path_prefix_conflict",
            "page paths on this site are prefixes of each other",
        ),
        DeliveryError::SlugTaken => {
            problem(StatusCode::CONFLICT, "slug_taken", "slug is already used")
        }
        DeliveryError::Forbidden => problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "the caller is not allowed to read this site",
        ),
        DeliveryError::Invalid(detail) => {
            problem(StatusCode::BAD_REQUEST, "validation_error", detail)
        }
        DeliveryError::InvalidCredentials => problem(
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
            "email or password is wrong",
        ),
        DeliveryError::AccountLocked => problem(
            StatusCode::UNAUTHORIZED,
            "account_locked",
            "this account is locked",
        ),
        DeliveryError::TenantFrozen => problem(
            StatusCode::FORBIDDEN,
            "tenant_frozen",
            "this tenant is frozen",
        ),
        DeliveryError::IdempotencyMismatch => problem(
            StatusCode::CONFLICT,
            "idempotency_fingerprint_mismatch",
            "idempotency key was already used with a different request",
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
        DeliveryError::ObjectStore(message) => {
            tracing::warn!(error = %message, "object store read failed");
            problem(
                StatusCode::SERVICE_UNAVAILABLE,
                "object_store_unavailable",
                "object storage did not answer",
            )
        }
        DeliveryError::Database(message) => {
            tracing::warn!(error = %message, "delivery request failed");
            database_problem()
        }
        DeliveryError::Search(message) => {
            tracing::warn!(error = %message, "search request failed");
            problem(
                StatusCode::SERVICE_UNAVAILABLE,
                "search_unavailable",
                "search did not answer",
            )
        }
    }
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
