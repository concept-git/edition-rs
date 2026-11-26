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

async fn scalar0(sql: &str) -> i64 {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar(sql)
        .fetch_one(&pool)
        .await
        .expect("count")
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

fn paths_of(site: &Value) -> Vec<String> {
    site["pages"]
        .as_array()
        .unwrap_or_else(|| panic!("pages missing from {site}"))
        .iter()
        .map(|page| page["path"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn a_private_site_shows_only_the_current_release_to_a_granted_reader() {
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
            "body": "first copy",
        })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{guide}");
    let guide_id = guide["page_id"].as_str().unwrap();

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
    assert_eq!(site["visibility"], "private");
    assert_eq!(site["slug"], slug);
    let hostname = site["hostname"].as_str().unwrap().to_string();
    assert_eq!(hostname, format!("{slug}.edition.test"));
    assert!(site.get("visibility").is_some());
    let site_id = site["site_id"].as_str().unwrap();
    assert_eq!(
        text(
            "SELECT visibility FROM delivery.sites WHERE site_id = $1::uuid",
            site_id
        )
        .await,
        "private"
    );
    assert_eq!(
        text(
            "SELECT hostname FROM delivery.sites WHERE site_id = $1::uuid",
            site_id
        )
        .await,
        hostname
    );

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
    assert_eq!(mount["space_id"], space_id);
    assert_eq!(mount["site_id"], site_id);
    assert_eq!(mount["slug"], slug);

    let (status, content_type, again) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/sites/{site_id}/mounts"),
        Some(&json!({ "space_id": space_id })),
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
    assert_eq!(
        scalar(
            "SELECT count(*) FROM delivery.mounts WHERE site_id = $1::uuid",
            site_id
        )
        .await,
        1
    );
    assert_eq!(
        scalar0(
            "SELECT count(*)
             FROM pg_constraint c
             JOIN pg_class rel ON rel.oid = c.conrelid
             JOIN pg_namespace rn ON rn.oid = rel.relnamespace
             JOIN pg_class foreign_rel ON foreign_rel.oid = c.confrelid
             JOIN pg_namespace fn ON fn.oid = foreign_rel.relnamespace
             WHERE c.contype = 'f'
               AND rn.nspname = 'delivery'
               AND fn.nspname IN ('authoring', 'release')"
        )
        .await,
        0
    );

    let reader = add_member(&app, &owner, "reader").await;
    let reader_id = reader["user_id"].as_str().unwrap();
    let (status, content_type, denied) = send(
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
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
    assert_problem(status, content_type.as_deref(), &denied, "forbidden");

    let (status, _, grant) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/site-grants"),
        Some(&json!({ "site_id": site_id, "user_id": reader_id })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{grant}");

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
    assert_eq!(session["token_type"], "Bearer");
    let reader_token = session["token"].as_str().unwrap();
    assert!(reader_token.len() >= 32);

    let (status, _, hidden) = send(
        &app,
        "GET",
        "/api/content/site",
        None,
        None,
        Some(reader_token),
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{hidden}");
    assert_eq!(hidden["visibility"], "private");
    assert_eq!(hidden["hostname"], hostname);
    assert!(paths_of(&hidden).is_empty(), "{hidden}");

    let (status, content_type, missing) = send(
        &app,
        "GET",
        "/api/content/pages/guide/start",
        None,
        None,
        Some(reader_token),
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");
    assert_problem(status, content_type.as_deref(), &missing, "not_found");
    assert!(!missing.to_string().contains("first copy"));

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
    assert_eq!(built["current"], false);

    let (status, _, still_hidden) = send(
        &app,
        "GET",
        "/api/content/site",
        None,
        None,
        Some(reader_token),
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{still_hidden}");
    assert!(paths_of(&still_hidden).is_empty(), "{still_hidden}");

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
    assert_eq!(promoted["current"], true);

    let (status, _, published) = send(
        &app,
        "GET",
        "/api/content/site",
        None,
        None,
        Some(reader_token),
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{published}");
    assert_eq!(paths_of(&published), vec!["guide/start".to_string()]);
    assert_eq!(published["pages"][0]["revision"], 1);
    assert_eq!(published["pages"][0]["format"], "markdown");
    assert!(published["pages"][0].get("body").is_none());

    let (status, content_type, page) = send(
        &app,
        "GET",
        "/api/content/pages/guide/start",
        None,
        None,
        Some(reader_token),
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(page["path"], "guide/start");
    assert_eq!(page["revision"], 1);
    assert_eq!(page["body"], "first copy");

    let (status, _, draft) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/pages"),
        Some(&json!({
            "path": "notes/scratch",
            "format": "markdown",
            "body": "secret draft",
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
            "body": "edited copy",
        })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_eq!(edited["body"], "edited copy");
    assert_eq!(edited["revision"], 2);

    let (status, _, during) = send(
        &app,
        "GET",
        "/api/content/site",
        None,
        None,
        Some(reader_token),
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{during}");
    assert_eq!(paths_of(&during), vec!["guide/start".to_string()]);
    let (status, _, held) = send(
        &app,
        "GET",
        "/api/content/pages/guide/start",
        None,
        None,
        Some(reader_token),
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{held}");
    assert_eq!(held["body"], "first copy");
    assert_eq!(held["revision"], 1);
    let (status, content_type, draft_page) = send(
        &app,
        "GET",
        "/api/content/pages/notes/scratch",
        None,
        None,
        Some(reader_token),
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{draft_page}");
    assert_problem(status, content_type.as_deref(), &draft_page, "not_found");
    assert!(!draft_page.to_string().contains("secret draft"));
    assert!(!held.to_string().contains("edited copy"));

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
    let second_id = second["release_id"].as_str().unwrap();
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

    let (status, _, next) = send(
        &app,
        "GET",
        "/api/content/pages/guide/start",
        None,
        None,
        Some(reader_token),
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{next}");
    assert_eq!(next["body"], "edited copy");
    assert_eq!(next["revision"], 2);
    let (status, _, scratch) = send(
        &app,
        "GET",
        "/api/content/pages/notes/scratch",
        None,
        None,
        Some(reader_token),
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{scratch}");
    assert_eq!(scratch["body"], "secret draft");

    let (status, _, aside) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/pages"),
        Some(&json!({
            "path": "notes/aside",
            "format": "markdown",
            "body": "never released",
        })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{aside}");
    let (status, _, listed) = send(
        &app,
        "GET",
        "/api/content/site",
        None,
        None,
        Some(reader_token),
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    let mut listed_paths = paths_of(&listed);
    listed_paths.sort();
    assert_eq!(
        listed_paths,
        vec!["guide/start".to_string(), "notes/scratch".to_string()]
    );

    let (status, _, rolled) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/releases/{first_id}/rollback"),
        None,
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rolled}");
    assert_eq!(rolled["current"], true);
    assert_eq!(rolled["release_id"], first_id);

    let (status, _, after) = send(
        &app,
        "GET",
        "/api/content/site",
        None,
        None,
        Some(reader_token),
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{after}");
    assert_eq!(paths_of(&after), vec!["guide/start".to_string()]);
    let (status, _, restored) = send(
        &app,
        "GET",
        "/api/content/pages/guide/start",
        None,
        None,
        Some(reader_token),
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    assert_eq!(restored["body"], "first copy");
    assert_eq!(restored["revision"], 1);
    let (status, content_type, replaced) = send(
        &app,
        "GET",
        "/api/content/pages/notes/scratch",
        None,
        None,
        Some(reader_token),
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{replaced}");
    assert_problem(status, content_type.as_deref(), &replaced, "not_found");
    assert!(!replaced.to_string().contains("secret draft"));
    assert!(!restored.to_string().contains("edited copy"));
    assert_eq!(
        text(
            "SELECT release_id::text FROM release.current_releases WHERE space_id = $1::uuid",
            space_id
        )
        .await,
        first_id
    );

    let (status, content_type, anon) = send(
        &app,
        "GET",
        "/api/content/pages/guide/start",
        None,
        None,
        None,
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{anon}");
    assert_problem(status, content_type.as_deref(), &anon, "unauthenticated");
    assert!(!anon.to_string().contains("first copy"));

    let (status, content_type, anon_site) = send(
        &app,
        "GET",
        "/api/content/site",
        None,
        None,
        None,
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{anon_site}");
    assert_problem(
        status,
        content_type.as_deref(),
        &anon_site,
        "unauthenticated",
    );

    let (status, content_type, ungranted) = send(
        &app,
        "GET",
        "/api/content/pages/guide/start",
        None,
        None,
        Some(&space_token),
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{ungranted}");
    assert_problem(status, content_type.as_deref(), &ungranted, "forbidden");
    assert!(!ungranted.to_string().contains("first copy"));
    let (status, content_type, ungranted_session) = send(
        &app,
        "POST",
        "/auth/session",
        Some(&json!({
            "email": space_member["email"],
            "password": "member-secret",
        })),
        None,
        None,
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{ungranted_session}");
    assert_problem(
        status,
        content_type.as_deref(),
        &ungranted_session,
        "forbidden",
    );

    let secret = uniq("operator-secret");
    unsafe { std::env::set_var("OPERATOR_TOKEN", &secret) };
    let (status, _, operator) = send(
        &app,
        "POST",
        "/auth/operator",
        Some(&json!({ "token": secret })),
        None,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{operator}");
    assert_eq!(operator["kind"], "operator");
    let operator_token = operator["token"].as_str().unwrap();
    let (status, content_type, leaked) = send(
        &app,
        "GET",
        "/api/content/pages/guide/start",
        None,
        None,
        Some(operator_token),
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{leaked}");
    assert_problem(status, content_type.as_deref(), &leaked, "forbidden");
    assert!(!leaked.to_string().contains("first copy"));
    let (status, content_type, leaked_site) = send(
        &app,
        "GET",
        "/api/content/site",
        None,
        None,
        Some(operator_token),
        Some(&hostname),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{leaked_site}");
    assert_problem(status, content_type.as_deref(), &leaked_site, "forbidden");
    assert!(!leaked_site.to_string().contains("guide/start"));

    let (status, content_type, wrong_host) = send(
        &app,
        "GET",
        "/api/content/site",
        None,
        None,
        Some(reader_token),
        Some("missing.edition.test"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{wrong_host}");
    assert_problem(
        status,
        content_type.as_deref(),
        &wrong_host,
        "site_not_found",
    );

    let (status, _, health) = send(&app, "GET", "/health", None, None, None, None).await;
    assert_eq!(status, StatusCode::OK, "{health}");
    let (status, _, still) = send(
        &app,
        "GET",
        &format!("/tenants/{tenant_id}/spaces/{space_id}"),
        None,
        None,
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{still}");
    assert_eq!(still["space_id"], space_id);
}
