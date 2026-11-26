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

fn payloads_include(dir: &std::path::Path, body: &str) -> bool {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(path) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&path) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() && std::fs::read(&path).unwrap() == body.as_bytes() {
                return true;
            }
        }
    }
    false
}

async fn scalar(sql: &str, bind: &str) -> i64 {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar(sql)
        .bind(bind)
        .fetch_one(&pool)
        .await
        .expect("count")
}

async fn scalar0(sql: &str) -> i64 {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar(sql)
        .fetch_one(&pool)
        .await
        .expect("count")
}

async fn scalar2(sql: &str, a: &str, b: &str) -> i64 {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar(sql)
        .bind(a)
        .bind(b)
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

async fn exec(sql: &str) {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query(sql).execute(&pool).await.expect("exec");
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

async fn create_space(app: &Router, owner: &Value, name: &str, kind: &str) -> Value {
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let (status, _, body) = send(
        app,
        "POST",
        &format!("/tenants/{tenant_id}/spaces"),
        Some(&json!({ "name": name, "kind": kind })),
        Some(&uniq("idem")),
        Some(owner["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["kind"], kind);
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
    owner_token: String,
}

async fn granted_member(app: &Router, kind: &str) -> Member {
    let owner = register(app, "owner").await;
    let space = create_space(app, &owner, &uniq("handbook"), kind).await;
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
        owner_token: owner["token"].as_str().unwrap().to_string(),
    }
}

fn releases_uri(member: &Member) -> String {
    format!(
        "/tenants/{}/spaces/{}/releases",
        member.tenant_id, member.space_id
    )
}

fn release_uri(member: &Member, release_id: &str) -> String {
    format!("{}/{}", releases_uri(member), release_id)
}

fn pages_uri(member: &Member) -> String {
    format!(
        "/tenants/{}/spaces/{}/pages",
        member.tenant_id, member.space_id
    )
}

fn toc_uri(member: &Member) -> String {
    format!(
        "/tenants/{}/spaces/{}/toc",
        member.tenant_id, member.space_id
    )
}

async fn create_page(app: &Router, member: &Member, path: &str, body: &str) -> Value {
    let (status, _, page) = send(
        app,
        "POST",
        &pages_uri(member),
        Some(&json!({ "path": path, "format": "markdown", "body": body })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{page}");
    page
}

async fn save_page(
    app: &Router,
    member: &Member,
    page_id: &str,
    revision: i64,
    body: &str,
) -> Value {
    let (status, _, page) = send(
        app,
        "PUT",
        &format!("{}/{}", pages_uri(member), page_id),
        Some(&json!({ "revision": revision, "format": "markdown", "body": body })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["body"], body);
    page
}

async fn put_toc(app: &Router, member: &Member, nodes: &Value) {
    let (status, _, body) = send(
        app,
        "PUT",
        &toc_uri(member),
        Some(&json!({ "nodes": nodes })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["nodes"], *nodes);
}

async fn live_toc(app: &Router, member: &Member) -> Value {
    let (status, _, body) = send(
        app,
        "GET",
        &toc_uri(member),
        None,
        None,
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

async fn list_releases(app: &Router, member: &Member) -> Value {
    let (status, content_type, body) = send(
        app,
        "GET",
        &releases_uri(member),
        None,
        None,
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    body
}

async fn read_release(app: &Router, member: &Member, release_id: &str) -> Value {
    let (status, content_type, body) = send(
        app,
        "GET",
        &release_uri(member, release_id),
        None,
        None,
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    body
}

async fn build(app: &Router, member: &Member, key: &str) -> (StatusCode, Option<String>, Value) {
    send(
        app,
        "POST",
        &releases_uri(member),
        Some(&json!({})),
        Some(key),
        Some(&member.token),
    )
    .await
}

async fn act(
    app: &Router,
    member: &Member,
    release_id: &str,
    action: &str,
) -> (StatusCode, Option<String>, Value) {
    send(
        app,
        "POST",
        &format!("{}/{action}", release_uri(member, release_id)),
        None,
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await
}

fn page_snap<'a>(release: &'a Value, page_id: &str) -> &'a Value {
    release["pages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|page| page["page_id"] == page_id)
        .unwrap_or_else(|| panic!("page {page_id} missing from {release}"))
}

fn release_count(body: &Value) -> usize {
    body["releases"].as_array().expect("releases").len()
}

fn assert_release_shape(release: &Value, member: &Member, current: bool) {
    assert_eq!(release["tenant_id"], member.tenant_id);
    assert_eq!(release["space_id"], member.space_id);
    assert_eq!(release["current"], current);
    assert!(release["sequence"].as_i64().unwrap() >= 1);
    assert_uuid_v7(release["release_id"].as_str().unwrap());
    assert!(release["pages"].is_array());
    assert!(release["toc"].is_array());
    assert!(release.get("body").is_none());
}

fn assert_no_body_field(release: &Value) {
    for page in release["pages"].as_array().unwrap() {
        assert!(page.get("body").is_none(), "{page}");
        let hash = page["content_hash"].as_str().unwrap();
        assert_eq!(hash.len(), 64, "{hash}");
        assert!(
            hash.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
    }
}

async fn current_id(space_id: &str) -> Option<String> {
    maybe_text(
        "SELECT release_id::text FROM release.current_releases WHERE space_id = $1::uuid",
        space_id,
    )
    .await
}

async fn release_rows(space_id: &str) -> i64 {
    scalar(
        "SELECT count(*) FROM release.releases WHERE space_id = $1::uuid",
        space_id,
    )
    .await
}

#[tokio::test]
async fn build_copies_committed_pages_and_toc_and_later_edits_stay_outside_it() {
    let dir = workspace();
    let app = service(&dir).await;
    let member = granted_member(&app, "authored").await;
    let (status, content_type, problem) = send(
        &app,
        "POST",
        &releases_uri(&member),
        Some(&json!({})),
        Some(&uniq("idem")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "unauthenticated");

    let stranger = add_member(
        &app,
        &json!({
            "tenant_id": member.tenant_id,
            "token": member.owner_token,
        }),
    )
    .await;
    let stranger_token = login(
        &app,
        &member.tenant_id,
        stranger["email"].as_str().unwrap(),
        "member-secret",
    )
    .await;
    let (status, content_type, problem) = send(
        &app,
        "POST",
        &releases_uri(&member),
        Some(&json!({})),
        Some(&uniq("idem")),
        Some(&stranger_token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "forbidden");

    let first_body = "snapshot-alpha";
    let second_body = "snapshot-beta";
    let alpha = create_page(&app, &member, &uniq("a-page"), first_body).await;
    let beta = create_page(&app, &member, &uniq("b-page"), second_body).await;
    let alpha_id = alpha["page_id"].as_str().unwrap();
    let beta_id = beta["page_id"].as_str().unwrap();
    assert_eq!(
        list_releases(&app, &member).await["releases"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(current_id(&member.space_id).await, None);

    let original_toc = json!([
        { "page_id": alpha_id, "children": [{ "page_id": beta_id, "children": [] }] }
    ]);
    put_toc(&app, &member, &original_toc).await;
    let key = uniq("build");
    let (status, content_type, built) = build(&app, &member, &key).await;
    assert_eq!(status, StatusCode::CREATED, "{built}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_release_shape(&built, &member, false);
    assert_eq!(built["sequence"], 1);
    assert_no_body_field(&built);
    assert_eq!(built["toc"], original_toc);
    assert_eq!(
        page_snap(&built, alpha_id)["content_hash"],
        alpha["content_hash"]
    );
    assert_eq!(page_snap(&built, alpha_id)["revision"], 1);
    assert_eq!(page_snap(&built, alpha_id)["path"], alpha["path"]);
    assert_eq!(page_snap(&built, alpha_id)["format"], "markdown");
    assert_eq!(page_snap(&built, alpha_id)["trashed"], false);
    assert_eq!(
        page_snap(&built, beta_id)["content_hash"],
        sha256_hex(second_body.as_bytes())
    );
    let release_id = built["release_id"].as_str().unwrap().to_string();
    assert!(payloads_include(&dir, first_body));
    assert_eq!(
        scalar2(
            "SELECT count(*) FROM release.releases
             WHERE release_id = $1::uuid
               AND (pages::text LIKE '%' || $2 || '%' OR toc::text LIKE '%' || $2 || '%')",
            &release_id,
            first_body,
        )
        .await,
        0
    );
    assert_eq!(
        scalar0(
            "SELECT count(*) FROM pg_constraint
             WHERE contype = 'f' AND connamespace = 'release'::regnamespace",
        )
        .await,
        0
    );
    assert!(
        scalar0(
            "SELECT count(*) FROM pg_index i
             JOIN pg_class c ON c.oid = i.indrelid
             JOIN pg_namespace n ON n.oid = c.relnamespace
             JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum = ANY (i.indkey)
             WHERE n.nspname = 'release'
               AND c.relname = 'current_releases'
               AND a.attname = 'space_id'
               AND i.indisunique",
        )
        .await
            >= 1
    );

    let (again_status, _, again) = build(&app, &member, &key).await;
    assert_eq!(again_status, StatusCode::CREATED, "{again}");
    assert_eq!(again["release_id"], release_id);
    assert_eq!(release_rows(&member.space_id).await, 1);

    let replacement = json!([{ "page_id": beta_id, "children": [] }]);
    put_toc(&app, &member, &replacement).await;
    let (status, content_type, problem) = build(&app, &member, &key).await;
    assert_eq!(status, StatusCode::CONFLICT, "{problem}");
    assert_problem(
        status,
        content_type.as_deref(),
        &problem,
        "idempotency_fingerprint_mismatch",
    );
    let kept = read_release(&app, &member, &release_id).await;
    assert_eq!(kept["toc"], original_toc);
    assert_eq!(
        page_snap(&kept, alpha_id)["content_hash"],
        alpha["content_hash"]
    );
    assert_eq!(live_toc(&app, &member).await["nodes"], replacement);

    let saved = save_page(&app, &member, alpha_id, 1, "snapshot-alpha-edited").await;
    assert_ne!(saved["content_hash"], alpha["content_hash"]);
    let listed = list_releases(&app, &member).await;
    assert_eq!(release_count(&listed), 2);
    let original = listed["releases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|release| release["release_id"] == release_id)
        .unwrap();
    assert_eq!(original["current"], false);
    assert_eq!(original["toc"], original_toc);
    assert_eq!(
        page_snap(original, alpha_id)["content_hash"],
        alpha["content_hash"]
    );
    assert_eq!(page_snap(original, alpha_id)["revision"], 1);
    let current = listed["releases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|release| release["current"] == true)
        .unwrap();
    assert_eq!(
        page_snap(current, alpha_id)["content_hash"],
        saved["content_hash"]
    );
    assert_eq!(current["toc"], replacement);
    assert_eq!(
        current_id(&member.space_id).await.as_deref(),
        current["release_id"].as_str()
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM release.current_releases WHERE space_id = $1::uuid",
            &member.space_id,
        )
        .await,
        1
    );
}

#[tokio::test]
async fn promote_is_the_only_current_pointer_and_rollback_returns_to_an_older_release() {
    let dir = workspace();
    let app = service(&dir).await;
    let member = granted_member(&app, "authored").await;
    let page = create_page(&app, &member, &uniq("guide"), "first copy").await;
    let missing = "018f5a3e-7c2a-7b1e-8f4a-9b0c1d2e3f40";
    let (status, content_type, problem) = act(&app, &member, missing, "promote").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "not_found");
    assert_eq!(current_id(&member.space_id).await, None);
    assert_eq!(release_rows(&member.space_id).await, 0);

    let (status, _, first) = build(&app, &member, &uniq("build")).await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    let first_id = first["release_id"].as_str().unwrap().to_string();
    assert_eq!(current_id(&member.space_id).await, None);

    let (status, _, promoted) = act(&app, &member, &first_id, "promote").await;
    assert_eq!(status, StatusCode::OK, "{promoted}");
    assert_eq!(promoted["release_id"], first_id);
    assert_eq!(promoted["current"], true);
    assert_eq!(
        page_snap(&promoted, page["page_id"].as_str().unwrap())["content_hash"],
        page["content_hash"]
    );
    assert_eq!(
        current_id(&member.space_id).await.as_deref(),
        Some(first_id.as_str())
    );

    let (status, _, second) = build(&app, &member, &uniq("build")).await;
    assert_eq!(status, StatusCode::CREATED, "{second}");
    let second_id = second["release_id"].as_str().unwrap().to_string();
    assert_eq!(second["current"], false);
    assert_eq!(
        current_id(&member.space_id).await.as_deref(),
        Some(first_id.as_str())
    );

    let (status, _, current) = act(&app, &member, &second_id, "promote").await;
    assert_eq!(status, StatusCode::OK, "{current}");
    assert_eq!(current["current"], true);
    assert_eq!(
        current_id(&member.space_id).await.as_deref(),
        Some(second_id.as_str())
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM release.current_releases WHERE space_id = $1::uuid",
            &member.space_id,
        )
        .await,
        1
    );
    let first_after = read_release(&app, &member, &first_id).await;
    assert_eq!(first_after["current"], false);
    assert_eq!(
        page_snap(&first_after, page["page_id"].as_str().unwrap())["content_hash"],
        page["content_hash"]
    );

    let (status, _, rolled) = act(&app, &member, &first_id, "rollback").await;
    assert_eq!(status, StatusCode::OK, "{rolled}");
    assert_eq!(rolled["release_id"], first_id);
    assert_eq!(rolled["current"], true);
    assert_eq!(
        current_id(&member.space_id).await.as_deref(),
        Some(first_id.as_str())
    );
    assert_eq!(release_rows(&member.space_id).await, 2);
    let second_after = read_release(&app, &member, &second_id).await;
    assert_eq!(second_after["current"], false);

    let (status, content_type, problem) = act(&app, &member, &second_id, "rollback").await;
    assert_eq!(status, StatusCode::CONFLICT, "{problem}");
    assert_problem(
        status,
        content_type.as_deref(),
        &problem,
        "release_not_older",
    );
    assert_eq!(
        current_id(&member.space_id).await.as_deref(),
        Some(first_id.as_str())
    );

    let (status, _, discarded) = act(&app, &member, &second_id, "discard").await;
    assert_eq!(status, StatusCode::OK, "{discarded}");
    assert_eq!(discarded["release_id"], second_id);
    assert_eq!(discarded["discarded"], true);
    assert_eq!(release_rows(&member.space_id).await, 1);
    let (status, content_type, problem) = send(
        &app,
        "GET",
        &release_uri(&member, &second_id),
        None,
        None,
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "not_found");
    let (status, content_type, problem) = act(&app, &member, &second_id, "rollback").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "not_found");

    let (status, content_type, problem) = act(&app, &member, &first_id, "discard").await;
    assert_eq!(status, StatusCode::CONFLICT, "{problem}");
    assert_problem(
        status,
        content_type.as_deref(),
        &problem,
        "release_is_current",
    );
    assert_eq!(
        current_id(&member.space_id).await.as_deref(),
        Some(first_id.as_str())
    );
    assert_eq!(
        read_release(&app, &member, &first_id).await["release_id"],
        first_id
    );
}

#[tokio::test]
async fn promoting_past_seven_drops_the_oldest_retained_release() {
    let dir = workspace();
    let app = service(&dir).await;
    let member = granted_member(&app, "authored").await;
    create_page(&app, &member, &uniq("guide"), "kept body").await;
    let mut ids = Vec::new();
    for _ in 0..7 {
        let (status, _, built) = build(&app, &member, &uniq("build")).await;
        assert_eq!(status, StatusCode::CREATED, "{built}");
        let id = built["release_id"].as_str().unwrap().to_string();
        let (status, _, promoted) = act(&app, &member, &id, "promote").await;
        assert_eq!(status, StatusCode::OK, "{promoted}");
        ids.push(id);
    }
    assert_eq!(release_count(&list_releases(&app, &member).await), 7);
    assert_eq!(
        read_release(&app, &member, &ids[0]).await["release_id"],
        ids[0]
    );

    let (status, _, eighth) = build(&app, &member, &uniq("build")).await;
    assert_eq!(status, StatusCode::CREATED, "{eighth}");
    let eighth_id = eighth["release_id"].as_str().unwrap().to_string();
    assert_eq!(release_count(&list_releases(&app, &member).await), 8);
    assert_eq!(
        current_id(&member.space_id).await.as_deref(),
        Some(ids[6].as_str())
    );

    let (status, _, promoted) = act(&app, &member, &eighth_id, "promote").await;
    assert_eq!(status, StatusCode::OK, "{promoted}");
    assert_eq!(promoted["current"], true);
    let listed = list_releases(&app, &member).await;
    assert_eq!(release_count(&listed), 7);
    assert_eq!(release_rows(&member.space_id).await, 7);
    assert_eq!(
        current_id(&member.space_id).await.as_deref(),
        Some(eighth_id.as_str())
    );
    let (status, content_type, problem) = send(
        &app,
        "GET",
        &release_uri(&member, &ids[0]),
        None,
        None,
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "not_found");
    assert_eq!(read_release(&app, &member, &ids[1]).await["current"], false);
    let (status, _, rolled) = act(&app, &member, &ids[1], "rollback").await;
    assert_eq!(status, StatusCode::OK, "{rolled}");
    assert_eq!(
        current_id(&member.space_id).await.as_deref(),
        Some(ids[1].as_str())
    );
    assert_eq!(release_rows(&member.space_id).await, 7);
}

#[tokio::test]
async fn changing_a_built_release_is_rejected() {
    let dir = workspace();
    let app = service(&dir).await;
    let member = granted_member(&app, "authored").await;
    let page = create_page(&app, &member, &uniq("guide"), "original body").await;
    let (status, _, built) = build(&app, &member, &uniq("build")).await;
    assert_eq!(status, StatusCode::CREATED, "{built}");
    let release_id = built["release_id"].as_str().unwrap();
    let page_id = page["page_id"].as_str().unwrap();
    let (status, content_type, problem) = send(
        &app,
        "PUT",
        &release_uri(&member, release_id),
        Some(&json!({
            "pages": [{
                "page_id": page_id,
                "path": "rewritten",
                "format": "text",
                "revision": 9,
                "content_hash": sha256_hex(b"other-body"),
                "trashed": false
            }],
            "toc": []
        })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{problem}");
    assert_problem(
        status,
        content_type.as_deref(),
        &problem,
        "release_immutable",
    );
    assert!(!problem.to_string().contains("rewritten"));
    let kept = read_release(&app, &member, release_id).await;
    assert_eq!(
        page_snap(&kept, page_id)["content_hash"],
        page["content_hash"]
    );
    assert_eq!(page_snap(&kept, page_id)["path"], page["path"]);
    assert_eq!(page_snap(&kept, page_id)["revision"], 1);
    assert_eq!(kept["toc"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn failed_build_or_promote_leaves_the_pointer_and_the_saved_page() {
    let dir = workspace();
    let app = service(&dir).await;
    let member = granted_member(&app, "authored").await;
    let original = "pointer-stays";
    let page = create_page(&app, &member, &uniq("guide"), original).await;
    let page_id = page["page_id"].as_str().unwrap().to_string();
    let original_hash = page["content_hash"].as_str().unwrap().to_string();

    let build_fn = uniq("fail_build").replace('-', "_");
    exec(&format!(
        "CREATE FUNCTION release.{build_fn}()
         RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
           IF NEW.pages::text LIKE '%{original_hash}%' THEN
             RAISE EXCEPTION 'forced release build failure';
           END IF;
           RETURN NEW;
         END;
         $$"
    ))
    .await;
    exec(&format!(
        "CREATE TRIGGER {build_fn}
         BEFORE INSERT ON release.releases
         FOR EACH ROW EXECUTE FUNCTION release.{build_fn}()"
    ))
    .await;
    let (status, content_type, problem) = build(&app, &member, &uniq("build")).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "database_error");
    assert!(!problem.to_string().contains("forced release"));
    assert_eq!(release_rows(&member.space_id).await, 0);
    assert_eq!(current_id(&member.space_id).await, None);
    assert_eq!(
        scalar2(
            "SELECT count(*) FROM authoring.pages WHERE page_id = $1::uuid AND content_hash = $2",
            &page_id,
            &original_hash,
        )
        .await,
        1
    );
    exec(&format!(
        "DROP TRIGGER IF EXISTS {build_fn} ON release.releases"
    ))
    .await;
    exec(&format!("DROP FUNCTION IF EXISTS release.{build_fn}()")).await;

    let (status, _, built) = build(&app, &member, &uniq("build")).await;
    assert_eq!(status, StatusCode::CREATED, "{built}");
    let release_id = built["release_id"].as_str().unwrap().to_string();
    let (status, _, promoted) = act(&app, &member, &release_id, "promote").await;
    assert_eq!(status, StatusCode::OK, "{promoted}");

    let (status, _, second) = build(&app, &member, &uniq("build")).await;
    assert_eq!(status, StatusCode::CREATED, "{second}");
    let second_id = second["release_id"].as_str().unwrap().to_string();
    let pointer_fn = uniq("fail_pointer").replace('-', "_");
    exec(&format!(
        "CREATE FUNCTION release.{pointer_fn}()
         RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
           IF NEW.release_id = '{second_id}'::uuid THEN
             RAISE EXCEPTION 'forced release pointer failure';
           END IF;
           RETURN NEW;
         END;
         $$"
    ))
    .await;
    exec(&format!(
        "CREATE TRIGGER {pointer_fn}
         BEFORE INSERT OR UPDATE ON release.current_releases
         FOR EACH ROW EXECUTE FUNCTION release.{pointer_fn}()"
    ))
    .await;
    let (status, content_type, problem) = act(&app, &member, &second_id, "promote").await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "database_error");
    assert!(!problem.to_string().contains("forced release"));
    assert_eq!(
        current_id(&member.space_id).await.as_deref(),
        Some(release_id.as_str())
    );
    assert_eq!(
        read_release(&app, &member, &second_id).await["current"],
        false
    );
    exec(&format!(
        "DROP TRIGGER IF EXISTS {pointer_fn} ON release.current_releases"
    ))
    .await;
    exec(&format!("DROP FUNCTION IF EXISTS release.{pointer_fn}()")).await;

    let edited = "pointer-stays-edited";
    let edited_hash = sha256_hex(edited.as_bytes());
    let save_fn = uniq("fail_auto").replace('-', "_");
    exec(&format!(
        "CREATE FUNCTION release.{save_fn}()
         RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
           IF NEW.pages::text LIKE '%{edited_hash}%' THEN
             RAISE EXCEPTION 'forced release promote failure';
           END IF;
           RETURN NEW;
         END;
         $$"
    ))
    .await;
    exec(&format!(
        "CREATE TRIGGER {save_fn}
         BEFORE INSERT ON release.releases
         FOR EACH ROW EXECUTE FUNCTION release.{save_fn}()"
    ))
    .await;
    let (status, _, saved) = send(
        &app,
        "PUT",
        &format!("{}/{}", pages_uri(&member), page_id),
        Some(&json!({ "revision": 1, "format": "markdown", "body": edited })),
        Some(&uniq("idem")),
        Some(&member.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["body"], edited);
    assert_eq!(saved["content_hash"], edited_hash);
    assert_eq!(saved["revision"], 2);
    assert_eq!(
        scalar2(
            "SELECT count(*) FROM authoring.pages WHERE page_id = $1::uuid AND content_hash = $2",
            &page_id,
            &edited_hash,
        )
        .await,
        1
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM authoring.revisions WHERE page_id = $1::uuid",
            &page_id,
        )
        .await,
        2
    );
    assert_eq!(
        current_id(&member.space_id).await.as_deref(),
        Some(release_id.as_str())
    );
    assert_eq!(
        scalar2(
            "SELECT count(*) FROM release.releases WHERE space_id = $1::uuid AND pages::text LIKE '%' || $2 || '%'",
            &member.space_id,
            &edited_hash,
        )
        .await,
        0
    );
    assert_eq!(
        page_snap(&read_release(&app, &member, &release_id).await, &page_id)["content_hash"],
        original_hash
    );
    assert!(payloads_include(&dir, edited));
    exec(&format!(
        "DROP TRIGGER IF EXISTS {save_fn} ON release.releases"
    ))
    .await;
    exec(&format!("DROP FUNCTION IF EXISTS release.{save_fn}()")).await;
}

#[tokio::test]
async fn authored_save_promotes_and_synced_save_does_not() {
    let dir = workspace();
    let app = service(&dir).await;
    let authored = granted_member(&app, "authored").await;
    let page = create_page(&app, &authored, &uniq("guide"), "draft").await;
    assert_eq!(release_rows(&authored.space_id).await, 0);
    let key = uniq("save");
    let (status, _, saved) = send(
        &app,
        "PUT",
        &format!(
            "{}/{}",
            pages_uri(&authored),
            page["page_id"].as_str().unwrap()
        ),
        Some(&json!({ "revision": 1, "format": "markdown", "body": "published draft" })),
        Some(&key),
        Some(&authored.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let listed = list_releases(&app, &authored).await;
    assert_eq!(release_count(&listed), 1);
    assert_eq!(listed["releases"][0]["current"], true);
    assert_eq!(
        page_snap(&listed["releases"][0], page["page_id"].as_str().unwrap())["content_hash"],
        saved["content_hash"]
    );
    let (status, _, replay) = send(
        &app,
        "PUT",
        &format!(
            "{}/{}",
            pages_uri(&authored),
            page["page_id"].as_str().unwrap()
        ),
        Some(&json!({ "revision": 1, "format": "markdown", "body": "published draft" })),
        Some(&key),
        Some(&authored.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{replay}");
    assert_eq!(replay["revision"], saved["revision"]);
    assert_eq!(release_rows(&authored.space_id).await, 1);

    let synced = granted_member(&app, "synced").await;
    let synced_page = create_page(&app, &synced, &uniq("guide"), "bundle source").await;
    let saved_synced = save_page(
        &app,
        &synced,
        synced_page["page_id"].as_str().unwrap(),
        1,
        "bundle source edited",
    )
    .await;
    assert_eq!(saved_synced["revision"], 2);
    assert_eq!(
        list_releases(&app, &synced).await["releases"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(release_rows(&synced.space_id).await, 0);
    assert_eq!(current_id(&synced.space_id).await, None);
    let (status, _, built) = build(&app, &synced, &uniq("build")).await;
    assert_eq!(status, StatusCode::CREATED, "{built}");
    assert_eq!(built["current"], false);
    assert_eq!(current_id(&synced.space_id).await, None);
    let (status, _, promoted) = act(
        &app,
        &synced,
        built["release_id"].as_str().unwrap(),
        "promote",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{promoted}");
    assert_eq!(promoted["current"], true);
    assert_eq!(
        current_id(&synced.space_id).await.as_deref(),
        built["release_id"].as_str()
    );
}

#[tokio::test]
async fn frozen_tenant_cannot_build_a_release() {
    let dir = workspace();
    let app = service(&dir).await;
    let member = granted_member(&app, "authored").await;
    create_page(&app, &member, &uniq("guide"), "frozen body").await;
    let (status, _, frozen) = send(
        &app,
        "POST",
        &format!("/tenants/{}/freeze", member.tenant_id),
        None,
        Some(&uniq("idem")),
        Some(&member.owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{frozen}");
    let (status, content_type, problem) = build(&app, &member, &uniq("build")).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "tenant_frozen");
    assert_eq!(release_rows(&member.space_id).await, 0);
}
