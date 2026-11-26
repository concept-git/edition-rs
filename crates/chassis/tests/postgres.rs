use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use uuid::Uuid;

async fn pool() -> chassis::PgPool {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = chassis::connect(&url).await.expect("postgres");
    chassis::migrate(&pool).await.expect("migrate");
    pool
}

#[tokio::test]
async fn tenant_cannot_read_another_tenants_outbox() {
    let pool = pool().await;
    let (superuser, bypass): (bool, bool) =
        sqlx::query_as("SELECT rolsuper, rolbypassrls FROM pg_roles WHERE rolname = current_user")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        !superuser && !bypass,
        "DATABASE_URL must be subject to row level security"
    );

    let forced: Vec<(String, bool, bool)> = sqlx::query_as(
        "SELECT c.relname, c.relrowsecurity, c.relforcerowsecurity
         FROM pg_class c
         JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname = 'chassis' AND c.relkind = 'r'
         ORDER BY c.relname",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        forced,
        vec![
            ("idempotency_keys".to_string(), true, true),
            ("outbox".to_string(), true, true),
        ]
    );
    let policies: Vec<String> =
        sqlx::query_scalar("SELECT qual FROM pg_policies WHERE schemaname = 'chassis'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(policies.len() >= 2);
    for policy in &policies {
        assert!(
            policy.contains("current_setting('app.tenant_id'::text, true)"),
            "{policy}"
        );
    }

    let tenant_a = Uuid::now_v7();
    let tenant_b = Uuid::now_v7();
    let mut tx = chassis::begin(&pool, tenant_a).await.unwrap();
    let setting: String = sqlx::query_scalar("SELECT current_setting('app.tenant_id', true)")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(setting, tenant_a.to_string());
    let id = chassis::enqueue(&mut tx, "page.saved", b"one")
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = chassis::begin(&pool, tenant_a).await.unwrap();
    let cross_tenant_insert = sqlx::query(
        "INSERT INTO chassis.outbox (id, tenant_id, topic, payload)
         VALUES ($1, $2, 'page.saved', '')",
    )
    .bind(Uuid::now_v7())
    .bind(tenant_b)
    .execute(&mut *tx)
    .await;
    assert!(
        cross_tenant_insert.is_err(),
        "a transaction must not write another tenant's outbox row"
    );
    tx.rollback().await.unwrap();

    let mut open = pool.begin().await.unwrap();
    let leaked: Option<String> =
        sqlx::query_scalar("SELECT current_setting('app.tenant_id', true)")
            .fetch_one(&mut *open)
            .await
            .unwrap();
    assert!(
        leaked.as_deref().unwrap_or("").is_empty(),
        "tenant id leaked across transactions: {leaked:?}"
    );
    let visible: i64 = sqlx::query_scalar("SELECT count(*) FROM chassis.outbox WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *open)
        .await
        .unwrap();
    assert_eq!(visible, 0);
    open.rollback().await.unwrap();

    let foreign = chassis::claim(&pool, tenant_b, Duration::from_secs(30))
        .await
        .unwrap();
    assert!(foreign.is_none());
    let owned = chassis::claim(&pool, tenant_a, Duration::from_secs(30))
        .await
        .unwrap()
        .expect("tenant A sees its own outbox row");
    assert_eq!(owned.id, id);
    assert_eq!(owned.payload, b"one");
}

#[tokio::test]
async fn idempotency_replays_the_same_fingerprint_and_rejects_a_different_one() {
    let pool = pool().await;
    let tenant = Uuid::now_v7();
    let other_tenant = Uuid::now_v7();
    let mut tx = chassis::begin(&pool, tenant).await.unwrap();
    let first = chassis::lookup_idempotency(&mut tx, "save-page", b"fp-1")
        .await
        .unwrap();
    assert!(matches!(first, chassis::Idempotency::New));
    chassis::store_idempotency(&mut tx, "save-page", b"fp-1", b"stored-result")
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = chassis::begin(&pool, tenant).await.unwrap();
    let replay = chassis::lookup_idempotency(&mut tx, "save-page", b"fp-1")
        .await
        .unwrap();
    assert!(matches!(replay, chassis::Idempotency::Replay(body) if body == b"stored-result"));
    let rejected = chassis::lookup_idempotency(&mut tx, "save-page", b"fp-2")
        .await
        .unwrap_err();
    assert_eq!(rejected.code(), "idempotency_fingerprint_mismatch");
    tx.rollback().await.unwrap();

    let mut tx = chassis::begin(&pool, other_tenant).await.unwrap();
    let hidden = chassis::lookup_idempotency(&mut tx, "save-page", b"fp-1")
        .await
        .unwrap();
    assert!(matches!(hidden, chassis::Idempotency::New));
}

#[tokio::test]
async fn idempotency_expires_after_twenty_four_hours() {
    let pool = pool().await;
    let tenant = Uuid::now_v7();
    let mut tx = chassis::begin(&pool, tenant).await.unwrap();
    chassis::store_idempotency(&mut tx, "save-page", b"fp", b"old")
        .await
        .unwrap();
    sqlx::query(
        "UPDATE chassis.idempotency_keys
         SET created_at = clock_timestamp() - interval '23 hours'
         WHERE idempotency_key = 'save-page'",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    let still = chassis::lookup_idempotency(&mut tx, "save-page", b"fp")
        .await
        .unwrap();
    assert!(matches!(still, chassis::Idempotency::Replay(body) if body == b"old"));

    sqlx::query(
        "UPDATE chassis.idempotency_keys
         SET created_at = clock_timestamp() - interval '24 hours 1 second'
         WHERE idempotency_key = 'save-page'",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    let expired = chassis::lookup_idempotency(&mut tx, "save-page", b"fp")
        .await
        .unwrap();
    assert!(matches!(expired, chassis::Idempotency::New));
    chassis::store_idempotency(&mut tx, "save-page", b"fp", b"new")
        .await
        .unwrap();
    let again = chassis::lookup_idempotency(&mut tx, "save-page", b"fp")
        .await
        .unwrap();
    assert!(matches!(again, chassis::Idempotency::Replay(body) if body == b"new"));
}

#[tokio::test]
async fn active_lease_hides_the_row_until_finish() {
    let pool = pool().await;
    let tenant = Uuid::now_v7();
    let mut tx = chassis::begin(&pool, tenant).await.unwrap();
    let id = chassis::enqueue(&mut tx, "page.saved", b"payload")
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let claimed = chassis::claim(&pool, tenant, Duration::from_secs(60))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(claimed.id, id);
    assert!(
        chassis::claim(&pool, tenant, Duration::from_secs(60))
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        chassis::finish(&pool, tenant, claimed.id, claimed.token)
            .await
            .unwrap()
    );
    assert!(
        chassis::claim(&pool, tenant, Duration::from_secs(60))
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn crashed_claim_can_be_claimed_again() {
    let pool = pool().await;
    let tenant = Uuid::now_v7();
    let mut tx = chassis::begin(&pool, tenant).await.unwrap();
    let id = chassis::enqueue(&mut tx, "page.saved", b"payload")
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let first = chassis::claim(&pool, tenant, Duration::ZERO)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.id, id);
    let second = chassis::claim(&pool, tenant, Duration::ZERO)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.id, id);
    assert_ne!(first.token, second.token);
    assert!(
        !chassis::finish(&pool, tenant, first.id, first.token)
            .await
            .unwrap()
    );
    assert!(
        chassis::finish(&pool, tenant, second.id, second.token)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn claim_loop_reclaims_a_row_abandoned_before_finish() {
    let pool = pool().await;
    let tenant = Uuid::now_v7();
    let mut tx = chassis::begin(&pool, tenant).await.unwrap();
    let id = chassis::enqueue(&mut tx, "page.saved", b"payload")
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let seen = std::sync::Arc::new(AtomicUsize::new(0));
    let seen_in_handler = seen.clone();
    let handle = chassis::spawn_claim_loop(pool, tenant, Duration::ZERO, move |claimed| {
        let seen_in_handler = seen_in_handler.clone();
        async move {
            assert_eq!(claimed.id, id);
            seen_in_handler.fetch_add(1, Ordering::SeqCst);
            false
        }
    });
    let stop = AbortOnDrop(handle);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while seen.load(Ordering::SeqCst) < 2 && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    drop(stop);
    assert!(
        seen.load(Ordering::SeqCst) >= 2,
        "a claim that never finished was not claimed again"
    );
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}
