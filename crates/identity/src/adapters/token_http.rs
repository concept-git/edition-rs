use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, post};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::PgStore;
use super::http::{bearer, failure, idempotency_key, invalid, problem, reject};
use crate::domain::{CommandScope, PrincipalKind, ScopeSet};
use crate::usecase::{IssueMachineToken, IssuedMachineToken, SessionError};

const STORE: PgStore = PgStore;

pub(super) fn routes() -> Router<chassis::PgPool> {
    Router::new()
        .route("/tenants/{tenant}/tokens", post(issue_token))
        .route("/tenants/{tenant}/tokens/{token}", delete(revoke_token))
}

#[derive(Deserialize, ToSchema)]
pub(super) struct IssueTokenBody {
    scopes: Vec<String>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct TokenBody {
    token: String,
    token_type: &'static str,
    token_id: Uuid,
    tenant_id: Uuid,
    user_id: Uuid,
    scopes: Vec<String>,
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/tokens",
    tag = "tokens",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("Authorization" = String, Header, description = "Bearer session of a tenant member"),
        ("Idempotency-Key" = String, Header, description = "Same key and same scopes returns the first token")
    ),
    request_body = IssueTokenBody,
    responses(
        (status = 201, description = "Opaque machine token. The secret is not stored.", body = TokenBody),
        (status = 400, description = "Rejected input", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller is not a member, lacks the identity scope, or the tenant is frozen", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key already used for different scopes", body = super::http::Problem, content_type = "application/problem+json")
    )
)]
pub(super) async fn issue_token(
    State(pool): State<chassis::PgPool>,
    Path(tenant): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(token) = bearer(&headers) else {
        return failure(SessionError::Unauthenticated);
    };
    let principal = match crate::usecase::authenticate(&pool, &STORE, &token).await {
        Ok(principal) => principal,
        Err(err) => return failure(err),
    };
    let Ok(tenant_id) = Uuid::parse_str(tenant.trim()) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "tenant id must be a uuid",
        );
    };
    if principal.kind != PrincipalKind::Member || principal.tenant_id != Some(tenant_id) {
        return problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "the caller is not allowed to issue a machine token",
        );
    }
    if !principal.credential.allows(CommandScope::Identity) {
        return failure(SessionError::InsufficientScope);
    }
    let Some(user_id) = principal.user_id else {
        return failure(SessionError::Unauthenticated);
    };
    let key = match idempotency_key(&headers) {
        Ok(key) => key,
        Err(err) => return reject(err),
    };
    let parsed: IssueTokenBody = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "validation_error",
                "request body is invalid",
            );
        }
    };
    let scopes = match ScopeSet::parse(&parsed.scopes) {
        Ok(scopes) => scopes,
        Err(detail) => return reject(invalid(detail)),
    };
    match crate::usecase::issue_machine_token(
        &pool,
        &STORE,
        IssueMachineToken {
            idempotency_key: key,
            tenant_id,
            user_id,
            scopes,
        },
    )
    .await
    {
        Ok(issued) => (StatusCode::CREATED, Json(token_body(issued))).into_response(),
        Err(err) => failure(err),
    }
}

#[utoipa::path(
    delete,
    path = "/tenants/{tenant}/tokens/{token}",
    tag = "tokens",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("token" = Uuid, Path, description = "Machine token id"),
        ("Authorization" = String, Header, description = "Bearer session of the member who issued the token")
    ),
    responses(
        (status = 204, description = "Token revoked"),
        (status = 400, description = "Rejected input", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller is not a member, lacks the identity scope, or the tenant is frozen", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 404, description = "Token was not found for this member", body = super::http::Problem, content_type = "application/problem+json")
    )
)]
pub(super) async fn revoke_token(
    State(pool): State<chassis::PgPool>,
    Path((tenant, token_id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let Some(token) = bearer(&headers) else {
        return failure(SessionError::Unauthenticated);
    };
    let principal = match crate::usecase::authenticate(&pool, &STORE, &token).await {
        Ok(principal) => principal,
        Err(err) => return failure(err),
    };
    let Ok(tenant_id) = Uuid::parse_str(tenant.trim()) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "tenant id must be a uuid",
        );
    };
    let Ok(token_id) = Uuid::parse_str(token_id.trim()) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "token id must be a uuid",
        );
    };
    if principal.kind != PrincipalKind::Member || principal.tenant_id != Some(tenant_id) {
        return problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "the caller is not allowed to revoke a machine token",
        );
    }
    if !principal.credential.allows(CommandScope::Identity) {
        return failure(SessionError::InsufficientScope);
    }
    let Some(user_id) = principal.user_id else {
        return failure(SessionError::Unauthenticated);
    };
    match crate::usecase::revoke_machine_token(&pool, &STORE, tenant_id, user_id, token_id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => failure(err),
    }
}

fn token_body(issued: IssuedMachineToken) -> TokenBody {
    TokenBody {
        token: issued.token,
        token_type: "Bearer",
        token_id: issued.token_id,
        tenant_id: issued.tenant_id,
        user_id: issued.user_id,
        scopes: issued.scopes,
    }
}
