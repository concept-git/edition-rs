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
    assert!(body["code"].as_str().is_some_and(|code| code.is_ascii()));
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

fn space_uri(member: &Member, suffix: &str) -> String {
    format!(
        "/tenants/{}/spaces/{}/{}",
        member.tenant_id, member.space_id, suffix
    )
}

async fn create_page(app: &Router, member: &Member, path: &str, body: &str) -> Value {
    let (status, content_type, page) = send(
        app,
        "POST",
        &space_uri(member, "pages"),
        Some(&json!({ "path": path, "format": "html", "body": body })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{page}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(page["tenant_id"], member.tenant_id);
    assert_eq!(page["space_id"], member.space_id);
    assert_eq!(page["revision"], 1);
    assert_eq!(page["body"], body);
    page
}

async fn create_tag(app: &Router, member: &Member, name: &str) -> Value {
    let (status, content_type, tag) = send(
        app,
        "POST",
        &space_uri(member, "tags"),
        Some(&json!({ "name": name })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{tag}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(tag["tenant_id"], member.tenant_id);
    assert_eq!(tag["space_id"], member.space_id);
    assert_eq!(tag["name"], name);
    assert_uuid_v7(tag["tag_id"].as_str().unwrap());
    tag
}

async fn create_collection(
    app: &Router,
    member: &Member,
    name: &str,
    parent_id: Option<&str>,
) -> Value {
    let parent = match parent_id {
        Some(parent_id) => Value::String(parent_id.to_string()),
        None => Value::Null,
    };
    let (status, content_type, collection) = send(
        app,
        "POST",
        &space_uri(member, "collections"),
        Some(&json!({ "name": name, "parent_id": parent })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{collection}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(collection["tenant_id"], member.tenant_id);
    assert_eq!(collection["space_id"], member.space_id);
    assert_eq!(collection["name"], name);
    assert_eq!(collection["parent_id"], parent);
    assert_uuid_v7(collection["collection_id"].as_str().unwrap());
    collection
}

#[tokio::test]
async fn granted_member_can_tag_a_page_and_take_it_off() {
    let dir = workspace();
    let app = service(&dir).await;
    let member = granted_member(&app).await;
    let page = create_page(&app, &member, &uniq("guide"), "<p>one</p>").await;
    let page_id = page["page_id"].as_str().unwrap();
    let tag = create_tag(&app, &member, "review").await;
    let tag_id = tag["tag_id"].as_str().unwrap();
    assert_eq!(tag["tenant_id"], page["tenant_id"]);

    let (status, content_type, attached) = send(
        &app,
        "POST",
        &space_uri(&member, &format!("pages/{page_id}/tags")),
        Some(&json!({ "tag_id": tag_id })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{attached}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(attached["page_id"], page_id);
    assert_eq!(attached["tag_id"], tag_id);
    assert_eq!(attached["name"], "review");

    let (status, _, listed) = send(
        &app,
        "GET",
        &space_uri(&member, &format!("pages/{page_id}/tags")),
        None,
        None,
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(listed["tags"].as_array().map(Vec::len), Some(1));
    assert_eq!(listed["tags"][0]["tag_id"], tag_id);
    assert_eq!(listed["tags"][0]["name"], "review");
    assert_eq!(
        scalar(
            "SELECT count(*) FROM authoring.page_tags WHERE page_id = $1::uuid",
            page_id,
        )
        .await,
        1
    );

    let (status, content_type, removed) = send(
        &app,
        "DELETE",
        &space_uri(&member, &format!("pages/{page_id}/tags/{tag_id}")),
        None,
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{removed}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(removed["page_id"], page_id);
    assert_eq!(removed["tag_id"], tag_id);
    assert_eq!(removed["attached"], false);

    let (status, _, listed) = send(
        &app,
        "GET",
        &space_uri(&member, &format!("pages/{page_id}/tags")),
        None,
        None,
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(listed["tags"].as_array().map(Vec::len), Some(0));
    assert_eq!(
        scalar(
            "SELECT count(*) FROM authoring.page_tags WHERE page_id = $1::uuid",
            page_id,
        )
        .await,
        0
    );
    assert_eq!(
        scalar(
            "SELECT revision FROM authoring.pages WHERE page_id = $1::uuid",
            page_id,
        )
        .await,
        1
    );
}

#[tokio::test]
async fn granted_member_can_put_a_page_in_a_collection_and_read_it_back() {
    let dir = workspace();
    let app = service(&dir).await;
    let member = granted_member(&app).await;
    let page = create_page(&app, &member, &uniq("guide"), "<p>member</p>").await;
    let page_id = page["page_id"].as_str().unwrap();
    let collection = create_collection(&app, &member, "Guides", None).await;
    assert_eq!(collection["depth"], 1);
    assert_eq!(collection["pages"].as_array().map(Vec::len), Some(0));
    let collection_id = collection["collection_id"].as_str().unwrap();

    let (status, content_type, member_body) = send(
        &app,
        "POST",
        &space_uri(&member, &format!("collections/{collection_id}/pages")),
        Some(&json!({ "page_id": page_id })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{member_body}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(member_body["collection_id"], collection_id);
    assert_eq!(member_body["page_id"], page_id);
    assert_uuid_v7(member_body["node_id"].as_str().unwrap());

    let (status, _, read) = send(
        &app,
        "GET",
        &space_uri(&member, &format!("collections/{collection_id}")),
        None,
        None,
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{read}");
    assert_eq!(read["collection_id"], collection_id);
    assert_eq!(read["name"], "Guides");
    assert_eq!(read["depth"], 1);
    assert_eq!(read["parent_id"], Value::Null);
    assert_eq!(read["tenant_id"], page["tenant_id"]);
    assert_eq!(read["pages"].as_array().map(Vec::len), Some(1));
    assert_eq!(read["pages"][0]["page_id"], page_id);
    assert_eq!(read["pages"][0]["node_id"], member_body["node_id"]);
}

#[tokio::test]
async fn collection_depth_three_is_accepted_and_four_leaves_it_unchanged() {
    let dir = workspace();
    let app = service(&dir).await;
    let member = granted_member(&app).await;
    let page = create_page(&app, &member, &uniq("guide"), "<p>nested</p>").await;
    let page_id = page["page_id"].as_str().unwrap();

    let root = create_collection(&app, &member, "Root", None).await;
    assert_eq!(root["depth"], 1);
    let second = create_collection(
        &app,
        &member,
        "Second",
        Some(root["collection_id"].as_str().unwrap()),
    )
    .await;
    assert_eq!(second["depth"], 2);
    let third = create_collection(
        &app,
        &member,
        "Third",
        Some(second["collection_id"].as_str().unwrap()),
    )
    .await;
    assert_eq!(third["depth"], 3);
    let third_id = third["collection_id"].as_str().unwrap();

    let (status, _, added) = send(
        &app,
        "POST",
        &space_uri(&member, &format!("collections/{third_id}/pages")),
        Some(&json!({ "page_id": page_id })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{added}");

    let (status, _, before) = send(
        &app,
        "GET",
        &space_uri(&member, &format!("collections/{third_id}")),
        None,
        None,
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{before}");
    assert_eq!(before["depth"], 3);
    assert_eq!(before["name"], "Third");
    assert_eq!(before["parent_id"], second["collection_id"]);
    assert_eq!(before["pages"].as_array().map(Vec::len), Some(1));

    let (status, content_type, rejected) = send(
        &app,
        "POST",
        &space_uri(&member, "collections"),
        Some(&json!({
            "name": "Fourth",
            "parent_id": third_id,
        })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{rejected}");
    assert_problem(
        status,
        content_type.as_deref(),
        &rejected,
        "collection_too_deep",
    );

    let (status, _, after) = send(
        &app,
        "GET",
        &space_uri(&member, &format!("collections/{third_id}")),
        None,
        None,
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{after}");
    assert_eq!(after, before);
    assert_eq!(
        scalar(
            "SELECT count(*) FROM authoring.collections WHERE parent_id = $1::uuid",
            third_id,
        )
        .await,
        0
    );
    assert_eq!(
        text(
            "SELECT name || ':' || depth::text FROM authoring.collections WHERE collection_id = $1::uuid",
            third_id,
        )
        .await,
        "Third:3"
    );
}

#[tokio::test]
async fn member_without_the_space_grant_cannot_change_tags_or_collections() {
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
    let page = create_page(&app, &owner_member, &uniq("guide"), "<p>kept</p>").await;
    let page_id = page["page_id"].as_str().unwrap();
    let tag = create_tag(&app, &owner_member, "kept").await;
    let tag_id = tag["tag_id"].as_str().unwrap();
    let (status, _, attached) = send(
        &app,
        "POST",
        &space_uri(&owner_member, &format!("pages/{page_id}/tags")),
        Some(&json!({ "tag_id": tag_id })),
        Some(&uniq("idem")),
        Some(&owner_member.token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{attached}");
    let collection = create_collection(&app, &owner_member, "Kept", None).await;
    let collection_id = collection["collection_id"].as_str().unwrap();
    let (status, _, added) = send(
        &app,
        "POST",
        &space_uri(&owner_member, &format!("collections/{collection_id}/pages")),
        Some(&json!({ "page_id": page_id })),
        Some(&uniq("idem")),
        Some(&owner_member.token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{added}");

    let outsider = add_member(&app, &owner).await;
    let token = login(
        &app,
        &tenant_id,
        outsider["email"].as_str().unwrap(),
        "member-secret",
    )
    .await;
    let outsider = Member {
        tenant_id,
        space_id,
        token,
    };

    let tags_before = scalar(
        "SELECT count(*) FROM authoring.tags WHERE space_id = $1::uuid",
        &owner_member.space_id,
    )
    .await;
    let links_before = scalar(
        "SELECT count(*) FROM authoring.page_tags WHERE page_id = $1::uuid",
        page_id,
    )
    .await;
    let collections_before = scalar(
        "SELECT count(*) FROM authoring.collections WHERE space_id = $1::uuid",
        &owner_member.space_id,
    )
    .await;
    let nodes_before = scalar(
        "SELECT count(*) FROM authoring.collection_nodes WHERE collection_id = $1::uuid",
        collection_id,
    )
    .await;

    let attempts = [
        (
            "POST",
            space_uri(&outsider, "tags"),
            Some(json!({ "name": "smuggled" })),
        ),
        (
            "POST",
            space_uri(&outsider, &format!("pages/{page_id}/tags")),
            Some(json!({ "tag_id": tag_id })),
        ),
        (
            "DELETE",
            space_uri(&outsider, &format!("pages/{page_id}/tags/{tag_id}")),
            None,
        ),
        (
            "POST",
            space_uri(&outsider, "collections"),
            Some(json!({ "name": "Smuggled", "parent_id": null })),
        ),
        (
            "POST",
            space_uri(&outsider, &format!("collections/{collection_id}/pages")),
            Some(json!({ "page_id": page_id })),
        ),
    ];
    for (method, uri, body) in attempts {
        let (status, content_type, problem) = send(
            &app,
            method,
            &uri,
            body.as_ref(),
            Some(&uniq("idem")),
            Some(&outsider.token),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri} {problem}");
        assert_problem(status, content_type.as_deref(), &problem, "forbidden");
    }

    assert_eq!(
        scalar(
            "SELECT count(*) FROM authoring.tags WHERE space_id = $1::uuid",
            &owner_member.space_id,
        )
        .await,
        tags_before
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM authoring.page_tags WHERE page_id = $1::uuid",
            page_id,
        )
        .await,
        links_before
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM authoring.collections WHERE space_id = $1::uuid",
            &owner_member.space_id,
        )
        .await,
        collections_before
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM authoring.collection_nodes WHERE collection_id = $1::uuid",
            collection_id,
        )
        .await,
        nodes_before
    );
    let (status, _, listed) = send(
        &app,
        "GET",
        &space_uri(&owner_member, &format!("pages/{page_id}/tags")),
        None,
        None,
        Some(&owner_member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(listed["tags"][0]["name"], "kept");
}

#[tokio::test]
async fn tags_and_collections_do_not_change_the_page_revision_conflict() {
    let dir = workspace();
    let app = service(&dir).await;
    let member = granted_member(&app).await;
    let created = create_page(&app, &member, &uniq("guide"), "<p>one</p>").await;
    let page_id = created["page_id"].as_str().unwrap();
    let (status, _, saved) = send(
        &app,
        "PUT",
        &space_uri(&member, &format!("pages/{page_id}")),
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
    assert_eq!(saved["revision"], 2);

    let tag = create_tag(&app, &member, "shipped").await;
    let tag_id = tag["tag_id"].as_str().unwrap();
    let (status, _, attached) = send(
        &app,
        "POST",
        &space_uri(&member, &format!("pages/{page_id}/tags")),
        Some(&json!({ "tag_id": tag_id })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{attached}");
    let collection = create_collection(&app, &member, "Release", None).await;
    let collection_id = collection["collection_id"].as_str().unwrap();
    let (status, _, added) = send(
        &app,
        "POST",
        &space_uri(&member, &format!("collections/{collection_id}/pages")),
        Some(&json!({ "page_id": page_id })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{added}");

    let (status, _, current) = send(
        &app,
        "GET",
        &space_uri(&member, &format!("pages/{page_id}")),
        None,
        None,
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{current}");
    assert_eq!(current["revision"], 2);
    assert_eq!(current["body"], "<p>theirs</p>");

    let (status, content_type, conflict) = send(
        &app,
        "PUT",
        &space_uri(&member, &format!("pages/{page_id}")),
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

    let (status, _, listed) = send(
        &app,
        "GET",
        &space_uri(&member, &format!("pages/{page_id}/tags")),
        None,
        None,
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(listed["tags"][0]["tag_id"], tag_id);
    let (status, _, read) = send(
        &app,
        "GET",
        &space_uri(&member, &format!("collections/{collection_id}")),
        None,
        None,
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{read}");
    assert_eq!(read["pages"][0]["page_id"], page_id);
}
