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

use super::http::{idempotency_key, parse_id, prepare, problem};
use super::objects::BundleObjects;
use super::postgres::PgStore;
use crate::usecase::{
    AttemptError, BundleView, ConfirmDrift, ExportCommand, ImportCommand, IncomingEntry,
    ReleaseError, RetryExport, RetryImport,
};

const STORE: PgStore = PgStore;

pub(super) fn routes() -> Router<chassis::PgPool> {
    Router::new()
        .route(
            "/tenants/{tenant}/spaces/{space}/imports",
            post(import_bundle),
        )
        .route(
            "/tenants/{tenant}/spaces/{space}/imports/{import}",
            get(read_import),
        )
        .route(
            "/tenants/{tenant}/spaces/{space}/imports/{import}/retry",
            post(retry_import),
        )
        .route(
            "/tenants/{tenant}/spaces/{space}/exports",
            post(export_bundle),
        )
        .route(
            "/tenants/{tenant}/spaces/{space}/exports/{export}",
            get(read_export),
        )
        .route(
            "/tenants/{tenant}/spaces/{space}/exports/{export}/retry",
            post(retry_export),
        )
        .route(
            "/tenants/{tenant}/spaces/{space}/drifts/{drift}/confirm",
            post(confirm_drift),
        )
}

pub(super) fn openapi() -> utoipa::openapi::OpenApi {
    BundleApi::openapi()
}

#[derive(OpenApi)]
#[openapi(
    paths(
        import_bundle,
        read_import,
        retry_import,
        export_bundle,
        read_export,
        retry_export,
        confirm_drift
    ),
    components(schemas(
        ManifestBody,
        EntryBody,
        ImportResponse,
        ExportResponse,
        JobProblem,
        EmptyBody,
        ConfirmedDrift
    )),
    tags((name = "bundle", description = "Import and export one bundle format"))
)]
struct BundleApi;

#[derive(Deserialize, ToSchema)]
struct EmptyBody {}

#[derive(Debug, Deserialize, Serialize, ToSchema)]
struct ManifestBody {
    entries: Vec<EntryBody>,
}

#[derive(Debug, Deserialize, Serialize, ToSchema)]
struct EntryBody {
    path: String,
    format: String,
    content_hash: String,
    toc_position: Option<Vec<u64>>,
}

#[derive(Serialize, ToSchema)]
struct ImportResponse {
    import_id: Uuid,
    space_id: Uuid,
    status: String,
    manifest_hash: String,
    manifest: ManifestBody,
    release_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
struct ExportResponse {
    export_id: Uuid,
    space_id: Uuid,
    status: String,
    manifest_hash: String,
    manifest: ManifestBody,
}

#[derive(Serialize, ToSchema)]
struct JobProblem {
    #[serde(rename = "type")]
    r#type: &'static str,
    title: &'static str,
    status: u16,
    detail: &'static str,
    code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    import_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    export_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    release_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    drift_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
struct ConfirmedDrift {
    drift_id: Uuid,
    space_id: Uuid,
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/spaces/{space}/imports",
    tag = "bundle",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Same key and same manifest continues the original import")
    ),
    request_body = ManifestBody,
    responses(
        (status = 201, description = "Import published one release", body = ImportResponse),
        (status = 400, description = "Rejected bundle", body = JobProblem, content_type = "application/problem+json"),
        (status = 401, description = "Missing bearer token", body = JobProblem, content_type = "application/problem+json"),
        (status = 403, description = "Caller cannot use this space", body = JobProblem, content_type = "application/problem+json"),
        (status = 409, description = "Authored space, unconfirmed drift, or idempotency mismatch", body = JobProblem, content_type = "application/problem+json"),
        (status = 500, description = "Import failed and can be retried", body = JobProblem, content_type = "application/problem+json")
    )
)]
async fn import_bundle(
    State(pool): State<chassis::PgPool>,
    Extension(objects): Extension<BundleObjects>,
    Path((tenant, space)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (tenant_id, space_id, key) = match caller(&pool, &headers, &tenant, &space).await {
        Ok(caller) => caller,
        Err(response) => return response,
    };
    let entries = match entries_from(&body) {
        Ok(entries) => entries,
        Err(response) => return response,
    };
    match crate::usecase::import_bundle(
        &pool,
        &STORE,
        &STORE,
        &STORE,
        &objects,
        ImportCommand {
            idempotency_key: key,
            tenant_id,
            space_id,
            entries,
        },
    )
    .await
    {
        Ok(view) => import_response(StatusCode::CREATED, &view),
        Err(err) => attempt_failed(err),
    }
}

#[utoipa::path(
    get,
    path = "/tenants/{tenant}/spaces/{space}/imports/{import}",
    tag = "bundle",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("import" = Uuid, Path, description = "Import id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space")
    ),
    responses(
        (status = 200, description = "Import job", body = ImportResponse),
        (status = 401, description = "Missing bearer token", body = JobProblem, content_type = "application/problem+json"),
        (status = 404, description = "Import was not found", body = JobProblem, content_type = "application/problem+json")
    )
)]
async fn read_import(
    State(pool): State<chassis::PgPool>,
    Extension(objects): Extension<BundleObjects>,
    Path((tenant, space, import)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    let (tenant_id, space_id) = match prepare(&pool, &headers, &tenant, &space, false).await {
        Ok(ids) => ids,
        Err(response) => return response,
    };
    let import_id = match parse_id(&import, "import id must be a uuid") {
        Ok(import_id) => import_id,
        Err(response) => return response,
    };
    match crate::usecase::read_import(&pool, &STORE, &objects, tenant_id, space_id, import_id).await
    {
        Ok(view) => import_response(StatusCode::OK, &view),
        Err(err) => super::http::failed(err),
    }
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/spaces/{space}/imports/{import}/retry",
    tag = "bundle",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("import" = Uuid, Path, description = "Import id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Retries the same import")
    ),
    responses(
        (status = 200, description = "Original import continued", body = ImportResponse),
        (status = 401, description = "Missing bearer token", body = JobProblem, content_type = "application/problem+json"),
        (status = 404, description = "Import was not found", body = JobProblem, content_type = "application/problem+json"),
        (status = 500, description = "Import failed and can be retried", body = JobProblem, content_type = "application/problem+json")
    )
)]
async fn retry_import(
    State(pool): State<chassis::PgPool>,
    Extension(objects): Extension<BundleObjects>,
    Path((tenant, space, import)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    let (tenant_id, space_id, _) = match caller(&pool, &headers, &tenant, &space).await {
        Ok(caller) => caller,
        Err(response) => return response,
    };
    let import_id = match parse_id(&import, "import id must be a uuid") {
        Ok(import_id) => import_id,
        Err(response) => return response,
    };
    match crate::usecase::retry_import(
        &pool,
        &STORE,
        &STORE,
        &STORE,
        &objects,
        RetryImport {
            tenant_id,
            space_id,
            import_id,
        },
    )
    .await
    {
        Ok(view) => import_response(StatusCode::OK, &view),
        Err(err) => attempt_failed(err),
    }
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/spaces/{space}/exports",
    tag = "bundle",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Same key and same snapshot continues the original export")
    ),
    responses(
        (status = 201, description = "Bundle exported", body = ExportResponse),
        (status = 401, description = "Missing bearer token", body = JobProblem, content_type = "application/problem+json"),
        (status = 500, description = "Export failed and can be retried", body = JobProblem, content_type = "application/problem+json")
    ),
    request_body = EmptyBody
)]
async fn export_bundle(
    State(pool): State<chassis::PgPool>,
    Extension(objects): Extension<BundleObjects>,
    Path((tenant, space)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (tenant_id, space_id, key) = match caller(&pool, &headers, &tenant, &space).await {
        Ok(caller) => caller,
        Err(response) => return response,
    };
    if let Err(response) = plain_object(&body) {
        return response;
    }
    match crate::usecase::export_space(
        &pool,
        &STORE,
        &objects,
        ExportCommand {
            idempotency_key: key,
            tenant_id,
            space_id,
        },
    )
    .await
    {
        Ok(view) => export_response(StatusCode::CREATED, &view),
        Err(err) => attempt_failed(err),
    }
}

#[utoipa::path(
    get,
    path = "/tenants/{tenant}/spaces/{space}/exports/{export}",
    tag = "bundle",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("export" = Uuid, Path, description = "Export id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space")
    ),
    responses(
        (status = 200, description = "Export job", body = ExportResponse),
        (status = 401, description = "Missing bearer token", body = JobProblem, content_type = "application/problem+json"),
        (status = 404, description = "Export was not found", body = JobProblem, content_type = "application/problem+json")
    )
)]
async fn read_export(
    State(pool): State<chassis::PgPool>,
    Extension(objects): Extension<BundleObjects>,
    Path((tenant, space, export)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    let (tenant_id, space_id) = match prepare(&pool, &headers, &tenant, &space, false).await {
        Ok(ids) => ids,
        Err(response) => return response,
    };
    let export_id = match parse_id(&export, "export id must be a uuid") {
        Ok(export_id) => export_id,
        Err(response) => return response,
    };
    match crate::usecase::read_export(&pool, &STORE, &objects, tenant_id, space_id, export_id).await
    {
        Ok(view) => export_response(StatusCode::OK, &view),
        Err(err) => super::http::failed(err),
    }
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/spaces/{space}/exports/{export}/retry",
    tag = "bundle",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("export" = Uuid, Path, description = "Export id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Retries the same export")
    ),
    responses(
        (status = 200, description = "Original export continued", body = ExportResponse),
        (status = 401, description = "Missing bearer token", body = JobProblem, content_type = "application/problem+json"),
        (status = 404, description = "Export was not found", body = JobProblem, content_type = "application/problem+json"),
        (status = 500, description = "Export failed and can be retried", body = JobProblem, content_type = "application/problem+json")
    )
)]
async fn retry_export(
    State(pool): State<chassis::PgPool>,
    Extension(objects): Extension<BundleObjects>,
    Path((tenant, space, export)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    let (tenant_id, space_id, _) = match caller(&pool, &headers, &tenant, &space).await {
        Ok(caller) => caller,
        Err(response) => return response,
    };
    let export_id = match parse_id(&export, "export id must be a uuid") {
        Ok(export_id) => export_id,
        Err(response) => return response,
    };
    let result = crate::usecase::retry_export(
        &pool,
        &STORE,
        &objects,
        RetryExport {
            tenant_id,
            space_id,
            export_id,
        },
    )
    .await;
    match result {
        Ok(view) => export_response(StatusCode::OK, &view),
        Err(err) => attempt_failed(err),
    }
}

async fn caller(
    pool: &chassis::PgPool,
    headers: &HeaderMap,
    tenant: &str,
    space: &str,
) -> Result<(Uuid, Uuid, String), Response> {
    let (tenant_id, space_id) = prepare(pool, headers, tenant, space, true).await?;
    let key = idempotency_key(headers)?;
    Ok((tenant_id, space_id, key))
}

fn entries_from(bytes: &[u8]) -> Result<Vec<IncomingEntry>, Response> {
    let parsed: ManifestBody = serde_json::from_slice(bytes).map_err(|_| {
        problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "request body is invalid",
        )
    })?;
    let mut entries = Vec::with_capacity(parsed.entries.len());
    for entry in parsed.entries {
        let toc_position = match entry.toc_position {
            None => None,
            Some(indexes) => {
                let mut converted = Vec::with_capacity(indexes.len());
                for index in indexes {
                    let Ok(index) = usize::try_from(index) else {
                        return Err(problem(
                            StatusCode::BAD_REQUEST,
                            "validation_error",
                            "toc position is invalid",
                        ));
                    };
                    converted.push(index);
                }
                Some(converted)
            }
        };
        entries.push(IncomingEntry {
            path: entry.path,
            format: entry.format,
            content_hash: entry.content_hash,
            toc_position,
        });
    }
    Ok(entries)
}

fn plain_object(bytes: &[u8]) -> Result<(), Response> {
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
    if value.is_object() {
        Ok(())
    } else {
        Err(problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "request body is invalid",
        ))
    }
}

fn import_response(status: StatusCode, view: &BundleView) -> Response {
    let Ok(manifest) = serde_json::from_value::<ManifestBody>(view.manifest.clone()) else {
        return problem(
            StatusCode::INTERNAL_SERVER_ERROR,
            "database_error",
            "the database could not complete the request",
        );
    };
    (
        status,
        Json(ImportResponse {
            import_id: view.job_id,
            space_id: view.space_id,
            status: view.status.clone(),
            manifest_hash: view.manifest_hash.clone(),
            manifest,
            release_id: view.release_id,
        }),
    )
        .into_response()
}

fn export_response(status: StatusCode, view: &BundleView) -> Response {
    let Ok(manifest) = serde_json::from_value::<ManifestBody>(view.manifest.clone()) else {
        return problem(
            StatusCode::INTERNAL_SERVER_ERROR,
            "database_error",
            "the database could not complete the request",
        );
    };
    (
        status,
        Json(ExportResponse {
            export_id: view.job_id,
            space_id: view.space_id,
            status: view.status.clone(),
            manifest_hash: view.manifest_hash.clone(),
            manifest,
        }),
    )
        .into_response()
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/spaces/{space}/drifts/{drift}/confirm",
    tag = "bundle",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("drift" = Uuid, Path, description = "Drift id returned when import was refused"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Same key and same drift returns the first confirmation")
    ),
    request_body = EmptyBody,
    responses(
        (status = 200, description = "This drift may be overwritten by the next import", body = ConfirmedDrift),
        (status = 401, description = "Missing bearer token", body = JobProblem, content_type = "application/problem+json"),
        (status = 409, description = "The drift id is not the one currently seen", body = JobProblem, content_type = "application/problem+json")
    )
)]
async fn confirm_drift(
    State(pool): State<chassis::PgPool>,
    Path((tenant, space, drift)): Path<(String, String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (tenant_id, space_id, key) = match caller(&pool, &headers, &tenant, &space).await {
        Ok(caller) => caller,
        Err(response) => return response,
    };
    let drift_id = match parse_id(&drift, "drift id must be a uuid") {
        Ok(drift_id) => drift_id,
        Err(response) => return response,
    };
    if let Err(response) = plain_object(&body) {
        return response;
    }
    match crate::usecase::confirm_drift(
        &pool,
        &STORE,
        ConfirmDrift {
            idempotency_key: key,
            tenant_id,
            space_id,
            drift_id,
        },
    )
    .await
    {
        Ok(confirmed) => (
            StatusCode::OK,
            Json(ConfirmedDrift {
                drift_id: confirmed.drift_id,
                space_id: confirmed.space_id,
            }),
        )
            .into_response(),
        Err(err) => super::http::failed(err),
    }
}

fn attempt_failed(err: AttemptError) -> Response {
    match err.error {
        ReleaseError::Database(message) => {
            tracing::warn!(error = %message, "bundle job failed");
            job_problem(
                StatusCode::INTERNAL_SERVER_ERROR,
                "database_error",
                "the database could not complete the request",
                err.import_id,
                err.export_id,
                err.release_id,
            )
        }
        other => super::http::failed(other),
    }
}

fn job_problem(
    status: StatusCode,
    code: &'static str,
    detail: &'static str,
    import_id: Option<Uuid>,
    export_id: Option<Uuid>,
    release_id: Option<Uuid>,
) -> Response {
    let body = JobProblem {
        r#type: "about:blank",
        title: status.canonical_reason().unwrap_or("Error"),
        status: status.as_u16(),
        detail,
        code,
        import_id,
        export_id,
        release_id,
        drift_id: None,
    };
    let mut response = (status, Json(body)).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("application/problem+json"),
    );
    response
}
