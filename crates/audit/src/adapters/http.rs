use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::Serialize;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use super::PgStore;
use crate::domain;
use crate::usecase::{self, AuditError, StoredEvent};

const STORE: PgStore = PgStore;

pub fn routes() -> Router<chassis::PgPool> {
    Router::new()
        .route("/tenants/{tenant}/audit", get(list_audit))
        .route("/tenants/{tenant}/audit/exports", post(open_export))
        .route(
            "/tenants/{tenant}/audit/exports/{export}",
            get(read_export).post(seal_export),
        )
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
    info(title = "Audit", version = "0.1.0", description = "Read committed facts for one tenant and export them."),
    paths(list_audit, open_export, read_export, seal_export),
    components(schemas(AuditBody, AuditEvent, PendingExport, FinishedExport, Problem)),
    tags((name = "audit", description = "Committed facts"))
)]
struct ApiDoc;

#[derive(Serialize, ToSchema)]
struct AuditBody {
    events: Vec<AuditEvent>,
}

#[derive(Serialize, ToSchema)]
struct AuditEvent {
    event_id: Uuid,
    topic: String,
    occurred_at: String,
    #[schema(value_type = Object)]
    fact: serde_json::Value,
}

#[derive(Serialize, ToSchema)]
struct PendingExport {
    export_id: Uuid,
    status: String,
}

#[derive(Serialize, ToSchema)]
struct FinishedExport {
    status: String,
    events: Vec<AuditEvent>,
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

#[utoipa::path(
    get,
    path = "/tenants/{tenant}/audit",
    tag = "audit",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("Authorization" = String, Header, description = "Bearer session of a tenant member")
    ),
    responses(
        (status = 200, description = "Committed facts for this tenant", body = AuditBody),
        (status = 401, description = "Missing or revoked bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller is not a member of this tenant", body = Problem, content_type = "application/problem+json")
    )
)]
async fn list_audit(
    State(pool): State<chassis::PgPool>,
    Path(tenant): Path<String>,
    headers: HeaderMap,
) -> Response {
    let tenant_id = match member(&pool, &headers, &tenant).await {
        Ok(tenant_id) => tenant_id,
        Err(response) => return response,
    };
    match usecase::list_events(&pool, &STORE, tenant_id).await {
        Ok(events) => Json(AuditBody {
            events: events.iter().map(event_body).collect(),
        })
        .into_response(),
        Err(err) => failed(err),
    }
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/audit/exports",
    tag = "audit",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("Authorization" = String, Header, description = "Bearer session of a tenant member"),
        ("Idempotency-Key" = String, Header, description = "Same key and same body returns the first export")
    ),
    request_body(content = serde_json::Value, content_type = "application/json"),
    responses(
        (status = 202, description = "Export started and not yet a file", body = PendingExport),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller is not a member of this tenant", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key already used for a different body", body = Problem, content_type = "application/problem+json")
    )
)]
async fn open_export(
    State(pool): State<chassis::PgPool>,
    Path(tenant): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let tenant_id = match member(&pool, &headers, &tenant).await {
        Ok(tenant_id) => tenant_id,
        Err(response) => return response,
    };
    if let Err(response) = open_tenant(&pool, tenant_id).await {
        return response;
    }
    let key = match idempotency_key(&headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    if serde_json::from_slice::<serde_json::Value>(&body).is_err() {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "request body is invalid",
        );
    }
    match usecase::open_export(&pool, &STORE, tenant_id, &key, &body).await {
        Ok(opened) => (
            StatusCode::ACCEPTED,
            Json(PendingExport {
                export_id: opened.export_id,
                status: opened.status,
            }),
        )
            .into_response(),
        Err(err) => failed(err),
    }
}

#[utoipa::path(
    get,
    path = "/tenants/{tenant}/audit/exports/{export}",
    tag = "audit",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("export" = Uuid, Path, description = "Export id"),
        ("Authorization" = String, Header, description = "Bearer session of a tenant member")
    ),
    responses(
        (status = 200, description = "Finished export", body = FinishedExport),
        (status = 401, description = "Missing or revoked bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller is not a member of this tenant", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Export was not found", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Export has not finished", body = Problem, content_type = "application/problem+json")
    )
)]
async fn read_export(
    State(pool): State<chassis::PgPool>,
    Path((tenant, export)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let tenant_id = match member(&pool, &headers, &tenant).await {
        Ok(tenant_id) => tenant_id,
        Err(response) => return response,
    };
    let export_id = match parse_id(&export) {
        Ok(export_id) => export_id,
        Err(response) => return response,
    };
    match usecase::read_export(&pool, &STORE, tenant_id, export_id).await {
        Ok(export) => export_response(&export.status, export.body.as_deref()),
        Err(err) => failed(err),
    }
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/audit/exports/{export}",
    tag = "audit",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("export" = Uuid, Path, description = "Export id"),
        ("Authorization" = String, Header, description = "Bearer session of a tenant member"),
        ("Idempotency-Key" = String, Header, description = "Sealing again returns the same finished export")
    ),
    request_body(content = serde_json::Value, content_type = "application/json"),
    responses(
        (status = 200, description = "Finished export", body = FinishedExport),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller is not a member of this tenant", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Export was not found", body = Problem, content_type = "application/problem+json")
    )
)]
async fn seal_export(
    State(pool): State<chassis::PgPool>,
    Path((tenant, export)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let tenant_id = match member(&pool, &headers, &tenant).await {
        Ok(tenant_id) => tenant_id,
        Err(response) => return response,
    };
    if let Err(response) = open_tenant(&pool, tenant_id).await {
        return response;
    }
    if let Err(response) = idempotency_key(&headers) {
        return response;
    }
    if serde_json::from_slice::<serde_json::Value>(&body).is_err() {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "request body is invalid",
        );
    }
    let export_id = match parse_id(&export) {
        Ok(export_id) => export_id,
        Err(response) => return response,
    };
    match usecase::seal_export(&pool, &STORE, tenant_id, export_id).await {
        Ok(body) => json_body(StatusCode::OK, &body),
        Err(err) => failed(err),
    }
}

fn event_body(event: &StoredEvent) -> AuditEvent {
    let value = usecase::event_json(event);
    AuditEvent {
        event_id: event.event_id,
        topic: event.topic.clone(),
        occurred_at: value["occurred_at"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        fact: value["fact"].clone(),
    }
}

fn export_response(status: &str, body: Option<&str>) -> Response {
    match domain::file_body(status, body) {
        Some(body) => json_body(StatusCode::OK, body),
        None => problem(
            StatusCode::CONFLICT,
            "export_incomplete",
            "the export is not finished",
        ),
    }
}

fn json_body(status: StatusCode, body: &str) -> Response {
    match serde_json::from_str::<serde_json::Value>(body) {
        Ok(value) => (status, Json(value)).into_response(),
        Err(_) => problem(
            StatusCode::CONFLICT,
            "export_incomplete",
            "the export is not finished",
        ),
    }
}

async fn member(
    pool: &chassis::PgPool,
    headers: &HeaderMap,
    tenant: &str,
) -> Result<Uuid, Response> {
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
            "the caller is not a member of this tenant",
        ));
    }
    if !principal.credential.allows(identity::CommandScope::Audit) {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "insufficient_scope",
            "this token cannot call audit commands",
        ));
    }
    if principal.user_id.is_none() {
        return Err(problem(
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
            "bearer token is missing or no longer valid",
        ));
    }
    Ok(tenant_id)
}

fn parse_id(raw: &str) -> Result<Uuid, Response> {
    Uuid::parse_str(raw.trim()).map_err(|_| {
        problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "export id must be a uuid",
        )
    })
}

fn idempotency_key(headers: &HeaderMap) -> Result<String, Response> {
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
    if key.is_empty() || key.len() > 200 || key.chars().any(|c| c.is_control()) {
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

async fn open_tenant(pool: &chassis::PgPool, tenant_id: Uuid) -> Result<(), Response> {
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

fn failed(err: AuditError) -> Response {
    match err {
        AuditError::NotFound => problem(StatusCode::NOT_FOUND, "not_found", "export was not found"),
        AuditError::IdempotencyMismatch => problem(
            StatusCode::CONFLICT,
            "idempotency_fingerprint_mismatch",
            "idempotency key was already used with a different request",
        ),
        AuditError::Database(message) => {
            tracing::warn!(error = %message, "audit request failed");
            database_problem()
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

fn problem(status: StatusCode, code: &'static str, detail: &'static str) -> Response {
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
