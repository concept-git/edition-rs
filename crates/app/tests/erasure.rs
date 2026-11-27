use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header::CONTENT_TYPE};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tower::ServiceExt;
use uuid::Uuid;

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
    let dir = std::env::temp_dir().join(uniq("erasure-objects"));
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
    assert!(body["code"].as_str().unwrap().is_ascii());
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
    body
}

fn page_uri(tenant_id: &str, space_id: &str, page_id: &str) -> String {
    format!("/tenants/{tenant_id}/spaces/{space_id}/pages/{page_id}")
}

fn save_body(body: &str) -> Value {
    json!({
        "revision": 1,
        "format": "markdown",
        "body": body,
    })
}

async fn credential(token_id: &str) -> (Option<Uuid>, bool, Vec<u8>) {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_as(
        "SELECT user_id, revoked_at IS NOT NULL, token_hash
         FROM identity.credentials
         WHERE token_id = $1::uuid",
    )
    .bind(token_id)
    .fetch_one(&pool)
    .await
    .expect("credential row")
}

async fn outbox_payloads(topic: &str) -> Vec<String> {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar("SELECT convert_from(payload, 'UTF8') FROM chassis.outbox WHERE topic = $1")
        .bind(topic)
        .fetch_all(&pool)
        .await
        .expect("outbox")
}

#[tokio::test]
async fn erasure_revokes_management_tokens_and_anonymizes_api_tokens() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let tenant_id = owner["tenant_id"].as_str().unwrap().to_string();
    let user_id = owner["user_id"].as_str().unwrap().to_string();
    let email = owner["email"].as_str().unwrap().to_string();
    let space = create_space(&app, &owner).await;
    let space_id = space["space_id"].as_str().unwrap().to_string();
    let other = create_space(&app, &owner).await;
    let other_id = other["space_id"].as_str().unwrap().to_string();
    let page = create_page(&app, &owner, &space_id).await;
    let page_id = page["page_id"].as_str().unwrap().to_string();
    let other_page = create_page(&app, &owner, &other_id).await;
    let other_page_id = other_page["page_id"].as_str().unwrap().to_string();

    let successor = add_member(&app, &owner).await;
    let successor_id = successor["user_id"].as_str().unwrap();
    let successor_session = login(
        &app,
        &tenant_id,
        successor["email"].as_str().unwrap(),
        "member-secret",
    )
    .await;
    let (status, _, issued) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/tokens/management"),
        Some(&json!({ "scopes": ["identity"] })),
        Some(&uniq("idem")),
        Some(&successor_session),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{issued}");
    let successor_token = issued["token"].as_str().unwrap().to_string();

    let (status, _, issued) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/tokens/management"),
        Some(&json!({ "scopes": ["identity"] })),
        Some(&uniq("idem")),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{issued}");
    let management_token = issued["token"].as_str().unwrap().to_string();
    let management_id = issued["token_id"].as_str().unwrap().to_string();
    let (status, _, team) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/teams"),
        Some(&json!({ "name": uniq("editors") })),
        Some(&uniq("idem")),
        Some(&management_token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{team}");

    let (status, _, issued) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/tokens/api"),
        Some(&json!({
            "name": "space-writer",
            "scopes": ["write"],
            "space_id": space_id,
        })),
        Some(&uniq("idem")),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{issued}");
    let api_token = issued["token"].as_str().unwrap().to_string();
    let api_id = issued["token_id"].as_str().unwrap().to_string();
    let (api_user, api_revoked, api_hash_before) = credential(&api_id).await;
    assert_eq!(api_user.unwrap().to_string(), user_id);
    assert!(!api_revoked);
    assert_eq!(
        api_hash_before,
        Sha256::digest(api_token.as_bytes()).as_slice()
    );

    let (status, _, transferred) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/teams/ownership"),
        Some(&json!({ "user_id": successor_id })),
        Some(&uniq("idem")),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{transferred}");
    let successor_session = login(
        &app,
        &tenant_id,
        successor["email"].as_str().unwrap(),
        "member-secret",
    )
    .await;

    let (status, _, deleted) = send(
        &app,
        "DELETE",
        &format!("/tenants/{tenant_id}/teams/owners/{user_id}"),
        None,
        Some(&uniq("idem")),
        Some(&successor_session),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{deleted}");

    let (status, content_type, problem) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/teams"),
        Some(&json!({ "name": uniq("later") })),
        Some(&uniq("idem")),
        Some(&management_token),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "unauthenticated");

    let (status, _, kept) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/teams"),
        Some(&json!({ "name": uniq("still") })),
        Some(&uniq("idem")),
        Some(&successor_token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{kept}");

    let (status, content_type, saved) = send(
        &app,
        "PUT",
        &page_uri(&tenant_id, &space_id, &page_id),
        Some(&save_body("after erasure")),
        Some(&uniq("save")),
        Some(&api_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(saved["revision"], 2);
    assert_eq!(saved["body"], "after erasure");

    let (status, content_type, problem) = send(
        &app,
        "PUT",
        &page_uri(&tenant_id, &other_id, &other_page_id),
        Some(&save_body("elsewhere")),
        Some(&uniq("save")),
        Some(&api_token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "forbidden");

    let (status, content_type, list) = send(
        &app,
        "GET",
        &format!("/tenants/{tenant_id}/tokens/api"),
        None,
        None,
        Some(&successor_session),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    let meta = list["tokens"]
        .as_array()
        .expect("token list")
        .iter()
        .find(|item| item["token_id"] == api_id)
        .expect("anonymized api token remains listed");
    assert_eq!(meta["name"], "space-writer");
    assert_eq!(meta["space_id"], space_id);
    assert_eq!(meta["scopes"], json!(["write"]));
    assert_eq!(meta["revoked"], false);
    assert!(meta.get("user_id").is_none(), "{meta}");
    assert!(meta.get("email").is_none(), "{meta}");
    let rendered = list.to_string();
    assert!(!rendered.contains(&user_id), "{list}");
    assert!(!rendered.contains(&email), "{list}");
    assert!(!rendered.contains(&api_token), "{list}");

    let (api_user, api_revoked, api_hash_after) = credential(&api_id).await;
    assert!(api_user.is_none(), "api issuer was cleared");
    assert!(!api_revoked);
    assert_ne!(api_hash_after, api_hash_before);
    assert_ne!(
        api_hash_after,
        Sha256::digest(api_token.as_bytes()).as_slice()
    );
    let (_, management_revoked, _) = credential(&management_id).await;
    assert!(management_revoked, "management credential stays revoked");

    let anonymized = outbox_payloads("credential.anonymized").await;
    let fact = anonymized
        .iter()
        .find(|payload| payload.contains(&api_id) && payload.contains(&management_id))
        .expect("identity committed an anonymized fact");
    assert!(!fact.contains(&user_id), "{fact}");
    assert!(!fact.contains(&email), "{fact}");
    let erased = outbox_payloads("user.erased").await;
    assert!(
        erased.iter().any(|payload| payload.contains(&user_id)),
        "{erased:?}"
    );

    let (status, _, audit) = send(
        &app,
        "GET",
        &format!("/tenants/{tenant_id}/audit"),
        None,
        None,
        Some(&successor_session),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{audit}");
    let rendered = audit.to_string();
    assert!(rendered.contains("credential.anonymized"), "{audit}");
    assert!(rendered.contains(&api_id), "{audit}");
    assert!(!rendered.contains(&user_id), "{audit}");
    assert!(!rendered.contains(&email), "{audit}");

    let marker = uniq("late-page");
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = chassis::connect(&url).await.expect("edition");
    let mut tx = chassis::begin(&pool, Uuid::parse_str(&tenant_id).unwrap())
        .await
        .unwrap();
    let payload = serde_json::to_vec(&json!({
        "path": marker,
        "user_id": user_id,
        "email": email,
    }))
    .unwrap();
    chassis::enqueue(&mut tx, "page.saved", &payload)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let (status, _, late) = send(
        &app,
        "GET",
        &format!("/tenants/{tenant_id}/audit"),
        None,
        None,
        Some(&successor_session),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{late}");
    let rendered = late.to_string();
    assert!(rendered.contains(&marker), "{late}");
    assert!(!rendered.contains(&user_id), "{late}");
    assert!(!rendered.contains(&email), "{late}");
}
