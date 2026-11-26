use std::path::PathBuf;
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

async fn service(object_dir: &std::path::Path) -> Router {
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

async fn maybe_text(sql: &str, bind: &str) -> Option<String> {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar(sql)
        .bind(bind)
        .fetch_optional(&pool)
        .await
        .expect("text")
}

async fn drift_mark(space_id: &str) -> Option<(Option<String>, Option<String>)> {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_as(
        "SELECT seen_drift::text, confirmed_drift::text
         FROM release.import_drift
         WHERE space_id = $1::uuid",
    )
    .bind(space_id)
    .fetch_optional(&pool)
    .await
    .expect("drift")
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

struct Space {
    tenant_id: String,
    space_id: String,
    token: String,
}

async fn owned_space(app: &Router, owner: &Value, kind: &str) -> Space {
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let (status, _, body) = send(
        app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces"),
        Some(&json!({ "name": uniq("handbook"), "kind": kind })),
        Some(&uniq("idem")),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["kind"], kind);
    Space {
        tenant_id: tenant_id.to_string(),
        space_id: body["space_id"].as_str().unwrap().to_string(),
        token: owner["token"].as_str().unwrap().to_string(),
    }
}

fn pages_uri(space: &Space) -> String {
    format!(
        "/tenants/{}/spaces/{}/pages",
        space.tenant_id, space.space_id
    )
}

fn page_uri(space: &Space, page_id: &str) -> String {
    format!("{}/{}", pages_uri(space), page_id)
}

fn imports_uri(space: &Space) -> String {
    format!(
        "/tenants/{}/spaces/{}/imports",
        space.tenant_id, space.space_id
    )
}

fn exports_uri(space: &Space) -> String {
    format!(
        "/tenants/{}/spaces/{}/exports",
        space.tenant_id, space.space_id
    )
}

fn releases_uri(space: &Space) -> String {
    format!(
        "/tenants/{}/spaces/{}/releases",
        space.tenant_id, space.space_id
    )
}

fn confirm_uri(space: &Space, drift_id: &str) -> String {
    format!(
        "/tenants/{}/spaces/{}/drifts/{drift_id}/confirm",
        space.tenant_id, space.space_id
    )
}

async fn create_page(app: &Router, space: &Space, path: &str, body: &str) -> Value {
    let (status, _, page) = send(
        app,
        "POST",
        &pages_uri(space),
        Some(&json!({ "path": path, "format": "markdown", "body": body })),
        Some(&uniq("idem")),
        Some(&space.token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{page}");
    assert_eq!(page["body"], body);
    assert_eq!(page["content_hash"], sha256_hex(body.as_bytes()));
    page
}

async fn save_page(app: &Router, space: &Space, page: &Value, body: &str) -> Value {
    let (status, _, saved) = send(
        app,
        "PUT",
        &page_uri(space, page["page_id"].as_str().unwrap()),
        Some(&json!({
            "revision": page["revision"],
            "format": "markdown",
            "body": body,
        })),
        Some(&uniq("idem")),
        Some(&space.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["body"], body);
    assert_eq!(saved["content_hash"], sha256_hex(body.as_bytes()));
    saved
}

async fn read_page(app: &Router, space: &Space, page_id: &str) -> Value {
    let (status, content_type, page) = send(
        app,
        "GET",
        &page_uri(space, page_id),
        None,
        None,
        Some(&space.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    page
}

async fn import_manifest(
    app: &Router,
    space: &Space,
    manifest: &Value,
) -> (StatusCode, Option<String>, Value) {
    send(
        app,
        "POST",
        &imports_uri(space),
        Some(manifest),
        Some(&uniq("import")),
        Some(&space.token),
    )
    .await
}

async fn confirm(
    app: &Router,
    space: &Space,
    drift_id: &str,
) -> (StatusCode, Option<String>, Value) {
    send(
        app,
        "POST",
        &confirm_uri(space, drift_id),
        Some(&json!({})),
        Some(&uniq("confirm")),
        Some(&space.token),
    )
    .await
}

async fn promote(app: &Router, space: &Space, release_id: &str) -> Value {
    let (status, _, body) = send(
        app,
        "POST",
        &format!("{}/{release_id}/promote", releases_uri(space)),
        None,
        Some(&uniq("idem")),
        Some(&space.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

async fn read_release(app: &Router, space: &Space, release_id: &str) -> Value {
    let (status, _, body) = send(
        app,
        "GET",
        &format!("{}/{release_id}", releases_uri(space)),
        None,
        None,
        Some(&space.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

async fn release_rows(space_id: &str) -> i64 {
    scalar(
        "SELECT count(*) FROM release.releases WHERE space_id = $1::uuid",
        space_id,
    )
    .await
}

async fn import_rows(space_id: &str) -> i64 {
    scalar(
        "SELECT count(*) FROM release.import_jobs WHERE space_id = $1::uuid",
        space_id,
    )
    .await
}

async fn current_id(space_id: &str) -> Option<String> {
    maybe_text(
        "SELECT release_id::text FROM release.current_releases WHERE space_id = $1::uuid",
        space_id,
    )
    .await
}

fn page_hash(release: &Value, path: &str) -> String {
    release["pages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|page| page["path"] == path)
        .unwrap_or_else(|| panic!("path {path} missing from {release}"))["content_hash"]
        .as_str()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn synced_hotfix_must_be_confirmed_before_the_next_import() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let source = owned_space(&app, &owner, "synced").await;
    let origin = create_page(&app, &source, "guide", "Guide body").await;
    let (status, _, exported) = send(
        &app,
        "POST",
        &exports_uri(&source),
        Some(&json!({})),
        Some(&uniq("export")),
        Some(&source.token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{exported}");
    let manifest = exported["manifest"].clone();

    let space = owned_space(&app, &owner, "synced").await;
    let created = create_page(&app, &space, "guide", "Guide body").await;
    let drafted = save_page(&app, &space, &created, "Local draft").await;
    assert!(
        drift_mark(&space.space_id).await.is_none(),
        "a save before any import is not drift"
    );

    let (status, _, first) = import_manifest(&app, &space, &manifest).await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    let current_release = first["release_id"].as_str().unwrap().to_string();
    assert_uuid_v7(&current_release);
    let promoted = promote(&app, &space, &current_release).await;
    assert_eq!(promoted["current"], true);
    let published_hash = page_hash(&read_release(&app, &space, &current_release).await, "guide");
    assert_eq!(published_hash, origin["content_hash"]);
    assert_eq!(drift_mark(&space.space_id).await, Some((None, None)));

    let (status, content_type, second) = import_manifest(&app, &space, &manifest).await;
    assert_eq!(status, StatusCode::CREATED, "{second}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    let second_release = second["release_id"].as_str().unwrap().to_string();
    assert_ne!(second_release, current_release);
    assert_eq!(release_rows(&space.space_id).await, 2);
    assert_eq!(import_rows(&space.space_id).await, 2);
    assert_eq!(
        current_id(&space.space_id).await.as_deref(),
        Some(current_release.as_str())
    );
    assert_eq!(
        read_page(&app, &space, drafted["page_id"].as_str().unwrap()).await["body"],
        "Local draft"
    );
    assert_eq!(drift_mark(&space.space_id).await, Some((None, None)));

    let hotfix = save_page(&app, &space, &drafted, "Hotfix one").await;

    let releases_before = release_rows(&space.space_id).await;
    let imports_before = import_rows(&space.space_id).await;
    let (status, content_type, problem) = import_manifest(&app, &space, &manifest).await;
    assert_eq!(status, StatusCode::CONFLICT, "{problem}");
    assert_problem(
        status,
        content_type.as_deref(),
        &problem,
        "drift_unconfirmed",
    );
    let seen_id = problem["drift_id"].as_str().unwrap().to_string();
    assert_uuid_v7(&seen_id);
    let seen = drift_mark(&space.space_id)
        .await
        .expect("page save marks drift");
    assert_eq!(seen, (Some(seen_id.clone()), None));
    assert!(problem.get("import_id").is_none() || problem["import_id"].is_null());
    assert!(problem.get("release_id").is_none() || problem["release_id"].is_null());
    assert_eq!(release_rows(&space.space_id).await, releases_before);
    assert_eq!(import_rows(&space.space_id).await, imports_before);
    assert_eq!(
        current_id(&space.space_id).await.as_deref(),
        Some(current_release.as_str())
    );
    let kept = read_page(&app, &space, hotfix["page_id"].as_str().unwrap()).await;
    assert_eq!(kept["body"], "Hotfix one");
    assert_eq!(kept["revision"], hotfix["revision"]);
    assert_eq!(
        page_hash(&read_release(&app, &space, &current_release).await, "guide"),
        published_hash
    );

    let (status, content_type, confirmed) = confirm(&app, &space, &seen_id).await;
    assert_eq!(status, StatusCode::OK, "{confirmed}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(confirmed["drift_id"], seen_id);
    assert_eq!(confirmed["space_id"], space.space_id);
    assert_eq!(
        drift_mark(&space.space_id).await,
        Some((Some(seen_id.clone()), Some(seen_id.clone())))
    );

    let later = save_page(&app, &space, &hotfix, "Hotfix two").await;
    let again = drift_mark(&space.space_id).await.expect("later hotfix");
    let later_id = again.0.expect("new seen drift");
    assert_ne!(later_id, seen_id);
    assert_eq!(again.1.as_deref(), Some(seen_id.as_str()));
    assert_uuid_v7(&later_id);

    let (status, content_type, problem) = import_manifest(&app, &space, &manifest).await;
    assert_eq!(status, StatusCode::CONFLICT, "{problem}");
    assert_problem(
        status,
        content_type.as_deref(),
        &problem,
        "drift_unconfirmed",
    );
    assert_eq!(problem["drift_id"], later_id);
    assert_eq!(release_rows(&space.space_id).await, releases_before);
    assert_eq!(import_rows(&space.space_id).await, imports_before);
    assert_eq!(
        current_id(&space.space_id).await.as_deref(),
        Some(current_release.as_str())
    );
    assert_eq!(
        read_page(&app, &space, later["page_id"].as_str().unwrap()).await["body"],
        "Hotfix two"
    );
    assert_eq!(
        page_hash(&read_release(&app, &space, &current_release).await, "guide"),
        published_hash
    );

    let (status, content_type, stale) = confirm(&app, &space, &seen_id).await;
    assert_eq!(status, StatusCode::CONFLICT, "{stale}");
    assert_problem(status, content_type.as_deref(), &stale, "drift_not_seen");
    let (status, _, still) = import_manifest(&app, &space, &manifest).await;
    assert_eq!(status, StatusCode::CONFLICT, "{still}");
    assert_eq!(still["code"], "drift_unconfirmed");
    assert_eq!(still["drift_id"], later_id);
    assert_eq!(release_rows(&space.space_id).await, releases_before);
    assert_eq!(
        drift_mark(&space.space_id).await,
        Some((Some(later_id.clone()), Some(seen_id.clone())))
    );

    let (status, _, confirmed) = confirm(&app, &space, &later_id).await;
    assert_eq!(status, StatusCode::OK, "{confirmed}");
    assert_eq!(confirmed["drift_id"], later_id);
    let (status, _, imported) = import_manifest(&app, &space, &manifest).await;
    assert_eq!(status, StatusCode::CREATED, "{imported}");
    let overwritten = imported["release_id"].as_str().unwrap();
    assert_uuid_v7(overwritten);
    assert_ne!(overwritten, current_release);
    assert_ne!(overwritten, second_release);
    assert_eq!(release_rows(&space.space_id).await, releases_before + 1);
    assert_eq!(import_rows(&space.space_id).await, imports_before + 1);
    assert_eq!(
        current_id(&space.space_id).await.as_deref(),
        Some(current_release.as_str())
    );
    assert_eq!(
        page_hash(&read_release(&app, &space, overwritten).await, "guide"),
        published_hash
    );
    assert_eq!(
        page_hash(&read_release(&app, &space, &current_release).await, "guide"),
        published_hash
    );
    assert_eq!(
        read_page(&app, &space, later["page_id"].as_str().unwrap()).await["body"],
        "Hotfix two"
    );
    assert_eq!(drift_mark(&space.space_id).await, Some((None, None)));
    let _ = dir;
}
