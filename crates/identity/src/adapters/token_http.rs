use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::PgStore;
use super::http::{bearer, failure, idempotency_key, invalid, problem, reject};
use crate::domain::{CommandScope, PrincipalKind};
use crate::usecase::{
    IssueApiToken, IssueManagementToken, IssuedApiToken, IssuedManagementToken, SessionError,
};

const STORE: PgStore = PgStore;

pub(super) fn routes() -> Router<chassis::PgPool> {
    Router::new()
        .route(
            "/tenants/{tenant}/tokens/management",
            post(issue_token).get(list_tokens),
        )
        .route(
            "/tenants/{tenant}/tokens/management/{token}/revoke",
            post(revoke_token),
        )
        .route(
            "/tenants/{tenant}/tokens/api",
            post(issue_api_token).get(list_api_tokens),
        )
        .route(
            "/tenants/{tenant}/tokens/api/{token}/revoke",
            post(revoke_api_token),
        )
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

#[derive(Serialize, ToSchema)]
pub(super) struct TokenMetaBody {
    token_id: Uuid,
    user_id: Uuid,
    scopes: Vec<String>,
    revoked: bool,
}

#[derive(Serialize, ToSchema)]
pub(super) struct TokenListBody {
    tokens: Vec<TokenMetaBody>,
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/tokens/management",
    tag = "tokens",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("Authorization" = String, Header, description = "Bearer session of a tenant member"),
        ("Idempotency-Key" = String, Header, description = "Same key and same scopes returns the first token")
    ),
    request_body = IssueTokenBody,
    responses(
        (status = 201, description = "Opaque management token. The secret is not stored.", body = TokenBody),
        (status = 400, description = "Rejected input", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller is not a member, lacks authority for the scopes, or the tenant is frozen", body = super::http::Problem, content_type = "application/problem+json"),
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
            "the caller is not allowed to issue a management token",
        );
    }
    if !principal.allows_command(CommandScope::Identity) {
        return failure(SessionError::InsufficientScope);
    }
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
    let scopes = match credential::ManagementScopes::parse(parsed.scopes.iter().map(String::as_str))
    {
        Ok(scopes) => scopes,
        Err(err) => return reject(invalid(err.as_str())),
    };
    let issuer = match crate::usecase::management_issuer(&principal) {
        Ok(issuer) => issuer,
        Err(err) => return failure(err),
    };
    match crate::usecase::issue_management_token(
        &pool,
        &STORE,
        IssueManagementToken {
            idempotency_key: key,
            issuer,
            scopes,
        },
    )
    .await
    {
        Ok(issued) => (StatusCode::CREATED, Json(token_body(issued))).into_response(),
        Err(SessionError::InsufficientScope) => problem(
            StatusCode::FORBIDDEN,
            "scope_denied",
            "scopes are wider than the caller's authority",
        ),
        Err(err) => failure(err),
    }
}

#[utoipa::path(
    get,
    path = "/tenants/{tenant}/tokens/management",
    tag = "tokens",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("Authorization" = String, Header, description = "Bearer session of a tenant member")
    ),
    responses(
        (status = 200, description = "Management token metadata. The secret and its hash are omitted.", body = TokenListBody),
        (status = 401, description = "Missing or revoked bearer token", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller is not a member or lacks the identity scope", body = super::http::Problem, content_type = "application/problem+json")
    )
)]
pub(super) async fn list_tokens(
    State(pool): State<chassis::PgPool>,
    Path(tenant): Path<String>,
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
    if principal.kind != PrincipalKind::Member || principal.tenant_id != Some(tenant_id) {
        return problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "the caller is not allowed to list management tokens",
        );
    }
    if !principal.allows_command(CommandScope::Identity) {
        return failure(SessionError::InsufficientScope);
    }
    let Some(user_id) = principal.user_id else {
        return failure(SessionError::Unauthenticated);
    };
    match crate::usecase::list_management_tokens(&pool, &STORE, tenant_id, user_id).await {
        Ok(tokens) => Json(TokenListBody {
            tokens: tokens
                .into_iter()
                .map(|token| TokenMetaBody {
                    token_id: token.token_id,
                    user_id: token.user_id,
                    scopes: token.scopes,
                    revoked: token.revoked,
                })
                .collect(),
        })
        .into_response(),
        Err(err) => failure(err),
    }
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/tokens/management/{token}/revoke",
    tag = "tokens",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("token" = Uuid, Path, description = "Management token id"),
        ("Authorization" = String, Header, description = "Bearer session of the member who issued the token"),
        ("Idempotency-Key" = String, Header, description = "Same key returns the first revocation")
    ),
    responses(
        (status = 204, description = "Token revoked"),
        (status = 400, description = "Rejected input", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller is not a member, lacks the identity scope, or the tenant is frozen", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 404, description = "Token was not found for this member", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key already used for a different revocation", body = super::http::Problem, content_type = "application/problem+json")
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
            "the caller is not allowed to revoke a management token",
        );
    }
    if !principal.allows_command(CommandScope::Identity) {
        return failure(SessionError::InsufficientScope);
    }
    let key = match idempotency_key(&headers) {
        Ok(key) => key,
        Err(err) => return reject(err),
    };
    let issuer = match crate::usecase::management_issuer(&principal) {
        Ok(issuer) => issuer,
        Err(err) => return failure(err),
    };
    match crate::usecase::revoke_management_token(&pool, &STORE, issuer, token_id, &key).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => failure(err),
    }
}

#[derive(Deserialize, ToSchema)]
pub(super) struct IssueApiBody {
    name: String,
    scopes: Vec<String>,
    space_id: String,
}

#[derive(Serialize, ToSchema)]
pub(super) struct ApiTokenBody {
    token: String,
    token_type: &'static str,
    token_id: Uuid,
    tenant_id: Uuid,
    space_id: Uuid,
    name: String,
    scopes: Vec<String>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct ApiTokenMetaBody {
    token_id: Uuid,
    space_id: Uuid,
    name: String,
    scopes: Vec<String>,
    revoked: bool,
}

#[derive(Serialize, ToSchema)]
pub(super) struct ApiTokenListBody {
    tokens: Vec<ApiTokenMetaBody>,
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/tokens/api",
    tag = "tokens",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("Authorization" = String, Header, description = "Bearer session of a tenant member"),
        ("Idempotency-Key" = String, Header, description = "Same key and same body returns the first token")
    ),
    request_body = IssueApiBody,
    responses(
        (status = 201, description = "Opaque API token pinned to one space. The secret is not stored.", body = ApiTokenBody),
        (status = 400, description = "Rejected input", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller is not a member, lacks the identity scope, or the tenant is frozen", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key already used for a different body", body = super::http::Problem, content_type = "application/problem+json")
    )
)]
pub(super) async fn issue_api_token(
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
            "the caller is not allowed to issue an API token",
        );
    }
    if !principal.allows_command(CommandScope::Identity) {
        return failure(SessionError::InsufficientScope);
    }
    let key = match idempotency_key(&headers) {
        Ok(key) => key,
        Err(err) => return reject(err),
    };
    let parsed: IssueApiBody = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "validation_error",
                "request body is invalid",
            );
        }
    };
    let name = parsed.name.trim();
    if name.is_empty() {
        return reject(invalid("name is required"));
    }
    let Ok(space_id) = Uuid::parse_str(parsed.space_id.trim()) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "space id must be a uuid",
        );
    };
    let scopes = match credential::ApiScopes::parse(parsed.scopes.iter().map(String::as_str)) {
        Ok(scopes) => scopes,
        Err(err) => return reject(invalid(err.as_str())),
    };
    let issuer = match crate::usecase::management_issuer(&principal) {
        Ok(issuer) => issuer,
        Err(err) => return failure(err),
    };
    match crate::usecase::issue_api_token(
        &pool,
        &STORE,
        IssueApiToken {
            idempotency_key: key,
            issuer,
            name: name.to_string(),
            space_id,
            scopes,
        },
    )
    .await
    {
        Ok(issued) => (StatusCode::CREATED, Json(api_token_body(issued))).into_response(),
        Err(SessionError::InsufficientScope) => problem(
            StatusCode::FORBIDDEN,
            "scope_denied",
            "this token cannot issue an API token",
        ),
        Err(err) => failure(err),
    }
}

#[utoipa::path(
    get,
    path = "/tenants/{tenant}/tokens/api",
    tag = "tokens",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("Authorization" = String, Header, description = "Bearer session of a tenant member")
    ),
    responses(
        (status = 200, description = "API token metadata. The secret and its hash are omitted.", body = ApiTokenListBody),
        (status = 401, description = "Missing or revoked bearer token", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller is not a member or lacks the identity scope", body = super::http::Problem, content_type = "application/problem+json")
    )
)]
pub(super) async fn list_api_tokens(
    State(pool): State<chassis::PgPool>,
    Path(tenant): Path<String>,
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
    if principal.kind != PrincipalKind::Member || principal.tenant_id != Some(tenant_id) {
        return problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "the caller is not allowed to list API tokens",
        );
    }
    if !principal.allows_command(CommandScope::Identity) {
        return failure(SessionError::InsufficientScope);
    }
    let Some(user_id) = principal.user_id else {
        return failure(SessionError::Unauthenticated);
    };
    match crate::usecase::list_api_tokens(&pool, &STORE, tenant_id, user_id).await {
        Ok(tokens) => Json(ApiTokenListBody {
            tokens: tokens
                .into_iter()
                .map(|token| ApiTokenMetaBody {
                    token_id: token.token_id,
                    space_id: token.space_id,
                    name: token.name,
                    scopes: token.scopes,
                    revoked: token.revoked,
                })
                .collect(),
        })
        .into_response(),
        Err(err) => failure(err),
    }
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/tokens/api/{token}/revoke",
    tag = "tokens",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("token" = Uuid, Path, description = "API token id"),
        ("Authorization" = String, Header, description = "Bearer session of the member who issued the token"),
        ("Idempotency-Key" = String, Header, description = "Same key returns the first revocation")
    ),
    responses(
        (status = 204, description = "Token revoked"),
        (status = 400, description = "Rejected input", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller is not a member, lacks the identity scope, or the tenant is frozen", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 404, description = "Token was not found for this member", body = super::http::Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key already used for a different revocation", body = super::http::Problem, content_type = "application/problem+json")
    )
)]
pub(super) async fn revoke_api_token(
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
            "the caller is not allowed to revoke an API token",
        );
    }
    if !principal.allows_command(CommandScope::Identity) {
        return failure(SessionError::InsufficientScope);
    }
    let key = match idempotency_key(&headers) {
        Ok(key) => key,
        Err(err) => return reject(err),
    };
    let issuer = match crate::usecase::management_issuer(&principal) {
        Ok(issuer) => issuer,
        Err(err) => return failure(err),
    };
    match crate::usecase::revoke_api_token(&pool, &STORE, issuer, token_id, &key).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => failure(err),
    }
}

fn api_token_body(issued: IssuedApiToken) -> ApiTokenBody {
    ApiTokenBody {
        token: issued.token,
        token_type: "Bearer",
        token_id: issued.token_id,
        tenant_id: issued.tenant_id,
        space_id: issued.space_id,
        name: issued.name,
        scopes: issued.scopes,
    }
}

fn token_body(issued: IssuedManagementToken) -> TokenBody {
    TokenBody {
        token: issued.token,
        token_type: "Bearer",
        token_id: issued.token_id,
        tenant_id: issued.tenant_id,
        user_id: issued.user_id,
        scopes: issued.scopes,
    }
}
