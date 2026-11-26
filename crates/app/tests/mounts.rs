use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header::CONTENT_TYPE};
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

async fn scalar(sql: &str, bind: &str) -> i64 {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar(sql)
        .bind(bind)
        .fetch_one(&pool)
        .await
        .expect("count")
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
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

async fn add_member(app: &Router, owner: &Value, label: &str) -> Value {
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let email = format!("{}@example.com", uniq(label));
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
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

async fn create_site(app: &Router, tenant_id: &str, token: &str, label: &str) -> Value {
    let slug = uniq(label);
    let (status, _, site) = send(
        app,
        "POST",
        &format!("/tenants/{tenant_id}/sites"),
        Some(&json!({ "slug": slug })),
        Some(&uniq("idem")),
        Some(token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{site}");
    assert_eq!(site["slug"], slug);
    assert_eq!(site["hostname"], format!("{slug}.edition.test"));
    site
}

async fn released_space(
    app: &Router,
    tenant_id: &str,
    token: &str,
    path: &str,
    body: &str,
) -> (String, String) {
    let (status, _, space) = send(
        app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces"),
        Some(&json!({ "name": uniq("space"), "kind": "synced" })),
        Some(&uniq("idem")),
        Some(token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{space}");
    let space_id = space["space_id"].as_str().unwrap().to_string();
    let (status, _, page) = send(
        app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/pages"),
        Some(&json!({
            "path": path,
            "format": "markdown",
            "body": body,
        })),
        Some(&uniq("idem")),
        Some(token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{page}");
    let page_id = page["page_id"].as_str().unwrap().to_string();
    promote_built(app, tenant_id, token, &space_id).await;
    (space_id, page_id)
}

async fn promote_built(app: &Router, tenant_id: &str, token: &str, space_id: &str) -> String {
    let (status, _, built) = send(
        app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/releases"),
        Some(&json!({})),
        Some(&uniq("idem")),
        Some(token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{built}");
    let release_id = built["release_id"].as_str().unwrap().to_string();
    let (status, _, promoted) = send(
        app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/releases/{release_id}/promote"),
        None,
        Some(&uniq("idem")),
        Some(token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{promoted}");
    assert_eq!(promoted["current"], true);
    release_id
}

async fn grant_site(app: &Router, tenant_id: &str, token: &str, site_id: &str, user_id: &str) {
    let (status, _, grant) = send(
        app,
        "POST",
        &format!("/tenants/{tenant_id}/site-grants"),
        Some(&json!({ "site_id": site_id, "user_id": user_id })),
        Some(&uniq("idem")),
        Some(token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{grant}");
}

async fn reader_session(app: &Router, email: &str, host: &str) -> String {
    let (status, _, session) = send(
        app,
        "POST",
        "/auth/session",
        Some(&json!({
            "email": email,
            "password": "member-secret",
        })),
        None,
        None,
        Some(host),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    session["token"].as_str().unwrap().to_string()
}

fn paths_of(site: &Value) -> Vec<String> {
    site["pages"]
        .as_array()
        .unwrap_or_else(|| panic!("pages missing from {site}"))
        .iter()
        .map(|page| page["path"].as_str().unwrap().to_string())
        .collect()
}

async fn mount_count(site_id: &str) -> i64 {
    scalar(
        "SELECT count(*) FROM delivery.mounts WHERE site_id = $1::uuid",
        site_id,
    )
    .await
}

#[tokio::test]
async fn one_space_mounts_on_two_sites_until_a_path_would_be_a_prefix() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let owner_token = owner["token"].as_str().unwrap();

    let (handbook_id, guide_id) =
        released_space(&app, tenant_id, owner_token, "handbook/intro", "first copy").await;
    let (reference_id, _) =
        released_space(&app, tenant_id, owner_token, "reference/auth", "api copy").await;
    let (shadow_id, _) = released_space(
        &app,
        tenant_id,
        owner_token,
        "handbook/intro/deep",
        "shadow copy",
    )
    .await;
    let (parent_id, _) =
        released_space(&app, tenant_id, owner_token, "handbook", "parent copy").await;
    let (duplicate_id, _) = released_space(
        &app,
        tenant_id,
        owner_token,
        "reference/auth",
        "duplicate copy",
    )
    .await;
    let (neighbor_id, _) = released_space(
        &app,
        tenant_id,
        owner_token,
        "handbook-extra",
        "neighbor copy",
    )
    .await;

    let north = create_site(&app, tenant_id, owner_token, "north").await;
    let south = create_site(&app, tenant_id, owner_token, "south").await;
    let north_id = north["site_id"].as_str().unwrap();
    let south_id = south["site_id"].as_str().unwrap();
    let north_slug = north["slug"].as_str().unwrap();
    let south_slug = south["slug"].as_str().unwrap();
    let north_host = north["hostname"].as_str().unwrap();
    let south_host = south["hostname"].as_str().unwrap();
    assert_ne!(north_slug, south_slug);

    let (status, _, north_mount) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/sites/{north_id}/mounts"),
        Some(&json!({ "space_id": handbook_id })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{north_mount}");
    assert_eq!(north_mount["space_id"], handbook_id);
    assert_eq!(north_mount["site_id"], north_id);
    assert_eq!(north_mount["slug"], north_slug);
    let north_handbook = north_mount["mount_id"].as_str().unwrap().to_string();

    let (status, _, south_mount) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/sites/{south_id}/mounts"),
        Some(&json!({ "space_id": handbook_id })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{south_mount}");
    assert_eq!(south_mount["space_id"], handbook_id);
    assert_eq!(south_mount["slug"], south_slug);
    assert_ne!(south_mount["mount_id"], north_handbook);

    let (status, content_type, again) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/sites/{north_id}/mounts"),
        Some(&json!({ "space_id": handbook_id })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{again}");
    assert_problem(
        status,
        content_type.as_deref(),
        &again,
        "site_already_mounted",
    );
    assert_eq!(mount_count(north_id).await, 1);
    assert_eq!(mount_count(south_id).await, 1);

    let north_reader = add_member(&app, &owner, "north-reader").await;
    let south_reader = add_member(&app, &owner, "south-reader").await;
    grant_site(
        &app,
        tenant_id,
        owner_token,
        north_id,
        north_reader["user_id"].as_str().unwrap(),
    )
    .await;
    grant_site(
        &app,
        tenant_id,
        owner_token,
        south_id,
        south_reader["user_id"].as_str().unwrap(),
    )
    .await;
    let north_token =
        reader_session(&app, north_reader["email"].as_str().unwrap(), north_host).await;
    let south_token =
        reader_session(&app, south_reader["email"].as_str().unwrap(), south_host).await;

    let (status, _, north_page) = send(
        &app,
        "GET",
        "/api/content/pages/handbook/intro",
        None,
        None,
        Some(&north_token),
        Some(north_host),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{north_page}");
    assert_eq!(north_page["path"], "handbook/intro");
    assert_eq!(north_page["body"], "first copy");
    assert_eq!(north_page["revision"], 1);
    let (status, _, south_page) = send(
        &app,
        "GET",
        "/api/content/pages/handbook/intro",
        None,
        None,
        Some(&south_token),
        Some(south_host),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{south_page}");
    assert_eq!(south_page["path"], "handbook/intro");
    assert_eq!(south_page["body"], "first copy");

    let (status, _, edited) = send(
        &app,
        "PUT",
        &format!("/tenants/{tenant_id}/spaces/{handbook_id}/pages/{guide_id}"),
        Some(&json!({
            "revision": 1,
            "format": "markdown",
            "body": "second copy",
        })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    promote_built(&app, tenant_id, owner_token, &handbook_id).await;
    let (status, _, north_next) = send(
        &app,
        "GET",
        "/api/content/pages/handbook/intro",
        None,
        None,
        Some(&north_token),
        Some(north_host),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{north_next}");
    assert_eq!(north_next["body"], "second copy");
    assert_eq!(north_next["revision"], 2);
    let (status, _, south_next) = send(
        &app,
        "GET",
        "/api/content/pages/handbook/intro",
        None,
        None,
        Some(&south_token),
        Some(south_host),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{south_next}");
    assert_eq!(south_next["body"], "second copy");
    assert_eq!(south_next["revision"], 2);

    let (status, content_type, denied) = send(
        &app,
        "GET",
        "/api/content/pages/handbook/intro",
        None,
        None,
        Some(&north_token),
        Some(south_host),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
    assert_problem(status, content_type.as_deref(), &denied, "forbidden");
    assert!(!denied.to_string().contains("second copy"));
    let (status, content_type, denied_session) = send(
        &app,
        "POST",
        "/auth/session",
        Some(&json!({
            "email": north_reader["email"],
            "password": "member-secret",
        })),
        None,
        None,
        Some(south_host),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied_session}");
    assert_problem(
        status,
        content_type.as_deref(),
        &denied_session,
        "forbidden",
    );

    let (status, _, reference_mount) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/sites/{north_id}/mounts"),
        Some(&json!({ "space_id": reference_id })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{reference_mount}");
    assert_eq!(reference_mount["slug"], north_slug);
    assert_eq!(reference_mount["space_id"], reference_id);
    assert_eq!(mount_count(north_id).await, 2);
    let (status, _, north_site) = send(
        &app,
        "GET",
        "/api/content/site",
        None,
        None,
        Some(&north_token),
        Some(north_host),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{north_site}");
    assert_eq!(north_site["slug"], north_slug);
    assert_eq!(
        paths_of(&north_site),
        vec!["handbook/intro".to_string(), "reference/auth".to_string(),]
    );
    let (status, _, api_page) = send(
        &app,
        "GET",
        "/api/content/pages/reference/auth",
        None,
        None,
        Some(&north_token),
        Some(north_host),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{api_page}");
    assert_eq!(api_page["path"], "reference/auth");
    assert_eq!(api_page["body"], "api copy");
    let (status, _, south_only) = send(
        &app,
        "GET",
        "/api/content/site",
        None,
        None,
        Some(&south_token),
        Some(south_host),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{south_only}");
    assert_eq!(paths_of(&south_only), vec!["handbook/intro".to_string()]);

    let north_mounts_before = mount_count(north_id).await;
    let (status, content_type, shadow) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/sites/{north_id}/mounts"),
        Some(&json!({ "space_id": shadow_id })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{shadow}");
    assert_problem(
        status,
        content_type.as_deref(),
        &shadow,
        "path_prefix_conflict",
    );
    assert_eq!(mount_count(north_id).await, north_mounts_before);
    assert_eq!(mount_count(south_id).await, 1);
    let (status, _, still_guide) = send(
        &app,
        "GET",
        "/api/content/pages/handbook/intro",
        None,
        None,
        Some(&north_token),
        Some(north_host),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{still_guide}");
    assert_eq!(still_guide["body"], "second copy");
    let (status, content_type, no_shadow) = send(
        &app,
        "GET",
        "/api/content/pages/handbook/intro/deep",
        None,
        None,
        Some(&north_token),
        Some(north_host),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{no_shadow}");
    assert_problem(status, content_type.as_deref(), &no_shadow, "not_found");
    assert!(!no_shadow.to_string().contains("shadow copy"));

    let (status, content_type, parent) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/sites/{north_id}/mounts"),
        Some(&json!({ "space_id": parent_id })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{parent}");
    assert_problem(
        status,
        content_type.as_deref(),
        &parent,
        "path_prefix_conflict",
    );
    let (status, content_type, duplicate) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/sites/{north_id}/mounts"),
        Some(&json!({ "space_id": duplicate_id })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{duplicate}");
    assert_problem(
        status,
        content_type.as_deref(),
        &duplicate,
        "path_prefix_conflict",
    );
    assert_eq!(mount_count(north_id).await, north_mounts_before);

    let (status, _, neighbor) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/sites/{north_id}/mounts"),
        Some(&json!({ "space_id": neighbor_id })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{neighbor}");
    assert_eq!(neighbor["slug"], north_slug);
    let (status, _, neighbor_page) = send(
        &app,
        "GET",
        "/api/content/pages/handbook-extra",
        None,
        None,
        Some(&north_token),
        Some(north_host),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{neighbor_page}");
    assert_eq!(neighbor_page["path"], "handbook-extra");
    assert_eq!(neighbor_page["body"], "neighbor copy");

    let (status, _, removed) = send(
        &app,
        "DELETE",
        &format!("/tenants/{tenant_id}/sites/{north_id}/mounts/{north_handbook}"),
        None,
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{removed}");
    assert_eq!(mount_count(north_id).await, 2);
    assert_eq!(mount_count(south_id).await, 1);
    let (status, content_type, gone) = send(
        &app,
        "GET",
        "/api/content/pages/handbook/intro",
        None,
        None,
        Some(&north_token),
        Some(north_host),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{gone}");
    assert_problem(status, content_type.as_deref(), &gone, "not_found");
    assert!(!gone.to_string().contains("second copy"));
    let (status, _, south_kept) = send(
        &app,
        "GET",
        "/api/content/pages/handbook/intro",
        None,
        None,
        Some(&south_token),
        Some(south_host),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{south_kept}");
    assert_eq!(south_kept["path"], "handbook/intro");
    assert_eq!(south_kept["body"], "second copy");
    assert_eq!(south_kept["revision"], 2);
    let (status, _, api_kept) = send(
        &app,
        "GET",
        "/api/content/pages/reference/auth",
        None,
        None,
        Some(&north_token),
        Some(north_host),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{api_kept}");
    assert_eq!(api_kept["body"], "api copy");

    let (status, _, shadow_mount) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/sites/{north_id}/mounts"),
        Some(&json!({ "space_id": shadow_id })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{shadow_mount}");
    let (status, _, deep) = send(
        &app,
        "GET",
        "/api/content/pages/handbook/intro/deep",
        None,
        None,
        Some(&north_token),
        Some(north_host),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deep}");
    assert_eq!(deep["path"], "handbook/intro/deep");
    assert_eq!(deep["body"], "shadow copy");
    let (status, content_type, south_without_shadow) = send(
        &app,
        "GET",
        "/api/content/pages/handbook/intro/deep",
        None,
        None,
        Some(&south_token),
        Some(south_host),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{south_without_shadow}");
    assert_problem(
        status,
        content_type.as_deref(),
        &south_without_shadow,
        "not_found",
    );
}
