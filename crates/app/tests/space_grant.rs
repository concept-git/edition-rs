use std::sync::atomic::{AtomicU64, Ordering};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header::CONTENT_TYPE};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

fn superuser() -> String {
    let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let host = database_url
        .split_once('@')
        .map(|(_, host)| host)
        .expect("DATABASE_URL host");
    format!("postgres://postgres:postgres@{host}")
}

fn uniq(label: &str) -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    format!("{label}-{n}-{}", std::process::id())
}

async fn service() -> Router {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = chassis::connect(&url).await.expect("postgres");
    app::boot(&pool).await.expect("schema");
    app::router(pool)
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
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

async fn add_member(app: &Router, owner: &Value) -> Value {
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let email = format!("{}@example.com", uniq("member"));
    let (status, content_type, body) = send(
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
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(body["email"], email);
    assert_eq!(body["role"], "member");
    assert_eq!(body["kind"], "member");
    assert_eq!(body["tenant_id"], owner["tenant_id"]);
    assert_uuid_v7(body["user_id"].as_str().unwrap());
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
    assert_ne!(body["kind"], "operator");
    body["token"].as_str().unwrap().to_string()
}

fn space_body(name: &str) -> Value {
    json!({
        "name": name,
        "kind": "authored",
    })
}

async fn create_space(app: &Router, owner: &Value, name: &str) -> Value {
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let (status, content_type, body) = send(
        app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces"),
        Some(&space_body(name)),
        Some(&uniq("idem")),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    body
}

#[tokio::test]
async fn member_who_creates_a_space_is_granted_access() {
    let app = service().await;
    let owner = register(&app, "owner").await;
    let token = owner["token"].as_str().unwrap();
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let name = uniq("handbook");
    let (status, content_type, missing_key) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces"),
        Some(&space_body(&name)),
        None,
        Some(token),
    )
    .await;
    assert_problem(
        status,
        content_type.as_deref(),
        &missing_key,
        "idempotency_key_required",
    );
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let key = uniq("idem");
    let (status, content_type, space) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces"),
        Some(&space_body(&name)),
        Some(&key),
        Some(token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{space}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(space["name"], name);
    assert_eq!(space["kind"], "authored");
    assert_eq!(space["tenant_id"], owner["tenant_id"]);
    let space_id = space["space_id"].as_str().unwrap();
    assert_uuid_v7(space_id);

    let (again_status, _, again) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces"),
        Some(&space_body(&name)),
        Some(&key),
        Some(token),
    )
    .await;
    assert_eq!(again_status, StatusCode::CREATED);
    assert_eq!(again, space);

    let (status, _, read) = send(
        &app,
        "GET",
        &format!("/tenants/{tenant_id}/spaces/{space_id}"),
        None,
        None,
        Some(token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{read}");
    assert_eq!(read, space);
    let (status, _, me) = send(&app, "GET", "/me", None, None, Some(token)).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(me["kind"], "member");
    assert_eq!(me["role"], "owner");

    let renamed = uniq("handbook");
    let (status, _, modified) = send(
        &app,
        "PATCH",
        &format!("/tenants/{tenant_id}/spaces/{space_id}"),
        Some(&json!({ "name": renamed })),
        Some(&uniq("idem")),
        Some(token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{modified}");
    assert_eq!(modified["name"], renamed);
    assert_eq!(modified["space_id"], space["space_id"]);

    let (status, content_type, mismatch) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces"),
        Some(&space_body(&uniq("other"))),
        Some(&key),
        Some(token),
    )
    .await;
    assert_problem(
        status,
        content_type.as_deref(),
        &mismatch,
        "idempotency_fingerprint_mismatch",
    );
    assert_eq!(status, StatusCode::CONFLICT);

    assert_eq!(
        scalar(
            "SELECT count(*) FROM authoring.spaces WHERE space_id = $1::uuid",
            space_id,
        )
        .await,
        1
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM access.grants WHERE space_id = $1::uuid",
            space_id,
        )
        .await,
        1
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM chassis.outbox
             WHERE topic = 'space.created'
               AND finished_at IS NOT NULL
               AND convert_from(payload, 'UTF8') LIKE '%' || $1 || '%'",
            space_id,
        )
        .await,
        1
    );
    let foreign_keys: i64 = scalar(
        "SELECT count(*) FROM pg_constraint c
         JOIN pg_namespace n ON n.oid = c.connamespace
         WHERE c.contype = 'f' AND n.nspname IN ('authoring', 'access') AND $1 = $1",
        "x",
    )
    .await;
    assert_eq!(foreign_keys, 0);
}

#[tokio::test]
async fn same_tenant_member_without_a_grant_is_rejected_on_read_and_modify() {
    let app = service().await;
    let owner = register(&app, "owner").await;
    let name = uniq("handbook");
    let space = create_space(&app, &owner, &name).await;
    let member = add_member(&app, &owner).await;
    let member_token = login(
        &app,
        owner["tenant_id"].as_str().unwrap(),
        member["email"].as_str().unwrap(),
        "member-secret",
    )
    .await;
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let space_id = space["space_id"].as_str().unwrap();
    let path = format!("/tenants/{tenant_id}/spaces/{space_id}");

    let (status, content_type, problem) =
        send(&app, "GET", &path, None, None, Some(&member_token)).await;
    assert_problem(status, content_type.as_deref(), &problem, "forbidden");
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!problem.to_string().contains(&name));

    let (status, content_type, problem) = send(
        &app,
        "PATCH",
        &path,
        Some(&json!({ "name": uniq("nope") })),
        Some(&uniq("idem")),
        Some(&member_token),
    )
    .await;
    assert_problem(status, content_type.as_deref(), &problem, "forbidden");
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, content_type, problem) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/grants"),
        Some(&json!({
            "space_id": space_id,
            "user_id": member["user_id"],
        })),
        Some(&uniq("idem")),
        Some(&member_token),
    )
    .await;
    assert_problem(status, content_type.as_deref(), &problem, "forbidden");
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _, read) = send(
        &app,
        "GET",
        &path,
        None,
        None,
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{read}");
    assert_eq!(read["name"], name);
}

#[tokio::test]
async fn granted_member_can_read_the_space() {
    let app = service().await;
    let owner = register(&app, "owner").await;
    let name = uniq("handbook");
    let space = create_space(&app, &owner, &name).await;
    let member = add_member(&app, &owner).await;
    let member_token = login(
        &app,
        owner["tenant_id"].as_str().unwrap(),
        member["email"].as_str().unwrap(),
        "member-secret",
    )
    .await;
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let space_id = space["space_id"].as_str().unwrap();
    let key = uniq("idem");
    let grant_body = json!({
        "space_id": space_id,
        "user_id": member["user_id"],
    });

    let (status, content_type, grant) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/grants"),
        Some(&grant_body),
        Some(&key),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{grant}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(grant["space_id"], space["space_id"]);
    assert_eq!(grant["user_id"], member["user_id"]);
    assert_eq!(grant["tenant_id"], owner["tenant_id"]);
    assert_uuid_v7(grant["grant_id"].as_str().unwrap());

    let (again_status, _, again) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/grants"),
        Some(&grant_body),
        Some(&key),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(again_status, StatusCode::CREATED);
    assert_eq!(again, grant);

    let (status, _, read) = send(
        &app,
        "GET",
        &format!("/tenants/{tenant_id}/spaces/{space_id}"),
        None,
        None,
        Some(&member_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{read}");
    assert_eq!(read["name"], name);
    assert_eq!(read["space_id"], space["space_id"]);

    let renamed = uniq("shared");
    let (status, _, modified) = send(
        &app,
        "PATCH",
        &format!("/tenants/{tenant_id}/spaces/{space_id}"),
        Some(&json!({ "name": renamed })),
        Some(&uniq("idem")),
        Some(&member_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{modified}");
    assert_eq!(modified["name"], renamed);
}

#[tokio::test]
async fn operator_cannot_read_a_customer_space() {
    let app = service().await;
    let owner = register(&app, "owner").await;
    let (status, _, me) = send(
        &app,
        "GET",
        "/me",
        None,
        None,
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["kind"], "member");
    assert_ne!(me["kind"], "operator");

    let name = uniq("handbook");
    let space = create_space(&app, &owner, &name).await;
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let space_id = space["space_id"].as_str().unwrap();
    let path = format!("/tenants/{tenant_id}/spaces/{space_id}");
    let secret = uniq("operator-secret");
    unsafe { std::env::set_var("OPERATOR_TOKEN", &secret) };

    let (status, _, registered) = send(
        &app,
        "POST",
        "/auth/register",
        Some(&json!({
            "tenant_name": uniq("other"),
            "email": format!("{}@example.com", uniq("owner")),
            "password": "correct-horse",
            "token": secret,
        })),
        Some(&uniq("idem")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{registered}");
    let (status, _, me) = send(
        &app,
        "GET",
        "/me",
        None,
        None,
        Some(registered["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["kind"], "member");

    let (status, content_type, rejected) = send(
        &app,
        "POST",
        "/auth/login",
        Some(&json!({
            "tenant_id": owner["tenant_id"],
            "email": owner["email"],
            "password": secret,
        })),
        None,
        None,
    )
    .await;
    assert_problem(
        status,
        content_type.as_deref(),
        &rejected,
        "invalid_credentials",
    );
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, content_type, raw) = send(&app, "GET", &path, None, None, Some(&secret)).await;
    assert_problem(status, content_type.as_deref(), &raw, "unauthenticated");
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(!raw.to_string().contains(&name));

    let (status, content_type, bad) = send(
        &app,
        "POST",
        "/auth/operator",
        Some(&json!({ "token": "not-the-operator-token" })),
        None,
        None,
    )
    .await;
    assert_problem(status, content_type.as_deref(), &bad, "invalid_credentials");
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, content_type, operator) = send(
        &app,
        "POST",
        "/auth/operator",
        Some(&json!({ "token": secret })),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{operator}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(operator["token_type"], "Bearer");
    assert_eq!(operator["kind"], "operator");
    let operator_token = operator["token"].as_str().expect("operator bearer");
    assert!(operator_token.len() >= 32);
    assert!(!operator_token.contains('.'));
    assert_ne!(operator_token, secret);
    assert!(operator.get("tenant_id").is_none());
    assert!(operator.get("user_id").is_none());

    let (status, _, me) = send(&app, "GET", "/me", None, None, Some(operator_token)).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(me["kind"], "operator");
    assert!(me.get("tenant_id").is_none());

    let (status, content_type, problem) =
        send(&app, "GET", &path, None, None, Some(operator_token)).await;
    assert_problem(status, content_type.as_deref(), &problem, "forbidden");
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!problem.to_string().contains(&name));

    let (status, _, still) = send(
        &app,
        "GET",
        &path,
        None,
        None,
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{still}");
    assert_eq!(still["name"], name);
}

#[tokio::test]
async fn other_tenant_member_cannot_see_the_space() {
    let app = service().await;
    let owner = register(&app, "owner").await;
    let name = uniq("handbook");
    let space = create_space(&app, &owner, &name).await;
    let stranger = register(&app, "stranger").await;
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let space_id = space["space_id"].as_str().unwrap();

    let (status, content_type, problem) = send(
        &app,
        "GET",
        &format!("/tenants/{tenant_id}/spaces/{space_id}"),
        None,
        None,
        Some(stranger["token"].as_str().unwrap()),
    )
    .await;
    assert_problem(status, content_type.as_deref(), &problem, "forbidden");
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!problem.to_string().contains(&name));

    let stranger_tenant = stranger["tenant_id"].as_str().unwrap();
    let (status, content_type, hidden) = send(
        &app,
        "GET",
        &format!("/tenants/{stranger_tenant}/spaces/{space_id}"),
        None,
        None,
        Some(stranger["token"].as_str().unwrap()),
    )
    .await;
    assert_problem(status, content_type.as_deref(), &hidden, "not_found");
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(!hidden.to_string().contains(&name));
}
