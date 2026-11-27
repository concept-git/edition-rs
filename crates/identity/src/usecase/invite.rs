use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{IdentityStore, SessionError, Tx};
use crate::domain::{
    CommandScope, Email, InvitationDenial, InvitationStatus, Password, Role, TeamName,
    owner_deletion_refused,
};

#[derive(Debug)]
pub enum InviteError {
    Unauthenticated,
    Forbidden,
    InsufficientScope,
    IdempotencyMismatch,
    TeamNotFound,
    InvitationNotFound,
    InvitationExpired,
    InvitationAlreadyAccepted,
    InvitationRequired,
    LastOwner,
    UserNotFound,
    TeamNameTaken,
    SameUser,
    Password,
    Database(String),
}

impl std::fmt::Display for InviteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unauthenticated => f.write_str("unauthenticated"),
            Self::Forbidden => f.write_str("forbidden"),
            Self::InsufficientScope => f.write_str("insufficient scope"),
            Self::IdempotencyMismatch => f.write_str("idempotency fingerprint mismatch"),
            Self::TeamNotFound => f.write_str("team was not found"),
            Self::InvitationNotFound => f.write_str("invitation was not found"),
            Self::InvitationExpired => f.write_str("invitation has expired"),
            Self::InvitationAlreadyAccepted => f.write_str("invitation was already accepted"),
            Self::InvitationRequired => {
                f.write_str("joining a team requires an accepted invitation")
            }
            Self::LastOwner => f.write_str("the last owner cannot be deleted"),
            Self::UserNotFound => f.write_str("user was not found"),
            Self::TeamNameTaken => f.write_str("team name is taken"),
            Self::SameUser => f.write_str("ownership must move to a different user"),
            Self::Password => f.write_str("password hash error"),
            Self::Database(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for InviteError {}

pub struct CreateTeam {
    pub tenant_id: Uuid,
    pub idempotency_key: String,
    pub name: TeamName,
}

pub struct CreateInvitation {
    pub tenant_id: Uuid,
    pub idempotency_key: String,
    pub team_id: Uuid,
    pub email: Email,
}

pub struct AcceptInvitation {
    pub tenant_id: Uuid,
    pub idempotency_key: String,
    pub token: String,
    pub password: Password,
}

pub struct TransferOwnership {
    pub tenant_id: Uuid,
    pub idempotency_key: String,
    pub user_id: Uuid,
}

pub struct DeleteUser {
    pub tenant_id: Uuid,
    pub idempotency_key: String,
    pub user_id: Uuid,
}

pub struct JoinTeam {
    pub tenant_id: Uuid,
    pub team_id: Uuid,
    pub user_id: Uuid,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
pub struct TeamCreated {
    pub team_id: Uuid,
    pub name: String,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
pub struct InvitationCreated {
    pub invitation_id: Uuid,
    pub team_id: Uuid,
    pub email: String,
    pub expires_at: String,
    #[serde(skip)]
    pub accept_token: Option<String>,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
pub struct AcceptedInvitation {
    pub user_id: Uuid,
    pub team_id: Uuid,
    pub email: String,
    pub role: String,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
pub struct OwnershipTransferred {
    pub owner_id: Uuid,
    pub previous_owner_id: Uuid,
}

#[derive(Serialize, Deserialize)]
struct DeletedUser {
    deleted: bool,
}

pub struct MemberView {
    pub user_id: Uuid,
    pub email: String,
}

pub struct NewInvitation<'a> {
    pub invitation_id: Uuid,
    pub tenant_id: Uuid,
    pub team_id: Uuid,
    pub email: &'a str,
    pub token_hash: &'a [u8],
}

pub struct InvitationRecord {
    pub invitation_id: Uuid,
    pub team_id: Uuid,
    pub email: String,
    pub accepted: bool,
    pub expired: bool,
}

pub struct LockedUser {
    pub user_id: Uuid,
    pub role: Role,
}

pub trait InviteStore {
    async fn lock_scope(&self, tx: &mut Tx, scope: &str) -> Result<(), InviteError>;

    async fn insert_team(
        &self,
        tx: &mut Tx,
        team_id: Uuid,
        tenant_id: Uuid,
        name: &str,
    ) -> Result<(), InviteError>;

    async fn team_exists(&self, tx: &mut Tx, team_id: Uuid) -> Result<bool, InviteError>;

    async fn insert_invitation(
        &self,
        tx: &mut Tx,
        invitation: NewInvitation<'_>,
    ) -> Result<String, InviteError>;

    async fn find_invitation(
        &self,
        tx: &mut Tx,
        token_hash: &[u8],
    ) -> Result<Option<InvitationRecord>, InviteError>;

    async fn mark_accepted(&self, tx: &mut Tx, invitation_id: Uuid) -> Result<bool, InviteError>;

    async fn insert_membership(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
        team_id: Uuid,
        user_id: Uuid,
    ) -> Result<(), InviteError>;

    async fn list_members(
        &self,
        tx: &mut Tx,
        team_id: Uuid,
    ) -> Result<Vec<MemberView>, InviteError>;

    async fn lock_users(&self, tx: &mut Tx, user_id: Uuid) -> Result<Vec<LockedUser>, InviteError>;

    async fn user_email(&self, tx: &mut Tx, user_id: Uuid) -> Result<Option<String>, InviteError>;

    async fn set_role(&self, tx: &mut Tx, user_id: Uuid, role: Role) -> Result<(), InviteError>;

    async fn delete_user(&self, tx: &mut Tx, user_id: Uuid) -> Result<(), InviteError>;
}

pub async fn create_team(
    pool: &chassis::PgPool,
    identities: &impl IdentityStore,
    invites: &impl InviteStore,
    token: &str,
    cmd: CreateTeam,
) -> Result<TeamCreated, InviteError> {
    let (_actor, mut tx) = open_owner(pool, identities, token, cmd.tenant_id).await?;
    let fingerprint = fingerprint(&serde_json::json!({
        "op": "create_team",
        "tenant_id": cmd.tenant_id,
        "name": cmd.name.as_str(),
    }));
    invites
        .lock_scope(&mut tx, &scope(cmd.tenant_id, &cmd.idempotency_key))
        .await?;
    if let Some(created) =
        replay::<TeamCreated>(&mut tx, &cmd.idempotency_key, &fingerprint).await?
    {
        tx.commit().await.map_err(db)?;
        return Ok(created);
    }
    let created = TeamCreated {
        team_id: Uuid::now_v7(),
        name: cmd.name.as_str().to_string(),
    };
    invites
        .insert_team(&mut tx, created.team_id, cmd.tenant_id, &created.name)
        .await?;
    remember(&mut tx, &cmd.idempotency_key, &fingerprint, &created).await?;
    tx.commit().await.map_err(db)?;
    Ok(created)
}

pub async fn create_invitation(
    pool: &chassis::PgPool,
    identities: &impl IdentityStore,
    invites: &impl InviteStore,
    token: &str,
    cmd: CreateInvitation,
) -> Result<InvitationCreated, InviteError> {
    let (_actor, mut tx) = open_owner(pool, identities, token, cmd.tenant_id).await?;
    let fingerprint = fingerprint(&serde_json::json!({
        "op": "create_invitation",
        "tenant_id": cmd.tenant_id,
        "team_id": cmd.team_id,
        "email": cmd.email.as_str(),
    }));
    invites
        .lock_scope(&mut tx, &scope(cmd.tenant_id, &cmd.idempotency_key))
        .await?;
    if let Some(mut created) =
        replay::<InvitationCreated>(&mut tx, &cmd.idempotency_key, &fingerprint).await?
    {
        created.accept_token = None;
        tx.commit().await.map_err(db)?;
        return Ok(created);
    }
    if !invites.team_exists(&mut tx, cmd.team_id).await? {
        return Err(InviteError::TeamNotFound);
    }
    let accept_token = super::new_token();
    let token_hash = super::sha256(accept_token.as_bytes());
    let invitation_id = Uuid::now_v7();
    let expires_at = invites
        .insert_invitation(
            &mut tx,
            NewInvitation {
                invitation_id,
                tenant_id: cmd.tenant_id,
                team_id: cmd.team_id,
                email: cmd.email.as_str(),
                token_hash: &token_hash,
            },
        )
        .await?;
    let created = InvitationCreated {
        invitation_id,
        team_id: cmd.team_id,
        email: cmd.email.as_str().to_string(),
        expires_at,
        accept_token: Some(accept_token),
    };
    remember(&mut tx, &cmd.idempotency_key, &fingerprint, &created).await?;
    tx.commit().await.map_err(db)?;
    Ok(created)
}

pub async fn accept_invitation(
    pool: &chassis::PgPool,
    identities: &impl IdentityStore,
    invites: &impl InviteStore,
    cmd: AcceptInvitation,
) -> Result<AcceptedInvitation, InviteError> {
    let password_hash =
        chassis::hash_password(cmd.password.as_str()).map_err(|_| InviteError::Password)?;
    let mut tx = chassis::begin(pool, cmd.tenant_id).await.map_err(db)?;
    let fingerprint = fingerprint(&serde_json::json!({
        "op": "accept_invitation",
        "tenant_id": cmd.tenant_id,
        "token": cmd.token,
        "password": cmd.password.as_str(),
    }));
    invites
        .lock_scope(&mut tx, &scope(cmd.tenant_id, &cmd.idempotency_key))
        .await?;
    if let Some(accepted) =
        replay::<AcceptedInvitation>(&mut tx, &cmd.idempotency_key, &fingerprint).await?
    {
        tx.commit().await.map_err(db)?;
        return Ok(accepted);
    }

    let token_hash = super::sha256(cmd.token.as_bytes());
    let Some(invitation) = invites.find_invitation(&mut tx, &token_hash).await? else {
        return Err(InviteError::InvitationNotFound);
    };
    match InvitationStatus::from_row(invitation.accepted, invitation.expired).accept() {
        Ok(()) => {}
        Err(InvitationDenial::AlreadyAccepted) => {
            return Err(InviteError::InvitationAlreadyAccepted);
        }
        Err(InvitationDenial::Expired) => return Err(InviteError::InvitationExpired),
    }

    let user = match identities
        .find_user_by_email(&mut tx, &invitation.email)
        .await
        .map_err(session_err)?
    {
        Some(existing) => {
            let account = identities
                .find_account(&mut tx, existing.user_id)
                .await
                .map_err(session_err)?
                .ok_or_else(|| InviteError::Database("invited user has no account".into()))?;
            (account.user_id, account.role)
        }
        None => {
            let user_id = Uuid::now_v7();
            identities
                .insert_user(
                    &mut tx,
                    super::NewUser {
                        user_id,
                        tenant_id: cmd.tenant_id,
                        email: &invitation.email,
                        password_hash: &password_hash,
                        role: Role::Member,
                    },
                )
                .await
                .map_err(session_err)?;
            (user_id, Role::Member)
        }
    };
    invites
        .insert_membership(&mut tx, cmd.tenant_id, invitation.team_id, user.0)
        .await?;
    if !invites
        .mark_accepted(&mut tx, invitation.invitation_id)
        .await?
    {
        return Err(refusal_after_race(&mut tx, invites, &token_hash).await);
    }
    let accepted = AcceptedInvitation {
        user_id: user.0,
        team_id: invitation.team_id,
        email: invitation.email,
        role: user.1.as_str().to_string(),
    };
    remember(&mut tx, &cmd.idempotency_key, &fingerprint, &accepted).await?;
    tx.commit().await.map_err(db)?;
    Ok(accepted)
}

pub async fn list_members(
    pool: &chassis::PgPool,
    identities: &impl IdentityStore,
    invites: &impl InviteStore,
    token: &str,
    tenant_id: Uuid,
    team_id: Uuid,
) -> Result<Vec<MemberView>, InviteError> {
    let (_actor, mut tx) = open_owner(pool, identities, token, tenant_id).await?;
    if !invites.team_exists(&mut tx, team_id).await? {
        return Err(InviteError::TeamNotFound);
    }
    let members = invites.list_members(&mut tx, team_id).await?;
    tx.commit().await.map_err(db)?;
    Ok(members)
}

/// Direct membership is not a way in. A person becomes a member only by
/// accepting an invitation.
pub async fn join_team(
    pool: &chassis::PgPool,
    identities: &impl IdentityStore,
    invites: &impl InviteStore,
    token: &str,
    cmd: JoinTeam,
) -> Result<(), InviteError> {
    let (_actor, mut tx) = open_session(pool, identities, token, cmd.tenant_id).await?;
    if !invites.team_exists(&mut tx, cmd.team_id).await? {
        return Err(InviteError::TeamNotFound);
    }
    let _ = cmd.user_id;
    Err(InviteError::InvitationRequired)
}

pub async fn transfer_ownership(
    pool: &chassis::PgPool,
    identities: &impl IdentityStore,
    invites: &impl InviteStore,
    token: &str,
    cmd: TransferOwnership,
) -> Result<OwnershipTransferred, InviteError> {
    let (actor, mut tx) = open_owner(pool, identities, token, cmd.tenant_id).await?;
    let fingerprint = fingerprint(&serde_json::json!({
        "op": "transfer_ownership",
        "tenant_id": cmd.tenant_id,
        "user_id": cmd.user_id,
    }));
    invites
        .lock_scope(&mut tx, &scope(cmd.tenant_id, &cmd.idempotency_key))
        .await?;
    if let Some(transferred) =
        replay::<OwnershipTransferred>(&mut tx, &cmd.idempotency_key, &fingerprint).await?
    {
        tx.commit().await.map_err(db)?;
        return Ok(transferred);
    }
    if cmd.user_id == actor.user_id {
        return Err(InviteError::SameUser);
    }
    let locked = invites.lock_users(&mut tx, cmd.user_id).await?;
    if !locked.iter().any(|user| user.user_id == cmd.user_id) {
        return Err(InviteError::UserNotFound);
    }
    invites.set_role(&mut tx, cmd.user_id, Role::Owner).await?;
    invites
        .set_role(&mut tx, actor.user_id, Role::Member)
        .await?;
    let transferred = OwnershipTransferred {
        owner_id: cmd.user_id,
        previous_owner_id: actor.user_id,
    };
    remember(&mut tx, &cmd.idempotency_key, &fingerprint, &transferred).await?;
    tx.commit().await.map_err(db)?;
    Ok(transferred)
}

pub async fn delete_user(
    pool: &chassis::PgPool,
    identities: &impl IdentityStore,
    invites: &impl InviteStore,
    token: &str,
    cmd: DeleteUser,
) -> Result<(), InviteError> {
    let (_actor, mut tx) = open_owner(pool, identities, token, cmd.tenant_id).await?;
    let fingerprint = fingerprint(&serde_json::json!({
        "op": "delete_user",
        "tenant_id": cmd.tenant_id,
        "user_id": cmd.user_id,
    }));
    invites
        .lock_scope(&mut tx, &scope(cmd.tenant_id, &cmd.idempotency_key))
        .await?;
    if replay::<DeletedUser>(&mut tx, &cmd.idempotency_key, &fingerprint)
        .await?
        .is_some()
    {
        tx.commit().await.map_err(db)?;
        return Ok(());
    }
    let locked = invites.lock_users(&mut tx, cmd.user_id).await?;
    let Some(target) = locked.iter().find(|user| user.user_id == cmd.user_id) else {
        return Err(InviteError::UserNotFound);
    };
    let owner_count = locked
        .iter()
        .filter(|user| user.role == Role::Owner)
        .count();
    if owner_deletion_refused(owner_count, target.role == Role::Owner) {
        return Err(InviteError::LastOwner);
    }
    let Some(email) = invites.user_email(&mut tx, cmd.user_id).await? else {
        return Err(InviteError::UserNotFound);
    };
    erase_credentials(&mut tx, identities, cmd.user_id).await?;
    invites.delete_user(&mut tx, cmd.user_id).await?;
    let erased = serde_json::to_vec(&serde_json::json!({
        "user_id": cmd.user_id,
        "email": email,
    }))
    .map_err(db)?;
    chassis::enqueue(&mut tx, super::USER_ERASED, &erased)
        .await
        .map_err(db)?;
    remember(
        &mut tx,
        &cmd.idempotency_key,
        &fingerprint,
        &DeletedUser { deleted: true },
    )
    .await?;
    tx.commit().await.map_err(db)?;
    Ok(())
}

async fn erase_credentials(
    tx: &mut Tx,
    identities: &impl IdentityStore,
    user_id: Uuid,
) -> Result<(), InviteError> {
    let held = identities
        .credentials_for_member(tx, user_id)
        .await
        .map_err(session_err)?;
    let stored = held
        .iter()
        .map(|row| super::stored_credential(&row.credential))
        .collect::<Result<Vec<_>, _>>()
        .map_err(session_err)?;
    let steps = credential::anonymize(user_id, &stored);
    if steps.is_empty() {
        return Ok(());
    }
    let mut revoked = Vec::new();
    let mut cleared = Vec::new();
    for step in steps {
        match step {
            credential::Anonymize::RevokeManagement { token } => {
                let revoked_row = identities
                    .mark_credential_revoked(tx, token)
                    .await
                    .map_err(session_err)?;
                if !revoked_row {
                    return Err(InviteError::Database(
                        "management credential was not revoked".into(),
                    ));
                }
                revoked.push(token);
            }
            credential::Anonymize::ClearApiIssuer { token } => {
                let Some(row) = held.iter().find(|row| row.credential.token_id == token) else {
                    return Err(InviteError::Database("api credential was not found".into()));
                };
                let next = super::replaced_api_hash(&row.token_hash);
                identities
                    .clear_api_issuer(tx, token, next.as_bytes())
                    .await
                    .map_err(session_err)?;
                cleared.push(token);
            }
        }
    }
    let fact = serde_json::to_vec(&serde_json::json!({
        "revoked": revoked,
        "cleared": cleared,
    }))
    .map_err(db)?;
    chassis::enqueue(tx, super::CREDENTIAL_ANONYMIZED, &fact)
        .await
        .map_err(db)?;
    Ok(())
}

async fn open_owner(
    pool: &chassis::PgPool,
    identities: &impl IdentityStore,
    token: &str,
    tenant_id: Uuid,
) -> Result<(super::Account, Tx), InviteError> {
    let (account, tx) = open_session(pool, identities, token, tenant_id).await?;
    if account.role != Role::Owner {
        return Err(InviteError::Forbidden);
    }
    Ok((account, tx))
}

async fn open_session(
    pool: &chassis::PgPool,
    identities: &impl IdentityStore,
    token: &str,
    tenant_id: Uuid,
) -> Result<(super::Account, Tx), InviteError> {
    let principal = super::authenticate(pool, identities, token)
        .await
        .map_err(session_err)?;
    let (actor_tenant, user_id) =
        super::require_scope(&principal, CommandScope::Identity).map_err(session_err)?;
    if actor_tenant != tenant_id {
        return Err(InviteError::Forbidden);
    }
    let mut tx = chassis::begin(pool, actor_tenant).await.map_err(db)?;
    let Some(account) = identities
        .find_account(&mut tx, user_id)
        .await
        .map_err(session_err)?
    else {
        return Err(InviteError::Unauthenticated);
    };
    Ok((account, tx))
}

async fn refusal_after_race(
    tx: &mut Tx,
    invites: &impl InviteStore,
    token_hash: &[u8],
) -> InviteError {
    match invites.find_invitation(tx, token_hash).await {
        Ok(Some(invitation)) => {
            match InvitationStatus::from_row(invitation.accepted, invitation.expired).accept() {
                Err(InvitationDenial::Expired) => InviteError::InvitationExpired,
                _ => InviteError::InvitationAlreadyAccepted,
            }
        }
        Ok(None) => InviteError::InvitationNotFound,
        Err(err) => err,
    }
}

async fn replay<T: for<'de> Deserialize<'de>>(
    tx: &mut Tx,
    key: &str,
    fingerprint: &[u8],
) -> Result<Option<T>, InviteError> {
    match chassis::lookup_idempotency(tx, key, fingerprint)
        .await
        .map_err(idem)?
    {
        chassis::Idempotency::New => Ok(None),
        chassis::Idempotency::Replay(body) => {
            let value = serde_json::from_slice(&body).map_err(db)?;
            Ok(Some(value))
        }
    }
}

async fn remember(
    tx: &mut Tx,
    key: &str,
    fingerprint: &[u8],
    body: &impl Serialize,
) -> Result<(), InviteError> {
    let bytes = serde_json::to_vec(body).map_err(db)?;
    chassis::store_idempotency(tx, key, fingerprint, &bytes)
        .await
        .map_err(idem)?;
    Ok(())
}

fn scope(tenant_id: Uuid, key: &str) -> String {
    format!("{tenant_id}\n{key}")
}

fn fingerprint(value: &serde_json::Value) -> [u8; 32] {
    let body = serde_json::to_vec(value).expect("fingerprint json");
    super::sha256(&body)
}

fn db(err: impl ToString) -> InviteError {
    InviteError::Database(err.to_string())
}

fn idem(err: chassis::IdempotencyError) -> InviteError {
    match err {
        chassis::IdempotencyError::FingerprintMismatch => InviteError::IdempotencyMismatch,
        chassis::IdempotencyError::Database(err) => db(err),
    }
}

fn session_err(err: SessionError) -> InviteError {
    match err {
        SessionError::Unauthenticated => InviteError::Unauthenticated,
        SessionError::InsufficientScope => InviteError::InsufficientScope,
        SessionError::IdempotencyMismatch => InviteError::IdempotencyMismatch,
        SessionError::Password => InviteError::Password,
        SessionError::Forbidden => InviteError::Forbidden,
        SessionError::NotFound
        | SessionError::InvalidCredentials
        | SessionError::AccountLocked
        | SessionError::TenantFrozen
        | SessionError::TenantNotFound
        | SessionError::Conflict
        | SessionError::Database(_) => InviteError::Database(err.to_string()),
    }
}
