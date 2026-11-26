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
    let dir = std::env::temp_dir().join(uniq("audit-objects"));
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
    assert_eq!(content_type, Some("application/problem+json"));
    assert_eq!(body["status"], status.as_u16());
    assert_eq!(body["code"], code);
    assert!(body["code"].as_str().unwrap().is_ascii());
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push(char::from(b"0123456789abcdef"[(byte >> 4) as usize]));
        out.push(char::from(b"0123456789abcdef"[(byte & 0xf) as usize]));
    }
    out
}

async fn scalar(sql: &str, bind: &str) -> i64 {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar(sql)
        .bind(bind)
        .fetch_one(&pool)
        .await
        .expect("count")
}

async fn exec(sql: &str) {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query(sql).execute(&pool).await.expect("statement");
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

async fn save_page(app: &Router, owner: &Value, space_id: &str, path: &str, body: &str) -> Value {
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let (status, _, page) = send(
        app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/pages"),
        Some(&json!({ "path": path, "format": "text", "body": body })),
        Some(&uniq("idem")),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{page}");
    page
}

fn audit_path(tenant_id: &str) -> String {
    format!("/tenants/{tenant_id}/audit")
}

async fn list_audit(app: &Router, tenant_id: &str, token: &str) -> Value {
    let (status, content_type, body) =
        send(app, "GET", &audit_path(tenant_id), None, None, Some(token)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    body
}

fn page_saved<'a>(body: &'a Value, page_id: &str) -> Option<&'a Value> {
    body["events"].as_array().and_then(|events| {
        events
            .iter()
            .find(|event| event["topic"] == "page.saved" && event["fact"]["page_id"] == page_id)
    })
}

#[tokio::test]
async fn a_committed_page_save_is_visible_only_to_that_tenant() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let space = create_space(&app, &owner).await;
    let path = uniq("saved");
    let page = save_page(
        &app,
        &owner,
        space["space_id"].as_str().unwrap(),
        &path,
        "hello",
    )
    .await;
    let page_id = page["page_id"].as_str().unwrap();
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let token = owner["token"].as_str().unwrap();

    let (status, content_type, missing) =
        send(&app, "GET", &audit_path(tenant_id), None, None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_problem(status, content_type.as_deref(), &missing, "unauthenticated");

    let audit = list_audit(&app, tenant_id, token).await;
    let event = page_saved(&audit, page_id).expect("committed page save is in the audit");
    assert_eq!(event["fact"]["path"], path);
    assert_eq!(event["fact"]["revision"], 1);
    assert_eq!(event["fact"]["content_hash"], page["content_hash"]);
    assert!(event["occurred_at"].as_str().unwrap().contains('T'));

    let other = register(&app, "other").await;
    let other_tenant = other["tenant_id"].as_str().unwrap();
    let other_token = other["token"].as_str().unwrap();
    let hidden = list_audit(&app, other_tenant, other_token).await;
    assert!(page_saved(&hidden, page_id).is_none());
    let (status, content_type, problem) = send(
        &app,
        "GET",
        &audit_path(tenant_id),
        None,
        None,
        Some(other_token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_problem(status, content_type.as_deref(), &problem, "forbidden");

    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = chassis::connect(&url).await.expect("edition");
    let forced: Vec<(String, bool, bool)> = sqlx::query_as(
        "SELECT c.relname, c.relrowsecurity, c.relforcerowsecurity
         FROM pg_class c
         JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname = 'audit' AND c.relkind = 'r' AND c.relname <> '_sqlx_migrations'
         ORDER BY c.relname",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        forced,
        vec![
            ("events".to_string(), true, true),
            ("exports".to_string(), true, true),
            ("tombstones".to_string(), true, true),
        ]
    );
    let foreign_keys: i64 = sqlx::query_scalar(
        "SELECT count(*)
         FROM pg_constraint c
         JOIN pg_namespace n ON n.oid = c.connamespace
         WHERE n.nspname = 'audit' AND c.contype = 'f'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(foreign_keys, 0);

    let mut bare = pool.begin().await.unwrap();
    let visible: i64 = sqlx::query_scalar("SELECT count(*) FROM audit.events")
        .fetch_one(&mut *bare)
        .await
        .unwrap();
    assert_eq!(visible, 0, "missing tenant setting hides every audit row");
    bare.rollback().await.unwrap();

    let mut foreign = chassis::begin(&pool, Uuid::parse_str(other_tenant).unwrap())
        .await
        .unwrap();
    let leaked: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit.events WHERE fact LIKE '%' || $1 || '%'")
            .bind(page_id)
            .fetch_one(&mut *foreign)
            .await
            .unwrap();
    assert_eq!(leaked, 0);
    foreign.rollback().await.unwrap();
}

#[tokio::test]
async fn a_rolled_back_save_leaves_no_audit_fact() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let space = create_space(&app, &owner).await;
    let body = uniq("force-authoring-rollback");
    let hash = sha256_hex(body.as_bytes());
    let path = uniq("doomed");
    exec("DROP TRIGGER IF EXISTS fail_audit_revision ON authoring.revisions").await;
    exec("DROP FUNCTION IF EXISTS authoring.fail_audit_revision()").await;
    exec(&format!(
        "CREATE FUNCTION authoring.fail_audit_revision()
         RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
           IF NEW.content_hash = '{hash}' THEN
             RAISE EXCEPTION 'forced authoring transaction failure';
           END IF;
           RETURN NEW;
         END;
         $$"
    ))
    .await;
    exec(
        "CREATE TRIGGER fail_audit_revision
         BEFORE INSERT ON authoring.revisions
         FOR EACH ROW EXECUTE FUNCTION authoring.fail_audit_revision()",
    )
    .await;

    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let (status, content_type, problem) = send(
        &app,
        "POST",
        &format!(
            "/tenants/{tenant_id}/spaces/{}/pages",
            space["space_id"].as_str().unwrap()
        ),
        Some(&json!({ "path": path, "format": "text", "body": body })),
        Some(&uniq("idem")),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "database_error");

    let audit = list_audit(&app, tenant_id, owner["token"].as_str().unwrap()).await;
    let rendered = audit.to_string();
    assert!(!rendered.contains(&path), "{audit}");
    assert!(!rendered.contains(&hash), "{audit}");
    assert_eq!(
        scalar(
            "SELECT count(*) FROM chassis.outbox
             WHERE topic = 'page.saved'
               AND convert_from(payload, 'UTF8') LIKE '%' || $1 || '%'",
            &path,
        )
        .await,
        0
    );

    exec("DROP TRIGGER IF EXISTS fail_audit_revision ON authoring.revisions").await;
    exec("DROP FUNCTION IF EXISTS authoring.fail_audit_revision()").await;
}

#[tokio::test]
async fn erasure_removes_the_person_and_a_late_event_does_not_restore_them() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let tenant_id = owner["tenant_id"].as_str().unwrap().to_string();
    let user_id = owner["user_id"].as_str().unwrap().to_string();
    let email = owner["email"].as_str().unwrap().to_string();
    create_space(&app, &owner).await;
    let before = list_audit(&app, &tenant_id, owner["token"].as_str().unwrap()).await;
    let rendered = before.to_string();
    assert!(rendered.contains(&user_id), "{before}");
    assert!(rendered.contains(&email), "{before}");

    let successor = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/members"),
        Some(&json!({
            "email": format!("{}@example.com", uniq("successor")),
            "password": "successor-secret",
        })),
        Some(&uniq("idem")),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(successor.0, StatusCode::CREATED, "{}", successor.2);
    let successor_id = successor.2["user_id"].as_str().unwrap();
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
    let (status, _, logged_in) = send(
        &app,
        "POST",
        "/auth/login",
        Some(&json!({
            "tenant_id": tenant_id,
            "email": successor.2["email"],
            "password": "successor-secret",
        })),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{logged_in}");
    let successor_token = logged_in["token"].as_str().unwrap();
    let (status, _, deleted) = send(
        &app,
        "DELETE",
        &format!("/tenants/{tenant_id}/teams/owners/{user_id}"),
        None,
        Some(&uniq("idem")),
        Some(successor_token),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{deleted}");

    let after = list_audit(&app, &tenant_id, successor_token).await;
    let rendered = after.to_string();
    assert!(rendered.contains("space.created"), "{after}");
    assert!(!rendered.contains(&user_id), "{after}");
    assert!(!rendered.contains(&email), "{after}");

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

    let late = list_audit(&app, &tenant_id, successor_token).await;
    let rendered = late.to_string();
    assert!(rendered.contains(&marker), "{late}");
    assert!(!rendered.contains(&user_id), "{late}");
    assert!(!rendered.contains(&email), "{late}");

    let (status, content_type, started) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/audit/exports"),
        Some(&json!({})),
        Some(&uniq("idem")),
        Some(successor_token),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");
    let export_id = started["export_id"].as_str().unwrap();
    let (status, _, sealed) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/audit/exports/{export_id}"),
        Some(&json!({})),
        Some(&uniq("idem")),
        Some(successor_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sealed}");
    let rendered = sealed.to_string();
    assert!(rendered.contains(&marker), "{sealed}");
    assert!(!rendered.contains(&user_id), "{sealed}");
    assert!(!rendered.contains(&email), "{sealed}");
    let _ = content_type;
}

#[tokio::test]
async fn an_unfinished_export_is_not_a_completed_empty_file() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let space = create_space(&app, &owner).await;
    let path = uniq("exported");
    let page = save_page(
        &app,
        &owner,
        space["space_id"].as_str().unwrap(),
        &path,
        "export me",
    )
    .await;
    let page_id = page["page_id"].as_str().unwrap();
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let token = owner["token"].as_str().unwrap();

    let (status, content_type, started) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/audit/exports"),
        Some(&json!({})),
        Some(&uniq("idem")),
        Some(token),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(started["status"], "pending");
    assert!(started.get("events").is_none(), "{started}");
    assert_ne!(started, json!([]));
    assert!(!started.to_string().contains("\"complete\""));
    let export_id = started["export_id"].as_str().unwrap();

    let (status, content_type, pending) = send(
        &app,
        "GET",
        &format!("/tenants/{tenant_id}/audit/exports/{export_id}"),
        None,
        None,
        Some(token),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{pending}");
    assert_problem(
        status,
        content_type.as_deref(),
        &pending,
        "export_incomplete",
    );
    assert_ne!(pending["status"], "complete");
    assert!(pending.get("events").is_none(), "{pending}");
    assert_ne!(pending, json!([]));
    assert_ne!(content_type.as_deref(), Some("application/octet-stream"));

    let (status, content_type, sealed) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/audit/exports/{export_id}"),
        Some(&json!({})),
        Some(&uniq("idem")),
        Some(token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sealed}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(sealed["status"], "complete");
    assert!(
        sealed["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["fact"]["page_id"] == page_id)
    );

    let (status, content_type, file) = send(
        &app,
        "GET",
        &format!("/tenants/{tenant_id}/audit/exports/{export_id}"),
        None,
        None,
        Some(token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{file}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(file["status"], "complete");
    assert!(file.to_string().contains(page_id));
    assert!(!file.to_string().is_empty());
}
