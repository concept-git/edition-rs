use std::future::Future;
use std::time::Duration;

use sqlx::Postgres;
use uuid::Uuid;

use crate::{PgPool, begin};

#[derive(Debug)]
pub struct Claimed {
    pub id: Uuid,
    pub topic: String,
    pub payload: Vec<u8>,
    pub token: Uuid,
}

pub async fn enqueue(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    topic: &str,
    payload: &[u8],
) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO chassis.outbox (id, tenant_id, topic, payload)
         VALUES ($1, current_setting('app.tenant_id', true)::uuid, $2, $3)",
    )
    .bind(id)
    .bind(topic)
    .bind(payload)
    .execute(&mut **tx)
    .await?;
    Ok(id)
}

pub async fn claim(
    pool: &PgPool,
    tenant_id: Uuid,
    lease: Duration,
) -> Result<Option<Claimed>, sqlx::Error> {
    let mut tx = begin(pool, tenant_id).await?;
    let token = Uuid::now_v7();
    let millis = i64::try_from(lease.as_millis()).unwrap_or(i64::MAX);
    let row = sqlx::query_as::<_, (Uuid, String, Vec<u8>, Uuid)>(
        "UPDATE chassis.outbox
         SET claimed_until = clock_timestamp() + ($1 * interval '1 millisecond'),
             claim_token = $2
         WHERE id = (
             SELECT id
             FROM chassis.outbox
             WHERE finished_at IS NULL
               AND (claimed_until IS NULL OR claimed_until <= clock_timestamp())
             ORDER BY created_at, id
             FOR UPDATE SKIP LOCKED
             LIMIT 1
         )
         RETURNING id, topic, payload, claim_token",
    )
    .bind(millis)
    .bind(token)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((id, topic, payload, token)) = row else {
        tx.rollback().await?;
        return Ok(None);
    };
    tx.commit().await?;
    Ok(Some(Claimed {
        id,
        topic,
        payload,
        token,
    }))
}

pub async fn finish(
    pool: &PgPool,
    tenant_id: Uuid,
    id: Uuid,
    token: Uuid,
) -> Result<bool, sqlx::Error> {
    let mut tx = begin(pool, tenant_id).await?;
    let finished = sqlx::query(
        "UPDATE chassis.outbox
         SET finished_at = clock_timestamp()
         WHERE id = $1 AND claim_token = $2 AND finished_at IS NULL",
    )
    .bind(id)
    .bind(token)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(finished.rows_affected() == 1)
}

pub fn spawn_claim_loop<F, Fut>(
    pool: PgPool,
    tenant_id: Uuid,
    lease: Duration,
    mut handler: F,
) -> tokio::task::JoinHandle<()>
where
    F: FnMut(Claimed) -> Fut + Send + 'static,
    Fut: Future<Output = bool> + Send + 'static,
{
    tokio::spawn(async move {
        loop {
            match claim(&pool, tenant_id, lease).await {
                Ok(Some(claimed)) => {
                    let id = claimed.id;
                    let token = claimed.token;
                    if handler(claimed).await {
                        if let Err(err) = finish(&pool, tenant_id, id, token).await {
                            tracing::error!(%id, error = %err, "outbox finish failed");
                        }
                    } else {
                        tracing::warn!(%id, "outbox claim abandoned before finish");
                    }
                }
                Ok(None) => {}
                Err(err) => tracing::error!(error = %err, "outbox claim failed"),
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
}
