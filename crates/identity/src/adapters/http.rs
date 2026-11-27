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
use crate::domain::{Email, Password, TenantName};
use crate::usecase::{
    CreateMemberCommand, IssuedOperator, IssuedSession, LoginCommand, Me, RegisterCommand,
    SessionError, TenantState,
};

const STORE: PgStore = PgStore;

pub fn routes() -> Router<chassis::PgPool> {
    Router::new()
        .route("/auth/register", post(register))
        .route("/auth/login", post(login))
        .route("/auth/logout", post(logout))
        .route("/auth/refresh", post(refresh))
        .route("/auth/operator", post(exchange_operator))
        .route("/tenants/{tenant}/members", post(create_member))
        .route("/me", get(me))
        .route("/tenants/{tenant_id}", get(show_tenant))
        .route("/tenants/{tenant_id}/freeze", post(freeze_tenant))
        .merge(super::team_http::routes())
        .merge(super::token_http::routes())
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
    info(
        title = "Identity",
        version = "0.1.0",
        description = "Register a tenant owner, add a member, sign in, freeze a tenant, invite people onto a team, and issue a revocable management or API token."
    ),
    paths(
        register,
        login,
        logout,
        refresh,
        exchange_operator,
        create_member,
        me,
        show_tenant,
        freeze_tenant,
        super::token_http::issue_token,
        super::token_http::list_tokens,
        super::token_http::revoke_token,
        super::token_http::issue_api_token,
        super::token_http::list_api_tokens,
        super::token_http::revoke_api_token,
        super::team_http::create_team,
        super::team_http::list_members,
        super::team_http::join_team,
        super::team_http::create_invitation,
        super::team_http::accept_invitation,
        super::team_http::transfer_ownership,
        super::team_http::delete_owner
    ),
    components(schemas(
        RegisterBody,
        LoginBody,
        SessionBody,
        OperatorSessionBody,
        MemberBody,
        MemberCreatedBody,
        MeBody,
        TenantBody,
        Problem,
        super::team_http::CreateTeamBody,
        super::team_http::TeamBody,
        super::team_http::CreateInvitationBody,
        super::team_http::InvitationBody,
        super::team_http::AcceptBody,
        super::team_http::AcceptedBody,
        super::team_http::JoinBody,
        super::team_http::TeamMemberBody,
        super::team_http::MembersBody,
        super::team_http::TransferBody,
        super::team_http::OwnershipBody,
        super::token_http::IssueTokenBody,
        super::token_http::TokenBody,
        super::token_http::TokenMetaBody,
        super::token_http::TokenListBody,
        super::token_http::IssueApiBody,
        super::token_http::ApiTokenBody,
        super::token_http::ApiTokenMetaBody,
        super::token_http::ApiTokenListBody
    )),
    tags(
        (name = "auth", description = "Registration and session"),
        (name = "tenants", description = "Tenant members and freeze"),
        (name = "teams", description = "Teams, membership, and ownership"),
        (name = "invitations", description = "Invite a person onto a team"),
        (name = "tokens", description = "Revocable management and API tokens")
    )
)]
struct ApiDoc;

#[derive(Deserialize, ToSchema)]
struct RegisterBody {
    tenant_name: String,
    #[schema(format = Email)]
    email: String,
    #[schema(format = Password)]
    password: String,
}

#[derive(Deserialize, ToSchema)]
struct LoginBody {
    #[schema(format = Uuid)]
    tenant_id: String,
    #[schema(format = Email)]
    email: String,
    #[schema(format = Password)]
    password: String,
}

#[derive(Serialize, ToSchema)]
struct SessionBody {
    token: String,
    token_type: &'static str,
    tenant_id: Uuid,
    user_id: Uuid,
    email: String,
}

#[derive(Deserialize, ToSchema)]
struct OperatorBody {
    token: String,
}

#[derive(Serialize, ToSchema)]
struct OperatorSessionBody {
    token: String,
    token_type: &'static str,
    kind: &'static str,
}

#[derive(Deserialize, ToSchema)]
struct MemberBody {
    #[schema(format = Email)]
    email: String,
    #[schema(format = Password)]
    password: String,
}

#[derive(Serialize, ToSchema)]
struct MemberCreatedBody {
    user_id: Uuid,
    tenant_id: Uuid,
    email: String,
    role: &'static str,
    kind: &'static str,
}

#[derive(Serialize, ToSchema)]
struct MeBody {
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    user_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tenant_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<&'static str>,
}

#[derive(Serialize, ToSchema)]
struct TenantBody {
    tenant_id: Uuid,
    name: String,
    frozen: bool,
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
    path = "/auth/register",
    tag = "auth",
    params(
        ("Idempotency-Key" = String, Header, description = "Same key and same body returns the first registration")
    ),
    request_body = RegisterBody,
    responses(
        (status = 201, description = "Owner session", body = SessionBody),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key already used for a different body", body = Problem, content_type = "application/problem+json")
    )
)]
async fn register(
    State(pool): State<chassis::PgPool>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let key = match idempotency_key(&headers) {
        Ok(key) => key,
        Err(err) => return reject(err),
    };
    let parsed: RegisterBody = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "validation_error",
                "request body is invalid",
            );
        }
    };
    let cmd = match register_command(key, parsed) {
        Ok(cmd) => cmd,
        Err(err) => return reject(err),
    };
    match crate::usecase::register(&pool, &STORE, cmd).await {
        Ok(issued) => (StatusCode::CREATED, Json(session_body(issued))).into_response(),
        Err(err) => failure(err),
    }
}

#[utoipa::path(
    post,
    path = "/auth/login",
    tag = "auth",
    request_body = LoginBody,
    responses(
        (status = 200, description = "Owner session", body = SessionBody),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Wrong email or password, or the account is locked", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Tenant is frozen", body = Problem, content_type = "application/problem+json")
    )
)]
async fn login(State(pool): State<chassis::PgPool>, body: Bytes) -> Response {
    let parsed: LoginBody = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "validation_error",
                "request body is invalid",
            );
        }
    };
    let cmd = match login_command(parsed) {
        Ok(cmd) => cmd,
        Err(err) => return reject(err),
    };
    match crate::usecase::login(&pool, &STORE, cmd).await {
        Ok(issued) => Json(session_body(issued)).into_response(),
        Err(err) => failure(err),
    }
}

#[utoipa::path(
    post,
    path = "/auth/logout",
    tag = "auth",
    params(("Authorization" = String, Header, description = "Bearer session token")),
    responses(
        (status = 204, description = "Session revoked"),
        (status = 401, description = "Missing or revoked bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Tenant is frozen", body = Problem, content_type = "application/problem+json")
    )
)]
async fn logout(State(pool): State<chassis::PgPool>, headers: HeaderMap) -> Response {
    let Some(token) = bearer(&headers) else {
        return failure(SessionError::Unauthenticated);
    };
    match crate::usecase::logout(&pool, &STORE, &token).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => failure(err),
    }
}

#[utoipa::path(
    post,
    path = "/auth/refresh",
    tag = "auth",
    params(("Authorization" = String, Header, description = "Bearer session token")),
    responses(
        (status = 200, description = "New session; the presented token no longer works", body = SessionBody),
        (status = 401, description = "Missing or revoked bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Tenant is frozen", body = Problem, content_type = "application/problem+json")
    )
)]
async fn refresh(State(pool): State<chassis::PgPool>, headers: HeaderMap) -> Response {
    let Some(token) = bearer(&headers) else {
        return failure(SessionError::Unauthenticated);
    };
    match crate::usecase::refresh(&pool, &STORE, &token).await {
        Ok(issued) => Json(session_body(issued)).into_response(),
        Err(err) => failure(err),
    }
}

#[utoipa::path(
    get,
    path = "/me",
    tag = "auth",
    params(("Authorization" = String, Header, description = "Bearer session token")),
    responses(
        (status = 200, description = "Signed-in user", body = MeBody),
        (status = 401, description = "Missing or revoked bearer token", body = Problem, content_type = "application/problem+json")
    )
)]
async fn me(State(pool): State<chassis::PgPool>, headers: HeaderMap) -> Response {
    let Some(token) = bearer(&headers) else {
        return failure(SessionError::Unauthenticated);
    };
    match crate::usecase::me(&pool, &STORE, &token).await {
        Ok(Me::Operator) => Json(MeBody {
            kind: "operator",
            user_id: None,
            tenant_id: None,
            email: None,
            role: None,
        })
        .into_response(),
        Ok(Me::Member(profile)) => Json(MeBody {
            kind: "member",
            user_id: Some(profile.user_id),
            tenant_id: Some(profile.tenant_id),
            email: Some(profile.email),
            role: Some(profile.role.as_str()),
        })
        .into_response(),
        Err(err) => failure(err),
    }
}

#[utoipa::path(
    post,
    path = "/auth/operator",
    tag = "auth",
    request_body = OperatorBody,
    responses(
        (status = 200, description = "Operator session", body = OperatorSessionBody),
        (status = 401, description = "Operator token was rejected", body = Problem, content_type = "application/problem+json")
    )
)]
async fn exchange_operator(State(pool): State<chassis::PgPool>, body: Bytes) -> Response {
    let parsed: OperatorBody = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "validation_error",
                "request body is invalid",
            );
        }
    };
    match crate::usecase::exchange_operator(&pool, &STORE, &parsed.token).await {
        Ok(issued) => Json(operator_body(issued)).into_response(),
        Err(SessionError::InvalidCredentials) => problem(
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
            "operator token was rejected",
        ),
        Err(err) => failure(err),
    }
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/members",
    tag = "auth",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("Authorization" = String, Header, description = "Bearer session of the tenant owner"),
        ("Idempotency-Key" = String, Header, description = "Same key and same body returns the first member")
    ),
    request_body = MemberBody,
    responses(
        (status = 201, description = "Member of the tenant", body = MemberCreatedBody),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller cannot add a member here", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key already used for a different body, or email is taken", body = Problem, content_type = "application/problem+json")
    )
)]
async fn create_member(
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
    let tenant_id = match Uuid::parse_str(tenant.trim()) {
        Ok(tenant_id) => tenant_id,
        Err(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "validation_error",
                "tenant id must be a uuid",
            );
        }
    };
    if principal.kind != crate::domain::PrincipalKind::Member
        || principal.tenant_id != Some(tenant_id)
    {
        return problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "the caller is not allowed to add a member",
        );
    }
    let Some(actor_id) = principal.user_id else {
        return failure(SessionError::Unauthenticated);
    };
    if !principal.allows_command(crate::domain::CommandScope::Identity) {
        return failure(SessionError::InsufficientScope);
    }
    let key = match idempotency_key(&headers) {
        Ok(key) => key,
        Err(err) => return reject(err),
    };
    let parsed: MemberBody = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "validation_error",
                "request body is invalid",
            );
        }
    };
    let cmd = match member_command(key, tenant_id, actor_id, parsed) {
        Ok(cmd) => cmd,
        Err(err) => return reject(err),
    };
    match crate::usecase::create_member(&pool, &STORE, cmd).await {
        Ok(created) => (
            StatusCode::CREATED,
            Json(MemberCreatedBody {
                user_id: created.user_id,
                tenant_id: created.tenant_id,
                email: created.email,
                role: "member",
                kind: "member",
            }),
        )
            .into_response(),
        Err(err) => failure(err),
    }
}

#[utoipa::path(
    get,
    path = "/tenants/{tenant_id}",
    tag = "tenants",
    params(
        ("tenant_id" = String, Path, description = "Tenant id"),
        ("Authorization" = String, Header, description = "Bearer session token")
    ),
    responses(
        (status = 200, description = "Tenant", body = TenantBody),
        (status = 401, description = "Missing or revoked bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Tenant is not the session tenant", body = Problem, content_type = "application/problem+json")
    )
)]
async fn show_tenant(
    State(pool): State<chassis::PgPool>,
    Path(tenant_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let Some(token) = bearer(&headers) else {
        return failure(SessionError::Unauthenticated);
    };
    let tenant_id = match parse_tenant_id(&tenant_id) {
        Ok(tenant_id) => tenant_id,
        Err(err) => return reject(err),
    };
    match crate::usecase::tenant(&pool, &STORE, &token, tenant_id).await {
        Ok(tenant) => Json(tenant_body(tenant)).into_response(),
        Err(err) => failure(err),
    }
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant_id}/freeze",
    tag = "tenants",
    params(
        ("tenant_id" = String, Path, description = "Tenant id"),
        ("Authorization" = String, Header, description = "Bearer session token")
    ),
    responses(
        (status = 200, description = "Tenant is frozen", body = TenantBody),
        (status = 401, description = "Missing or revoked bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Tenant is not the session tenant", body = Problem, content_type = "application/problem+json")
    )
)]
async fn freeze_tenant(
    State(pool): State<chassis::PgPool>,
    Path(tenant_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let Some(token) = bearer(&headers) else {
        return failure(SessionError::Unauthenticated);
    };
    let tenant_id = match parse_tenant_id(&tenant_id) {
        Ok(tenant_id) => tenant_id,
        Err(err) => return reject(err),
    };
    match crate::usecase::freeze(&pool, &STORE, &token, tenant_id).await {
        Ok(tenant) => Json(tenant_body(tenant)).into_response(),
        Err(err) => failure(err),
    }
}

fn register_command(key: String, body: RegisterBody) -> Result<RegisterCommand, Rejected> {
    Ok(RegisterCommand {
        idempotency_key: key,
        tenant_name: TenantName::parse(&body.tenant_name).map_err(invalid)?,
        email: Email::parse(&body.email).map_err(invalid)?,
        password: Password::parse(&body.password).map_err(invalid)?,
    })
}

fn member_command(
    key: String,
    tenant_id: Uuid,
    actor_id: Uuid,
    body: MemberBody,
) -> Result<CreateMemberCommand, Rejected> {
    Ok(CreateMemberCommand {
        idempotency_key: key,
        tenant_id,
        actor_id,
        email: Email::parse(&body.email).map_err(invalid)?,
        password: Password::parse(&body.password).map_err(invalid)?,
    })
}

fn login_command(body: LoginBody) -> Result<LoginCommand, Rejected> {
    let tenant_id = Uuid::parse_str(body.tenant_id.trim()).map_err(|_| Rejected {
        status: StatusCode::BAD_REQUEST,
        code: "validation_error",
        detail: "tenant id must be a uuid",
    })?;
    Ok(LoginCommand {
        tenant_id,
        email: Email::parse(&body.email).map_err(invalid)?,
        password: Password::parse(&body.password).map_err(invalid)?,
    })
}

pub(super) struct Rejected {
    status: StatusCode,
    code: &'static str,
    detail: &'static str,
}

pub(super) fn reject(err: Rejected) -> Response {
    problem(err.status, err.code, err.detail)
}

pub(super) fn invalid(detail: &'static str) -> Rejected {
    Rejected {
        status: StatusCode::BAD_REQUEST,
        code: "validation_error",
        detail,
    }
}

pub(super) fn idempotency_key(headers: &HeaderMap) -> Result<String, Rejected> {
    let Some(value) = headers.get("idempotency-key") else {
        return Err(Rejected {
            status: StatusCode::BAD_REQUEST,
            code: "idempotency_key_required",
            detail: "idempotency key is required",
        });
    };
    let Ok(key) = value.to_str() else {
        return Err(invalid("idempotency key is invalid"));
    };
    let key = key.trim();
    if key.is_empty() {
        return Err(Rejected {
            status: StatusCode::BAD_REQUEST,
            code: "idempotency_key_required",
            detail: "idempotency key is required",
        });
    }
    if key.len() > 200 || key.chars().any(|c| c.is_control()) {
        return Err(invalid("idempotency key is invalid"));
    }
    Ok(key.to_string())
}

pub(super) fn bearer(headers: &HeaderMap) -> Option<String> {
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

fn parse_tenant_id(raw: &str) -> Result<Uuid, Rejected> {
    Uuid::parse_str(raw.trim()).map_err(|_| Rejected {
        status: StatusCode::BAD_REQUEST,
        code: "validation_error",
        detail: "tenant id must be a uuid",
    })
}

fn tenant_body(tenant: TenantState) -> TenantBody {
    TenantBody {
        tenant_id: tenant.tenant_id,
        name: tenant.name,
        frozen: tenant.access.is_frozen(),
    }
}

fn operator_body(issued: IssuedOperator) -> OperatorSessionBody {
    OperatorSessionBody {
        token: issued.token,
        token_type: "Bearer",
        kind: "operator",
    }
}

fn session_body(issued: IssuedSession) -> SessionBody {
    SessionBody {
        token: issued.token,
        token_type: "Bearer",
        tenant_id: issued.tenant_id,
        user_id: issued.user_id,
        email: issued.email,
    }
}

pub(super) fn failure(err: SessionError) -> Response {
    match err {
        SessionError::InvalidCredentials => problem(
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
            "email or password is wrong",
        ),
        SessionError::AccountLocked => problem(
            StatusCode::UNAUTHORIZED,
            "account_locked",
            "this account is locked",
        ),
        SessionError::TenantFrozen => problem(
            StatusCode::FORBIDDEN,
            "tenant_frozen",
            "this tenant is frozen",
        ),
        SessionError::TenantNotFound => problem(
            StatusCode::NOT_FOUND,
            "tenant_not_found",
            "tenant was not found",
        ),
        SessionError::Unauthenticated => problem(
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
            "bearer token is missing or no longer valid",
        ),
        SessionError::Forbidden => problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "the caller is not allowed to add a member",
        ),
        SessionError::InsufficientScope => problem(
            StatusCode::FORBIDDEN,
            "scope_denied",
            "this token cannot call identity commands",
        ),
        SessionError::NotFound => problem(
            StatusCode::NOT_FOUND,
            "token_not_found",
            "management token was not found",
        ),
        SessionError::Conflict => problem(
            StatusCode::CONFLICT,
            "email_taken",
            "email is already registered in this tenant",
        ),
        SessionError::IdempotencyMismatch => problem(
            StatusCode::CONFLICT,
            "idempotency_fingerprint_mismatch",
            "idempotency key was already used with a different request",
        ),
        SessionError::Password => {
            tracing::warn!("password hash failed");
            problem(
                StatusCode::INTERNAL_SERVER_ERROR,
                "password_hash_error",
                "password could not be hashed",
            )
        }
        SessionError::Database(message) => {
            tracing::warn!(error = %message, "identity request failed");
            problem(
                StatusCode::INTERNAL_SERVER_ERROR,
                "database_error",
                "the database could not complete the request",
            )
        }
    }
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
