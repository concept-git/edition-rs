use std::sync::atomic::{AtomicU64, Ordering};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header::CONTENT_TYPE};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

fn superuser() -> String {
    let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let host = database_url
        .split_once('@')
        .map(|(_, host)| host)
        .expect("DATABASE_URL host");
    format!("postgres://postgres:postgres@{host}")
}

fn uniq(label: &str) -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    format!("lockout-{label}-{n}-{}", std::process::id())
}

async fn service() -> Router {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = chassis::connect(&url).await.expect("postgres");
    app::boot(&pool).await.expect("schema");
    app::router(pool)
}

async fn send(
    app: &Router,
    method: &str,
    uri: &str,
    body: Option<&Value>,
    bearer: Option<&str>,
    idempotency_key: Option<&str>,
) -> (StatusCode, Option<String>, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if body.is_some() {
        builder = builder.header(CONTENT_TYPE, "application/json");
    }
    if let Some(key) = idempotency_key {
        builder = builder.header("idempotency-key", key);
    }
    if let Some(token) = bearer {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    let payload = body
        .map(|value| serde_json::to_vec(value).unwrap())
        .unwrap_or_default();
    let response = app
        .clone()
        .oneshot(builder.body(Body::from(payload)).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, content_type, parsed)
}

async fn scalar(sql: &str, bind: &str) -> i64 {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar(sql)
        .bind(bind)
        .fetch_one(&pool)
        .await
        .expect("count")
}

async fn register(app: &Router, password: &str) -> (String, Value) {
    let name = uniq("tenant");
    let email = format!("{}@example.com", uniq("owner"));
    let (status, _, body) = send(
        app,
        "POST",
        "/auth/register",
        Some(&json!({
            "tenant_name": name,
            "email": email,
            "password": password,
        })),
        None,
        Some(&uniq("idem")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let token = body["token"].as_str().expect("bearer").to_string();
    (
        email,
        json!({ "tenant_id": body["tenant_id"], "token": token, "name": name }),
    )
}

async fn login(
    app: &Router,
    tenant_id: &Value,
    email: &str,
    password: &str,
) -> (StatusCode, Option<String>, Value) {
    send(
        app,
        "POST",
        "/auth/login",
        Some(&json!({
            "tenant_id": tenant_id,
            "email": email,
            "password": password,
        })),
        None,
        None,
    )
    .await
}

fn assert_problem(status: StatusCode, content_type: Option<&str>, body: &Value, code: &str) {
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(content_type, Some("application/problem+json"));
    assert_eq!(body["status"], 401);
    assert_eq!(body["code"], code);
    assert!(body.get("token").is_none(), "{body}");
}

async fn wrong_password(app: &Router, tenant_id: &Value, email: &str) -> Value {
    let (status, content_type, body) = login(app, tenant_id, email, "wrong-password").await;
    assert_problem(
        status,
        content_type.as_deref(),
        &body,
        "invalid_credentials",
    );
    body
}

async fn active_sessions(email: &str) -> i64 {
    scalar(
        "SELECT count(*) FROM identity.sessions s
         JOIN identity.users u ON u.user_id = s.user_id
         WHERE u.email = $1 AND s.revoked_at IS NULL",
        email,
    )
    .await
}

async fn failure_count(email: &str) -> i32 {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar("SELECT failed_attempts FROM identity.users WHERE email = $1")
        .bind(email)
        .fetch_one(&pool)
        .await
        .expect("failed attempts")
}

async fn frozen_stamp(name: &str) -> Option<String> {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar("SELECT frozen_at::text FROM identity.tenants WHERE name = $1")
        .bind(name)
        .fetch_one(&pool)
        .await
        .expect("frozen_at")
}

#[tokio::test]
async fn five_wrong_passwords_lock_the_user_and_the_right_password_stays_rejected() {
    let app = service().await;
    let password = "correct-horse";
    let (email, owner) = register(&app, password).await;
    let (other_email, other) = register(&app, password).await;
    let tenant_id = &owner["tenant_id"];
    let token = owner["token"].as_str().unwrap();

    for attempt in 1..5 {
        let body = wrong_password(&app, tenant_id, &email).await;
        assert_eq!(body["code"], "invalid_credentials", "attempt {attempt}");
    }
    let (status, content_type, body) = login(&app, tenant_id, &email, "wrong-password").await;
    assert_problem(status, content_type.as_deref(), &body, "account_locked");

    let (status, content_type, body) = login(&app, tenant_id, &email, password).await;
    assert_problem(status, content_type.as_deref(), &body, "account_locked");

    let (status, _, me) = send(&app, "GET", "/me", None, Some(token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["email"], email);

    let (status, _, other_login) = login(&app, &other["tenant_id"], &other_email, password).await;
    assert_eq!(status, StatusCode::OK, "{other_login}");
    assert!(other_login["token"].as_str().is_some());
    let (status, _, other_me) = send(
        &app,
        "GET",
        "/me",
        None,
        Some(other_login["token"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(other_me["tenant_id"], other["tenant_id"]);
    assert_eq!(failure_count(&email).await, 5);
    assert_eq!(failure_count(&other_email).await, 0);
}

#[tokio::test]
async fn a_successful_login_clears_a_failure_count_below_five() {
    let app = service().await;
    let password = "correct-horse";
    let (email, owner) = register(&app, password).await;
    let tenant_id = &owner["tenant_id"];

    for _ in 0..4 {
        wrong_password(&app, tenant_id, &email).await;
    }
    assert_eq!(failure_count(&email).await, 4);
    let (status, _, first) = login(&app, tenant_id, &email, password).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert!(first["token"].as_str().is_some());
    assert_eq!(failure_count(&email).await, 0);

    for attempt in 1..5 {
        let body = wrong_password(&app, tenant_id, &email).await;
        assert_eq!(
            body["code"], "invalid_credentials",
            "failure {attempt} after a successful login must not lock"
        );
    }
    assert_eq!(failure_count(&email).await, 4);
    let (status, _, second) = login(&app, tenant_id, &email, password).await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert!(second["token"].as_str().is_some());
    assert_eq!(failure_count(&email).await, 0);

    for _ in 0..4 {
        wrong_password(&app, tenant_id, &email).await;
    }
    let (status, content_type, body) = login(&app, tenant_id, &email, "wrong-password").await;
    assert_problem(status, content_type.as_deref(), &body, "account_locked");
    let (status, content_type, body) = login(&app, tenant_id, &email, password).await;
    assert_problem(status, content_type.as_deref(), &body, "account_locked");
    assert_eq!(failure_count(&email).await, 5);
}

#[tokio::test]
async fn freezing_the_tenant_stops_login_and_blocks_later_writes() {
    let app = service().await;
    let password = "correct-horse";
    let (email, owner) = register(&app, password).await;
    let (other_email, other) = register(&app, password).await;
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let token = owner["token"].as_str().unwrap();
    let other_token = other["token"].as_str().unwrap();

    let (status, _, logged_in) = login(&app, &owner["tenant_id"], &email, password).await;
    assert_eq!(status, StatusCode::OK, "{logged_in}");
    let sessions_before = active_sessions(&email).await;

    let (status, content_type, frozen) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/freeze"),
        None,
        Some(token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{frozen}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(frozen["tenant_id"], tenant_id);
    assert_eq!(frozen["name"], owner["name"]);
    assert_eq!(frozen["frozen"], true);
    let stamp = frozen_stamp(owner["name"].as_str().unwrap()).await;
    assert!(stamp.is_some(), "freeze stores frozen_at");

    let (status, _, shown) = send(
        &app,
        "GET",
        &format!("/tenants/{tenant_id}"),
        None,
        Some(token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{shown}");
    assert_eq!(shown["frozen"], true);
    assert_eq!(shown["name"], owner["name"]);

    let (status, content_type, body) = login(&app, &owner["tenant_id"], &email, password).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(content_type.as_deref(), Some("application/problem+json"));
    assert_eq!(body["status"], 403);
    assert_eq!(body["code"], "tenant_frozen");
    assert!(body.get("token").is_none(), "{body}");

    let (status, _, me) = send(&app, "GET", "/me", None, Some(token), None).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(me["email"], email);

    let (status, content_type, body) =
        send(&app, "POST", "/auth/refresh", None, Some(token), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(content_type.as_deref(), Some("application/problem+json"));
    assert_eq!(body["code"], "tenant_frozen");
    assert!(body.get("token").is_none(), "{body}");
    assert_eq!(active_sessions(&email).await, sessions_before);

    let (status, content_type, body) =
        send(&app, "POST", "/auth/logout", None, Some(token), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(content_type.as_deref(), Some("application/problem+json"));
    assert_eq!(body["code"], "tenant_frozen");
    assert_eq!(active_sessions(&email).await, sessions_before);
    let (status, _, me) = send(&app, "GET", "/me", None, Some(token), None).await;
    assert_eq!(status, StatusCode::OK, "{me}");

    let (status, _, again) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/freeze"),
        None,
        Some(token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["frozen"], true);
    assert_eq!(
        frozen_stamp(owner["name"].as_str().unwrap()).await,
        stamp,
        "freezing again does not rewrite the tenant"
    );
    assert_eq!(failure_count(&email).await, 0);

    let (status, _, other_login) = login(&app, &other["tenant_id"], &other_email, password).await;
    assert_eq!(status, StatusCode::OK, "{other_login}");
    let (status, _, refreshed) =
        send(&app, "POST", "/auth/refresh", None, Some(other_token), None).await;
    assert_eq!(status, StatusCode::OK, "{refreshed}");
    assert!(refreshed["token"].as_str().is_some());
    let other_tenant = other["tenant_id"].as_str().unwrap();
    let (status, _, other_tenant_body) = send(
        &app,
        "GET",
        &format!("/tenants/{other_tenant}"),
        None,
        Some(other_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{other_tenant_body}");

    let fresh = refreshed["token"].as_str().unwrap();
    let (status, _, other_tenant_body) = send(
        &app,
        "GET",
        &format!("/tenants/{other_tenant}"),
        None,
        Some(fresh),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{other_tenant_body}");
    assert_eq!(other_tenant_body["frozen"], false);
    assert_eq!(other_tenant_body["tenant_id"], other_tenant);

    let (status, content_type, missing) = send(
        &app,
        "GET",
        &format!("/tenants/{tenant_id}"),
        None,
        Some(fresh),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");
    assert_eq!(content_type.as_deref(), Some("application/problem+json"));
    assert_eq!(missing["code"], "tenant_not_found");
    let (status, _, other_still) = send(
        &app,
        "GET",
        &format!("/tenants/{other_tenant}"),
        None,
        Some(fresh),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{other_still}");
    assert_eq!(other_still["frozen"], false);
}
