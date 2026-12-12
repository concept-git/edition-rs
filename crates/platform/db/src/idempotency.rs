use sqlx::Postgres;

const FORGET_EXPIRED: &str = "DELETE FROM chassis.idempotency_keys
    WHERE idempotency_key = $1
      AND created_at <= clock_timestamp() - interval '24 hours'";

#[derive(Debug, PartialEq, Eq)]
pub enum Idempotency {
    New,
    Replay(Vec<u8>),
}

#[derive(Debug)]
pub enum IdempotencyError {
    FingerprintMismatch,
    Database(sqlx::Error),
}

impl IdempotencyError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::FingerprintMismatch => "idempotency_fingerprint_mismatch",
            Self::Database(_) => "database_error",
        }
    }
}

impl std::fmt::Display for IdempotencyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::FingerprintMismatch => f.write_str("idempotency fingerprint mismatch"),
            Self::Database(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for IdempotencyError {}

impl From<sqlx::Error> for IdempotencyError {
    fn from(value: sqlx::Error) -> Self {
        Self::Database(value)
    }
}

pub async fn lookup_idempotency(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    key: &str,
    fingerprint: &[u8],
) -> Result<Idempotency, IdempotencyError> {
    forget_expired(tx, key).await?;
    let row = sqlx::query_as::<_, (Vec<u8>, Vec<u8>)>(
        "SELECT fingerprint, body
         FROM chassis.idempotency_keys
         WHERE idempotency_key = $1",
    )
    .bind(key)
    .fetch_optional(&mut **tx)
    .await?;
    match row {
        None => Ok(Idempotency::New),
        Some((stored, body)) if stored == fingerprint => Ok(Idempotency::Replay(body)),
        Some(_) => Err(IdempotencyError::FingerprintMismatch),
    }
}

pub async fn store_idempotency(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    key: &str,
    fingerprint: &[u8],
    body: &[u8],
) -> Result<(), IdempotencyError> {
    forget_expired(tx, key).await?;
    let inserted = sqlx::query(
        "INSERT INTO chassis.idempotency_keys (tenant_id, idempotency_key, fingerprint, body)
         VALUES (current_setting('app.tenant_id', true)::uuid, $1, $2, $3)
         ON CONFLICT (tenant_id, idempotency_key) DO NOTHING",
    )
    .bind(key)
    .bind(fingerprint)
    .bind(body)
    .execute(&mut **tx)
    .await?;
    if inserted.rows_affected() == 1 {
        return Ok(());
    }
    match lookup_idempotency(tx, key, fingerprint).await? {
        Idempotency::Replay(_) => Ok(()),
        Idempotency::New => Err(IdempotencyError::FingerprintMismatch),
    }
}

async fn forget_expired(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    key: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(FORGET_EXPIRED)
        .bind(key)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
