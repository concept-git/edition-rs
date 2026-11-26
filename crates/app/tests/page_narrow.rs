use std::path::{Path, PathBuf};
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
    assert!(body.get("body").is_none(), "page body leaked: {body}");
}

async fn count(sql: &str, first: &str, second: &str) -> i64 {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar(sql)
        .bind(first)
        .bind(second)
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

async fn create_page(app: &Router, owner: &Value, space_id: &str, path: &str, body: &str) -> Value {
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let (status, content_type, page) = send(
        app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces/{space_id}/pages"),
        Some(&json!({ "path": path, "format": "markdown", "body": body })),
        Some(&uniq("idem")),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{page}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(page["body"], body);
    page
}

fn page_uri(tenant_id: &str, space_id: &str, page_id: &str) -> String {
    format!("/tenants/{tenant_id}/spaces/{space_id}/pages/{page_id}")
}

fn restriction_uri(tenant_id: &str, space_id: &str, page_id: &str) -> String {
    format!("/tenants/{tenant_id}/spaces/{space_id}/pages/{page_id}/restriction")
}

async fn read_page(app: &Router, token: &str, uri: &str) -> (StatusCode, Option<String>, Value) {
    send(app, "GET", uri, None, None, Some(token)).await
}

#[tokio::test]
async fn page_restriction_narrows_read_and_cannot_widen_past_the_space_grant() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let owner_id = owner["user_id"].as_str().unwrap();
    let owner_token = owner["token"].as_str().unwrap();
    let space = create_space(&app, &owner).await;
    let space_id = space["space_id"].as_str().unwrap();

    let guide = create_page(&app, &owner, space_id, &uniq("guide"), "guide body").await;
    let notes = create_page(&app, &owner, space_id, &uniq("notes"), "notes body").await;
    let guide_id = guide["page_id"].as_str().unwrap();
    let notes_id = notes["page_id"].as_str().unwrap();
    let guide_uri = page_uri(tenant_id, space_id, guide_id);
    let notes_uri = page_uri(tenant_id, space_id, notes_id);

    let colleague = add_member(&app, &owner).await;
    let colleague_id = colleague["user_id"].as_str().unwrap();
    grant(&app, &owner, space_id, colleague_id).await;
    let colleague_token = login(&app, tenant_id, colleague["email"].as_str().unwrap()).await;

    let outsider = add_member(&app, &owner).await;
    let outsider_id = outsider["user_id"].as_str().unwrap();
    let outsider_token = login(&app, tenant_id, outsider["email"].as_str().unwrap()).await;

    let (status, content_type, page) = read_page(&app, &colleague_token, &guide_uri).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(page["body"], "guide body");
    let (status, _, page) = read_page(&app, &colleague_token, &notes_uri).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["body"], "notes body");

    let restrict_key = uniq("restrict");
    let named = json!({ "user_ids": [owner_id, outsider_id] });
    let (status, content_type, restriction) = send(
        &app,
        "PUT",
        &restriction_uri(tenant_id, space_id, guide_id),
        Some(&named),
        Some(&restrict_key),
        Some(owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{restriction}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(restriction["tenant_id"], tenant_id);
    assert_eq!(restriction["space_id"], space_id);
    assert_eq!(restriction["page_id"], guide_id);
    let mut listed = restriction["user_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    listed.sort();
    let mut expected = vec![owner_id.to_string(), outsider_id.to_string()];
    expected.sort();
    assert_eq!(listed, expected);
    assert!(!listed.iter().any(|id| id == colleague_id));

    let (status, content_type, denied) = read_page(&app, &colleague_token, &guide_uri).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
    assert_problem(
        StatusCode::FORBIDDEN,
        content_type.as_deref(),
        &denied,
        "forbidden",
    );

    let (status, _, page) = read_page(&app, &colleague_token, &notes_uri).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["body"], "notes body");

    let (status, _, page) = read_page(&app, owner_token, &guide_uri).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["body"], "guide body");

    let (status, content_type, denied) = read_page(&app, &outsider_token, &guide_uri).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
    assert_problem(
        StatusCode::FORBIDDEN,
        content_type.as_deref(),
        &denied,
        "forbidden",
    );
    let (status, content_type, denied) = read_page(&app, &outsider_token, &notes_uri).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
    assert_problem(
        StatusCode::FORBIDDEN,
        content_type.as_deref(),
        &denied,
        "forbidden",
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM access.grants WHERE space_id = $1::uuid AND user_id = $2::uuid",
            space_id,
            outsider_id,
        )
        .await,
        0,
        "a page restriction must not insert a space grant"
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM access.page_restrictions WHERE page_id = $1::uuid AND user_id = $2::uuid",
            guide_id,
            outsider_id,
        )
        .await,
        1
    );

    let (status, _, replay) = send(
        &app,
        "PUT",
        &restriction_uri(tenant_id, space_id, guide_id),
        Some(&named),
        Some(&restrict_key),
        Some(owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{replay}");
    assert_eq!(replay["user_ids"], restriction["user_ids"]);
    assert_eq!(
        count(
            "SELECT count(*) FROM access.page_restrictions WHERE page_id = $1::uuid AND user_id = $2::uuid",
            guide_id,
            outsider_id,
        )
        .await,
        1,
        "replaying the restriction must not write a second row"
    );

    let (status, content_type, cleared) = send(
        &app,
        "DELETE",
        &restriction_uri(tenant_id, space_id, guide_id),
        None,
        Some(&uniq("clear")),
        Some(owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cleared}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(cleared["user_ids"], json!([]));
    assert_eq!(
        count(
            "SELECT count(*) FROM access.page_restrictions WHERE page_id = $1::uuid AND user_id = $2::uuid",
            guide_id,
            owner_id,
        )
        .await,
        0
    );

    let (status, _, page) = read_page(&app, &colleague_token, &guide_uri).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["body"], "guide body");
    let (status, content_type, denied) = read_page(&app, &outsider_token, &guide_uri).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
    assert_problem(
        StatusCode::FORBIDDEN,
        content_type.as_deref(),
        &denied,
        "forbidden",
    );
}
