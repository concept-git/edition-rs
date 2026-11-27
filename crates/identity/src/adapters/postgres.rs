use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::domain::{FailureCount, Role, TenantAccess};
use crate::usecase::{
    Account, ApiCredentialMeta, ApiCredentialRecord, CredentialRow, Credentials, HeldCredential,
    IdentityStore, InvitationRecord, InviteError, InviteStore, LockedUser,
    ManagementCredentialMeta, ManagementCredentialRecord, MemberView, NewApiCredential,
    NewInvitation, NewManagementCredential, NewSession, NewUser, SessionError, SessionRecord,
    TenantState, Tx,
};

#[derive(Clone, Copy)]
pub struct PgStore;

pub async fn migrate(pool: &sqlx::PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    let mut conn = pool
        .acquire()
        .await
        .map_err(sqlx::migrate::MigrateError::from)?;
    // Close instead of returning this connection: search_path is session state.
    conn.close_on_drop();
    let applied = apply(&mut conn).await;
    let closed = conn
        .close()
        .await
        .map_err(sqlx::migrate::MigrateError::from);
    applied.and(closed)
}

async fn apply(conn: &mut sqlx::PgConnection) -> Result<(), sqlx::migrate::MigrateError> {
    // CREATE SCHEMA is not race-free under IF NOT EXISTS. Hold a session lock
    // across the schema and the identity migration table.
    sqlx::query("SELECT pg_advisory_lock(hashtextextended('identity.migrate', 2))")
        .fetch_one(&mut *conn)
        .await
        .map_err(sqlx::migrate::MigrateError::from)?;
    sqlx::query("CREATE SCHEMA IF NOT EXISTS identity")
        .execute(&mut *conn)
        .await
        .map_err(sqlx::migrate::MigrateError::from)?;
    sqlx::query("SET search_path TO identity, public")
        .execute(&mut *conn)
        .await
        .map_err(sqlx::migrate::MigrateError::from)?;
    sqlx::migrate!("./migrations").run_direct(&mut *conn).await
}

impl IdentityStore for PgStore {
    async fn lock_registration(&self, tx: &mut Tx, key: &str) -> Result<(), SessionError> {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 2))")
            .bind(format!("register\n{key}"))
            .fetch_one(&mut **tx)
            .await
            .map_err(db)?;
        Ok(())
    }

    async fn find_claim(
        &self,
        pool: &chassis::PgPool,
        key: &str,
    ) -> Result<Option<Uuid>, SessionError> {
        let mut tx = pool.begin().await.map_err(db)?;
        let found = read_claim(&mut tx, key).await?;
        tx.commit().await.map_err(db)?;
        Ok(found)
    }

    async fn find_claim_in(&self, tx: &mut Tx, key: &str) -> Result<Option<Uuid>, SessionError> {
        read_claim(tx, key).await
    }

    async fn insert_claim(
        &self,
        tx: &mut Tx,
        key: &str,
        tenant_id: Uuid,
    ) -> Result<(), SessionError> {
        sqlx::query(
            "INSERT INTO identity.registration_claims (idempotency_key, tenant_id)
             VALUES ($1, $2)",
        )
        .bind(key)
        .bind(tenant_id)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn insert_tenant(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
        name: &str,
    ) -> Result<(), SessionError> {
        sqlx::query("INSERT INTO identity.tenants (tenant_id, name) VALUES ($1, $2)")
            .bind(tenant_id)
            .bind(name)
            .execute(&mut **tx)
            .await
            .map_err(db)?;
        Ok(())
    }

    async fn insert_user(&self, tx: &mut Tx, user: NewUser<'_>) -> Result<(), SessionError> {
        sqlx::query(
            "INSERT INTO identity.users (user_id, tenant_id, email, password_hash, role)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(user.user_id)
        .bind(user.tenant_id)
        .bind(user.email)
        .bind(user.password_hash)
        .bind(user.role.as_str())
        .execute(&mut **tx)
        .await
        .map_err(user_write)?;
        Ok(())
    }

    async fn find_user_by_email(
        &self,
        tx: &mut Tx,
        email: &str,
    ) -> Result<Option<Credentials>, SessionError> {
        let row = sqlx::query_as(
            "SELECT user_id, email, password_hash, failed_attempts
             FROM identity.users
             WHERE email = $1",
        )
        .bind(email)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        credentials(row)
    }

    async fn lock_user(
        &self,
        tx: &mut Tx,
        user_id: Uuid,
    ) -> Result<Option<Credentials>, SessionError> {
        let row = sqlx::query_as(
            "SELECT user_id, email, password_hash, failed_attempts
             FROM identity.users
             WHERE user_id = $1
             FOR UPDATE",
        )
        .bind(user_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        credentials(row)
    }

    async fn set_failed_attempts(
        &self,
        tx: &mut Tx,
        user_id: Uuid,
        attempts: FailureCount,
    ) -> Result<(), SessionError> {
        let updated =
            sqlx::query("UPDATE identity.users SET failed_attempts = $2 WHERE user_id = $1")
                .bind(user_id)
                .bind(attempts.as_stored())
                .execute(&mut **tx)
                .await
                .map_err(db)?;
        if updated.rows_affected() == 1 {
            Ok(())
        } else {
            Err(SessionError::Database(
                "user failed attempts were not updated".into(),
            ))
        }
    }

    async fn find_tenant(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
    ) -> Result<Option<TenantState>, SessionError> {
        tenant(tx, tenant_id, false).await
    }

    async fn lock_tenant(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
    ) -> Result<Option<TenantState>, SessionError> {
        tenant(tx, tenant_id, true).await
    }

    async fn freeze_tenant(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
    ) -> Result<Option<TenantState>, SessionError> {
        sqlx::query(
            "UPDATE identity.tenants
             SET frozen_at = clock_timestamp()
             WHERE tenant_id = $1 AND frozen_at IS NULL",
        )
        .bind(tenant_id)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        tenant(tx, tenant_id, false).await
    }

    async fn find_account(
        &self,
        tx: &mut Tx,
        user_id: Uuid,
    ) -> Result<Option<Account>, SessionError> {
        let row: Option<(Uuid, String, String)> =
            sqlx::query_as("SELECT user_id, email, role FROM identity.users WHERE user_id = $1")
                .bind(user_id)
                .fetch_optional(&mut **tx)
                .await
                .map_err(db)?;
        let Some((user_id, email, role)) = row else {
            return Ok(None);
        };
        let role =
            Role::parse(&role).ok_or_else(|| SessionError::Database("unknown role".into()))?;
        Ok(Some(Account {
            user_id,
            email,
            role,
        }))
    }

    async fn insert_session(&self, tx: &mut Tx, session: &NewSession) -> Result<(), SessionError> {
        sqlx::query(
            "INSERT INTO identity.sessions (session_id, tenant_id, user_id, token_hash)
             VALUES ($1, $2, $3, $4)",
        )
        .bind(session.session_id)
        .bind(session.tenant_id)
        .bind(session.user_id)
        .bind(&session.token_hash)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn revoke_session(&self, tx: &mut Tx, session_id: Uuid) -> Result<bool, SessionError> {
        let result = sqlx::query(
            "UPDATE identity.sessions
             SET revoked_at = clock_timestamp()
             WHERE session_id = $1 AND revoked_at IS NULL",
        )
        .bind(session_id)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(result.rows_affected() == 1)
    }

    async fn find_session(
        &self,
        pool: &chassis::PgPool,
        token_hash: &[u8],
    ) -> Result<Option<SessionRecord>, SessionError> {
        let mut tx = pool.begin().await.map_err(db)?;
        sqlx::query("SELECT set_config('app.token_hash', $1, true)")
            .bind(hex_encode(token_hash))
            .fetch_one(&mut *tx)
            .await
            .map_err(db)?;
        let row: Option<(Uuid, Uuid, Uuid)> = sqlx::query_as(
            "SELECT session_id, tenant_id, user_id
             FROM identity.sessions
             WHERE token_hash = $1 AND revoked_at IS NULL",
        )
        .bind(token_hash)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db)?;
        tx.commit().await.map_err(db)?;
        Ok(row.map(|(session_id, tenant_id, user_id)| SessionRecord {
            session_id,
            tenant_id,
            user_id,
        }))
    }

    async fn lock_scope(&self, tx: &mut Tx, scope: &str) -> Result<(), SessionError> {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 2))")
            .bind(scope)
            .fetch_one(&mut **tx)
            .await
            .map_err(db)?;
        Ok(())
    }

    async fn insert_operator_session(
        &self,
        pool: &chassis::PgPool,
        session_id: Uuid,
        token_hash: &[u8],
    ) -> Result<(), SessionError> {
        let mut tx = pool.begin().await.map_err(db)?;
        sqlx::query("SELECT set_config('app.operator_session', 'on', true)")
            .fetch_one(&mut *tx)
            .await
            .map_err(db)?;
        sqlx::query(
            "INSERT INTO identity.operator_sessions (session_id, token_hash) VALUES ($1, $2)",
        )
        .bind(session_id)
        .bind(token_hash)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
        tx.commit().await.map_err(db)?;
        Ok(())
    }

    async fn operator_session_exists(
        &self,
        pool: &chassis::PgPool,
        token_hash: &[u8],
    ) -> Result<bool, SessionError> {
        let mut tx = pool.begin().await.map_err(db)?;
        sqlx::query("SELECT set_config('app.token_hash', $1, true)")
            .bind(hex_encode(token_hash))
            .fetch_one(&mut *tx)
            .await
            .map_err(db)?;
        let found: Option<(Uuid,)> = sqlx::query_as(
            "SELECT session_id FROM identity.operator_sessions
             WHERE token_hash = $1 AND revoked_at IS NULL",
        )
        .bind(token_hash)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db)?;
        tx.commit().await.map_err(db)?;
        Ok(found.is_some())
    }

    async fn insert_management_credential(
        &self,
        tx: &mut Tx,
        credential: &NewManagementCredential<'_>,
    ) -> Result<(), SessionError> {
        sqlx::query(
            "INSERT INTO identity.credentials
                (token_id, tenant_id, user_id, kind, token_hash, scopes)
             VALUES ($1, $2, $3, 'management', $4, $5)",
        )
        .bind(credential.token_id)
        .bind(credential.tenant_id)
        .bind(credential.user_id)
        .bind(credential.token_hash)
        .bind(credential.scopes)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn find_management_credential(
        &self,
        pool: &chassis::PgPool,
        token_hash: &[u8],
    ) -> Result<Option<ManagementCredentialRecord>, SessionError> {
        let mut tx = pool.begin().await.map_err(db)?;
        sqlx::query("SELECT set_config('app.token_hash', $1, true)")
            .bind(hex_encode(token_hash))
            .fetch_one(&mut *tx)
            .await
            .map_err(db)?;
        let row: Option<(Uuid, Uuid, Uuid, Vec<String>)> = sqlx::query_as(
            "SELECT token_id, tenant_id, user_id, scopes
             FROM identity.credentials
             WHERE token_hash = $1
               AND kind = 'management'
               AND revoked_at IS NULL
               AND space_id IS NULL",
        )
        .bind(token_hash)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db)?;
        tx.commit().await.map_err(db)?;
        Ok(row.map(
            |(token_id, tenant_id, user_id, scopes)| ManagementCredentialRecord {
                token_id,
                tenant_id,
                user_id,
                scopes,
            },
        ))
    }

    async fn list_management_credentials(
        &self,
        tx: &mut Tx,
        user_id: Uuid,
    ) -> Result<Vec<ManagementCredentialMeta>, SessionError> {
        let rows: Vec<(Uuid, Uuid, Vec<String>, bool)> = sqlx::query_as(
            "SELECT token_id, user_id, scopes, revoked_at IS NOT NULL
             FROM identity.credentials
             WHERE kind = 'management' AND user_id = $1
             ORDER BY created_at, token_id",
        )
        .bind(user_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db)?;
        Ok(rows
            .into_iter()
            .map(
                |(token_id, user_id, scopes, revoked)| ManagementCredentialMeta {
                    token_id,
                    user_id,
                    scopes,
                    revoked,
                },
            )
            .collect())
    }

    async fn find_credential(
        &self,
        tx: &mut Tx,
        token_id: Uuid,
    ) -> Result<Option<CredentialRow>, SessionError> {
        let row: Option<(Uuid, Uuid, Option<Uuid>, Option<Uuid>, String, bool)> = sqlx::query_as(
            "SELECT token_id, tenant_id, user_id, space_id, kind, revoked_at IS NOT NULL
             FROM identity.credentials
             WHERE token_id = $1",
        )
        .bind(token_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        Ok(row.map(
            |(token_id, tenant_id, user_id, space_id, kind, revoked)| CredentialRow {
                token_id,
                tenant_id,
                user_id,
                space_id,
                kind,
                revoked,
            },
        ))
    }

    async fn insert_api_credential(
        &self,
        tx: &mut Tx,
        credential: &NewApiCredential<'_>,
    ) -> Result<(), SessionError> {
        sqlx::query(
            "INSERT INTO identity.credentials
                (token_id, tenant_id, user_id, space_id, kind, token_hash, scopes, name)
             VALUES ($1, $2, $3, $4, 'api', $5, $6, $7)",
        )
        .bind(credential.token_id)
        .bind(credential.tenant_id)
        .bind(credential.user_id)
        .bind(credential.space_id)
        .bind(credential.token_hash)
        .bind(credential.scopes)
        .bind(credential.name)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn find_api_credential(
        &self,
        pool: &chassis::PgPool,
        token_hash: &[u8],
    ) -> Result<Option<ApiCredentialRecord>, SessionError> {
        let mut tx = pool.begin().await.map_err(db)?;
        sqlx::query("SELECT set_config('app.token_hash', $1, true)")
            .bind(hex_encode(token_hash))
            .fetch_one(&mut *tx)
            .await
            .map_err(db)?;
        let row: Option<(Uuid, Uuid, Uuid, Vec<String>)> = sqlx::query_as(
            "SELECT token_id, tenant_id, space_id, scopes
             FROM identity.credentials
             WHERE token_hash = $1
               AND kind = 'api'
               AND revoked_at IS NULL
               AND space_id IS NOT NULL",
        )
        .bind(token_hash)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db)?;
        tx.commit().await.map_err(db)?;
        Ok(row.map(
            |(token_id, tenant_id, space_id, scopes)| ApiCredentialRecord {
                token_id,
                tenant_id,
                space_id,
                scopes,
            },
        ))
    }

    async fn list_api_credentials(
        &self,
        tx: &mut Tx,
        user_id: Uuid,
    ) -> Result<Vec<ApiCredentialMeta>, SessionError> {
        let rows: Vec<(Uuid, String, Uuid, Vec<String>, bool)> = sqlx::query_as(
            "SELECT token_id, name, space_id, scopes, revoked_at IS NOT NULL
             FROM identity.credentials
             WHERE kind = 'api' AND (user_id = $1 OR user_id IS NULL)
             ORDER BY created_at, token_id",
        )
        .bind(user_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db)?;
        Ok(rows
            .into_iter()
            .map(
                |(token_id, name, space_id, scopes, revoked)| ApiCredentialMeta {
                    token_id,
                    name,
                    space_id,
                    scopes,
                    revoked,
                },
            )
            .collect())
    }

    async fn mark_credential_revoked(
        &self,
        tx: &mut Tx,
        token_id: Uuid,
    ) -> Result<bool, SessionError> {
        let result = sqlx::query(
            "UPDATE identity.credentials
             SET revoked_at = clock_timestamp()
             WHERE token_id = $1 AND revoked_at IS NULL",
        )
        .bind(token_id)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(result.rows_affected() == 1)
    }

    async fn credentials_for_member(
        &self,
        tx: &mut Tx,
        user_id: Uuid,
    ) -> Result<Vec<HeldCredential>, SessionError> {
        let rows: Vec<(
            Uuid,
            Uuid,
            Option<Uuid>,
            Option<Uuid>,
            String,
            bool,
            Vec<u8>,
        )> = sqlx::query_as(
            "SELECT token_id, tenant_id, user_id, space_id, kind,
                        revoked_at IS NOT NULL, token_hash
                 FROM identity.credentials
                 WHERE user_id = $1
                 ORDER BY created_at, token_id
                 FOR UPDATE",
        )
        .bind(user_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db)?;
        Ok(rows
            .into_iter()
            .map(
                |(token_id, tenant_id, user_id, space_id, kind, revoked, token_hash)| {
                    HeldCredential {
                        credential: CredentialRow {
                            token_id,
                            tenant_id,
                            user_id,
                            space_id,
                            kind,
                            revoked,
                        },
                        token_hash,
                    }
                },
            )
            .collect())
    }

    async fn clear_api_issuer(
        &self,
        tx: &mut Tx,
        token_id: Uuid,
        token_hash: &[u8],
    ) -> Result<(), SessionError> {
        let result = sqlx::query(
            "UPDATE identity.credentials
             SET user_id = NULL, token_hash = $2
             WHERE token_id = $1 AND kind = 'api'",
        )
        .bind(token_id)
        .bind(token_hash)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        if result.rows_affected() == 1 {
            Ok(())
        } else {
            Err(SessionError::Database(
                "api credential was not anonymized".into(),
            ))
        }
    }
}

async fn read_claim(tx: &mut Tx, key: &str) -> Result<Option<Uuid>, SessionError> {
    sqlx::query("SELECT set_config('app.idempotency_key', $1, true)")
        .bind(key)
        .fetch_one(&mut **tx)
        .await
        .map_err(db)?;
    let row: Option<(Uuid,)> = sqlx::query_as(
        "SELECT tenant_id FROM identity.registration_claims WHERE idempotency_key = $1",
    )
    .bind(key)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db)?;
    Ok(row.map(|(tenant_id,)| tenant_id))
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0xf) as usize] as char);
    }
    out
}

fn credentials(
    row: Option<(Uuid, String, String, i32)>,
) -> Result<Option<Credentials>, SessionError> {
    let Some((user_id, email, password_hash, attempts)) = row else {
        return Ok(None);
    };
    let failed_attempts = FailureCount::from_stored(attempts)
        .ok_or_else(|| SessionError::Database("failed attempts are invalid".into()))?;
    Ok(Some(Credentials {
        user_id,
        email,
        password_hash,
        failed_attempts,
    }))
}

async fn tenant(
    tx: &mut Tx,
    tenant_id: Uuid,
    for_update: bool,
) -> Result<Option<TenantState>, SessionError> {
    let sql = if for_update {
        "SELECT tenant_id, name, frozen_at IS NOT NULL
         FROM identity.tenants
         WHERE tenant_id = $1
         FOR UPDATE"
    } else {
        "SELECT tenant_id, name, frozen_at IS NOT NULL
         FROM identity.tenants
         WHERE tenant_id = $1"
    };
    let row: Option<(Uuid, String, bool)> = sqlx::query_as(sql)
        .bind(tenant_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
    Ok(row.map(|(tenant_id, name, frozen)| TenantState {
        tenant_id,
        name,
        access: TenantAccess::from_persisted(frozen),
    }))
}

fn db(err: sqlx::Error) -> SessionError {
    SessionError::Database(err.to_string())
}

impl InviteStore for PgStore {
    async fn lock_scope(&self, tx: &mut Tx, scope: &str) -> Result<(), InviteError> {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 2))")
            .bind(scope)
            .fetch_one(&mut **tx)
            .await
            .map_err(invite_db)?;
        Ok(())
    }

    async fn insert_team(
        &self,
        tx: &mut Tx,
        team_id: Uuid,
        tenant_id: Uuid,
        name: &str,
    ) -> Result<(), InviteError> {
        sqlx::query("INSERT INTO identity.teams (team_id, tenant_id, name) VALUES ($1, $2, $3)")
            .bind(team_id)
            .bind(tenant_id)
            .bind(name)
            .execute(&mut **tx)
            .await
            .map_err(team_write)?;
        Ok(())
    }

    async fn team_exists(&self, tx: &mut Tx, team_id: Uuid) -> Result<bool, InviteError> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM identity.teams WHERE team_id = $1)")
            .bind(team_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(invite_db)
    }

    async fn insert_invitation(
        &self,
        tx: &mut Tx,
        invitation: NewInvitation<'_>,
    ) -> Result<String, InviteError> {
        let expires: time::OffsetDateTime = sqlx::query_scalar(
            "INSERT INTO identity.invitations
                (invitation_id, tenant_id, team_id, email, token_hash, expires_at)
             VALUES ($1, $2, $3, $4, $5, clock_timestamp() + interval '7 days')
             RETURNING expires_at",
        )
        .bind(invitation.invitation_id)
        .bind(invitation.tenant_id)
        .bind(invitation.team_id)
        .bind(invitation.email)
        .bind(invitation.token_hash)
        .fetch_one(&mut **tx)
        .await
        .map_err(invite_db)?;
        expires
            .format(&Rfc3339)
            .map_err(|err| InviteError::Database(err.to_string()))
    }

    async fn find_invitation(
        &self,
        tx: &mut Tx,
        token_hash: &[u8],
    ) -> Result<Option<InvitationRecord>, InviteError> {
        let row: Option<(Uuid, Uuid, String, bool, bool)> = sqlx::query_as(
            "SELECT invitation_id, team_id, email,
                    accepted_at IS NOT NULL,
                    expires_at <= clock_timestamp()
             FROM identity.invitations
             WHERE token_hash = $1",
        )
        .bind(token_hash)
        .fetch_optional(&mut **tx)
        .await
        .map_err(invite_db)?;
        Ok(row.map(
            |(invitation_id, team_id, email, accepted, expired)| InvitationRecord {
                invitation_id,
                team_id,
                email,
                accepted,
                expired,
            },
        ))
    }

    async fn mark_accepted(&self, tx: &mut Tx, invitation_id: Uuid) -> Result<bool, InviteError> {
        let result = sqlx::query(
            "UPDATE identity.invitations
             SET accepted_at = clock_timestamp()
             WHERE invitation_id = $1
               AND accepted_at IS NULL
               AND expires_at > clock_timestamp()",
        )
        .bind(invitation_id)
        .execute(&mut **tx)
        .await
        .map_err(invite_db)?;
        Ok(result.rows_affected() == 1)
    }

    async fn insert_membership(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
        team_id: Uuid,
        user_id: Uuid,
    ) -> Result<(), InviteError> {
        sqlx::query(
            "INSERT INTO identity.memberships (tenant_id, team_id, user_id)
             VALUES ($1, $2, $3)
             ON CONFLICT DO NOTHING",
        )
        .bind(tenant_id)
        .bind(team_id)
        .bind(user_id)
        .execute(&mut **tx)
        .await
        .map_err(invite_db)?;
        Ok(())
    }

    async fn list_members(
        &self,
        tx: &mut Tx,
        team_id: Uuid,
    ) -> Result<Vec<MemberView>, InviteError> {
        let rows: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT u.user_id, u.email
             FROM identity.memberships m
             JOIN identity.users u ON u.user_id = m.user_id
             WHERE m.team_id = $1
             ORDER BY u.email",
        )
        .bind(team_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(invite_db)?;
        Ok(rows
            .into_iter()
            .map(|(user_id, email)| MemberView { user_id, email })
            .collect())
    }

    async fn lock_users(&self, tx: &mut Tx, user_id: Uuid) -> Result<Vec<LockedUser>, InviteError> {
        let rows: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT user_id, role
             FROM identity.users
             WHERE role = 'owner' OR user_id = $1
             FOR UPDATE",
        )
        .bind(user_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(invite_db)?;
        rows.into_iter()
            .map(|(user_id, role)| {
                let role = Role::parse(&role)
                    .ok_or_else(|| InviteError::Database(format!("unknown role {role}")))?;
                Ok(LockedUser { user_id, role })
            })
            .collect()
    }

    async fn user_email(&self, tx: &mut Tx, user_id: Uuid) -> Result<Option<String>, InviteError> {
        let email: Option<String> =
            sqlx::query_scalar("SELECT email FROM identity.users WHERE user_id = $1")
                .bind(user_id)
                .fetch_optional(&mut **tx)
                .await
                .map_err(invite_db)?;
        Ok(email)
    }

    async fn set_role(&self, tx: &mut Tx, user_id: Uuid, role: Role) -> Result<(), InviteError> {
        let result = sqlx::query("UPDATE identity.users SET role = $2 WHERE user_id = $1")
            .bind(user_id)
            .bind(role.as_str())
            .execute(&mut **tx)
            .await
            .map_err(invite_db)?;
        if result.rows_affected() == 1 {
            Ok(())
        } else {
            Err(InviteError::UserNotFound)
        }
    }

    async fn delete_user(&self, tx: &mut Tx, user_id: Uuid) -> Result<(), InviteError> {
        sqlx::query("DELETE FROM identity.sessions WHERE user_id = $1")
            .bind(user_id)
            .execute(&mut **tx)
            .await
            .map_err(invite_db)?;
        sqlx::query("DELETE FROM identity.memberships WHERE user_id = $1")
            .bind(user_id)
            .execute(&mut **tx)
            .await
            .map_err(invite_db)?;
        let result = sqlx::query("DELETE FROM identity.users WHERE user_id = $1")
            .bind(user_id)
            .execute(&mut **tx)
            .await
            .map_err(invite_db)?;
        if result.rows_affected() == 1 {
            Ok(())
        } else {
            Err(InviteError::UserNotFound)
        }
    }
}

fn invite_db(err: sqlx::Error) -> InviteError {
    InviteError::Database(err.to_string())
}

fn team_write(err: sqlx::Error) -> InviteError {
    if let sqlx::Error::Database(db) = &err {
        if db.code().as_deref() == Some("23505") {
            return InviteError::TeamNameTaken;
        }
    }
    InviteError::Database(err.to_string())
}

fn user_write(err: sqlx::Error) -> SessionError {
    if let sqlx::Error::Database(db_err) = &err {
        if db_err.code().as_deref() == Some("23505") {
            return SessionError::Conflict;
        }
    }
    SessionError::Database(err.to_string())
}
