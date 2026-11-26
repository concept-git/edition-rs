use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header::CONTENT_TYPE};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tower::ServiceExt;

fn uniq(label: &str) -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    format!("{label}-{n}-{}", std::process::id())
}

fn superuser() -> String {
    let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let host = database_url
        .split_once('@')
        .map(|(_, host)| host)
        .expect("DATABASE_URL host");
    format!("postgres://postgres:postgres@{host}")
}

fn workspace() -> PathBuf {
    let dir = std::env::temp_dir().join(uniq("objects"));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn service(object_dir: &Path) -> Router {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = chassis::connect(&url).await.expect("postgres");
    app::boot(&pool).await.expect("schema");
    app::router_with_object_dir(pool, object_dir)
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

fn assert_problem(status: StatusCode, content_type: Option<&str>, body: &Value, code: &str) {
    assert_eq!(
        content_type,
        Some("application/problem+json"),
        "status {status} body {body}"
    );
    assert_eq!(body["status"], status.as_u16());
    assert_eq!(body["code"], code);
    assert!(
        body["title"]
            .as_str()
            .is_some_and(|title| !title.is_empty())
    );
    assert!(
        body["detail"]
            .as_str()
            .is_some_and(|detail| !detail.is_empty())
    );
    assert_eq!(body["type"], "about:blank");
}

async fn count(sql: &str) -> i64 {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar(sql)
        .fetch_one(&pool)
        .await
        .expect("count")
}

async fn token_hash(token_id: &str) -> Vec<u8> {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar("SELECT token_hash FROM identity.credentials WHERE token_id = $1::uuid")
        .bind(token_id)
        .fetch_one(&pool)
        .await
        .expect("token hash")
}

async fn revoked_row(token_id: &str) -> i64 {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar(
        "SELECT count(*) FROM identity.credentials
         WHERE token_id = $1::uuid AND revoked_at IS NOT NULL",
    )
    .bind(token_id)
    .fetch_one(&pool)
    .await
    .expect("revoked row")
}

async fn register(app: &Router, label: &str) -> Value {
    let email = format!("{}@example.com", uniq(label));
    let (status, _, body) = send(
        app,
        "POST",
        "/auth/register",
        Some(&json!({
            "tenant_name": uniq(label),
            "email": email,
            "password": "correct-horse",
        })),
        Some(&uniq("idem")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

async fn add_member(app: &Router, owner: &Value) -> Value {
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let email = format!("{}@example.com", uniq("member"));
    let (status, _, body) = send(
        app,
        "POST",
        &format!("/tenants/{tenant_id}/members"),
        Some(&json!({
            "email": email,
            "password": "member-secret",
        })),
        Some(&uniq("idem")),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

async fn login(app: &Router, tenant_id: &str, email: &str, password: &str) -> String {
    let (status, _, body) = send(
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
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["token"].as_str().unwrap().to_string()
}

async fn create_space(app: &Router, owner: &Value) -> Value {
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let (status, _, body) = send(
        app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces"),
        Some(&json!({ "name": uniq("handbook"), "kind": "authored" })),
        Some(&uniq("idem")),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

async fn create_page(app: &Router, owner: &Value, space_id: &str) -> Value {
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let (status, _, body) = send(
        app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/pages"),
        Some(&json!({
            "path": uniq("guide"),
            "format": "markdown",
            "body": "first",
        })),
        Some(&uniq("idem")),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["revision"], 1);
    assert_eq!(body["body"], "first");
    body
}

fn page_uri(tenant_id: &str, space_id: &str, page_id: &str) -> String {
    format!("/tenants/{tenant_id}/spaces/{space_id}/pages/{page_id}")
}

fn tokens_uri(tenant_id: &str) -> String {
    format!("/tenants/{tenant_id}/tokens/management")
}

async fn issue(
    app: &Router,
    owner: &Value,
    scopes: &[&str],
) -> (StatusCode, Option<String>, Value) {
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    send(
        app,
        "POST",
        &tokens_uri(tenant_id),
        Some(&json!({ "scopes": scopes })),
        Some(&uniq("idem")),
        Some(owner["token"].as_str().unwrap()),
    )
    .await
}

fn save_body() -> Value {
    json!({
        "revision": 1,
        "format": "markdown",
        "body": "second",
    })
}

fn assert_list_hides_secret(list: &Value, plaintext: &str, token_id: &str) {
    let rendered = list.to_string();
    assert!(!rendered.contains(plaintext), "{list}");
    assert!(!rendered.contains("token_hash"), "{list}");
    let tokens = list["tokens"].as_array().expect("token list");
    let meta = tokens
        .iter()
        .find(|item| item["token_id"] == token_id)
        .expect("listed token");
    assert!(meta.get("token").is_none(), "{meta}");
    assert!(meta.get("token_hash").is_none(), "{meta}");
    assert!(meta.get("hash").is_none(), "{meta}");
}

#[tokio::test]
async fn content_token_with_a_space_grant_can_save_a_page() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let space = create_space(&app, &owner).await;
    let space_id = space["space_id"].as_str().unwrap();
    let page = create_page(&app, &owner, space_id).await;
    let page_id = page["page_id"].as_str().unwrap();

    let key = uniq("idem");
    let requested = json!({ "scopes": ["release", "content"] });
    let (status, content_type, issued) = send(
        &app,
        "POST",
        &tokens_uri(tenant_id),
        Some(&requested),
        Some(&key),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{issued}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(issued["token_type"], "Bearer");
    assert_eq!(issued["tenant_id"], owner["tenant_id"]);
    assert_eq!(issued["user_id"], owner["user_id"]);
    assert_eq!(issued["scopes"], json!(["content", "release"]));
    let token = issued["token"].as_str().expect("opaque bearer").to_string();
    let token_id = issued["token_id"].as_str().unwrap().to_string();
    assert!(token.len() >= 32, "{token}");
    assert!(
        !token.contains('.'),
        "management token is opaque, got {token}"
    );
    assert_ne!(token, token_id);
    assert_uuid_v7(&token_id);

    let (again_status, _, again) = send(
        &app,
        "POST",
        &tokens_uri(tenant_id),
        Some(&requested),
        Some(&key),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(again_status, StatusCode::CREATED, "{again}");
    assert_eq!(again["token"], token);
    assert_eq!(again["token_id"], token_id);

    let (list_status, list_type, list) = send(
        &app,
        "GET",
        &tokens_uri(tenant_id),
        None,
        None,
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(list_status, StatusCode::OK, "{list}");
    assert_eq!(list_type.as_deref(), Some("application/json"));
    assert_list_hides_secret(&list, &token, &token_id);
    assert_eq!(list["tokens"][0]["scopes"], json!(["content", "release"]));
    assert_eq!(list["tokens"][0]["user_id"], owner["user_id"]);
    assert_eq!(list["tokens"][0]["revoked"], false);

    let stored = token_hash(&token_id).await;
    let digest = Sha256::digest(token.as_bytes());
    assert_eq!(stored, digest.as_slice());
    assert_ne!(stored, token.as_bytes());
    assert_eq!(
        count(
            "SELECT count(*) FROM information_schema.columns
             WHERE table_schema = 'identity'
               AND table_name = 'credentials'
               AND column_name IN ('token', 'secret')",
        )
        .await,
        0
    );

    let (status, content_type, saved) = send(
        &app,
        "PUT",
        &page_uri(tenant_id, space_id, page_id),
        Some(&save_body()),
        Some(&uniq("save")),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(saved["revision"], 2);
    assert_eq!(saved["body"], "second");
    assert_eq!(saved["page_id"], page_id);
}

#[tokio::test]
async fn token_missing_the_content_scope_cannot_save_a_page() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let space = create_space(&app, &owner).await;
    let space_id = space["space_id"].as_str().unwrap();
    let page = create_page(&app, &owner, space_id).await;
    let page_id = page["page_id"].as_str().unwrap();
    let (status, _, issued) = issue(&app, &owner, &["audit"]).await;
    assert_eq!(status, StatusCode::CREATED, "{issued}");
    assert_eq!(issued["scopes"], json!(["audit"]));
    let token = issued["token"].as_str().unwrap();

    let (status, content_type, problem) = send(
        &app,
        "PUT",
        &page_uri(tenant_id, space_id, page_id),
        Some(&save_body()),
        Some(&uniq("save")),
        Some(token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_problem(status, content_type.as_deref(), &problem, "scope_denied");

    let (status, _, current) = send(
        &app,
        "GET",
        &page_uri(tenant_id, space_id, page_id),
        None,
        None,
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{current}");
    assert_eq!(current["revision"], 1);
    assert_eq!(current["body"], "first");
}

#[tokio::test]
async fn content_token_without_a_space_grant_cannot_save_that_page() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let tenant_id = owner["tenant_id"].as_str().unwrap().to_string();
    let space = create_space(&app, &owner).await;
    let space_id = space["space_id"].as_str().unwrap().to_string();
    let page = create_page(&app, &owner, &space_id).await;
    let page_id = page["page_id"].as_str().unwrap().to_string();
    let member = add_member(&app, &owner).await;
    let member_session = login(
        &app,
        &tenant_id,
        member["email"].as_str().unwrap(),
        "member-secret",
    )
    .await;
    let (status, _, issued) = send(
        &app,
        "POST",
        &tokens_uri(&tenant_id),
        Some(&json!({ "scopes": ["content"] })),
        Some(&uniq("idem")),
        Some(&member_session),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{issued}");
    assert_eq!(issued["user_id"], member["user_id"]);
    assert_eq!(issued["scopes"], json!(["content"]));
    let token = issued["token"].as_str().unwrap();

    let (status, content_type, problem) = send(
        &app,
        "PUT",
        &page_uri(&tenant_id, &space_id, &page_id),
        Some(&save_body()),
        Some(&uniq("save")),
        Some(token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_problem(status, content_type.as_deref(), &problem, "forbidden");

    let (status, _, current) = send(
        &app,
        "GET",
        &page_uri(&tenant_id, &space_id, &page_id),
        None,
        None,
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{current}");
    assert_eq!(current["body"], "first");
    assert_eq!(current["revision"], 1);
}

#[tokio::test]
async fn revoked_token_cannot_call_management_commands() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let space = create_space(&app, &owner).await;
    let space_id = space["space_id"].as_str().unwrap();
    let page = create_page(&app, &owner, space_id).await;
    let page_id = page["page_id"].as_str().unwrap();
    let (status, _, issued) = issue(&app, &owner, &["content"]).await;
    assert_eq!(status, StatusCode::CREATED, "{issued}");
    let token = issued["token"].as_str().unwrap().to_string();
    let token_id = issued["token_id"].as_str().unwrap();

    let (status, _, saved) = send(
        &app,
        "PUT",
        &page_uri(tenant_id, space_id, page_id),
        Some(&save_body()),
        Some(&uniq("save")),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");

    let revoke_key = uniq("revoke");
    let revoke_uri = format!("/tenants/{tenant_id}/tokens/management/{token_id}/revoke");
    let (status, content_type, body) = send(
        &app,
        "POST",
        &revoke_uri,
        None,
        Some(&revoke_key),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    assert!(content_type.is_none());
    assert_eq!(revoked_row(token_id).await, 1);

    let (again_status, _, again) = send(
        &app,
        "POST",
        &revoke_uri,
        None,
        Some(&revoke_key),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(again_status, StatusCode::NO_CONTENT, "{again}");

    let (status, content_type, problem) = send(
        &app,
        "PUT",
        &page_uri(tenant_id, space_id, page_id),
        Some(&json!({
            "revision": 2,
            "format": "markdown",
            "body": "after revoke",
        })),
        Some(&uniq("save")),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_problem(status, content_type.as_deref(), &problem, "unauthenticated");

    let (list_status, _, list) = send(
        &app,
        "GET",
        &tokens_uri(tenant_id),
        None,
        None,
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(list_status, StatusCode::OK, "{list}");
    assert_list_hides_secret(&list, &token, token_id);
    assert_eq!(list["tokens"][0]["revoked"], true);
}

#[tokio::test]
async fn unknown_scope_is_rejected_and_there_is_no_machine_token_path() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let tenant_id = owner["tenant_id"].as_str().unwrap();

    let (status, content_type, problem) = issue(&app, &owner, &["publish"]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_problem(
        status,
        content_type.as_deref(),
        &problem,
        "validation_error",
    );

    let (status, content_type, problem) = issue(&app, &owner, &["content", "content"]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_problem(
        status,
        content_type.as_deref(),
        &problem,
        "validation_error",
    );

    let (status, _, issued) = issue(&app, &owner, &["identity", "content"]).await;
    assert_eq!(status, StatusCode::CREATED, "{issued}");
    let limited = issued["token"].as_str().unwrap();
    let (status, content_type, problem) = send(
        &app,
        "POST",
        &tokens_uri(tenant_id),
        Some(&json!({ "scopes": ["identity", "content", "release"] })),
        Some(&uniq("idem")),
        Some(limited),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_problem(status, content_type.as_deref(), &problem, "scope_denied");

    let (status, _, narrower) = send(
        &app,
        "POST",
        &tokens_uri(tenant_id),
        Some(&json!({ "scopes": ["content"] })),
        Some(&uniq("idem")),
        Some(limited),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{narrower}");
    assert_eq!(narrower["scopes"], json!(["content"]));
    assert_eq!(narrower["user_id"], owner["user_id"]);

    let (status, _, body) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/tokens"),
        Some(&json!({ "scopes": ["content"] })),
        Some(&uniq("idem")),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(
        count(
            "SELECT count(*) FROM information_schema.tables
             WHERE table_schema = 'identity' AND table_name = 'machine_tokens'",
        )
        .await,
        0
    );
}
