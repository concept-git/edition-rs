use std::path::{Path, PathBuf};

use axum::Extension;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router, routing::get};
use serde::Serialize;
use serde_json::json;

#[derive(Serialize)]
struct HealthBody {
    status: &'static str,
}

#[derive(Debug)]
pub struct BootError {
    message: String,
}

impl std::fmt::Display for BootError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for BootError {}

pub async fn boot(pool: &chassis::PgPool) -> Result<(), BootError> {
    chassis::migrate(pool).await.map_err(|err| BootError {
        message: err.to_string(),
    })?;
    identity::migrate(pool).await.map_err(|err| BootError {
        message: err.to_string(),
    })?;
    authoring::migrate(pool).await.map_err(|err| BootError {
        message: err.to_string(),
    })?;
    access::migrate(pool).await.map_err(|err| BootError {
        message: err.to_string(),
    })?;
    release::migrate(pool).await.map_err(|err| BootError {
        message: err.to_string(),
    })?;
    delivery::migrate(pool).await.map_err(|err| BootError {
        message: err.to_string(),
    })?;
    audit::migrate(pool).await.map_err(|err| BootError {
        message: err.to_string(),
    })?;
    Ok(())
}

pub fn router(pool: chassis::PgPool) -> Router {
    let dir = object_dir();
    let _ = std::fs::create_dir_all(&dir);
    router_with(
        pool,
        &dir,
        delivery::HickoryDns,
        delivery::RustlsCertificates,
        delivery::Search::open_default(),
    )
}

pub fn router_with_object_dir(pool: chassis::PgPool, object_dir: &Path) -> Router {
    router_with(
        pool,
        object_dir,
        delivery::HickoryDns,
        delivery::RustlsCertificates,
        delivery::Search::open_default(),
    )
}

pub fn router_with_object_dir_and_search(
    pool: chassis::PgPool,
    object_dir: &Path,
    search_url: &str,
) -> Router {
    router_with(
        pool,
        object_dir,
        delivery::HickoryDns,
        delivery::RustlsCertificates,
        delivery::Search::open(search_url),
    )
}

pub fn router_with_domain_checks<D, C>(
    pool: chassis::PgPool,
    object_dir: &Path,
    dns: D,
    certificates: C,
) -> Router
where
    D: delivery::DnsLookup + Clone + Send + Sync + 'static,
    C: delivery::CertificateCheck + Clone + Send + Sync + 'static,
{
    router_with(
        pool,
        object_dir,
        dns,
        certificates,
        delivery::Search::open_default(),
    )
}

fn object_dir() -> PathBuf {
    std::env::var_os("OBJECT_STORE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("edition-rs-objects"))
}

fn router_with<D, C>(
    pool: chassis::PgPool,
    object_dir: &Path,
    dns: D,
    certificates: C,
    search: delivery::Search,
) -> Router
where
    D: delivery::DnsLookup + Clone + Send + Sync + 'static,
    C: delivery::CertificateCheck + Clone + Send + Sync + 'static,
{
    let objects = authoring::Objects::open(object_dir);
    let bundles = release::BundleObjects::open(object_dir);
    let after = release::AfterCurrentHook::new(delivery::ProjectCurrent);
    let follow = authoring::PageSaveHook::new(release::AuthoredFollow::new(after.clone()));
    Router::new()
        .route("/health", get(health))
        .merge(identity::routes())
        .merge(authoring::routes())
        .merge(access::routes())
        .merge(release::routes())
        .merge(delivery::routes_with(dns, certificates))
        .merge(audit::routes())
        .layer(Extension(bundles))
        .layer(Extension(objects))
        .layer(Extension(search))
        .layer(Extension(follow))
        .layer(Extension(after))
        .with_state(pool)
}

async fn health(
    State(pool): State<chassis::PgPool>,
    Extension(objects): Extension<authoring::Objects>,
    Extension(search): Extension<delivery::Search>,
) -> Response {
    if let Err(err) = chassis::postgres_answers(&pool).await {
        tracing::warn!(error = %err, "postgres health check failed");
        return problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "database_unavailable",
            "Postgres did not answer",
        );
    }
    if !objects.ready().await {
        tracing::warn!("object store health check failed");
        return problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "object_store_unavailable",
            "object storage did not answer",
        );
    }
    if !search.ready().await {
        tracing::warn!("search health check failed");
        return problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "search_unavailable",
            "search did not answer",
        );
    }
    (StatusCode::OK, Json(HealthBody { status: "ok" })).into_response()
}

fn problem(status: StatusCode, code: &'static str, detail: &str) -> Response {
    let body = json!({
        "type": "about:blank",
        "title": status.canonical_reason().unwrap_or("Error"),
        "status": status.as_u16(),
        "detail": detail,
        "code": code,
    });
    let mut response = (status, Json(body)).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("application/problem+json"),
    );
    response
}
