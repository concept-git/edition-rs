use sqlx::Postgres;
use uuid::Uuid;

use crate::PgPool;

pub async fn begin(
    pool: &PgPool,
    tenant_id: Uuid,
) -> Result<sqlx::Transaction<'static, Postgres>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant_id.to_string())
        .fetch_one(&mut *tx)
        .await?;
    Ok(tx)
}
