use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::domain::{
    CommandScope, Credential, Email, FailureCount, Password, PrincipalKind, Role, ScopeSet,
    TenantAccess, TenantName,
};

mod invite;

pub use invite::*;

pub type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

pub const USER_REGISTERED: &str = "user.registered";
pub const USER_ERASED: &str = "user.erased";
pub const CREDENTIAL_ANONYMIZED: &str = "credential.anonymized";

#[derive(Debug)]
pub enum SessionError {
    InvalidCredentials,
    AccountLocked,
    TenantFrozen,
    TenantNotFound,
    Unauthenticated,
    Forbidden,
    Conflict,
    IdempotencyMismatch,
    InsufficientScope,
    NotFound,
    Password,
    Database(String),
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidCredentials => f.write_str("invalid credentials"),
            Self::AccountLocked => f.write_str("account locked"),
            Self::TenantFrozen => f.write_str("tenant frozen"),
            Self::TenantNotFound => f.write_str("tenant not found"),
            Self::Unauthenticated => f.write_str("unauthenticated"),
            Self::Forbidden => f.write_str("forbidden"),
            Self::Conflict => f.write_str("conflict"),
            Self::IdempotencyMismatch => f.write_str("idempotency fingerprint mismatch"),
            Self::InsufficientScope => f.write_str("insufficient scope"),
            Self::NotFound => f.write_str("management token was not found"),
            Self::Password => f.write_str("password hash error"),
            Self::Database(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for SessionError {}

pub struct RegisterCommand {
    pub idempotency_key: String,
    pub tenant_name: TenantName,
    pub email: Email,
    pub password: Password,
}

pub struct LoginCommand {
    pub tenant_id: Uuid,
    pub email: Email,
    pub password: Password,
}

#[derive(Serialize, Deserialize)]
pub struct IssuedSession {
    pub token: String,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub email: String,
}

pub struct Profile {
    pub user_id: Uuid,
    pub tenant_id: Uuid,
    pub email: String,
    pub role: Role,
}

pub struct Principal {
    pub kind: PrincipalKind,
    pub tenant_id: Option<Uuid>,
    pub user_id: Option<Uuid>,
    pub credential: Credential,
    /// Set when this caller is a stored credential. Sessions leave it empty.
    pub credential_id: Option<Uuid>,
    /// Set when this caller is `credential::Bearer::Api`. Sessions and management
    /// credentials leave it empty. An API bearer does not carry a user id.
    pub api: Option<credential::Bearer>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ApiDenial {
    OtherSpace,
    MissingScope,
}

impl Principal {
    pub fn api_space(&self) -> Option<Uuid> {
        match self.api {
            Some(credential::Bearer::Api { space, .. }) => Some(space),
            _ => None,
        }
    }

    /// Management commands. An API bearer is refused here: it does not inherit
    /// the issuer's grants. The machine carrier is only for management scopes.
    pub fn allows_command(&self, scope: CommandScope) -> bool {
        if let Some(bearer) = &self.api {
            return credential::permits_management(bearer, management_scope(scope));
        }
        self.credential.allows(scope)
    }

    pub fn permit_read(&self, space: Uuid) -> Result<(), ApiDenial> {
        self.permit(space, credential::ApiScope::Read)
    }

    pub fn permit_write(&self, space: Uuid) -> Result<(), ApiDenial> {
        self.permit(space, credential::ApiScope::Write)
    }

    pub fn permit_publish(&self, space: Uuid) -> Result<(), ApiDenial> {
        self.permit(space, credential::ApiScope::Publish)
    }

    fn permit(&self, space: Uuid, scope: credential::ApiScope) -> Result<(), ApiDenial> {
        let Some(bearer) = self.api else {
            return Err(ApiDenial::MissingScope);
        };
        credential::permit_api(&bearer, space, scope).map_err(|err| match err {
            credential::ApiDenial::OtherSpace => ApiDenial::OtherSpace,
            credential::ApiDenial::MissingScope | credential::ApiDenial::NotApi => {
                ApiDenial::MissingScope
            }
        })
    }
}

fn management_scope(scope: CommandScope) -> credential::ManagementScope {
    match scope {
        CommandScope::Identity => credential::ManagementScope::Identity,
        CommandScope::Content => credential::ManagementScope::Content,
        CommandScope::Release => credential::ManagementScope::Release,
        CommandScope::Delivery => credential::ManagementScope::Delivery,
        CommandScope::Audit => credential::ManagementScope::Audit,
    }
}

/// A member session clears every scope. A management credential must carry `scope`.
/// An API bearer does not inherit those scopes.
pub fn require_scope(
    principal: &Principal,
    scope: CommandScope,
) -> Result<(Uuid, Uuid), SessionError> {
    if principal.kind != PrincipalKind::Member {
        return Err(SessionError::Unauthenticated);
    }
    let Some(tenant_id) = principal.tenant_id else {
        return Err(SessionError::Unauthenticated);
    };
    if !principal.allows_command(scope) {
        return Err(SessionError::InsufficientScope);
    }
    let Some(user_id) = principal.user_id else {
        return Err(SessionError::Unauthenticated);
    };
    Ok((tenant_id, user_id))
}

pub enum Me {
    Member(Profile),
    Operator,
}

pub struct CreateMemberCommand {
    pub idempotency_key: String,
    pub tenant_id: Uuid,
    pub actor_id: Uuid,
    pub email: Email,
    pub password: Password,
}

#[derive(Serialize, Deserialize)]
pub struct CreatedMember {
    pub user_id: Uuid,
    pub tenant_id: Uuid,
    pub email: String,
    pub role: String,
}

pub struct IssuedOperator {
    pub token: String,
}

pub struct NewUser<'a> {
    pub user_id: Uuid,
    pub tenant_id: Uuid,
    pub email: &'a str,
    pub password_hash: &'a str,
    pub role: Role,
}

pub struct NewSession {
    pub session_id: Uuid,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub token_hash: Vec<u8>,
}

pub struct Credentials {
    pub user_id: Uuid,
    pub email: String,
    pub password_hash: String,
    pub failed_attempts: FailureCount,
}

pub struct TenantState {
    pub tenant_id: Uuid,
    pub name: String,
    pub access: TenantAccess,
}

pub struct Account {
    pub user_id: Uuid,
    pub email: String,
    pub role: Role,
}

pub struct SessionRecord {
    pub session_id: Uuid,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
}

pub trait IdentityStore {
    async fn lock_registration(&self, tx: &mut Tx, key: &str) -> Result<(), SessionError>;

    async fn find_claim(
        &self,
        pool: &chassis::PgPool,
        key: &str,
    ) -> Result<Option<Uuid>, SessionError>;

    async fn find_claim_in(&self, tx: &mut Tx, key: &str) -> Result<Option<Uuid>, SessionError>;

    async fn insert_claim(
        &self,
        tx: &mut Tx,
        key: &str,
        tenant_id: Uuid,
    ) -> Result<(), SessionError>;

    async fn insert_tenant(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
        name: &str,
    ) -> Result<(), SessionError>;

    async fn insert_user(&self, tx: &mut Tx, user: NewUser<'_>) -> Result<(), SessionError>;

    async fn find_user_by_email(
        &self,
        tx: &mut Tx,
        email: &str,
    ) -> Result<Option<Credentials>, SessionError>;

    async fn lock_user(
        &self,
        tx: &mut Tx,
        user_id: Uuid,
    ) -> Result<Option<Credentials>, SessionError>;

    async fn set_failed_attempts(
        &self,
        tx: &mut Tx,
        user_id: Uuid,
        attempts: FailureCount,
    ) -> Result<(), SessionError>;

    async fn find_tenant(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
    ) -> Result<Option<TenantState>, SessionError>;

    async fn lock_tenant(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
    ) -> Result<Option<TenantState>, SessionError>;

    async fn freeze_tenant(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
    ) -> Result<Option<TenantState>, SessionError>;

    async fn find_account(
        &self,
        tx: &mut Tx,
        user_id: Uuid,
    ) -> Result<Option<Account>, SessionError>;

    async fn insert_session(&self, tx: &mut Tx, session: &NewSession) -> Result<(), SessionError>;

    async fn revoke_session(&self, tx: &mut Tx, session_id: Uuid) -> Result<bool, SessionError>;

    async fn find_session(
        &self,
        pool: &chassis::PgPool,
        token_hash: &[u8],
    ) -> Result<Option<SessionRecord>, SessionError>;

    async fn lock_scope(&self, tx: &mut Tx, scope: &str) -> Result<(), SessionError>;

    async fn insert_operator_session(
        &self,
        pool: &chassis::PgPool,
        session_id: Uuid,
        token_hash: &[u8],
    ) -> Result<(), SessionError>;

    async fn operator_session_exists(
        &self,
        pool: &chassis::PgPool,
        token_hash: &[u8],
    ) -> Result<bool, SessionError>;

    async fn insert_management_credential(
        &self,
        tx: &mut Tx,
        credential: &NewManagementCredential<'_>,
    ) -> Result<(), SessionError>;

    async fn find_management_credential(
        &self,
        pool: &chassis::PgPool,
        token_hash: &[u8],
    ) -> Result<Option<ManagementCredentialRecord>, SessionError>;

    async fn list_management_credentials(
        &self,
        tx: &mut Tx,
        user_id: Uuid,
    ) -> Result<Vec<ManagementCredentialMeta>, SessionError>;

    async fn find_credential(
        &self,
        tx: &mut Tx,
        token_id: Uuid,
    ) -> Result<Option<CredentialRow>, SessionError>;

    async fn mark_credential_revoked(
        &self,
        tx: &mut Tx,
        token_id: Uuid,
    ) -> Result<bool, SessionError>;

    async fn insert_api_credential(
        &self,
        tx: &mut Tx,
        credential: &NewApiCredential<'_>,
    ) -> Result<(), SessionError>;

    async fn find_api_credential(
        &self,
        pool: &chassis::PgPool,
        token_hash: &[u8],
    ) -> Result<Option<ApiCredentialRecord>, SessionError>;

    async fn list_api_credentials(
        &self,
        tx: &mut Tx,
        user_id: Uuid,
    ) -> Result<Vec<ApiCredentialMeta>, SessionError>;

    async fn credentials_for_member(
        &self,
        tx: &mut Tx,
        user_id: Uuid,
    ) -> Result<Vec<HeldCredential>, SessionError>;

    async fn clear_api_issuer(
        &self,
        tx: &mut Tx,
        token_id: Uuid,
        token_hash: &[u8],
    ) -> Result<(), SessionError>;
}

pub struct NewManagementCredential<'a> {
    pub token_id: Uuid,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub token_hash: &'a [u8],
    pub scopes: &'a [String],
}

pub struct ManagementCredentialRecord {
    pub token_id: Uuid,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub scopes: Vec<String>,
}

pub struct ManagementCredentialMeta {
    pub token_id: Uuid,
    pub user_id: Uuid,
    pub scopes: Vec<String>,
    pub revoked: bool,
}

pub struct CredentialRow {
    pub token_id: Uuid,
    pub tenant_id: Uuid,
    pub user_id: Option<Uuid>,
    pub space_id: Option<Uuid>,
    pub kind: String,
    pub revoked: bool,
}

pub struct HeldCredential {
    pub credential: CredentialRow,
    pub token_hash: Vec<u8>,
}

pub struct NewApiCredential<'a> {
    pub token_id: Uuid,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub space_id: Uuid,
    pub name: &'a str,
    pub token_hash: &'a [u8],
    pub scopes: &'a [String],
}

pub struct ApiCredentialRecord {
    pub token_id: Uuid,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub scopes: Vec<String>,
}

pub struct ApiCredentialMeta {
    pub token_id: Uuid,
    pub name: String,
    pub space_id: Uuid,
    pub scopes: Vec<String>,
    pub revoked: bool,
}

pub struct IssueApiToken {
    pub idempotency_key: String,
    pub issuer: credential::Bearer,
    pub name: String,
    pub space_id: Uuid,
    pub scopes: credential::ApiScopes,
}

#[derive(Serialize, Deserialize)]
pub struct IssuedApiToken {
    pub token: String,
    pub token_id: Uuid,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub name: String,
    pub scopes: Vec<String>,
}

pub struct IssueManagementToken {
    pub idempotency_key: String,
    pub issuer: credential::Bearer,
    pub scopes: credential::ManagementScopes,
}

#[derive(Serialize, Deserialize)]
pub struct IssuedManagementToken {
    pub token: String,
    pub token_id: Uuid,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub scopes: Vec<String>,
}

pub async fn register(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    cmd: RegisterCommand,
) -> Result<IssuedSession, SessionError> {
    let fingerprint = fingerprint(&cmd);
    if let Some(tenant_id) = store.find_claim(pool, &cmd.idempotency_key).await? {
        return replay(pool, &cmd.idempotency_key, &fingerprint, tenant_id).await;
    }

    let password_hash =
        chassis::hash_password(cmd.password.as_str()).map_err(|_| SessionError::Password)?;
    let tenant_id = Uuid::now_v7();
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    // Wait out a registration that started before this password hash finished.
    store
        .lock_registration(&mut tx, &cmd.idempotency_key)
        .await?;
    if let Some(existing) = store.find_claim_in(&mut tx, &cmd.idempotency_key).await? {
        tx.rollback().await.map_err(db)?;
        return replay(pool, &cmd.idempotency_key, &fingerprint, existing).await;
    }

    if let Some(issued) = stored_result(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(issued);
    }

    let user_id = Uuid::now_v7();
    store
        .insert_tenant(&mut tx, tenant_id, cmd.tenant_name.as_str())
        .await?;
    store
        .insert_user(
            &mut tx,
            NewUser {
                user_id,
                tenant_id,
                email: cmd.email.as_str(),
                password_hash: &password_hash,
                role: Role::Owner,
            },
        )
        .await?;
    let registered = serde_json::to_vec(&serde_json::json!({
        "user_id": user_id,
        "email": cmd.email.as_str(),
    }))
    .map_err(db)?;
    chassis::enqueue(&mut tx, USER_REGISTERED, &registered)
        .await
        .map_err(db)?;
    let token = insert_session(store, &mut tx, tenant_id, user_id).await?;
    store
        .insert_claim(&mut tx, &cmd.idempotency_key, tenant_id)
        .await?;
    let issued = IssuedSession {
        token,
        tenant_id,
        user_id,
        email: cmd.email.as_str().to_string(),
    };
    let body = serde_json::to_vec(&issued).map_err(db)?;
    chassis::store_idempotency(&mut tx, &cmd.idempotency_key, &fingerprint, &body)
        .await
        .map_err(idem)?;
    tx.commit().await.map_err(db)?;
    Ok(issued)
}

pub async fn login(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    cmd: LoginCommand,
) -> Result<IssuedSession, SessionError> {
    let (mut tx, user) =
        open_accepted(pool, store, cmd.tenant_id, &cmd.email, &cmd.password).await?;
    let token = insert_session(store, &mut tx, cmd.tenant_id, user.user_id).await?;
    tx.commit().await.map_err(db)?;
    Ok(IssuedSession {
        token,
        tenant_id: cmd.tenant_id,
        user_id: user.user_id,
        email: user.email,
    })
}

pub struct ConfirmedMember {
    pub user_id: Uuid,
    pub email: String,
}

/// Checks the password and clears the failure count without issuing a session.
pub async fn confirm_member(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    tenant_id: Uuid,
    email: &str,
    password: &str,
) -> Result<ConfirmedMember, SessionError> {
    let email = Email::parse(email).map_err(|_| SessionError::InvalidCredentials)?;
    let password = Password::parse(password).map_err(|_| SessionError::InvalidCredentials)?;
    let (tx, user) = open_accepted(pool, store, tenant_id, &email, &password).await?;
    tx.commit().await.map_err(db)?;
    Ok(ConfirmedMember {
        user_id: user.user_id,
        email: user.email,
    })
}

/// Issues a member session after the caller has already accepted this person.
pub async fn issue_member_session(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<IssuedSession, SessionError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    ensure_open(store, &mut tx, tenant_id).await?;
    let Some(account) = store.find_account(&mut tx, user_id).await? else {
        return Err(SessionError::InvalidCredentials);
    };
    let token = insert_session(store, &mut tx, tenant_id, user_id).await?;
    tx.commit().await.map_err(db)?;
    Ok(IssuedSession {
        token,
        tenant_id,
        user_id,
        email: account.email,
    })
}

struct AcceptedUser {
    user_id: Uuid,
    email: String,
}

async fn open_accepted(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    tenant_id: Uuid,
    email: &Email,
    password: &Password,
) -> Result<(Tx, AcceptedUser), SessionError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    let user = store.find_user_by_email(&mut tx, email.as_str()).await?;
    let tenant = match &user {
        Some(_) => store.find_tenant(&mut tx, tenant_id).await?,
        None => None,
    };
    tx.commit().await.map_err(db)?;
    let Some(user) = user else {
        return Err(SessionError::InvalidCredentials);
    };
    let Some(tenant) = tenant else {
        return Err(SessionError::InvalidCredentials);
    };
    if tenant.access.is_frozen() {
        return Err(SessionError::TenantFrozen);
    }
    if user.failed_attempts.is_locked() {
        return Err(SessionError::AccountLocked);
    }

    let accepted = chassis::verify_password(password.as_str(), &user.password_hash)
        .map_err(|_| SessionError::Password)?;

    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    ensure_open(store, &mut tx, tenant_id).await?;
    let Some(user) = store.lock_user(&mut tx, user.user_id).await? else {
        return Err(SessionError::InvalidCredentials);
    };
    if user.failed_attempts.is_locked() {
        return Err(SessionError::AccountLocked);
    }
    if !accepted {
        let next = user.failed_attempts.after_wrong_password();
        store
            .set_failed_attempts(&mut tx, user.user_id, next)
            .await?;
        tx.commit().await.map_err(db)?;
        return Err(if next.is_locked() {
            SessionError::AccountLocked
        } else {
            SessionError::InvalidCredentials
        });
    }
    let Some(cleared) = user.failed_attempts.cleared() else {
        return Err(SessionError::AccountLocked);
    };
    store
        .set_failed_attempts(&mut tx, user.user_id, cleared)
        .await?;
    Ok((
        tx,
        AcceptedUser {
            user_id: user.user_id,
            email: user.email,
        },
    ))
}

pub async fn logout(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    token: &str,
) -> Result<(), SessionError> {
    let Some(session) = live_session(pool, store, token).await? else {
        return Err(SessionError::Unauthenticated);
    };
    let mut tx = chassis::begin(pool, session.tenant_id).await.map_err(db)?;
    ensure_open(store, &mut tx, session.tenant_id).await?;
    let revoked = store.revoke_session(&mut tx, session.session_id).await?;
    if !revoked {
        return Err(SessionError::Unauthenticated);
    }
    tx.commit().await.map_err(db)?;
    Ok(())
}

pub async fn refresh(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    token: &str,
) -> Result<IssuedSession, SessionError> {
    let Some(session) = live_session(pool, store, token).await? else {
        return Err(SessionError::Unauthenticated);
    };
    let mut tx = chassis::begin(pool, session.tenant_id).await.map_err(db)?;
    ensure_open(store, &mut tx, session.tenant_id).await?;
    let revoked = store.revoke_session(&mut tx, session.session_id).await?;
    if !revoked {
        return Err(SessionError::Unauthenticated);
    }
    let Some(account) = store.find_account(&mut tx, session.user_id).await? else {
        return Err(SessionError::Unauthenticated);
    };
    let token = insert_session(store, &mut tx, session.tenant_id, account.user_id).await?;
    tx.commit().await.map_err(db)?;
    Ok(IssuedSession {
        token,
        tenant_id: session.tenant_id,
        user_id: account.user_id,
        email: account.email,
    })
}

pub async fn me(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    token: &str,
) -> Result<Me, SessionError> {
    match authenticate(pool, store, token).await? {
        Principal {
            kind: PrincipalKind::Operator,
            ..
        } => Ok(Me::Operator),
        Principal {
            tenant_id: Some(tenant_id),
            user_id: Some(user_id),
            ..
        } => {
            let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
            let Some(account) = store.find_account(&mut tx, user_id).await? else {
                return Err(SessionError::Unauthenticated);
            };
            tx.commit().await.map_err(db)?;
            Ok(Me::Member(Profile {
                user_id: account.user_id,
                tenant_id,
                email: account.email,
                role: account.role,
            }))
        }
        Principal { .. } => Err(SessionError::Unauthenticated),
    }
}

pub async fn authenticate(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    token: &str,
) -> Result<Principal, SessionError> {
    let hash = sha256(token.as_bytes());
    if let Some(session) = store.find_session(pool, &hash).await? {
        return Ok(Principal {
            kind: PrincipalKind::Member,
            tenant_id: Some(session.tenant_id),
            user_id: Some(session.user_id),
            credential: Credential::Session,
            credential_id: None,
            api: None,
        });
    }
    let hash = bearer::hash(token.as_bytes());
    if let Some(found) = store
        .find_management_credential(pool, hash.as_bytes())
        .await?
    {
        let scopes = management_scopes(&found.scopes)?;
        return Ok(Principal {
            kind: PrincipalKind::Member,
            tenant_id: Some(found.tenant_id),
            user_id: Some(found.user_id),
            credential: Credential::Machine(scopes),
            credential_id: Some(found.token_id),
            api: None,
        });
    }
    if let Some(found) = store.find_api_credential(pool, hash.as_bytes()).await? {
        return api_principal(found);
    }
    // Erasure replaces the stored digest with the hash of that digest. The
    // secret is unchanged, so a miss on the first digest tries the replacement.
    let replaced = replaced_api_hash(hash.as_bytes());
    if let Some(found) = store.find_api_credential(pool, replaced.as_bytes()).await? {
        return api_principal(found);
    }
    if store
        .operator_session_exists(pool, &sha256(token.as_bytes()))
        .await?
    {
        return Ok(Principal {
            kind: PrincipalKind::Operator,
            tenant_id: None,
            user_id: None,
            credential: Credential::Session,
            credential_id: None,
            api: None,
        });
    }
    Err(SessionError::Unauthenticated)
}

pub fn management_issuer(principal: &Principal) -> Result<credential::Bearer, SessionError> {
    let (Some(user), Some(tenant)) = (principal.user_id, principal.tenant_id) else {
        return Err(SessionError::Unauthenticated);
    };
    match principal.credential {
        Credential::Session => Ok(credential::Bearer::Session { user, tenant }),
        Credential::Machine(scopes) => {
            let names = scopes.names();
            let scopes =
                credential::ManagementScopes::parse(names.iter().copied()).map_err(|err| {
                    SessionError::Database(format!(
                        "management scopes are invalid: {}",
                        err.as_str()
                    ))
                })?;
            let Some(token) = principal.credential_id else {
                return Err(SessionError::Unauthenticated);
            };
            Ok(credential::Bearer::Management {
                token,
                user,
                tenant,
                scopes,
            })
        }
    }
}

pub async fn issue_management_token(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    cmd: IssueManagementToken,
) -> Result<IssuedManagementToken, SessionError> {
    let grant = credential::issue_management(&cmd.issuer, cmd.scopes)
        .map_err(|_| SessionError::InsufficientScope)?;
    let fingerprint = token_fingerprint(grant.scopes);
    let mut tx = chassis::begin(pool, grant.tenant).await.map_err(db)?;
    store
        .lock_scope(
            &mut tx,
            &format!(
                "management-token\n{}\n{}",
                grant.tenant, cmd.idempotency_key
            ),
        )
        .await?;
    if let Some(existing) = stored_token(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    ensure_open(store, &mut tx, grant.tenant).await?;
    if store.find_account(&mut tx, grant.user).await?.is_none() {
        return Err(SessionError::Unauthenticated);
    }
    let token = new_token();
    let token_id = Uuid::now_v7();
    let scopes: Vec<String> = grant
        .scopes
        .names()
        .into_iter()
        .map(str::to_string)
        .collect();
    let hash = bearer::hash(token.as_bytes());
    store
        .insert_management_credential(
            &mut tx,
            &NewManagementCredential {
                token_id,
                tenant_id: grant.tenant,
                user_id: grant.user,
                token_hash: hash.as_bytes(),
                scopes: &scopes,
            },
        )
        .await?;
    let issued = IssuedManagementToken {
        token,
        token_id,
        tenant_id: grant.tenant,
        user_id: grant.user,
        scopes,
    };
    let body = serde_json::to_vec(&issued).map_err(db)?;
    chassis::store_idempotency(&mut tx, &cmd.idempotency_key, &fingerprint, &body)
        .await
        .map_err(idem)?;
    tx.commit().await.map_err(db)?;
    Ok(issued)
}

pub async fn issue_api_token(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    cmd: IssueApiToken,
) -> Result<IssuedApiToken, SessionError> {
    let grant = credential::issue_api(&cmd.issuer, cmd.space_id, cmd.scopes)
        .map_err(|_| SessionError::InsufficientScope)?;
    let fingerprint = api_fingerprint(&cmd.name, grant.space, grant.scopes);
    let mut tx = chassis::begin(pool, grant.tenant).await.map_err(db)?;
    store
        .lock_scope(
            &mut tx,
            &format!("api-token\n{}\n{}", grant.tenant, cmd.idempotency_key),
        )
        .await?;
    if let Some(existing) = stored_api_token(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    ensure_open(store, &mut tx, grant.tenant).await?;
    if store.find_account(&mut tx, grant.issuer).await?.is_none() {
        return Err(SessionError::Unauthenticated);
    }
    let token = new_token();
    let token_id = Uuid::now_v7();
    let scopes: Vec<String> = grant
        .scopes
        .names()
        .into_iter()
        .map(str::to_string)
        .collect();
    let hash = bearer::hash(token.as_bytes());
    store
        .insert_api_credential(
            &mut tx,
            &NewApiCredential {
                token_id,
                tenant_id: grant.tenant,
                user_id: grant.issuer,
                space_id: grant.space,
                name: &cmd.name,
                token_hash: hash.as_bytes(),
                scopes: &scopes,
            },
        )
        .await?;
    let issued = IssuedApiToken {
        token,
        token_id,
        tenant_id: grant.tenant,
        space_id: grant.space,
        name: cmd.name,
        scopes,
    };
    let body = serde_json::to_vec(&issued).map_err(db)?;
    chassis::store_idempotency(&mut tx, &cmd.idempotency_key, &fingerprint, &body)
        .await
        .map_err(idem)?;
    tx.commit().await.map_err(db)?;
    Ok(issued)
}

pub async fn list_api_tokens(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<Vec<ApiCredentialMeta>, SessionError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    let tokens = store.list_api_credentials(&mut tx, user_id).await?;
    tx.commit().await.map_err(db)?;
    Ok(tokens)
}

pub async fn revoke_api_token(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    issuer: credential::Bearer,
    token_id: Uuid,
    idempotency_key: &str,
) -> Result<(), SessionError> {
    let tenant_id = match issuer {
        credential::Bearer::Session { tenant, .. }
        | credential::Bearer::Management { tenant, .. } => tenant,
        credential::Bearer::Api { .. } => return Err(SessionError::NotFound),
    };
    let fingerprint = api_revoke_fingerprint(token_id);
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    store
        .lock_scope(
            &mut tx,
            &format!("api-revoke\n{tenant_id}\n{idempotency_key}"),
        )
        .await?;
    if stored_revoke(&mut tx, idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(());
    }
    ensure_open(store, &mut tx, tenant_id).await?;
    let Some(row) = store.find_credential(&mut tx, token_id).await? else {
        return Err(SessionError::NotFound);
    };
    let stored = stored_credential(&row)?;
    credential::revoke_api(&issuer, stored).map_err(|_| SessionError::NotFound)?;
    let revoked = store.mark_credential_revoked(&mut tx, token_id).await?;
    if !revoked {
        return Err(SessionError::NotFound);
    }
    chassis::store_idempotency(&mut tx, idempotency_key, &fingerprint, b"revoked")
        .await
        .map_err(idem)?;
    tx.commit().await.map_err(db)?;
    Ok(())
}

pub async fn list_management_tokens(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<Vec<ManagementCredentialMeta>, SessionError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    let tokens = store.list_management_credentials(&mut tx, user_id).await?;
    tx.commit().await.map_err(db)?;
    Ok(tokens)
}

pub async fn revoke_management_token(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    issuer: credential::Bearer,
    token_id: Uuid,
    idempotency_key: &str,
) -> Result<(), SessionError> {
    let tenant_id = match issuer {
        credential::Bearer::Session { tenant, .. }
        | credential::Bearer::Management { tenant, .. } => tenant,
        credential::Bearer::Api { .. } => return Err(SessionError::NotFound),
    };
    let fingerprint = revoke_fingerprint(token_id);
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    store
        .lock_scope(
            &mut tx,
            &format!("management-revoke\n{tenant_id}\n{idempotency_key}"),
        )
        .await?;
    if stored_revoke(&mut tx, idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(());
    }
    ensure_open(store, &mut tx, tenant_id).await?;
    let Some(row) = store.find_credential(&mut tx, token_id).await? else {
        return Err(SessionError::NotFound);
    };
    let stored = stored_credential(&row)?;
    credential::revoke(&issuer, stored).map_err(|_| SessionError::NotFound)?;
    let revoked = store.mark_credential_revoked(&mut tx, token_id).await?;
    if !revoked {
        return Err(SessionError::NotFound);
    }
    chassis::store_idempotency(&mut tx, idempotency_key, &fingerprint, b"revoked")
        .await
        .map_err(idem)?;
    tx.commit().await.map_err(db)?;
    Ok(())
}

pub async fn member_exists(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<bool, SessionError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    let found = store.find_account(&mut tx, user_id).await?.is_some();
    tx.commit().await.map_err(db)?;
    Ok(found)
}

pub async fn exchange_operator(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    presented: &str,
) -> Result<IssuedOperator, SessionError> {
    let Ok(expected) = std::env::var("OPERATOR_TOKEN") else {
        return Err(SessionError::InvalidCredentials);
    };
    if expected.is_empty()
        || presented.is_empty()
        || sha256(presented.as_bytes()) != sha256(expected.as_bytes())
    {
        return Err(SessionError::InvalidCredentials);
    }
    let token = new_token();
    store
        .insert_operator_session(pool, Uuid::now_v7(), &sha256(token.as_bytes()))
        .await?;
    Ok(IssuedOperator { token })
}

pub async fn create_member(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    cmd: CreateMemberCommand,
) -> Result<CreatedMember, SessionError> {
    let fingerprint = member_fingerprint(&cmd);
    let password_hash =
        chassis::hash_password(cmd.password.as_str()).map_err(|_| SessionError::Password)?;
    let mut tx = chassis::begin(pool, cmd.tenant_id).await.map_err(db)?;
    store
        .lock_scope(
            &mut tx,
            &format!("member\n{}\n{}", cmd.tenant_id, cmd.idempotency_key),
        )
        .await?;
    if let Some(existing) = stored_member(&mut tx, &cmd.idempotency_key, &fingerprint).await? {
        tx.commit().await.map_err(db)?;
        return Ok(existing);
    }
    ensure_open(store, &mut tx, cmd.tenant_id).await?;
    let Some(actor) = store.find_account(&mut tx, cmd.actor_id).await? else {
        return Err(SessionError::Unauthenticated);
    };
    if actor.role != Role::Owner {
        return Err(SessionError::Forbidden);
    }
    let created = CreatedMember {
        user_id: Uuid::now_v7(),
        tenant_id: cmd.tenant_id,
        email: cmd.email.as_str().to_string(),
        role: Role::Member.as_str().to_string(),
    };
    store
        .insert_user(
            &mut tx,
            NewUser {
                user_id: created.user_id,
                tenant_id: cmd.tenant_id,
                email: cmd.email.as_str(),
                password_hash: &password_hash,
                role: Role::Member,
            },
        )
        .await?;
    let body = serde_json::to_vec(&created).map_err(db)?;
    chassis::store_idempotency(&mut tx, &cmd.idempotency_key, &fingerprint, &body)
        .await
        .map_err(idem)?;
    tx.commit().await.map_err(db)?;
    Ok(created)
}

pub async fn tenant(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    token: &str,
    tenant_id: Uuid,
) -> Result<TenantState, SessionError> {
    let (actor_tenant, _) = authenticated(pool, store, token).await?;
    if actor_tenant != tenant_id {
        return Err(SessionError::TenantNotFound);
    }
    let mut tx = chassis::begin(pool, actor_tenant).await.map_err(db)?;
    let Some(tenant) = store.find_tenant(&mut tx, tenant_id).await? else {
        return Err(SessionError::TenantNotFound);
    };
    tx.commit().await.map_err(db)?;
    Ok(tenant)
}

pub async fn freeze(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    token: &str,
    tenant_id: Uuid,
) -> Result<TenantState, SessionError> {
    let (actor_tenant, _) = authenticated(pool, store, token).await?;
    if actor_tenant != tenant_id {
        return Err(SessionError::TenantNotFound);
    }
    let mut tx = chassis::begin(pool, actor_tenant).await.map_err(db)?;
    let Some(tenant) = store.freeze_tenant(&mut tx, tenant_id).await? else {
        return Err(SessionError::TenantNotFound);
    };
    tx.commit().await.map_err(db)?;
    Ok(tenant)
}

async fn authenticated(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    token: &str,
) -> Result<(Uuid, Uuid), SessionError> {
    let principal = authenticate(pool, store, token).await?;
    require_scope(&principal, CommandScope::Identity)
}

pub async fn require_open_tenant(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    tenant_id: Uuid,
) -> Result<(), SessionError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    ensure_open(store, &mut tx, tenant_id).await?;
    tx.commit().await.map_err(db)?;
    Ok(())
}

async fn ensure_open(
    store: &impl IdentityStore,
    tx: &mut Tx,
    tenant_id: Uuid,
) -> Result<(), SessionError> {
    let Some(tenant) = store.lock_tenant(tx, tenant_id).await? else {
        return Err(SessionError::Database("tenant is missing".into()));
    };
    if tenant.access.is_frozen() {
        Err(SessionError::TenantFrozen)
    } else {
        Ok(())
    }
}

async fn replay(
    pool: &chassis::PgPool,
    key: &str,
    fingerprint: &[u8],
    tenant_id: Uuid,
) -> Result<IssuedSession, SessionError> {
    let mut tx = chassis::begin(pool, tenant_id).await.map_err(db)?;
    let Some(issued) = stored_result(&mut tx, key, fingerprint).await? else {
        return Err(SessionError::Database(
            "registration claim has no stored result".into(),
        ));
    };
    tx.commit().await.map_err(db)?;
    Ok(issued)
}

async fn stored_result(
    tx: &mut Tx,
    key: &str,
    fingerprint: &[u8],
) -> Result<Option<IssuedSession>, SessionError> {
    match chassis::lookup_idempotency(tx, key, fingerprint)
        .await
        .map_err(idem)?
    {
        chassis::Idempotency::New => Ok(None),
        chassis::Idempotency::Replay(body) => {
            let issued = serde_json::from_slice(&body).map_err(db)?;
            Ok(Some(issued))
        }
    }
}

async fn live_session(
    pool: &chassis::PgPool,
    store: &impl IdentityStore,
    token: &str,
) -> Result<Option<SessionRecord>, SessionError> {
    let hash = sha256(token.as_bytes());
    store.find_session(pool, &hash).await
}

async fn insert_session(
    store: &impl IdentityStore,
    tx: &mut Tx,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<String, SessionError> {
    let token = new_token();
    store
        .insert_session(
            tx,
            &NewSession {
                session_id: Uuid::now_v7(),
                tenant_id,
                user_id,
                token_hash: sha256(token.as_bytes()).to_vec(),
            },
        )
        .await?;
    Ok(token)
}

async fn stored_member(
    tx: &mut Tx,
    key: &str,
    fingerprint: &[u8],
) -> Result<Option<CreatedMember>, SessionError> {
    match chassis::lookup_idempotency(tx, key, fingerprint)
        .await
        .map_err(idem)?
    {
        chassis::Idempotency::New => Ok(None),
        chassis::Idempotency::Replay(body) => {
            let created = serde_json::from_slice(&body).map_err(db)?;
            Ok(Some(created))
        }
    }
}

async fn stored_token(
    tx: &mut Tx,
    key: &str,
    fingerprint: &[u8],
) -> Result<Option<IssuedManagementToken>, SessionError> {
    match chassis::lookup_idempotency(tx, key, fingerprint)
        .await
        .map_err(idem)?
    {
        chassis::Idempotency::New => Ok(None),
        chassis::Idempotency::Replay(body) => {
            let issued = serde_json::from_slice(&body).map_err(db)?;
            Ok(Some(issued))
        }
    }
}

async fn stored_revoke(tx: &mut Tx, key: &str, fingerprint: &[u8]) -> Result<bool, SessionError> {
    match chassis::lookup_idempotency(tx, key, fingerprint)
        .await
        .map_err(idem)?
    {
        chassis::Idempotency::New => Ok(false),
        chassis::Idempotency::Replay(_) => Ok(true),
    }
}

fn api_fingerprint(name: &str, space_id: Uuid, scopes: credential::ApiScopes) -> [u8; 32] {
    let body = serde_json::to_vec(&serde_json::json!({
        "op": "issue_api_token",
        "name": name,
        "space_id": space_id,
        "scopes": scopes.names(),
    }))
    .expect("fingerprint json");
    sha256(&body)
}

fn api_revoke_fingerprint(token_id: Uuid) -> [u8; 32] {
    let body = serde_json::to_vec(&serde_json::json!({
        "op": "revoke_api_token",
        "token_id": token_id,
    }))
    .expect("fingerprint json");
    sha256(&body)
}

async fn stored_api_token(
    tx: &mut Tx,
    key: &str,
    fingerprint: &[u8],
) -> Result<Option<IssuedApiToken>, SessionError> {
    match chassis::lookup_idempotency(tx, key, fingerprint)
        .await
        .map_err(idem)?
    {
        chassis::Idempotency::New => Ok(None),
        chassis::Idempotency::Replay(body) => {
            let issued = serde_json::from_slice(&body).map_err(db)?;
            Ok(Some(issued))
        }
    }
}

fn api_principal(found: ApiCredentialRecord) -> Result<Principal, SessionError> {
    let scopes = api_scopes(&found.scopes)?;
    Ok(Principal {
        kind: PrincipalKind::Member,
        tenant_id: Some(found.tenant_id),
        user_id: None,
        credential: Credential::Machine(ScopeSet::empty()),
        credential_id: Some(found.token_id),
        api: Some(credential::Bearer::Api {
            token: found.token_id,
            tenant: found.tenant_id,
            space: found.space_id,
            scopes,
        }),
    })
}

/// Digest written when an API issuer is cleared. Callers store this in place
/// of the previous digest; `authenticate` resolves the same secret through it.
pub(super) fn replaced_api_hash(previous: &[u8]) -> bearer::TokenHash {
    bearer::hash(previous)
}

fn api_scopes(names: &[String]) -> Result<credential::ApiScopes, SessionError> {
    credential::ApiScopes::parse(names.iter().map(String::as_str))
        .map_err(|err| SessionError::Database(format!("api scopes are invalid: {}", err.as_str())))
}

fn token_fingerprint(scopes: credential::ManagementScopes) -> [u8; 32] {
    let body = serde_json::to_vec(&serde_json::json!({
        "op": "issue_management_token",
        "scopes": scopes.names(),
    }))
    .expect("fingerprint json");
    sha256(&body)
}

fn revoke_fingerprint(token_id: Uuid) -> [u8; 32] {
    let body = serde_json::to_vec(&serde_json::json!({
        "op": "revoke_management_token",
        "token_id": token_id,
    }))
    .expect("fingerprint json");
    sha256(&body)
}

fn management_scopes(names: &[String]) -> Result<ScopeSet, SessionError> {
    let parsed =
        credential::ManagementScopes::parse(names.iter().map(String::as_str)).map_err(|err| {
            SessionError::Database(format!("management scopes are invalid: {}", err.as_str()))
        })?;
    let canonical: Vec<String> = parsed.names().into_iter().map(str::to_string).collect();
    ScopeSet::parse(&canonical).map_err(|detail| {
        SessionError::Database(format!("management scopes are invalid: {detail}"))
    })
}

fn stored_credential(row: &CredentialRow) -> Result<credential::StoredCredential, SessionError> {
    let kind = match row.kind.as_str() {
        "management" => credential::Kind::Management,
        "api" => credential::Kind::Api,
        other => {
            return Err(SessionError::Database(format!(
                "credential kind is invalid: {other}"
            )));
        }
    };
    Ok(credential::StoredCredential {
        kind,
        token: row.token_id,
        tenant: row.tenant_id,
        user: row.user_id,
        space: row.space_id,
        revoked: row.revoked,
    })
}

fn member_fingerprint(cmd: &CreateMemberCommand) -> [u8; 32] {
    let body = serde_json::to_vec(&serde_json::json!({
        "op": "create_member",
        "email": cmd.email.as_str(),
        "password": cmd.password.as_str(),
    }))
    .expect("fingerprint json");
    sha256(&body)
}

fn fingerprint(cmd: &RegisterCommand) -> [u8; 32] {
    let body = serde_json::to_vec(&serde_json::json!({
        "email": cmd.email.as_str(),
        "password": cmd.password.as_str(),
        "tenant_name": cmd.tenant_name.as_str(),
    }))
    .expect("fingerprint json");
    sha256(&body)
}

fn new_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes).expect("os rng");
    URL_SAFE_NO_PAD.encode(bytes)
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.finalize().into()
}

fn db(err: impl ToString) -> SessionError {
    SessionError::Database(err.to_string())
}

fn idem(err: chassis::IdempotencyError) -> SessionError {
    match err {
        chassis::IdempotencyError::FingerprintMismatch => SessionError::IdempotencyMismatch,
        chassis::IdempotencyError::Database(err) => db(err),
    }
}
