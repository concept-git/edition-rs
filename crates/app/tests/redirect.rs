use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header::CONTENT_TYPE, header::LOCATION};
use http_body_util::BodyExt;
use serde_json::{Value, json};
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
    host: Option<&str>,
) -> (StatusCode, Option<String>, Option<String>, Value) {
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
    if let Some(host) = host {
        builder = builder.header("host", host);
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
    let location = response
        .headers()
        .get(LOCATION)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, content_type, location, parsed)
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

async fn register(app: &Router, label: &str) -> Value {
    let email = format!("{}@example.com", uniq(label));
    let (status, _, _, body) = send(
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
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

async fn add_member(app: &Router, owner: &Value, label: &str) -> Value {
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let email = format!("{}@example.com", uniq(label));
    let (status, _, _, body) = send(
        app,
        "POST",
        &format!("/tenants/{tenant_id}/members"),
        Some(&json!({
            "email": email,
            "password": "member-secret",
        })),
        Some(&uniq("idem")),
        Some(owner["token"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

async fn login(app: &Router, tenant_id: &str, email: &str) -> String {
    let (status, _, _, body) = send(
        app,
        "POST",
        "/auth/login",
        Some(&json!({
            "tenant_id": tenant_id,
            "email": email,
            "password": "member-secret",
        })),
        None,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["token"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn published_path_change_redirects_old_reader_path_to_the_current_release() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let owner_token = owner["token"].as_str().unwrap();

    let (status, _, _, space) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces"),
        Some(&json!({ "name": uniq("handbook"), "kind": "synced" })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{space}");
    let space_id = space["space_id"].as_str().unwrap();

    let (status, _, _, guide) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/pages"),
        Some(&json!({
            "path": "guide/start",
            "format": "markdown",
            "body": "published copy",
        })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{guide}");
    let guide_id = guide["page_id"].as_str().unwrap();

    let (status, _, _, stayed) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/pages"),
        Some(&json!({
            "path": "notes/stay",
            "format": "markdown",
            "body": "stays put",
        })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{stayed}");
    let stayed_id = stayed["page_id"].as_str().unwrap();

    let slug = uniq("handbook");
    let (status, _, _, site) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/sites"),
        Some(&json!({ "slug": slug })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{site}");
    let hostname = site["hostname"].as_str().unwrap();
    let site_id = site["site_id"].as_str().unwrap();

    let (status, _, _, mount) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/sites/{site_id}/mounts"),
        Some(&json!({ "space_id": space_id })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{mount}");

    let reader = add_member(&app, &owner, "reader").await;
    let (status, _, _, grant) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/site-grants"),
        Some(&json!({
            "site_id": site_id,
            "user_id": reader["user_id"],
        })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{grant}");
    let (status, _, _, session) = send(
        &app,
        "POST",
        "/auth/session",
        Some(&json!({
            "email": reader["email"],
            "password": "member-secret",
        })),
        None,
        None,
        Some(hostname),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let reader_token = session["token"].as_str().unwrap();

    let (status, _, _, built) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/releases"),
        Some(&json!({})),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{built}");
    let first_id = built["release_id"].as_str().unwrap();
    let (status, _, _, promoted) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/releases/{first_id}/promote"),
        None,
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{promoted}");

    let (status, _, _, published) = send(
        &app,
        "GET",
        "/api/content/pages/guide/start",
        None,
        None,
        Some(reader_token),
        Some(hostname),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{published}");
    assert_eq!(published["body"], "published copy");
    assert_eq!(published["revision"], 1);

    let stranger = add_member(&app, &owner, "stranger").await;
    let stranger_token = login(&app, tenant_id, stranger["email"].as_str().unwrap()).await;
    let (status, content_type, _, denied) = send(
        &app,
        "PUT",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/pages/{guide_id}/path"),
        Some(&json!({
            "revision": 1,
            "path": "guide/stolen",
        })),
        Some(&uniq("idem")),
        Some(&stranger_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
    assert_problem(status, content_type.as_deref(), &denied, "forbidden");
    assert!(!denied.to_string().contains("published copy"));
    assert_eq!(
        text(
            "SELECT path FROM authoring.pages WHERE page_id = $1::uuid",
            guide_id,
        )
        .await,
        "guide/start"
    );

    let (status, _, _, edited) = send(
        &app,
        "PUT",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/pages/{guide_id}"),
        Some(&json!({
            "revision": 1,
            "format": "markdown",
            "body": "draft copy",
        })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_eq!(edited["revision"], 2);
    assert_eq!(edited["path"], "guide/start");
    assert_eq!(
        scalar(
            "SELECT count(*) FROM chassis.outbox
             WHERE topic = 'page.path_changed'
               AND convert_from(payload, 'UTF8') LIKE '%' || $1 || '%'",
            guide_id,
        )
        .await,
        0
    );

    let (status, _, _, moved) = send(
        &app,
        "PUT",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/pages/{guide_id}/path"),
        Some(&json!({
            "revision": 2,
            "path": "guide/begin",
        })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["path"], "guide/begin");
    assert_eq!(moved["body"], "draft copy");
    assert_eq!(moved["revision"], 2);
    assert_eq!(
        text(
            "SELECT path FROM authoring.pages WHERE page_id = $1::uuid",
            guide_id,
        )
        .await,
        "guide/begin"
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM chassis.outbox
             WHERE topic = 'page.path_changed'
               AND convert_from(payload, 'UTF8') LIKE '%' || $1 || '%'",
            guide_id,
        )
        .await,
        1
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM delivery.redirects WHERE space_id = $1::uuid",
            space_id,
        )
        .await,
        0,
        "the path change must commit before delivery writes the redirect"
    );

    let (status, _, location, redirect) = send(
        &app,
        "GET",
        "/api/content/pages/guide/start",
        None,
        None,
        Some(reader_token),
        Some(hostname),
    )
    .await;
    assert_eq!(status, StatusCode::MOVED_PERMANENTLY, "{redirect}");
    assert_eq!(location.as_deref(), Some("/api/content/pages/guide/begin"));
    assert!(!redirect.to_string().contains("draft copy"));
    assert_eq!(
        scalar(
            "SELECT count(*) FROM delivery.redirects WHERE space_id = $1::uuid",
            space_id,
        )
        .await,
        1
    );
    assert_eq!(
        text(
            "SELECT from_path FROM delivery.redirects WHERE space_id = $1::uuid",
            space_id,
        )
        .await,
        "guide/start"
    );
    assert_eq!(
        text(
            "SELECT to_path FROM delivery.redirects WHERE space_id = $1::uuid",
            space_id,
        )
        .await,
        "guide/begin"
    );

    let (status, content_type, _, followed) = send(
        &app,
        "GET",
        location.as_deref().unwrap(),
        None,
        None,
        Some(reader_token),
        Some(hostname),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{followed}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(followed["path"], "guide/begin");
    assert_eq!(followed["body"], "published copy");
    assert_eq!(followed["revision"], 1);
    assert!(!followed.to_string().contains("draft copy"));

    let (status, _, _, held) = send(
        &app,
        "GET",
        "/api/content/pages/notes/stay",
        None,
        None,
        Some(reader_token),
        Some(hostname),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{held}");
    assert_eq!(held["body"], "stays put");
    assert_eq!(
        scalar(
            "SELECT count(*) FROM delivery.redirects WHERE space_id = $1::uuid",
            space_id,
        )
        .await,
        1
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM delivery.redirects
             WHERE space_id = $1::uuid AND from_path = 'notes/stay'",
            space_id,
        )
        .await,
        0
    );

    let (status, _, _, second) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/releases"),
        Some(&json!({})),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{second}");
    let second_id = second["release_id"].as_str().unwrap();
    let (status, _, _, current) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/releases/{second_id}/promote"),
        None,
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{current}");

    let (status, _, _, released) = send(
        &app,
        "GET",
        "/api/content/pages/guide/begin",
        None,
        None,
        Some(reader_token),
        Some(hostname),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{released}");
    assert_eq!(released["path"], "guide/begin");
    assert_eq!(released["body"], "draft copy");
    assert_eq!(released["revision"], 2);
    let (status, _, location, again) = send(
        &app,
        "GET",
        "/api/content/pages/guide/start",
        None,
        None,
        Some(reader_token),
        Some(hostname),
    )
    .await;
    assert_eq!(status, StatusCode::MOVED_PERMANENTLY, "{again}");
    assert_eq!(location.as_deref(), Some("/api/content/pages/guide/begin"));
    assert_eq!(
        scalar(
            "SELECT count(*) FROM delivery.redirects WHERE space_id = $1::uuid",
            space_id,
        )
        .await,
        1
    );
    assert_eq!(
        text(
            "SELECT path FROM authoring.pages WHERE page_id = $1::uuid",
            stayed_id,
        )
        .await,
        "notes/stay"
    );
}
