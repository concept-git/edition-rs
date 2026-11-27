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
    format!("/tenants/{tenant_id}/tokens/api")
}

fn save_body(revision: i64, body: &str) -> Value {
    json!({
        "revision": revision,
        "format": "markdown",
        "body": body,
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

async fn issue(
    app: &Router,
    session: &str,
    tenant_id: &str,
    name: &str,
    scopes: &[&str],
    space_id: &str,
) -> (StatusCode, Option<String>, Value) {
    send(
        app,
        "POST",
        &tokens_uri(tenant_id),
        Some(&json!({
            "name": name,
            "scopes": scopes,
            "space_id": space_id,
        })),
        Some(&uniq("idem")),
        Some(session),
    )
    .await
}

#[tokio::test]
async fn api_token_is_pinned_to_one_space_and_does_not_need_a_grant() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let tenant_id = owner["tenant_id"].as_str().unwrap().to_string();
    let space = create_space(&app, &owner).await;
    let space_id = space["space_id"].as_str().unwrap().to_string();
    let other = create_space(&app, &owner).await;
    let other_id = other["space_id"].as_str().unwrap().to_string();
    let page = create_page(&app, &owner, &space_id).await;
    let page_id = page["page_id"].as_str().unwrap().to_string();
    let other_page = create_page(&app, &owner, &other_id).await;
    let other_page_id = other_page["page_id"].as_str().unwrap().to_string();

    let (status, content_type, problem) = send(
        &app,
        "POST",
        &tokens_uri(&tenant_id),
        Some(&json!({ "name": "writer", "scopes": ["write"] })),
        Some(&uniq("idem")),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{problem}");
    assert_problem(
        status,
        content_type.as_deref(),
        &problem,
        "validation_error",
    );

    let (status, content_type, problem) = send(
        &app,
        "POST",
        &tokens_uri(&tenant_id),
        Some(&json!({
            "name": "writer",
            "scopes": [],
            "space_id": space_id,
        })),
        Some(&uniq("idem")),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{problem}");
    assert_problem(
        status,
        content_type.as_deref(),
        &problem,
        "validation_error",
    );

    let (status, content_type, problem) = send(
        &app,
        "POST",
        &tokens_uri(&tenant_id),
        Some(&json!({ "scopes": ["write"], "space_id": space_id })),
        Some(&uniq("idem")),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{problem}");
    assert_problem(
        status,
        content_type.as_deref(),
        &problem,
        "validation_error",
    );

    let member = add_member(&app, &owner).await;
    let member_session = login(
        &app,
        &tenant_id,
        member["email"].as_str().unwrap(),
        "member-secret",
    )
    .await;
    let (status, _, denied) = send(
        &app,
        "PUT",
        &page_uri(&tenant_id, &space_id, &page_id),
        Some(&save_body(1, "member")),
        Some(&uniq("save")),
        Some(&member_session),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");

    let key = uniq("idem");
    let requested = json!({
        "name": "writer",
        "scopes": ["write"],
        "space_id": space_id,
    });
    let (status, content_type, issued) = send(
        &app,
        "POST",
        &tokens_uri(&tenant_id),
        Some(&requested),
        Some(&key),
        Some(&member_session),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{issued}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(issued["token_type"], "Bearer");
    assert_eq!(issued["tenant_id"], tenant_id);
    assert_eq!(issued["space_id"], space_id);
    assert_eq!(issued["name"], "writer");
    assert_eq!(issued["scopes"], json!(["write"]));
    assert!(issued.get("user_id").is_none(), "{issued}");
    let write_token = issued["token"].as_str().expect("opaque bearer").to_string();
    let write_id = issued["token_id"].as_str().unwrap().to_string();
    assert!(write_token.len() >= 32, "{write_token}");
    assert!(!write_token.contains('.'), "{write_token}");
    assert_ne!(write_token, write_id);

    let (again_status, _, again) = send(
        &app,
        "POST",
        &tokens_uri(&tenant_id),
        Some(&requested),
        Some(&key),
        Some(&member_session),
    )
    .await;
    assert_eq!(again_status, StatusCode::CREATED, "{again}");
    assert_eq!(again["token"], write_token);

    let stored = token_hash(&write_id).await;
    let digest = Sha256::digest(write_token.as_bytes());
    assert_eq!(stored, digest.as_slice());
    assert_ne!(stored, write_token.as_bytes());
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
        &page_uri(&tenant_id, &space_id, &page_id),
        Some(&save_body(1, "second")),
        Some(&uniq("save")),
        Some(&write_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(saved["revision"], 2);
    assert_eq!(saved["body"], "second");

    let (status, content_type, problem) = send(
        &app,
        "PUT",
        &page_uri(&tenant_id, &other_id, &other_page_id),
        Some(&save_body(1, "elsewhere")),
        Some(&uniq("save")),
        Some(&write_token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "forbidden");

    let (status, content_type, problem) = send(
        &app,
        "GET",
        &page_uri(&tenant_id, &other_id, &other_page_id),
        None,
        None,
        Some(&write_token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "forbidden");

    let (status, _, issued) = issue(
        &app,
        &member_session,
        &tenant_id,
        "reader",
        &["read"],
        &space_id,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{issued}");
    assert_eq!(issued["scopes"], json!(["read"]));
    let read_token = issued["token"].as_str().unwrap();
    let (status, content_type, read) = send(
        &app,
        "GET",
        &page_uri(&tenant_id, &space_id, &page_id),
        None,
        None,
        Some(read_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{read}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(read["body"], "second");
    assert_eq!(read["revision"], 2);

    let (status, _, issued) = issue(
        &app,
        owner["token"].as_str().unwrap(),
        &tenant_id,
        "publisher",
        &["publish"],
        &space_id,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{issued}");
    assert_eq!(issued["scopes"], json!(["publish"]));
    let publish_token = issued["token"].as_str().unwrap();
    let (status, content_type, release) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/releases"),
        Some(&json!({})),
        Some(&uniq("publish")),
        Some(publish_token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{release}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(release["space_id"], space_id);
    assert!(release["release_id"].is_string());

    let (status, _, untouched) = send(
        &app,
        "GET",
        &page_uri(&tenant_id, &other_id, &other_page_id),
        None,
        None,
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{untouched}");
    assert_eq!(untouched["body"], "first");
    assert_eq!(untouched["revision"], 1);
}

#[tokio::test]
async fn api_token_cannot_call_teams_grants_domains_or_audit() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let space = create_space(&app, &owner).await;
    let space_id = space["space_id"].as_str().unwrap();
    let (status, _, issued) = issue(
        &app,
        owner["token"].as_str().unwrap(),
        tenant_id,
        "pinned",
        &["read", "write", "publish"],
        space_id,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{issued}");
    let token = issued["token"].as_str().unwrap();

    let (status, content_type, problem) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/teams"),
        Some(&json!({ "name": "ops" })),
        Some(&uniq("idem")),
        Some(token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "scope_denied");

    let (status, content_type, problem) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/grants"),
        Some(&json!({
            "space_id": space_id,
            "user_id": owner["user_id"],
        })),
        Some(&uniq("idem")),
        Some(token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "scope_denied");

    let (status, content_type, problem) = send(
        &app,
        "POST",
        &format!(
            "/tenants/{tenant_id}/sites/{}/domains",
            "00000000-0000-7000-8000-000000000001"
        ),
        Some(&json!({ "hostname": "docs.example.test" })),
        Some(&uniq("idem")),
        Some(token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "scope_denied");

    let (status, content_type, problem) = send(
        &app,
        "GET",
        &format!("/tenants/{tenant_id}/audit"),
        None,
        None,
        Some(token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "scope_denied");
}

#[tokio::test]
async fn api_token_list_omits_the_hash_and_revoke_fails_closed() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let space = create_space(&app, &owner).await;
    let space_id = space["space_id"].as_str().unwrap();
    let page = create_page(&app, &owner, space_id).await;
    let page_id = page["page_id"].as_str().unwrap();
    let (status, _, issued) = issue(
        &app,
        owner["token"].as_str().unwrap(),
        tenant_id,
        "writer",
        &["write"],
        space_id,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{issued}");
    let token = issued["token"].as_str().unwrap().to_string();
    let token_id = issued["token_id"].as_str().unwrap().to_string();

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
    assert_eq!(list["tokens"][0]["name"], "writer");
    assert_eq!(list["tokens"][0]["space_id"], space_id);
    assert_eq!(list["tokens"][0]["scopes"], json!(["write"]));
    assert_eq!(list["tokens"][0]["revoked"], false);
    assert!(list["tokens"][0].get("user_id").is_none(), "{list}");

    let revoke_key = uniq("revoke");
    let revoke_uri = format!("/tenants/{tenant_id}/tokens/api/{token_id}/revoke");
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
    assert_eq!(revoked_row(&token_id).await, 1);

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
        Some(&save_body(1, "after revoke")),
        Some(&uniq("save")),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{problem}");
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
    assert_list_hides_secret(&list, &token, &token_id);
    assert_eq!(list["tokens"][0]["revoked"], true);
    assert_eq!(
        count(&format!(
            "SELECT count(*) FROM identity.credentials WHERE token_id = '{token_id}'::uuid"
        ))
        .await,
        1
    );
}
