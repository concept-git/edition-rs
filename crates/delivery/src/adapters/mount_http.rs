use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::delete;
use uuid::Uuid;

use super::http::{Problem, failed, idempotency_key, manager, problem};
use super::postgres::PgStore;
use crate::usecase::RemoveMount;

const STORE: PgStore = PgStore;

pub fn routes() -> Router<chassis::PgPool> {
    Router::new().route(
        "/tenants/{tenant}/sites/{site}/mounts/{mount}",
        delete(remove_mount),
    )
}

#[utoipa::path(
    delete,
    path = "/tenants/{tenant}/sites/{site}/mounts/{mount}",
    tag = "delivery",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("site" = Uuid, Path, description = "Site id"),
        ("mount" = Uuid, Path, description = "Mount id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted the site and the space"),
        ("Idempotency-Key" = String, Header, description = "Same key returns the first removal")
    ),
    responses(
        (status = 204, description = "That mount is gone. Mounts of the same space on other sites stay."),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller cannot remove this mount", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Site or mount was not found", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The key was reused for a different request", body = Problem, content_type = "application/problem+json")
    )
)]
pub async fn remove_mount(
    State(pool): State<chassis::PgPool>,
    Path((tenant, site, mount)): Path<(String, String, String)>,
    headers: HeaderMap,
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
    let Ok(mount_id) = Uuid::parse_str(mount.trim()) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "mount id must be a uuid",
        );
    };
    let key = match idempotency_key(&headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    match crate::usecase::remove_mount(
        &pool,
        &STORE,
        RemoveMount {
            idempotency_key: key,
            tenant_id,
            actor_id: user_id,
            site_id,
            mount_id,
        },
    )
    .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => failed(err, "site or mount was not found"),
    }
}
