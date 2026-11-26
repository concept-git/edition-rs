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

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

async fn scalar(sql: &str, bind: &str) -> i64 {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar(sql)
        .bind(bind)
        .fetch_one(&pool)
        .await
        .expect("count")
}

async fn text(sql: &str, bind: &str) -> String {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar(sql)
        .bind(bind)
        .fetch_one(&pool)
        .await
        .expect("text")
}

async fn exec(sql: &str) {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query(sql).execute(&pool).await.expect("exec");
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

async fn create_space(app: &Router, owner: &Value, name: &str) -> Value {
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let (status, _, body) = send(
        app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces"),
        Some(&json!({ "name": name, "kind": "authored" })),
        Some(&uniq("idem")),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

async fn grant(app: &Router, owner: &Value, space_id: &str, user_id: &str) {
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let (status, _, body) = send(
        app,
        "POST",
        &format!("/tenants/{tenant_id}/grants"),
        Some(&json!({ "space_id": space_id, "user_id": user_id })),
        Some(&uniq("idem")),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

struct Member {
    tenant_id: String,
    space_id: String,
    token: String,
    owner_token: String,
}

async fn granted_member(app: &Router) -> Member {
    let owner = register(app, "owner").await;
    let space = create_space(app, &owner, &uniq("handbook")).await;
    let member = add_member(app, &owner).await;
    let tenant_id = owner["tenant_id"].as_str().unwrap().to_string();
    let space_id = space["space_id"].as_str().unwrap().to_string();
    grant(app, &owner, &space_id, member["user_id"].as_str().unwrap()).await;
    let token = login(
        app,
        &tenant_id,
        member["email"].as_str().unwrap(),
        "member-secret",
    )
    .await;
    Member {
        tenant_id,
        space_id,
        token,
        owner_token: owner["token"].as_str().unwrap().to_string(),
    }
}

fn page_uri(member: &Member, page_id: &str) -> String {
    format!(
        "/tenants/{}/spaces/{}/pages/{page_id}",
        member.tenant_id, member.space_id
    )
}

fn revisions_uri(member: &Member, page_id: &str) -> String {
    format!("{}/revisions", page_uri(member, page_id))
}

fn restore_uri(member: &Member, page_id: &str, source: i64) -> String {
    format!("{}/revisions/{source}/restore", page_uri(member, page_id))
}

async fn create_page(app: &Router, member: &Member, path: &str, format: &str, body: &str) -> Value {
    let (status, _, page) = send(
        app,
        "POST",
        &format!(
            "/tenants/{}/spaces/{}/pages",
            member.tenant_id, member.space_id
        ),
        Some(&json!({ "path": path, "format": format, "body": body })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{page}");
    assert_eq!(page["body"], body);
    page
}

async fn save_page(
    app: &Router,
    member: &Member,
    page_id: &str,
    revision: i64,
    format: &str,
    body: &str,
) -> Value {
    let (status, _, page) = send(
        app,
        "PUT",
        &page_uri(member, page_id),
        Some(&json!({ "revision": revision, "format": format, "body": body })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{page}");
    page
}

#[tokio::test]
async fn granted_member_lists_history_and_restores_an_older_body() {
    let app = service(&workspace()).await;
    let member = granted_member(&app).await;
    let created = create_page(&app, &member, &uniq("guide"), "markdown", "first body").await;
    assert_eq!(created["revision"], 1, "{created}");
    let page_id = created["page_id"].as_str().unwrap().to_string();
    let saved = save_page(&app, &member, &page_id, 1, "text", "second body").await;
    assert_eq!(saved["revision"], 2);

    let (status, content_type, listed) = send(
        &app,
        "GET",
        &revisions_uri(&member, &page_id),
        None,
        None,
        Some(&member.token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "list revisions: {content_type:?} {listed}"
    );
    assert_eq!(content_type.as_deref(), Some("application/json"));
    let revisions = listed.as_array().expect("revision list");
    assert_eq!(revisions.len(), 2);
    assert_eq!(revisions[0]["revision"], 1);
    assert_eq!(revisions[0]["format"], "markdown");
    assert_eq!(revisions[0]["body"], "first body");
    assert_eq!(revisions[0]["content_hash"], sha256_hex(b"first body"));
    assert_eq!(revisions[1]["revision"], 2);
    assert_eq!(revisions[1]["format"], "text");
    assert_eq!(revisions[1]["body"], "second body");

    let before = saved["revision"].as_i64().unwrap();
    let key = uniq("restore");
    let (status, content_type, restored) = send(
        &app,
        "POST",
        &restore_uri(&member, &page_id, 1),
        Some(&json!({ "revision": before })),
        Some(&key),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{content_type:?} {restored}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(restored["body"], "first body");
    assert_eq!(restored["format"], "markdown");
    assert_eq!(restored["content_hash"], sha256_hex(b"first body"));
    assert!(restored["revision"].as_i64().unwrap() > before);
    assert_eq!(restored["trashed"], false);
    assert_eq!(restored["page_id"], page_id);

    let (status, _, current) = send(
        &app,
        "GET",
        &page_uri(&member, &page_id),
        None,
        None,
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{current}");
    assert_eq!(current["body"], "first body");
    assert_eq!(current["revision"], restored["revision"]);
    assert_eq!(
        text(
            "SELECT content_hash FROM authoring.pages WHERE page_id = $1::uuid",
            &page_id,
        )
        .await,
        restored["content_hash"].as_str().unwrap()
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM authoring.revisions WHERE page_id = $1::uuid",
            &page_id,
        )
        .await,
        3
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM chassis.outbox
             WHERE topic = 'page.saved'
               AND convert_from(payload, 'UTF8') LIKE '%' || $1 || '%'",
            &page_id,
        )
        .await,
        3
    );

    let (again_status, _, again) = send(
        &app,
        "POST",
        &restore_uri(&member, &page_id, 1),
        Some(&json!({ "revision": before })),
        Some(&key),
        Some(&member.token),
    )
    .await;
    assert_eq!(again_status, StatusCode::OK, "{again}");
    assert_eq!(again, restored);
    assert_eq!(
        scalar(
            "SELECT count(*) FROM authoring.revisions WHERE page_id = $1::uuid",
            &page_id,
        )
        .await,
        3
    );
}

#[tokio::test]
async fn stale_baseline_returns_the_other_page_and_keeps_it() {
    let app = service(&workspace()).await;
    let member = granted_member(&app).await;
    let created = create_page(&app, &member, &uniq("guide"), "html", "<p>one</p>").await;
    let page_id = created["page_id"].as_str().unwrap();
    let saved = save_page(&app, &member, page_id, 1, "html", "<p>theirs</p>").await;

    let (status, content_type, conflict) = send(
        &app,
        "POST",
        &restore_uri(&member, page_id, 1),
        Some(&json!({ "revision": 1 })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{conflict}");
    assert_problem(
        status,
        content_type.as_deref(),
        &conflict,
        "revision_conflict",
    );
    assert_eq!(conflict["page"]["page_id"], page_id);
    assert_eq!(conflict["page"]["revision"], 2);
    assert_eq!(conflict["page"]["body"], "<p>theirs</p>");
    assert_eq!(conflict["page"]["format"], "html");
    assert_eq!(conflict["page"]["content_hash"], saved["content_hash"]);
    assert_eq!(
        text(
            "SELECT content_hash FROM authoring.pages WHERE page_id = $1::uuid",
            page_id,
        )
        .await,
        saved["content_hash"].as_str().unwrap()
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM authoring.revisions WHERE page_id = $1::uuid",
            page_id,
        )
        .await,
        2
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM chassis.outbox
             WHERE topic = 'page.saved'
               AND convert_from(payload, 'UTF8') LIKE '%' || $1 || '%'",
            page_id,
        )
        .await,
        2
    );
}

#[tokio::test]
async fn member_without_a_space_grant_cannot_restore() {
    let app = service(&workspace()).await;
    let member = granted_member(&app).await;
    let created = create_page(&app, &member, &uniq("guide"), "text", "secret draft").await;
    let page_id = created["page_id"].as_str().unwrap();
    let saved = save_page(&app, &member, page_id, 1, "text", "still secret").await;
    let owner = json!({
        "tenant_id": member.tenant_id,
        "token": member.owner_token,
    });
    let stranger = add_member(&app, &owner).await;
    let stranger_token = login(
        &app,
        &member.tenant_id,
        stranger["email"].as_str().unwrap(),
        "member-secret",
    )
    .await;

    let (status, content_type, problem) = send(
        &app,
        "GET",
        &revisions_uri(&member, page_id),
        None,
        None,
        Some(&stranger_token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "forbidden");
    assert!(!problem.to_string().contains("secret"));

    let (status, content_type, problem) = send(
        &app,
        "POST",
        &restore_uri(&member, page_id, 1),
        Some(&json!({ "revision": saved["revision"].as_i64().unwrap() })),
        Some(&uniq("idem")),
        Some(&stranger_token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "forbidden");
    assert!(!problem.to_string().contains("secret"));
    assert_eq!(
        text(
            "SELECT content_hash FROM authoring.pages WHERE page_id = $1::uuid",
            page_id,
        )
        .await,
        saved["content_hash"].as_str().unwrap()
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM authoring.revisions WHERE page_id = $1::uuid",
            page_id,
        )
        .await,
        2
    );
}

#[tokio::test]
async fn failed_restore_leaves_revision_and_outbox_unchanged() {
    let app = service(&workspace()).await;
    let member = granted_member(&app).await;
    let original = uniq("original-body");
    let created = create_page(&app, &member, &uniq("guide"), "text", &original).await;
    let page_id = created["page_id"].as_str().unwrap().to_string();
    let saved = save_page(&app, &member, &page_id, 1, "text", "kept body").await;
    let hash = sha256_hex(original.as_bytes());

    exec("DROP TRIGGER IF EXISTS fail_restore_revision ON authoring.revisions").await;
    exec("DROP FUNCTION IF EXISTS authoring.fail_restore_revision()").await;
    exec(&format!(
        "CREATE FUNCTION authoring.fail_restore_revision()
         RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
           IF NEW.content_hash = '{hash}' AND NEW.revision > 1 THEN
             RAISE EXCEPTION 'forced authoring transaction failure';
           END IF;
           RETURN NEW;
         END;
         $$"
    ))
    .await;
    exec(
        "CREATE TRIGGER fail_restore_revision
         BEFORE INSERT ON authoring.revisions
         FOR EACH ROW EXECUTE FUNCTION authoring.fail_restore_revision()",
    )
    .await;

    let (status, content_type, problem) = send(
        &app,
        "POST",
        &restore_uri(&member, &page_id, 1),
        Some(&json!({ "revision": 2 })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "database_error");
    assert!(!problem.to_string().contains("forced authoring"));
    assert_eq!(
        text(
            "SELECT content_hash FROM authoring.pages WHERE page_id = $1::uuid",
            &page_id,
        )
        .await,
        saved["content_hash"].as_str().unwrap()
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM authoring.revisions WHERE page_id = $1::uuid",
            &page_id,
        )
        .await,
        2
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM chassis.outbox
             WHERE topic = 'page.saved'
               AND convert_from(payload, 'UTF8') LIKE '%' || $1 || '%'",
            &page_id,
        )
        .await,
        2
    );

    exec("DROP TRIGGER IF EXISTS fail_restore_revision ON authoring.revisions").await;
    exec("DROP FUNCTION IF EXISTS authoring.fail_restore_revision()").await;
}
