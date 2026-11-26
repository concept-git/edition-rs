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
    }
}

fn toc_uri(tenant_id: &str, space_id: &str) -> String {
    format!("/tenants/{tenant_id}/spaces/{space_id}/toc")
}

async fn create_page(app: &Router, member: &Member, path: &str) -> String {
    let (status, _, page) = send(
        app,
        "POST",
        &format!(
            "/tenants/{}/spaces/{}/pages",
            member.tenant_id, member.space_id
        ),
        Some(&json!({ "path": path, "format": "markdown", "body": path })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{page}");
    page["page_id"].as_str().unwrap().to_string()
}

fn leaf(page_id: &str) -> Value {
    json!({ "page_id": page_id, "children": [] })
}

fn chain(page_ids: &[&str]) -> Value {
    let mut node = Value::Null;
    for page_id in page_ids.iter().rev() {
        let children = if node.is_null() {
            json!([])
        } else {
            json!([node])
        };
        node = json!({ "page_id": page_id, "children": children });
    }
    json!({ "nodes": [node] })
}

async fn put_toc(
    app: &Router,
    member: &Member,
    body: &Value,
    key: &str,
) -> (StatusCode, Option<String>, Value) {
    send(
        app,
        "PUT",
        &toc_uri(&member.tenant_id, &member.space_id),
        Some(body),
        Some(key),
        Some(&member.token),
    )
    .await
}

async fn read_toc(app: &Router, member: &Member) -> Value {
    let (status, content_type, body) = send(
        app,
        "GET",
        &toc_uri(&member.tenant_id, &member.space_id),
        None,
        None,
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(body["space_id"], member.space_id);
    body
}

async fn stored_tree(space_id: &str) -> String {
    text(
        "SELECT coalesce(string_agg(
            page_id::text || '>' || coalesce(parent_id::text, '-') || '#' || position::text,
            ',' ORDER BY position, page_id::text
         ), '')
         FROM authoring.toc_nodes
         WHERE space_id = $1::uuid",
        space_id,
    )
    .await
}

#[tokio::test]
async fn granted_member_places_pages_and_reads_the_same_tree() {
    let dir = workspace();
    let app = service(&dir).await;
    let member = granted_member(&app).await;
    let root = create_page(&app, &member, &uniq("root")).await;
    let left = create_page(&app, &member, &uniq("left")).await;
    let right = create_page(&app, &member, &uniq("right")).await;
    let nested = create_page(&app, &member, &uniq("nested")).await;
    let tree = json!({
        "nodes": [
            {
                "page_id": root,
                "children": [leaf(&left), {
                    "page_id": right,
                    "children": [leaf(&nested)]
                }]
            }
        ]
    });
    let key = uniq("idem");
    let (status, content_type, placed) = put_toc(&app, &member, &tree, &key).await;
    assert_eq!(status, StatusCode::OK, "{placed}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(placed["space_id"], member.space_id);
    assert_eq!(placed["nodes"], tree["nodes"]);

    let read = read_toc(&app, &member).await;
    assert_eq!(read, placed);

    let (again_status, _, again) = put_toc(&app, &member, &tree, &key).await;
    assert_eq!(again_status, StatusCode::OK, "{again}");
    assert_eq!(again, placed);
}

#[tokio::test]
async fn depth_seven_is_kept_and_depth_eight_leaves_the_tree() {
    let dir = workspace();
    let app = service(&dir).await;
    let member = granted_member(&app).await;
    let mut pages = Vec::new();
    for index in 0..8 {
        pages.push(create_page(&app, &member, &uniq(&format!("level-{index}"))).await);
    }
    let ids: Vec<&str> = pages.iter().map(String::as_str).collect();
    let seven = chain(&ids[..7]);
    let (status, _, placed) = put_toc(&app, &member, &seven, &uniq("idem")).await;
    assert_eq!(status, StatusCode::OK, "{placed}");
    assert_eq!(placed["nodes"], seven["nodes"]);
    assert_eq!(read_toc(&app, &member).await["nodes"], seven["nodes"]);
    let before = stored_tree(&member.space_id).await;

    let eight = chain(&ids);
    let (status, content_type, problem) = put_toc(&app, &member, &eight, &uniq("idem")).await;
    assert_problem(status, content_type.as_deref(), &problem, "toc_too_deep");
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(read_toc(&app, &member).await["nodes"], seven["nodes"]);
    assert_eq!(stored_tree(&member.space_id).await, before);
}

#[tokio::test]
async fn member_without_the_space_grant_cannot_change_the_toc() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let space = create_space(&app, &owner, &uniq("handbook")).await;
    let tenant_id = owner["tenant_id"].as_str().unwrap().to_string();
    let space_id = space["space_id"].as_str().unwrap().to_string();
    let owner_member = Member {
        tenant_id: tenant_id.clone(),
        space_id: space_id.clone(),
        token: owner["token"].as_str().unwrap().to_string(),
    };
    let page_id = create_page(&app, &owner_member, &uniq("page")).await;
    let tree = json!({ "nodes": [leaf(&page_id)] });
    let (status, _, placed) = put_toc(&app, &owner_member, &tree, &uniq("idem")).await;
    assert_eq!(status, StatusCode::OK, "{placed}");

    let stranger = add_member(&app, &owner).await;
    let stranger_token = login(
        &app,
        &tenant_id,
        stranger["email"].as_str().unwrap(),
        "member-secret",
    )
    .await;
    let (status, content_type, problem) = send(
        &app,
        "PUT",
        &toc_uri(&tenant_id, &space_id),
        Some(&json!({ "nodes": [] })),
        Some(&uniq("idem")),
        Some(&stranger_token),
    )
    .await;
    assert_problem(status, content_type.as_deref(), &problem, "forbidden");
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(read_toc(&app, &owner_member).await["nodes"], tree["nodes"]);
}

#[tokio::test]
async fn toc_page_must_belong_to_the_same_space() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let home = create_space(&app, &owner, &uniq("home")).await;
    let elsewhere = create_space(&app, &owner, &uniq("elsewhere")).await;
    let person = add_member(&app, &owner).await;
    let tenant_id = owner["tenant_id"].as_str().unwrap().to_string();
    let home_id = home["space_id"].as_str().unwrap();
    grant(&app, &owner, home_id, person["user_id"].as_str().unwrap()).await;
    let token = login(
        &app,
        &tenant_id,
        person["email"].as_str().unwrap(),
        "member-secret",
    )
    .await;
    let member = Member {
        tenant_id: tenant_id.clone(),
        space_id: home_id.to_string(),
        token,
    };
    let owner_elsewhere = Member {
        tenant_id: tenant_id.clone(),
        space_id: elsewhere["space_id"].as_str().unwrap().to_string(),
        token: owner["token"].as_str().unwrap().to_string(),
    };
    let local = create_page(&app, &member, &uniq("local")).await;
    let kept = json!({ "nodes": [leaf(&local)] });
    let (status, _, placed) = put_toc(&app, &member, &kept, &uniq("idem")).await;
    assert_eq!(status, StatusCode::OK, "{placed}");
    let before = stored_tree(&member.space_id).await;
    let foreign = create_page(&app, &owner_elsewhere, &uniq("foreign")).await;
    let mixed = json!({
        "nodes": [leaf(&local), leaf(&foreign)]
    });
    let (status, content_type, problem) = put_toc(&app, &member, &mixed, &uniq("idem")).await;
    assert_problem(
        status,
        content_type.as_deref(),
        &problem,
        "page_not_in_space",
    );
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(read_toc(&app, &member).await["nodes"], kept["nodes"]);
    assert_eq!(stored_tree(&member.space_id).await, before);
}
