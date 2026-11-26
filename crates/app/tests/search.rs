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

async fn login(app: &Router, tenant_id: &str, email: &str) -> String {
    let (status, _, body) = send(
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

async fn search(
    app: &Router,
    q: &str,
    token: Option<&str>,
    host: Option<&str>,
) -> (StatusCode, Option<String>, Value) {
    send(
        app,
        "GET",
        &format!("/api/content/search?q={q}"),
        None,
        None,
        token,
        host,
    )
    .await
}

fn hits_of(body: &Value) -> Vec<(String, i64, String)> {
    body["hits"]
        .as_array()
        .unwrap_or_else(|| panic!("hits missing from {body}"))
        .iter()
        .map(|hit| {
            (
                hit["path"].as_str().unwrap().to_string(),
                hit["revision"].as_i64().unwrap(),
                hit["body"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

#[tokio::test]
async fn search_finds_only_the_current_release() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let owner_token = owner["token"].as_str().unwrap();

    let (status, _, space) = send(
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

    let (status, _, guide) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/pages"),
        Some(&json!({
            "path": "guide/start",
            "format": "markdown",
            "body": "published lighthouse",
        })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{guide}");
    let guide_id = guide["page_id"].as_str().unwrap();

    let (status, _, old) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/pages"),
        Some(&json!({
            "path": "notes/old",
            "format": "markdown",
            "body": "obsolete marigold",
        })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{old}");
    let old_id = old["page_id"].as_str().unwrap();

    let slug = uniq("handbook");
    let (status, _, site) = send(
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
    let hostname = site["hostname"].as_str().unwrap().to_string();
    let site_id = site["site_id"].as_str().unwrap();

    let (status, _, mount) = send(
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
    let (status, _, grant) = send(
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
    let (status, _, session) = send(
        &app,
        "POST",
        "/auth/session",
        Some(&json!({
            "email": reader["email"],
            "password": "member-secret",
        })),
        None,
        None,
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let reader_token = session["token"].as_str().unwrap();

    let space_member = add_member(&app, &owner, "space-member").await;
    let (status, _, space_grant) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/grants"),
        Some(&json!({
            "space_id": space_id,
            "user_id": space_member["user_id"],
        })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{space_grant}");
    let space_token = login(&app, tenant_id, space_member["email"].as_str().unwrap()).await;

    let (status, content_type, hidden) =
        search(&app, "lighthouse", Some(reader_token), Some(&hostname)).await;
    assert_eq!(status, StatusCode::OK, "{content_type:?} {hidden}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert!(hits_of(&hidden).is_empty(), "{hidden}");
    assert!(hidden["release_id"].is_null(), "{hidden}");
    assert!(!hidden.to_string().contains("published lighthouse"));
    assert!(!hidden.to_string().contains("obsolete marigold"));

    let (status, _, built) = send(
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
    let first_id = built["release_id"].as_str().unwrap().to_string();
    let (status, _, promoted) = send(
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

    let (status, content_type, found) =
        search(&app, "lighthouse", Some(reader_token), Some(&hostname)).await;
    assert_eq!(status, StatusCode::OK, "{content_type:?} {found}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(found["release_id"], first_id);
    assert_eq!(
        hits_of(&found),
        vec![(
            "guide/start".to_string(),
            1,
            "published lighthouse".to_string()
        )]
    );
    let (status, _, old_hit) = search(&app, "marigold", Some(reader_token), Some(&hostname)).await;
    assert_eq!(status, StatusCode::OK, "{old_hit}");
    assert_eq!(old_hit["release_id"], first_id);
    assert_eq!(
        hits_of(&old_hit),
        vec![("notes/old".to_string(), 1, "obsolete marigold".to_string())]
    );

    let (status, _, draft) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/pages"),
        Some(&json!({
            "path": "notes/scratch",
            "format": "markdown",
            "body": "secret canary",
        })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let (status, _, edited) = send(
        &app,
        "PUT",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/pages/{guide_id}"),
        Some(&json!({
            "revision": 1,
            "format": "markdown",
            "body": "replaced lighthouse",
        })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    let (status, _, discarded) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/pages/{old_id}/discard"),
        None,
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{discarded}");

    let (status, _, during) = search(&app, "lighthouse", Some(reader_token), Some(&hostname)).await;
    assert_eq!(status, StatusCode::OK, "{during}");
    assert_eq!(during["release_id"], first_id);
    assert_eq!(
        hits_of(&during),
        vec![(
            "guide/start".to_string(),
            1,
            "published lighthouse".to_string()
        )]
    );
    assert!(!during.to_string().contains("replaced lighthouse"));
    let (status, _, draft_hit) = search(&app, "canary", Some(reader_token), Some(&hostname)).await;
    assert_eq!(status, StatusCode::OK, "{draft_hit}");
    assert!(hits_of(&draft_hit).is_empty(), "{draft_hit}");
    assert!(!draft_hit.to_string().contains("secret canary"));

    let (status, _, second) = send(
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
    let second_id = second["release_id"].as_str().unwrap().to_string();
    let (status, _, current) = send(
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
    assert_eq!(
        text(
            "SELECT release_id::text FROM release.current_releases WHERE space_id = $1::uuid",
            space_id
        )
        .await,
        second_id
    );

    let (status, _, next) = search(&app, "lighthouse", Some(reader_token), Some(&hostname)).await;
    assert_eq!(status, StatusCode::OK, "{next}");
    assert_eq!(next["release_id"], second_id);
    assert_ne!(next["release_id"], first_id);
    assert_eq!(
        hits_of(&next),
        vec![(
            "guide/start".to_string(),
            2,
            "replaced lighthouse".to_string()
        )]
    );
    assert!(!next.to_string().contains("published lighthouse"));
    let (status, _, gone) = search(&app, "published", Some(reader_token), Some(&hostname)).await;
    assert_eq!(status, StatusCode::OK, "{gone}");
    assert_eq!(gone["release_id"], second_id);
    assert!(hits_of(&gone).is_empty(), "{gone}");
    assert!(!gone.to_string().contains("published lighthouse"));
    let (status, _, retired) = search(&app, "marigold", Some(reader_token), Some(&hostname)).await;
    assert_eq!(status, StatusCode::OK, "{retired}");
    assert!(hits_of(&retired).is_empty(), "{retired}");
    assert!(!retired.to_string().contains("obsolete marigold"));
    let (status, _, published_draft) =
        search(&app, "canary", Some(reader_token), Some(&hostname)).await;
    assert_eq!(status, StatusCode::OK, "{published_draft}");
    assert_eq!(published_draft["release_id"], second_id);
    assert_eq!(
        hits_of(&published_draft),
        vec![("notes/scratch".to_string(), 1, "secret canary".to_string())]
    );

    let (status, _, later) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/pages"),
        Some(&json!({
            "path": "notes/later",
            "format": "markdown",
            "body": "hidden sparrow",
        })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{later}");
    let (status, _, still_draft) =
        search(&app, "sparrow", Some(reader_token), Some(&hostname)).await;
    assert_eq!(status, StatusCode::OK, "{still_draft}");
    assert_eq!(still_draft["release_id"], second_id);
    assert!(hits_of(&still_draft).is_empty(), "{still_draft}");
    assert!(!still_draft.to_string().contains("hidden sparrow"));

    let (status, content_type, anon) = search(&app, "lighthouse", None, Some(&hostname)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{anon}");
    assert_problem(status, content_type.as_deref(), &anon, "unauthenticated");
    assert!(!anon.to_string().contains("replaced lighthouse"));

    let (status, content_type, ungranted) =
        search(&app, "lighthouse", Some(&space_token), Some(&hostname)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{ungranted}");
    assert_problem(status, content_type.as_deref(), &ungranted, "forbidden");
    assert!(!ungranted.to_string().contains("replaced lighthouse"));

    let (status, _, health) = send(&app, "GET", "/health", None, None, None, None).await;
    assert_eq!(status, StatusCode::OK, "{health}");
    assert_eq!(health["status"], "ok");
}

#[tokio::test]
async fn search_and_health_fail_when_meilisearch_is_down() {
    let dir = workspace();
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = chassis::connect(&url).await.expect("postgres");
    app::boot(&pool).await.expect("schema");
    let app = app::router_with_object_dir_and_search(pool, &dir, "http://127.0.0.1:9");

    let (status, content_type, health) = send(&app, "GET", "/health", None, None, None, None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{health}");
    assert_problem(
        status,
        content_type.as_deref(),
        &health,
        "search_unavailable",
    );

    let owner = register(&app, "owner").await;
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let owner_token = owner["token"].as_str().unwrap();
    let (status, _, space) = send(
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
    let (status, _, page) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/pages"),
        Some(&json!({
            "path": "guide/start",
            "format": "markdown",
            "body": "visible lighthouse",
        })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{page}");
    let slug = uniq("handbook");
    let (status, _, site) = send(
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
    let hostname = site["hostname"].as_str().unwrap().to_string();
    let site_id = site["site_id"].as_str().unwrap();
    let (status, _, mount) = send(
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
    let (status, _, built) = send(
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
    let release_id = built["release_id"].as_str().unwrap();
    let (status, _, promoted) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/releases/{release_id}/promote"),
        None,
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{promoted}");

    let reader = add_member(&app, &owner, "reader").await;
    let (status, _, grant) = send(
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
    let (status, _, session) = send(
        &app,
        "POST",
        "/auth/session",
        Some(&json!({
            "email": reader["email"],
            "password": "member-secret",
        })),
        None,
        None,
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");

    let (status, content_type, missed) = search(
        &app,
        "lighthouse",
        Some(session["token"].as_str().unwrap()),
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{missed}");
    assert_problem(
        status,
        content_type.as_deref(),
        &missed,
        "search_unavailable",
    );
    assert!(!missed.to_string().contains("visible lighthouse"));
    assert!(missed["hits"].is_null(), "{missed}");
}
