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
    Ok(())
}

pub fn router(pool: chassis::PgPool) -> Router {
    Router::new()
        .route("/health", get(health))
        .merge(identity::routes())
        .merge(authoring::routes())
        .merge(access::routes())
        .with_state(pool)
}

async fn health(State(pool): State<chassis::PgPool>) -> Response {
    match chassis::postgres_answers(&pool).await {
        Ok(()) => (StatusCode::OK, Json(HealthBody { status: "ok" })).into_response(),
        Err(err) => {
            tracing::warn!(error = %err, "postgres health check failed");
            problem(
                StatusCode::SERVICE_UNAVAILABLE,
                "database_unavailable",
                "Postgres did not answer",
            )
        }
    }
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
