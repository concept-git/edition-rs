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
    format!("{label}-{n}-{}", std::process::id())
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
    idempotency_key: Option<&str>,
    bearer: Option<&str>,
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

fn assert_uuid_v7(value: &str) {
    let mut parts = value.split('-');
    assert_eq!(parts.next().map(str::len), Some(8), "{value}");
    assert_eq!(parts.next().map(str::len), Some(4), "{value}");
    let version = parts.next().unwrap_or("");
    assert_eq!(version.len(), 4, "{value}");
    assert!(version.starts_with('7'), "expected uuid v7, got {value}");
}

async fn scalar(sql: &str, bind: &str) -> i64 {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar(sql)
        .bind(bind)
        .fetch_one(&pool)
        .await
        .expect("count")
}

async fn password_hash(email: &str) -> String {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar("SELECT password_hash FROM identity.users WHERE email = $1")
        .bind(email)
        .fetch_one(&pool)
        .await
        .expect("password hash")
}

fn register_body(name: &str, email: &str, password: &str) -> Value {
    json!({
        "tenant_name": name,
        "email": email,
        "password": password,
    })
}

#[tokio::test]
async fn register_returns_a_bearer_session_and_me_recognizes_the_owner() {
    let app = service().await;
    let name = uniq("acme");
    let email = format!("{}@example.com", uniq("owner"));
    let password = "correct-horse";
    let (status, content_type, body) = send(
        &app,
        "POST",
        "/auth/register",
        Some(&register_body(&name, &email, password)),
        Some(&uniq("idem")),
        None,
    )
    .await;

    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(body["token_type"], "Bearer");
    let token = body["token"].as_str().expect("bearer token");
    assert!(token.len() >= 32, "{token}");
    assert!(!token.contains('.'), "session token is opaque, got {token}");
    assert_uuid_v7(body["tenant_id"].as_str().unwrap());
    assert_uuid_v7(body["user_id"].as_str().unwrap());
    assert_eq!(body["email"], email);

    let stored = password_hash(&email).await;
    assert!(stored.starts_with("$argon2"), "{stored}");
    assert!(!stored.contains(password));

    let (status, _, me) = send(&app, "GET", "/me", None, None, Some(token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["user_id"], body["user_id"]);
    assert_eq!(me["tenant_id"], body["tenant_id"]);
    assert_eq!(me["email"], email);
    assert_eq!(me["role"], "owner");

    let (status, _, logged_in) = send(
        &app,
        "POST",
        "/auth/login",
        Some(&json!({
            "tenant_id": body["tenant_id"],
            "email": email,
            "password": password,
        })),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let login_token = logged_in["token"].as_str().expect("login token");
    assert_ne!(login_token, token);
    let (status, _, me) = send(&app, "GET", "/me", None, None, Some(login_token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["user_id"], body["user_id"]);
}

#[tokio::test]
async fn wrong_password_returns_a_problem_and_issues_no_token() {
    let app = service().await;
    let email = format!("{}@example.com", uniq("owner"));
    let password = "correct-horse";
    let (status, _, registered) = send(
        &app,
        "POST",
        "/auth/register",
        Some(&register_body(&uniq("acme"), &email, password)),
        Some(&uniq("idem")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let token = registered["token"].as_str().unwrap();
    let active_before = scalar(
        "SELECT count(*) FROM identity.sessions s
         JOIN identity.users u ON u.user_id = s.user_id
         WHERE u.email = $1 AND s.revoked_at IS NULL",
        &email,
    )
    .await;

    let (status, content_type, body) = send(
        &app,
        "POST",
        "/auth/login",
        Some(&json!({
            "tenant_id": registered["tenant_id"],
            "email": email,
            "password": "wrong-password",
        })),
        None,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(content_type.as_deref(), Some("application/problem+json"));
    assert_eq!(body["status"], 401);
    assert_eq!(body["code"], "invalid_credentials");
    assert!(body.get("token").is_none());
    let active_after = scalar(
        "SELECT count(*) FROM identity.sessions s
         JOIN identity.users u ON u.user_id = s.user_id
         WHERE u.email = $1 AND s.revoked_at IS NULL",
        &email,
    )
    .await;
    assert_eq!(active_after, active_before);
    let (status, _, me) = send(&app, "GET", "/me", None, None, Some(token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["email"], email);
}

#[tokio::test]
async fn logout_makes_the_bearer_unable_to_call_me() {
    let app = service().await;
    let email = format!("{}@example.com", uniq("owner"));
    let (status, _, registered) = send(
        &app,
        "POST",
        "/auth/register",
        Some(&register_body(&uniq("acme"), &email, "correct-horse")),
        Some(&uniq("idem")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let token = registered["token"].as_str().unwrap().to_string();

    let (status, _, body) = send(&app, "POST", "/auth/logout", None, None, Some(&token)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(body.is_null());

    let (status, content_type, problem) = send(&app, "GET", "/me", None, None, Some(&token)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(content_type.as_deref(), Some("application/problem+json"));
    assert_eq!(problem["code"], "unauthenticated");
    let active = scalar(
        "SELECT count(*) FROM identity.sessions s
         JOIN identity.users u ON u.user_id = s.user_id
         WHERE u.email = $1 AND s.revoked_at IS NULL",
        &email,
    )
    .await;
    assert_eq!(active, 0);
}

#[tokio::test]
async fn refresh_issues_a_new_bearer_and_retires_the_old_one() {
    let app = service().await;
    let email = format!("{}@example.com", uniq("owner"));
    let (status, _, registered) = send(
        &app,
        "POST",
        "/auth/register",
        Some(&register_body(&uniq("acme"), &email, "correct-horse")),
        Some(&uniq("idem")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let old = registered["token"].as_str().unwrap().to_string();

    let (status, _, refreshed) = send(&app, "POST", "/auth/refresh", None, None, Some(&old)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(refreshed["token_type"], "Bearer");
    let new_token = refreshed["token"].as_str().expect("refreshed token");
    assert_ne!(new_token, old);
    assert_eq!(refreshed["user_id"], registered["user_id"]);
    assert_eq!(refreshed["tenant_id"], registered["tenant_id"]);

    let (status, _, problem) = send(&app, "GET", "/me", None, None, Some(&old)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(problem["code"], "unauthenticated");
    let (status, _, me) = send(&app, "GET", "/me", None, None, Some(new_token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["email"], email);
    let active = scalar(
        "SELECT count(*) FROM identity.sessions s
         JOIN identity.users u ON u.user_id = s.user_id
         WHERE u.email = $1 AND s.revoked_at IS NULL",
        &email,
    )
    .await;
    assert_eq!(active, 1);
}

#[tokio::test]
async fn same_idempotency_key_replays_register_without_a_second_tenant() {
    let app = service().await;
    let name = uniq("acme");
    let email = format!("{}@example.com", uniq("owner"));
    let body = register_body(&name, &email, "correct-horse");
    let key = uniq("idem");

    let (first_status, _, first) = send(
        &app,
        "POST",
        "/auth/register",
        Some(&body),
        Some(&key),
        None,
    )
    .await;
    let (second_status, _, second) = send(
        &app,
        "POST",
        "/auth/register",
        Some(&body),
        Some(&key),
        None,
    )
    .await;

    assert_eq!(first_status, StatusCode::CREATED);
    assert_eq!(second_status, StatusCode::CREATED);
    assert_eq!(first, second);
    let token = first["token"].as_str().unwrap();
    let (status, _, me) = send(&app, "GET", "/me", None, None, Some(token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["tenant_id"], first["tenant_id"]);

    assert_eq!(
        scalar(
            "SELECT count(*) FROM identity.tenants WHERE name = $1",
            &name
        )
        .await,
        1
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM identity.users WHERE email = $1",
            &email
        )
        .await,
        1
    );

    let (status, content_type, problem) = send(
        &app,
        "POST",
        "/auth/register",
        Some(&register_body(&name, &email, "different-password")),
        Some(&key),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(content_type.as_deref(), Some("application/problem+json"));
    assert_eq!(problem["code"], "idempotency_fingerprint_mismatch");
    assert_eq!(
        scalar(
            "SELECT count(*) FROM identity.tenants WHERE name = $1",
            &name
        )
        .await,
        1
    );
    let (status, _, me) = send(&app, "GET", "/me", None, None, Some(token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["tenant_id"], first["tenant_id"]);
}
