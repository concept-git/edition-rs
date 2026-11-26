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

async fn exec(sql: &str) -> Result<(), String> {
    let pool = chassis::connect(&superuser())
        .await
        .map_err(|err| err.to_string())?;
    sqlx::query(sql)
        .execute(&pool)
        .await
        .map(|_| ())
        .map_err(|err| err.to_string())
}

async fn text(sql: &str, bind: &str) -> String {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar(sql)
        .bind(bind)
        .fetch_one(&pool)
        .await
        .expect("text")
}

async fn count(sql: &str, bind: &str) -> i64 {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar(sql)
        .bind(bind)
        .fetch_one(&pool)
        .await
        .expect("count")
}

fn paths_of(site: &Value) -> Vec<String> {
    site["pages"]
        .as_array()
        .unwrap_or_else(|| panic!("pages missing from {site}"))
        .iter()
        .map(|page| page["path"].as_str().unwrap().to_string())
        .collect()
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

async fn create_page(
    app: &Router,
    tenant_id: &str,
    space_id: &str,
    token: &str,
    path: &str,
    body: &str,
) -> String {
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
    page["page_id"].as_str().unwrap().to_string()
}

async fn save_page(
    app: &Router,
    tenant_id: &str,
    space_id: &str,
    page_id: &str,
    token: &str,
    revision: i64,
    body: &str,
) {
    let (status, _, page) = send(
        app,
        "PUT",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/pages/{page_id}"),
        Some(&json!({
            "revision": revision,
            "format": "markdown",
            "body": body,
        })),
        Some(&uniq("idem")),
        Some(token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{page}");
}

async fn build(app: &Router, tenant_id: &str, space_id: &str, token: &str) -> String {
    let (status, _, release) = send(
        app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/releases"),
        Some(&json!({})),
        Some(&uniq("idem")),
        Some(token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{release}");
    release["release_id"].as_str().unwrap().to_string()
}

async fn promote(
    app: &Router,
    tenant_id: &str,
    space_id: &str,
    release_id: &str,
    token: &str,
) -> (StatusCode, Option<String>, Value) {
    send(
        app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/releases/{release_id}/promote"),
        None,
        Some(&uniq("idem")),
        Some(token),
        None,
    )
    .await
}

async fn reader_session(app: &Router, hostname: &str, email: &str) -> String {
    let (status, _, session) = send(
        app,
        "POST",
        "/auth/session",
        Some(&json!({
            "email": email,
            "password": "correct-horse",
        })),
        None,
        None,
        Some(hostname),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    session["token"].as_str().unwrap().to_string()
}

async fn site_paths(app: &Router, token: &str, hostname: &str) -> Vec<String> {
    let (status, _, site) = send(
        app,
        "GET",
        "/api/content/site",
        None,
        None,
        Some(token),
        Some(hostname),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{site}");
    let mut paths = paths_of(&site);
    paths.sort();
    paths
}

async fn page_body(app: &Router, token: &str, hostname: &str, path: &str) -> (StatusCode, Value) {
    let (status, content_type, page) = send(
        app,
        "GET",
        &format!("/api/content/pages/{path}"),
        None,
        None,
        Some(token),
        Some(hostname),
    )
    .await;
    if status == StatusCode::NOT_FOUND {
        assert_problem(status, content_type.as_deref(), &page, "not_found");
    }
    (status, page)
}

/// Aborts the insert of one new path. None means the document table is absent.
async fn arm_halfway(path: &str) -> Option<String> {
    let name = uniq("fail_project").replace('-', "_");
    let function = format!(
        "CREATE FUNCTION delivery.{name}()
         RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
           IF NEW.path = '{path}' THEN
             RAISE EXCEPTION 'forced projection failure';
           END IF;
           RETURN NEW;
         END;
         $$"
    );
    if let Err(err) = exec(&function).await {
        eprintln!("projection trigger was not armed: {err}");
        return None;
    }
    let trigger = format!(
        "CREATE TRIGGER {name}
         BEFORE INSERT ON delivery.documents
         FOR EACH ROW EXECUTE FUNCTION delivery.{name}()"
    );
    if let Err(err) = exec(&trigger).await {
        eprintln!("projection trigger was not armed: {err}");
        let _ = exec(&format!("DROP FUNCTION IF EXISTS delivery.{name}()")).await;
        return None;
    }
    Some(name)
}

async fn disarm(name: &str) {
    let _ = exec(&format!(
        "DROP TRIGGER IF EXISTS {name} ON delivery.documents"
    ))
    .await;
    let _ = exec(&format!("DROP FUNCTION IF EXISTS delivery.{name}()")).await;
}

#[tokio::test]
async fn a_failed_projection_keeps_the_previous_complete_release() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let owner_token = owner["token"].as_str().unwrap();
    let email = owner["email"].as_str().unwrap();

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

    let guide_id = create_page(
        &app,
        tenant_id,
        space_id,
        owner_token,
        "guide/start",
        "first copy",
    )
    .await;
    create_page(
        &app,
        tenant_id,
        space_id,
        owner_token,
        "notes/keep",
        "kept copy",
    )
    .await;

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
    let site_id = site["site_id"].as_str().unwrap();
    let hostname = site["hostname"].as_str().unwrap().to_string();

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

    let reader = reader_session(&app, &hostname, email).await;
    assert!(site_paths(&app, &reader, &hostname).await.is_empty());

    let first_id = build(&app, tenant_id, space_id, owner_token).await;
    let (status, _, promoted) = promote(&app, tenant_id, space_id, &first_id, owner_token).await;
    assert_eq!(status, StatusCode::OK, "{promoted}");

    let published = site_paths(&app, &reader, &hostname).await;
    assert_eq!(
        published,
        vec!["guide/start".to_string(), "notes/keep".to_string()]
    );
    let (status, page) = page_body(&app, &reader, &hostname, "guide/start").await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["body"], "first copy");
    let (status, page) = page_body(&app, &reader, &hostname, "notes/keep").await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["body"], "kept copy");

    save_page(
        &app,
        tenant_id,
        space_id,
        &guide_id,
        owner_token,
        1,
        "second copy",
    )
    .await;
    let next_path = format!("notes/{}", uniq("next"));
    create_page(
        &app,
        tenant_id,
        space_id,
        owner_token,
        &next_path,
        "new copy",
    )
    .await;
    let second_id = build(&app, tenant_id, space_id, owner_token).await;

    let held = site_paths(&app, &reader, &hostname).await;
    assert_eq!(
        held,
        vec!["guide/start".to_string(), "notes/keep".to_string()],
        "a built release is not visible before it is projected"
    );

    let armed = arm_halfway(&next_path).await;
    let (status, content_type, failed) =
        promote(&app, tenant_id, space_id, &second_id, owner_token).await;
    let during = site_paths(&app, &reader, &hostname).await;
    assert_eq!(
        during,
        vec!["guide/start".to_string(), "notes/keep".to_string()],
        "a failed projection must not show a partial release, saw {during:?} from {failed}"
    );
    let (status_page, page) = page_body(&app, &reader, &hostname, "guide/start").await;
    assert_eq!(status_page, StatusCode::OK, "{page}");
    assert_eq!(page["body"], "first copy");
    assert_eq!(page["revision"], 1);
    let (status_page, page) = page_body(&app, &reader, &hostname, "notes/keep").await;
    assert_eq!(status_page, StatusCode::OK, "{page}");
    assert_eq!(page["body"], "kept copy");
    let (status_page, missing) = page_body(&app, &reader, &hostname, &next_path).await;
    assert_eq!(status_page, StatusCode::NOT_FOUND, "{missing}");
    assert!(!missing.to_string().contains("new copy"));

    let (pointer_status, _, pointer) = send(
        &app,
        "GET",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/releases/{second_id}"),
        None,
        None,
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(pointer_status, StatusCode::OK, "{pointer}");
    assert_eq!(pointer["current"], true, "{pointer}");
    assert_eq!(
        text(
            "SELECT release_id::text FROM release.current_releases WHERE space_id = $1::uuid",
            space_id,
        )
        .await,
        second_id
    );
    assert_eq!(
        text(
            "SELECT release_id::text FROM delivery.projections WHERE space_id = $1::uuid",
            space_id,
        )
        .await,
        first_id,
        "the served projection stays on the previous complete release"
    );

    let name = armed.expect("delivery.documents must exist so the projection can fail halfway");
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{failed}");
    assert_problem(
        status,
        content_type.as_deref(),
        &failed,
        "projection_failed",
    );
    assert!(!failed.to_string().contains("forced projection"));
    assert_eq!(
        count(
            "SELECT count(*) FROM delivery.documents WHERE release_id = $1::uuid",
            &second_id,
        )
        .await,
        0,
        "a rolled-back projection leaves no partial documents"
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM delivery.documents WHERE release_id = $1::uuid",
            &first_id,
        )
        .await,
        2
    );

    disarm(&name).await;
    let (status, _, retried) = promote(&app, tenant_id, space_id, &second_id, owner_token).await;
    assert_eq!(status, StatusCode::OK, "{retried}");
    let switched = site_paths(&app, &reader, &hostname).await;
    assert_eq!(
        switched,
        vec![
            "guide/start".to_string(),
            "notes/keep".to_string(),
            next_path.clone(),
        ]
    );
    let (status, page) = page_body(&app, &reader, &hostname, "guide/start").await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["body"], "second copy");
    assert_eq!(page["revision"], 2);
    let (status, page) = page_body(&app, &reader, &hostname, "notes/keep").await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["body"], "kept copy");
    let (status, page) = page_body(&app, &reader, &hostname, &next_path).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["body"], "new copy");
    assert_eq!(
        text(
            "SELECT release_id::text FROM release.current_releases WHERE space_id = $1::uuid",
            space_id,
        )
        .await,
        second_id
    );
    assert_eq!(
        text(
            "SELECT release_id::text FROM delivery.projections WHERE space_id = $1::uuid",
            space_id,
        )
        .await,
        second_id
    );
}
