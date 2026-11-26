use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::PgStore;
use super::http::{Problem, bearer, idempotency_key, invalid, problem, reject};
use crate::domain::{Email, Password, TeamName};
use crate::usecase::{
    AcceptInvitation, CreateInvitation, CreateTeam, DeleteUser, InviteError, JoinTeam,
    TransferOwnership,
};

const STORE: PgStore = PgStore;

pub(super) fn routes() -> Router<chassis::PgPool> {
    Router::new()
        .route("/tenants/{tenant}/teams", post(create_team))
        .route(
            "/tenants/{tenant}/teams/{team}/members",
            get(list_members).post(join_team),
        )
        .route(
            "/tenants/{tenant}/teams/ownership",
            post(transfer_ownership),
        )
        .route(
            "/tenants/{tenant}/teams/owners/{user}",
            delete(delete_owner),
        )
        .route("/tenants/{tenant}/invitations", post(create_invitation))
        .route(
            "/tenants/{tenant}/invitations/{token}/accept",
            post(accept_invitation),
        )
}

#[derive(Deserialize, ToSchema)]
pub(super) struct CreateTeamBody {
    name: String,
}

#[derive(Serialize, ToSchema)]
pub(super) struct TeamBody {
    team_id: Uuid,
    name: String,
}

#[derive(Deserialize, ToSchema)]
pub(super) struct CreateInvitationBody {
    #[schema(format = Uuid)]
    team_id: String,
    #[schema(format = Email)]
    email: String,
}

#[derive(Serialize, ToSchema)]
pub(super) struct InvitationBody {
    invitation_id: Uuid,
    team_id: Uuid,
    email: String,
    expires_at: String,
}

#[derive(Deserialize, ToSchema)]
pub(super) struct AcceptBody {
    #[schema(format = Password)]
    password: String,
}

#[derive(Serialize, ToSchema)]
pub(super) struct AcceptedBody {
    user_id: Uuid,
    team_id: Uuid,
    email: String,
    role: String,
}

#[derive(Deserialize, ToSchema)]
pub(super) struct JoinBody {
    #[schema(format = Uuid)]
    user_id: String,
}

#[derive(Serialize, ToSchema)]
pub(super) struct TeamMemberBody {
    user_id: Uuid,
    email: String,
}

#[derive(Serialize, ToSchema)]
pub(super) struct MembersBody {
    members: Vec<TeamMemberBody>,
}

#[derive(Deserialize, ToSchema)]
pub(super) struct TransferBody {
    #[schema(format = Uuid)]
    user_id: String,
}

#[derive(Serialize, ToSchema)]
pub(super) struct OwnershipBody {
    owner_id: Uuid,
    previous_owner_id: Uuid,
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/teams",
    tag = "teams",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("Authorization" = String, Header, description = "Bearer session token"),
        ("Idempotency-Key" = String, Header, description = "Same key and same body returns the first team")
    ),
    request_body = CreateTeamBody,
    responses(
        (status = 201, description = "Team created", body = TeamBody),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Not an owner", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key reused with a different body, or team name taken", body = Problem, content_type = "application/problem+json")
    )
)]
pub(super) async fn create_team(
    State(pool): State<chassis::PgPool>,
    Path(tenant): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (tenant_id, key) = match tenant_and_key(&tenant, &headers) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let parsed: CreateTeamBody = match json_body(&body) {
        Ok(parsed) => parsed,
        Err(response) => return response,
    };
    let name = match TeamName::parse(&parsed.name) {
        Ok(name) => name,
        Err(detail) => return reject(invalid(detail)),
    };
    let Some(token) = bearer(&headers) else {
        return invite_failure(InviteError::Unauthenticated);
    };
    match crate::usecase::create_team(
        &pool,
        &STORE,
        &STORE,
        &token,
        CreateTeam {
            tenant_id,
            idempotency_key: key,
            name,
        },
    )
    .await
    {
        Ok(created) => (
            StatusCode::CREATED,
            Json(TeamBody {
                team_id: created.team_id,
                name: created.name,
            }),
        )
            .into_response(),
        Err(err) => invite_failure(err),
    }
}

#[utoipa::path(
    get,
    path = "/tenants/{tenant}/teams/{team}/members",
    tag = "teams",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("team" = Uuid, Path, description = "Team id"),
        ("Authorization" = String, Header, description = "Bearer session token")
    ),
    responses(
        (status = 200, description = "People who accepted an invitation to this team", body = MembersBody),
        (status = 401, description = "Missing bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Team was not found", body = Problem, content_type = "application/problem+json")
    )
)]
pub(super) async fn list_members(
    State(pool): State<chassis::PgPool>,
    Path((tenant, team)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let tenant_id = match parse_uuid(&tenant, "tenant id must be a uuid") {
        Ok(id) => id,
        Err(response) => return response,
    };
    let team_id = match parse_uuid(&team, "team id must be a uuid") {
        Ok(id) => id,
        Err(response) => return response,
    };
    let Some(token) = bearer(&headers) else {
        return invite_failure(InviteError::Unauthenticated);
    };
    match crate::usecase::list_members(&pool, &STORE, &STORE, &token, tenant_id, team_id).await {
        Ok(members) => Json(MembersBody {
            members: members
                .into_iter()
                .map(|member| TeamMemberBody {
                    user_id: member.user_id,
                    email: member.email,
                })
                .collect(),
        })
        .into_response(),
        Err(err) => invite_failure(err),
    }
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/teams/{team}/members",
    tag = "teams",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("team" = Uuid, Path, description = "Team id"),
        ("Authorization" = String, Header, description = "Bearer session token"),
        ("Idempotency-Key" = String, Header, description = "Required on management writes")
    ),
    request_body = JoinBody,
    responses(
        (status = 403, description = "Membership only follows an accepted invitation", body = Problem, content_type = "application/problem+json"),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Team was not found", body = Problem, content_type = "application/problem+json")
    )
)]
pub(super) async fn join_team(
    State(pool): State<chassis::PgPool>,
    Path((tenant, team)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (tenant_id, _key) = match tenant_and_key(&tenant, &headers) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let team_id = match parse_uuid(&team, "team id must be a uuid") {
        Ok(id) => id,
        Err(response) => return response,
    };
    let parsed: JoinBody = match json_body(&body) {
        Ok(parsed) => parsed,
        Err(response) => return response,
    };
    let user_id = match parse_uuid(&parsed.user_id, "user id must be a uuid") {
        Ok(id) => id,
        Err(response) => return response,
    };
    let Some(token) = bearer(&headers) else {
        return invite_failure(InviteError::Unauthenticated);
    };
    match crate::usecase::join_team(
        &pool,
        &STORE,
        &STORE,
        &token,
        JoinTeam {
            tenant_id,
            team_id,
            user_id,
        },
    )
    .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => invite_failure(err),
    }
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/invitations",
    tag = "invitations",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("Authorization" = String, Header, description = "Bearer session token"),
        ("Idempotency-Key" = String, Header, description = "Same key and same body returns the first invitation")
    ),
    request_body = CreateInvitationBody,
    responses(
        (status = 201, description = "Invitation recorded. The accept link is in the message.", body = InvitationBody),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Team was not found", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key reused with a different body", body = Problem, content_type = "application/problem+json"),
        (status = 502, description = "Invitation could not be delivered", body = Problem, content_type = "application/problem+json")
    )
)]
pub(super) async fn create_invitation(
    State(pool): State<chassis::PgPool>,
    Path(tenant): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (tenant_id, key) = match tenant_and_key(&tenant, &headers) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let parsed: CreateInvitationBody = match json_body(&body) {
        Ok(parsed) => parsed,
        Err(response) => return response,
    };
    let team_id = match parse_uuid(&parsed.team_id, "team id must be a uuid") {
        Ok(id) => id,
        Err(response) => return response,
    };
    let email = match Email::parse(&parsed.email) {
        Ok(email) => email,
        Err(detail) => return reject(invalid(detail)),
    };
    let Some(token) = bearer(&headers) else {
        return invite_failure(InviteError::Unauthenticated);
    };
    let created = match crate::usecase::create_invitation(
        &pool,
        &STORE,
        &STORE,
        &token,
        CreateInvitation {
            tenant_id,
            idempotency_key: key,
            team_id,
            email,
        },
    )
    .await
    {
        Ok(created) => created,
        Err(err) => return invite_failure(err),
    };
    if let Some(accept_token) = created.accept_token.clone() {
        if let Err(message) =
            super::mail::deliver_invitation(&created.email, tenant_id, &accept_token).await
        {
            tracing::warn!(error = %message, "invitation mail failed");
            return problem(
                StatusCode::BAD_GATEWAY,
                "mail_delivery_failed",
                "invitation could not be delivered",
            );
        }
    }
    (
        StatusCode::CREATED,
        Json(InvitationBody {
            invitation_id: created.invitation_id,
            team_id: created.team_id,
            email: created.email,
            expires_at: created.expires_at,
        }),
    )
        .into_response()
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/invitations/{token}/accept",
    tag = "invitations",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("token" = String, Path, description = "Secret from the invitation message"),
        ("Idempotency-Key" = String, Header, description = "Same key and same body returns the first acceptance")
    ),
    request_body = AcceptBody,
    responses(
        (status = 201, description = "The invited person is now a member", body = AcceptedBody),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Invitation was not found", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Invitation expired, already accepted, or key reused", body = Problem, content_type = "application/problem+json")
    )
)]
pub(super) async fn accept_invitation(
    State(pool): State<chassis::PgPool>,
    Path((tenant, token)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let tenant_id = match parse_uuid(&tenant, "tenant id must be a uuid") {
        Ok(id) => id,
        Err(response) => return response,
    };
    let key = match idempotency_key(&headers) {
        Ok(key) => key,
        Err(err) => return reject(err),
    };
    let parsed: AcceptBody = match json_body(&body) {
        Ok(parsed) => parsed,
        Err(response) => return response,
    };
    let password = match Password::parse(&parsed.password) {
        Ok(password) => password,
        Err(detail) => return reject(invalid(detail)),
    };
    let token = token.trim();
    if token.is_empty() || token.len() > 200 || token.chars().any(|c| c.is_control()) {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "invitation token is invalid",
        );
    }
    match crate::usecase::accept_invitation(
        &pool,
        &STORE,
        &STORE,
        AcceptInvitation {
            tenant_id,
            idempotency_key: key,
            token: token.to_string(),
            password,
        },
    )
    .await
    {
        Ok(accepted) => (
            StatusCode::CREATED,
            Json(AcceptedBody {
                user_id: accepted.user_id,
                team_id: accepted.team_id,
                email: accepted.email,
                role: accepted.role,
            }),
        )
            .into_response(),
        Err(err) => invite_failure(err),
    }
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/teams/ownership",
    tag = "teams",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("Authorization" = String, Header, description = "Bearer session token"),
        ("Idempotency-Key" = String, Header, description = "Same key and same body returns the first transfer")
    ),
    request_body = TransferBody,
    responses(
        (status = 200, description = "Ownership moved to the named user", body = OwnershipBody),
        (status = 400, description = "Rejected input", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "User was not found", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key reused with a different body", body = Problem, content_type = "application/problem+json")
    )
)]
pub(super) async fn transfer_ownership(
    State(pool): State<chassis::PgPool>,
    Path(tenant): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (tenant_id, key) = match tenant_and_key(&tenant, &headers) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let parsed: TransferBody = match json_body(&body) {
        Ok(parsed) => parsed,
        Err(response) => return response,
    };
    let user_id = match parse_uuid(&parsed.user_id, "user id must be a uuid") {
        Ok(id) => id,
        Err(response) => return response,
    };
    let Some(token) = bearer(&headers) else {
        return invite_failure(InviteError::Unauthenticated);
    };
    match crate::usecase::transfer_ownership(
        &pool,
        &STORE,
        &STORE,
        &token,
        TransferOwnership {
            tenant_id,
            idempotency_key: key,
            user_id,
        },
    )
    .await
    {
        Ok(transferred) => Json(OwnershipBody {
            owner_id: transferred.owner_id,
            previous_owner_id: transferred.previous_owner_id,
        })
        .into_response(),
        Err(err) => invite_failure(err),
    }
}

#[utoipa::path(
    delete,
    path = "/tenants/{tenant}/teams/owners/{user}",
    tag = "teams",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("user" = Uuid, Path, description = "User id"),
        ("Authorization" = String, Header, description = "Bearer session token"),
        ("Idempotency-Key" = String, Header, description = "Same key returns the first deletion")
    ),
    responses(
        (status = 204, description = "User deleted"),
        (status = 401, description = "Missing bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "User was not found", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The last owner must transfer ownership first", body = Problem, content_type = "application/problem+json")
    )
)]
pub(super) async fn delete_owner(
    State(pool): State<chassis::PgPool>,
    Path((tenant, user)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let (tenant_id, key) = match tenant_and_key(&tenant, &headers) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let user_id = match parse_uuid(&user, "user id must be a uuid") {
        Ok(id) => id,
        Err(response) => return response,
    };
    let Some(token) = bearer(&headers) else {
        return invite_failure(InviteError::Unauthenticated);
    };
    match crate::usecase::delete_user(
        &pool,
        &STORE,
        &STORE,
        &token,
        DeleteUser {
            tenant_id,
            idempotency_key: key,
            user_id,
        },
    )
    .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => invite_failure(err),
    }
}

fn tenant_and_key(tenant: &str, headers: &HeaderMap) -> Result<(Uuid, String), Response> {
    let tenant_id = parse_uuid(tenant, "tenant id must be a uuid")?;
    let key = idempotency_key(headers).map_err(reject)?;
    Ok((tenant_id, key))
}

fn parse_uuid(value: &str, detail: &'static str) -> Result<Uuid, Response> {
    Uuid::parse_str(value.trim())
        .map_err(|_| problem(StatusCode::BAD_REQUEST, "validation_error", detail))
}

fn json_body<T: serde::de::DeserializeOwned>(bytes: &Bytes) -> Result<T, Response> {
    serde_json::from_slice(bytes).map_err(|_| {
        problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "request body is invalid",
        )
    })
}

fn invite_failure(err: InviteError) -> Response {
    let (status, code, detail) = match err {
        InviteError::Unauthenticated => (
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
            "bearer token is missing or no longer valid",
        ),
        InviteError::Forbidden => (
            StatusCode::FORBIDDEN,
            "forbidden",
            "the signed-in user cannot do that",
        ),
        InviteError::InsufficientScope => (
            StatusCode::FORBIDDEN,
            "insufficient_scope",
            "this token cannot call identity commands",
        ),
        InviteError::IdempotencyMismatch => (
            StatusCode::CONFLICT,
            "idempotency_fingerprint_mismatch",
            "idempotency key was already used with a different request",
        ),
        InviteError::TeamNotFound => (
            StatusCode::NOT_FOUND,
            "team_not_found",
            "team was not found",
        ),
        InviteError::InvitationNotFound => (
            StatusCode::NOT_FOUND,
            "invitation_not_found",
            "invitation was not found",
        ),
        InviteError::InvitationExpired => (
            StatusCode::CONFLICT,
            "invitation_expired",
            "invitation has expired",
        ),
        InviteError::InvitationAlreadyAccepted => (
            StatusCode::CONFLICT,
            "invitation_already_accepted",
            "invitation was already accepted",
        ),
        InviteError::InvitationRequired => (
            StatusCode::FORBIDDEN,
            "invitation_required",
            "joining a team requires an accepted invitation",
        ),
        InviteError::LastOwner => (
            StatusCode::CONFLICT,
            "last_owner",
            "the last owner must transfer ownership before they can be deleted",
        ),
        InviteError::UserNotFound => (
            StatusCode::NOT_FOUND,
            "user_not_found",
            "user was not found",
        ),
        InviteError::TeamNameTaken => (
            StatusCode::CONFLICT,
            "team_name_taken",
            "a team with that name already exists",
        ),
        InviteError::SameUser => (
            StatusCode::BAD_REQUEST,
            "validation_error",
            "ownership must move to a different user",
        ),
        InviteError::Password => {
            tracing::warn!("password hash failed");
            return problem(
                StatusCode::INTERNAL_SERVER_ERROR,
                "password_hash_error",
                "password could not be hashed",
            );
        }
        InviteError::Database(message) => {
            tracing::warn!(error = %message, "identity request failed");
            return problem(
                StatusCode::INTERNAL_SERVER_ERROR,
                "database_error",
                "the database could not complete the request",
            );
        }
    };
    problem(status, code, detail)
}
