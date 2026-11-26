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

fn assert_page(page: &Value, tenant_id: &str, space_id: &str, path: &str, format: &str) {
    assert_eq!(page["tenant_id"], tenant_id);
    assert_eq!(page["space_id"], space_id);
    assert_eq!(page["path"], path);
    assert_eq!(page["format"], format);
    assert_uuid_v7(page["page_id"].as_str().unwrap());
    let hash = page["content_hash"].as_str().unwrap();
    assert_eq!(hash.len(), 64, "{hash}");
    assert!(
        hash.chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
    assert_eq!(hash, sha256_hex(page["body"].as_str().unwrap().as_bytes()));
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn stored_payloads(dir: &Path) -> Vec<Vec<u8>> {
    let mut files = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(path) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&path) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() {
                files.push(std::fs::read(&path).unwrap());
            }
        }
    }
    files.sort();
    files
}

fn payloads_include(dir: &Path, body: &str) -> bool {
    stored_payloads(dir)
        .iter()
        .any(|bytes| bytes.as_slice() == body.as_bytes())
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

fn pages(member: &Member) -> String {
    format!(
        "/tenants/{}/spaces/{}/pages",
        member.tenant_id, member.space_id
    )
}

fn page_uri(member: &Member, page_id: &str) -> String {
    format!("{}/{}", pages(member), page_id)
}

async fn create_page(app: &Router, member: &Member, path: &str, format: &str, body: &str) -> Value {
    let (status, content_type, page) = send(
        app,
        "POST",
        &pages(member),
        Some(&json!({ "path": path, "format": format, "body": body })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{page}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_page(&page, &member.tenant_id, &member.space_id, path, format);
    assert_eq!(page["revision"], 1);
    assert_eq!(page["body"], body);
    assert_eq!(page["trashed"], false);
    page
}

#[tokio::test]
async fn granted_member_can_create_and_save_a_page() {
    let dir = workspace();
    let app = service(&dir).await;
    let (status, _, health) = send(&app, "GET", "/health", None, None, None).await;
    assert_eq!(status, StatusCode::OK, "{health}");
    assert_eq!(health["status"], "ok");

    let member = granted_member(&app).await;
    for (format, body) in [
        ("markdown", "# Hello"),
        ("html", "<p>Hello</p>"),
        ("text", "Hello"),
    ] {
        let path = uniq("page");
        let page = create_page(&app, &member, &path, format, body).await;
        assert!(
            payloads_include(&dir, body),
            "body was not stored for {format}"
        );
        assert_eq!(
            scalar(
                "SELECT count(*) FROM authoring.revisions WHERE page_id = $1::uuid",
                page["page_id"].as_str().unwrap(),
            )
            .await,
            1
        );
    }

    let (status, content_type, rejected) = send(
        &app,
        "POST",
        &pages(&member),
        Some(&json!({
            "path": uniq("page"),
            "format": "richtext",
            "body": "nope",
        })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_problem(
        status,
        content_type.as_deref(),
        &rejected,
        "validation_error",
    );
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let path = uniq("guide");
    let created = create_page(&app, &member, &path, "markdown", "first").await;
    let page_id = created["page_id"].as_str().unwrap().to_string();
    let key = uniq("save");
    let save = json!({
        "revision": 1,
        "format": "markdown",
        "body": "second",
    });
    let (status, content_type, saved) = send(
        &app,
        "PUT",
        &page_uri(&member, &page_id),
        Some(&save),
        Some(&key),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_page(
        &saved,
        &member.tenant_id,
        &member.space_id,
        &path,
        "markdown",
    );
    assert_eq!(saved["page_id"], page_id);
    assert_eq!(saved["revision"], 2);
    assert_eq!(saved["body"], "second");
    assert_eq!(saved["trashed"], false);
    assert!(payloads_include(&dir, "first"));
    assert!(payloads_include(&dir, "second"));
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

    let (again_status, _, again) = send(
        &app,
        "PUT",
        &page_uri(&member, &page_id),
        Some(&save),
        Some(&key),
        Some(&member.token),
    )
    .await;
    assert_eq!(again_status, StatusCode::OK, "{again}");
    assert_eq!(again, saved);
    assert_eq!(
        scalar(
            "SELECT count(*) FROM authoring.revisions WHERE page_id = $1::uuid",
            &page_id,
        )
        .await,
        2
    );

    let (status, content_type, mismatch) = send(
        &app,
        "PUT",
        &page_uri(&member, &page_id),
        Some(&json!({
            "revision": 2,
            "format": "markdown",
            "body": "different",
        })),
        Some(&key),
        Some(&member.token),
    )
    .await;
    assert_problem(
        status,
        content_type.as_deref(),
        &mismatch,
        "idempotency_fingerprint_mismatch",
    );
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(!payloads_include(&dir, "different"));
    assert_eq!(
        text(
            "SELECT content_hash FROM authoring.pages WHERE page_id = $1::uuid",
            &page_id,
        )
        .await,
        saved["content_hash"].as_str().unwrap()
    );
}

#[tokio::test]
async fn stale_revision_returns_the_other_page_and_keeps_it() {
    let dir = workspace();
    let app = service(&dir).await;
    let member = granted_member(&app).await;
    let created = create_page(&app, &member, &uniq("guide"), "html", "<p>one</p>").await;
    let page_id = created["page_id"].as_str().unwrap();
    let (status, _, saved) = send(
        &app,
        "PUT",
        &page_uri(&member, page_id),
        Some(&json!({
            "revision": 1,
            "format": "html",
            "body": "<p>theirs</p>",
        })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");

    let before = stored_payloads(&dir);
    let (status, content_type, conflict) = send(
        &app,
        "PUT",
        &page_uri(&member, page_id),
        Some(&json!({
            "revision": 1,
            "format": "text",
            "body": "mine, too late",
        })),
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
    assert_eq!(conflict["page"]["trashed"], false);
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
    assert_eq!(stored_payloads(&dir), before);
    assert!(!payloads_include(&dir, "mine, too late"));
}

#[tokio::test]
async fn body_over_two_mib_is_rejected_before_object_storage() {
    let dir = workspace();
    let app = service(&dir).await;
    let member = granted_member(&app).await;
    let limit = 2 * 1024 * 1024;
    let accepted = "a".repeat(limit);
    let path = uniq("big");
    let page = create_page(&app, &member, &path, "text", &accepted).await;
    assert!(payloads_include(&dir, &accepted));
    assert_eq!(
        stored_payloads(&dir)
            .iter()
            .filter(|bytes| bytes.len() == limit)
            .count(),
        1
    );

    let before = stored_payloads(&dir);
    let rejected_path = uniq("too-big");
    let (status, content_type, problem) = send(
        &app,
        "POST",
        &pages(&member),
        Some(&json!({
            "path": rejected_path,
            "format": "text",
            "body": "b".repeat(limit + 1),
        })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "body_too_large");
    assert_eq!(
        scalar(
            "SELECT count(*) FROM authoring.pages WHERE path = $1",
            &rejected_path,
        )
        .await,
        0
    );
    assert_eq!(stored_payloads(&dir), before);
    assert_eq!(page["body"].as_str().unwrap().len(), limit);
}

#[tokio::test]
async fn failed_save_transaction_leaves_no_page_revision_or_outbox() {
    let dir = workspace();
    let app = service(&dir).await;
    let member = granted_member(&app).await;
    let body = "force-authoring-rollback";
    let hash = sha256_hex(body.as_bytes());
    exec("DROP TRIGGER IF EXISTS fail_forced_revision ON authoring.revisions").await;
    exec("DROP FUNCTION IF EXISTS authoring.fail_forced_revision()").await;
    exec(&format!(
        "CREATE FUNCTION authoring.fail_forced_revision()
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
        "CREATE TRIGGER fail_forced_revision
         BEFORE INSERT ON authoring.revisions
         FOR EACH ROW EXECUTE FUNCTION authoring.fail_forced_revision()",
    )
    .await;

    let path = uniq("doomed");
    let (status, content_type, problem) = send(
        &app,
        "POST",
        &pages(&member),
        Some(&json!({
            "path": path,
            "format": "text",
            "body": body,
        })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "database_error");
    assert!(!problem.to_string().contains("forced authoring"));
    assert_eq!(
        scalar(
            "SELECT count(*) FROM authoring.pages WHERE path = $1",
            &path
        )
        .await,
        0
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM authoring.revisions WHERE content_hash = $1",
            &hash,
        )
        .await,
        0
    );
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
    assert!(!payloads_include(&dir, body));

    exec("DROP TRIGGER IF EXISTS fail_forced_revision ON authoring.revisions").await;
    exec("DROP FUNCTION IF EXISTS authoring.fail_forced_revision()").await;
}

#[tokio::test]
async fn discarded_page_can_be_restored_and_edited() {
    let dir = workspace();
    let app = service(&dir).await;
    let member = granted_member(&app).await;
    let created = create_page(&app, &member, &uniq("guide"), "markdown", "keep me").await;
    let page_id = created["page_id"].as_str().unwrap();
    let uri = page_uri(&member, page_id);

    let (status, content_type, discarded) = send(
        &app,
        "POST",
        &format!("{uri}/discard"),
        None,
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{discarded}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(discarded["trashed"], true);
    assert_eq!(discarded["body"], "keep me");
    assert_eq!(discarded["revision"], 1);
    assert_eq!(
        scalar(
            "SELECT count(*) FROM authoring.pages WHERE page_id = $1::uuid AND trashed_at IS NOT NULL",
            page_id,
        )
        .await,
        1
    );

    let (status, content_type, blocked) = send(
        &app,
        "PUT",
        &uri,
        Some(&json!({
            "revision": 1,
            "format": "markdown",
            "body": "edited in the trash",
        })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{blocked}");
    assert_problem(status, content_type.as_deref(), &blocked, "page_trashed");
    assert_eq!(blocked["page"]["body"], "keep me");
    assert_eq!(blocked["page"]["trashed"], true);
    assert!(!payloads_include(&dir, "edited in the trash"));
    assert_eq!(
        scalar(
            "SELECT count(*) FROM authoring.revisions WHERE page_id = $1::uuid",
            page_id,
        )
        .await,
        1
    );

    let (status, _, restored) = send(
        &app,
        "POST",
        &format!("{uri}/restore"),
        None,
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    assert_eq!(restored["trashed"], false);
    assert_eq!(restored["body"], "keep me");
    assert_eq!(restored["revision"], 1);

    let (status, _, saved) = send(
        &app,
        "PUT",
        &uri,
        Some(&json!({
            "revision": 1,
            "format": "markdown",
            "body": "editable again",
        })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["revision"], 2);
    assert_eq!(saved["body"], "editable again");
    assert_eq!(saved["trashed"], false);
    assert!(payloads_include(&dir, "editable again"));
}

#[tokio::test]
async fn member_without_a_space_grant_cannot_save() {
    let dir = workspace();
    let app = service(&dir).await;
    let member = granted_member(&app).await;
    let created = create_page(&app, &member, &uniq("guide"), "text", "secret draft").await;
    let page_id = created["page_id"].as_str().unwrap();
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
        "POST",
        &pages(&member),
        Some(&json!({
            "path": uniq("nope"),
            "format": "text",
            "body": "not allowed to create",
        })),
        Some(&uniq("idem")),
        Some(&stranger_token),
    )
    .await;
    assert_problem(status, content_type.as_deref(), &problem, "forbidden");
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!payloads_include(&dir, "not allowed to create"));

    let (status, content_type, problem) = send(
        &app,
        "PUT",
        &page_uri(&member, page_id),
        Some(&json!({
            "revision": 1,
            "format": "text",
            "body": "not allowed to save",
        })),
        Some(&uniq("idem")),
        Some(&stranger_token),
    )
    .await;
    assert_problem(status, content_type.as_deref(), &problem, "forbidden");
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!problem.to_string().contains("secret draft"));
    assert!(!payloads_include(&dir, "not allowed to save"));
    assert_eq!(
        text(
            "SELECT content_hash FROM authoring.pages WHERE page_id = $1::uuid",
            page_id,
        )
        .await,
        created["content_hash"].as_str().unwrap()
    );
}

#[tokio::test]
async fn object_store_unavailable_fails_save_and_health() {
    let blocker = std::env::temp_dir().join(uniq("not-a-directory"));
    std::fs::write(&blocker, b"x").unwrap();
    let app = service(&blocker).await;
    let (status, content_type, health) = send(&app, "GET", "/health", None, None, None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{health}");
    assert_problem(
        status,
        content_type.as_deref(),
        &health,
        "object_store_unavailable",
    );

    let member = granted_member(&app).await;
    let path = uniq("unsaved");
    let (status, content_type, problem) = send(
        &app,
        "POST",
        &pages(&member),
        Some(&json!({
            "path": path,
            "format": "markdown",
            "body": "never stored",
        })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{problem}");
    assert_problem(
        status,
        content_type.as_deref(),
        &problem,
        "object_store_unavailable",
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM authoring.pages WHERE path = $1",
            &path
        )
        .await,
        0
    );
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
}

#[tokio::test]
async fn frozen_tenant_session_cannot_save() {
    let dir = workspace();
    let app = service(&dir).await;
    let member = granted_member(&app).await;
    let created = create_page(&app, &member, &uniq("guide"), "markdown", "before freeze").await;
    let page_id = created["page_id"].as_str().unwrap();
    let (status, _, frozen) = send(
        &app,
        "POST",
        &format!("/tenants/{}/freeze", member.tenant_id),
        None,
        None,
        Some(&member.owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{frozen}");
    assert_eq!(frozen["frozen"], true);

    let (status, content_type, problem) = send(
        &app,
        "PUT",
        &page_uri(&member, page_id),
        Some(&json!({
            "revision": 1,
            "format": "markdown",
            "body": "after freeze",
        })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "tenant_frozen");
    assert!(!payloads_include(&dir, "after freeze"));
    assert_eq!(
        text(
            "SELECT content_hash FROM authoring.pages WHERE page_id = $1::uuid",
            page_id,
        )
        .await,
        created["content_hash"].as_str().unwrap()
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM authoring.revisions WHERE page_id = $1::uuid",
            page_id,
        )
        .await,
        1
    );
}
