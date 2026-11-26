use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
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

fn object_with_hash(dir: &Path, hash: &str) -> Vec<u8> {
    let direct = dir.join(hash);
    if direct.is_file() {
        return std::fs::read(direct).unwrap();
    }
    let mut stack = vec![dir.to_path_buf()];
    while let Some(path) = stack.pop() {
        for entry in std::fs::read_dir(&path).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            if sha256_hex(&bytes) == hash {
                return bytes;
            }
        }
    }
    panic!("object {hash} is not in {}", dir.display());
}

async fn scalar(sql: &str, bind: &str) -> i64 {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar(sql)
        .bind(bind)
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

struct Space {
    tenant_id: String,
    space_id: String,
    token: String,
}

async fn owned_space(app: &Router, owner: &Value, kind: &str) -> Space {
    let space = create_space(app, owner, &uniq("handbook"), kind).await;
    Space {
        tenant_id: owner["tenant_id"].as_str().unwrap().to_string(),
        space_id: space["space_id"].as_str().unwrap().to_string(),
        token: owner["token"].as_str().unwrap().to_string(),
    }
}

fn pages_uri(space: &Space) -> String {
    format!(
        "/tenants/{}/spaces/{}/pages",
        space.tenant_id, space.space_id
    )
}

fn toc_uri(space: &Space) -> String {
    format!("/tenants/{}/spaces/{}/toc", space.tenant_id, space.space_id)
}

fn imports_uri(space: &Space) -> String {
    format!(
        "/tenants/{}/spaces/{}/imports",
        space.tenant_id, space.space_id
    )
}

fn exports_uri(space: &Space) -> String {
    format!(
        "/tenants/{}/spaces/{}/exports",
        space.tenant_id, space.space_id
    )
}

fn releases_uri(space: &Space) -> String {
    format!(
        "/tenants/{}/spaces/{}/releases",
        space.tenant_id, space.space_id
    )
}

async fn create_page(app: &Router, space: &Space, path: &str, format: &str, body: &str) -> Value {
    let (status, _, page) = send(
        app,
        "POST",
        &pages_uri(space),
        Some(&json!({ "path": path, "format": format, "body": body })),
        Some(&uniq("idem")),
        Some(&space.token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{page}");
    assert_eq!(page["body"], body);
    assert_eq!(page["content_hash"], sha256_hex(body.as_bytes()));
    page
}

async fn put_toc(app: &Router, space: &Space, nodes: &Value) {
    let (status, _, body) = send(
        app,
        "PUT",
        &toc_uri(space),
        Some(&json!({ "nodes": nodes })),
        Some(&uniq("idem")),
        Some(&space.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

async fn read_release(app: &Router, space: &Space, release_id: &str) -> Value {
    let (status, content_type, body) = send(
        app,
        "GET",
        &format!("{}/{release_id}", releases_uri(space)),
        None,
        None,
        Some(&space.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    body
}

async fn promote(app: &Router, space: &Space, release_id: &str) -> Value {
    let (status, _, body) = send(
        app,
        "POST",
        &format!("{}/{release_id}/promote", releases_uri(space)),
        None,
        Some(&uniq("idem")),
        Some(&space.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

async fn release_rows(space_id: &str) -> i64 {
    scalar(
        "SELECT count(*) FROM release.releases WHERE space_id = $1::uuid",
        space_id,
    )
    .await
}

async fn current_id(space_id: &str) -> Option<String> {
    maybe_text(
        "SELECT release_id::text FROM release.current_releases WHERE space_id = $1::uuid",
        space_id,
    )
    .await
}

async fn job_rows(table: &str, space_id: &str) -> i64 {
    scalar(
        &format!("SELECT count(*) FROM release.{table} WHERE space_id = $1::uuid"),
        space_id,
    )
    .await
}

fn leaf(page_id: &str) -> Value {
    json!({ "page_id": page_id, "children": [] })
}

fn entry_map(manifest: &Value) -> BTreeMap<String, Value> {
    manifest["entries"]
        .as_array()
        .unwrap_or_else(|| panic!("manifest entries missing from {manifest}"))
        .iter()
        .map(|entry| {
            assert!(entry.get("body").is_none(), "{entry}");
            assert!(entry.get("page_id").is_none(), "{entry}");
            let path = entry["path"].as_str().unwrap().to_string();
            let format = entry["format"].as_str().unwrap();
            assert!(matches!(format, "markdown" | "html" | "text"), "{entry}");
            let hash = entry["content_hash"].as_str().unwrap();
            assert_eq!(hash.len(), 64, "{entry}");
            assert!(
                hash.chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
                "{entry}"
            );
            assert!(
                entry["toc_position"].is_null() || entry["toc_position"].is_array(),
                "{entry}"
            );
            (
                path,
                json!({
                    "format": entry["format"],
                    "content_hash": entry["content_hash"],
                    "toc_position": entry["toc_position"],
                }),
            )
        })
        .collect()
}

fn toc_paths(release: &Value) -> Value {
    let mut by_id = BTreeMap::new();
    for page in release["pages"].as_array().unwrap() {
        by_id.insert(
            page["page_id"].as_str().unwrap().to_string(),
            page["path"].as_str().unwrap().to_string(),
        );
    }
    fn walk(nodes: &Value, by_id: &BTreeMap<String, String>) -> Value {
        Value::Array(
            nodes
                .as_array()
                .unwrap()
                .iter()
                .map(|node| {
                    let id = node["page_id"].as_str().unwrap();
                    json!({
                        "path": by_id[id],
                        "children": walk(&node["children"], by_id),
                    })
                })
                .collect(),
        )
    }
    walk(&release["toc"], &by_id)
}

fn page_by_path<'a>(release: &'a Value, path: &str) -> &'a Value {
    release["pages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|page| page["path"] == path)
        .unwrap_or_else(|| panic!("path {path} missing from {release}"))
}

struct Handbook {
    pages: Vec<(&'static str, &'static str, &'static str)>,
}

fn handbook() -> Handbook {
    Handbook {
        pages: vec![
            ("guide", "markdown", "Guide body"),
            ("guide/start", "markdown", "Start body"),
            ("notes", "html", "<p>Notes</p>"),
            ("loose", "text", "Loose body"),
        ],
    }
}

async fn write_handbook(app: &Router, space: &Space) -> Vec<Value> {
    let book = handbook();
    let mut saved = Vec::new();
    for (path, format, body) in book.pages {
        saved.push(create_page(app, space, path, format, body).await);
    }
    let guide = saved[0]["page_id"].as_str().unwrap();
    let start = saved[1]["page_id"].as_str().unwrap();
    let notes = saved[2]["page_id"].as_str().unwrap();
    put_toc(
        app,
        space,
        &json!([
            json!({ "page_id": guide, "children": [leaf(start)] }),
            leaf(notes),
        ]),
    )
    .await;
    saved
}

fn manifest_from(entries: &BTreeMap<String, Value>) -> Value {
    json!({
        "entries": entries
            .iter()
            .map(|(path, entry)| {
                json!({
                    "path": path,
                    "format": entry["format"],
                    "content_hash": entry["content_hash"],
                    "toc_position": entry["toc_position"],
                })
            })
            .collect::<Vec<_>>()
    })
}

fn expected_entries(saved: &[Value]) -> BTreeMap<String, Value> {
    let positions = [
        Some(json!([0])),
        Some(json!([0, 0])),
        Some(json!([1])),
        None,
    ];
    saved
        .iter()
        .zip(positions)
        .map(|(page, position)| {
            (
                page["path"].as_str().unwrap().to_string(),
                json!({
                    "format": page["format"],
                    "content_hash": page["content_hash"],
                    "toc_position": position,
                }),
            )
        })
        .collect()
}

async fn export_space(
    app: &Router,
    space: &Space,
    key: &str,
) -> (StatusCode, Option<String>, Value) {
    send(
        app,
        "POST",
        &exports_uri(space),
        Some(&json!({})),
        Some(key),
        Some(&space.token),
    )
    .await
}

async fn import_manifest(
    app: &Router,
    space: &Space,
    manifest: &Value,
    key: &str,
) -> (StatusCode, Option<String>, Value) {
    send(
        app,
        "POST",
        &imports_uri(space),
        Some(manifest),
        Some(key),
        Some(&space.token),
    )
    .await
}

fn assert_manifest_bytes(dir: &Path, job: &Value, expected: &BTreeMap<String, Value>) {
    let hash = job["manifest_hash"].as_str().unwrap();
    assert_eq!(hash.len(), 64, "{job}");
    let stored = object_with_hash(dir, hash);
    let parsed: Value = serde_json::from_slice(&stored).expect("manifest bytes");
    assert_eq!(entry_map(&parsed), *expected);
    assert_eq!(entry_map(&job["manifest"]), *expected);
    for (path, entry) in expected {
        let body = handbook()
            .pages
            .into_iter()
            .find(|(candidate, _, _)| *candidate == path)
            .map(|(_, _, body)| body)
            .unwrap();
        let content_hash = entry["content_hash"].as_str().unwrap();
        assert_eq!(object_with_hash(dir, content_hash), body.as_bytes());
    }
}

async fn install_block(table: &str, space_id: &str) -> String {
    let name = uniq(&format!("block_{table}")).replace('-', "_");
    exec(&format!(
        "CREATE FUNCTION release.{name}()
         RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
           IF NEW.space_id = '{space_id}'::uuid AND NEW.status = 'succeeded' THEN
             RAISE EXCEPTION 'forced bundle failure';
           END IF;
           RETURN NEW;
         END;
         $$"
    ))
    .await;
    exec(&format!(
        "CREATE TRIGGER {name}
         BEFORE UPDATE ON release.{table}
         FOR EACH ROW EXECUTE FUNCTION release.{name}()"
    ))
    .await;
    name
}

async fn drop_block(table: &str, name: &str) {
    exec(&format!("DROP TRIGGER IF EXISTS {name} ON release.{table}")).await;
    exec(&format!("DROP FUNCTION IF EXISTS release.{name}()")).await;
}

#[tokio::test]
async fn authored_import_is_rejected_and_creates_no_release() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let authored = owned_space(&app, &owner, "authored").await;
    let saved = write_handbook(&app, &authored).await;
    let manifest = manifest_from(&expected_entries(&saved));
    let (status, content_type, problem) = send(
        &app,
        "POST",
        &imports_uri(&authored),
        Some(&manifest),
        Some(&uniq("idem")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "unauthenticated");

    let before = release_rows(&authored.space_id).await;
    let current_before = current_id(&authored.space_id).await;
    let (status, content_type, problem) =
        import_manifest(&app, &authored, &manifest, &uniq("import")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "import_rejected");
    assert_eq!(release_rows(&authored.space_id).await, before);
    assert_eq!(job_rows("import_jobs", &authored.space_id).await, 0);
    assert_eq!(current_id(&authored.space_id).await, current_before);
}

#[tokio::test]
async fn export_and_import_round_trip_paths_and_bodies() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let source = owned_space(&app, &owner, "synced").await;
    let saved = write_handbook(&app, &source).await;
    let expected = expected_entries(&saved);
    assert_eq!(release_rows(&source.space_id).await, 0);

    let (status, content_type, exported) = export_space(&app, &source, &uniq("export")).await;
    assert_eq!(status, StatusCode::CREATED, "{exported}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(exported["status"], "succeeded");
    assert_eq!(exported["space_id"], source.space_id);
    assert_uuid_v7(exported["export_id"].as_str().unwrap());
    assert_manifest_bytes(&dir, &exported, &expected);
    assert_eq!(release_rows(&source.space_id).await, 0);
    assert_eq!(current_id(&source.space_id).await, None);
    assert_eq!(job_rows("export_jobs", &source.space_id).await, 1);

    let destination = owned_space(&app, &owner, "synced").await;
    let (status, _, imported) =
        import_manifest(&app, &destination, &exported["manifest"], &uniq("import")).await;
    assert_eq!(status, StatusCode::CREATED, "{imported}");
    assert_eq!(imported["status"], "succeeded");
    assert_eq!(entry_map(&imported["manifest"]), expected);
    let release_id = imported["release_id"].as_str().unwrap();
    assert_uuid_v7(release_id);
    assert_eq!(release_rows(&destination.space_id).await, 1);
    assert_eq!(job_rows("import_jobs", &destination.space_id).await, 1);
    assert_eq!(current_id(&destination.space_id).await, None);

    let promoted = promote(&app, &destination, release_id).await;
    assert_eq!(promoted["current"], true);
    let release = read_release(&app, &destination, release_id).await;
    assert_eq!(release["current"], true);
    assert_eq!(
        toc_paths(&release),
        json!([
            {"path": "guide", "children": [{"path": "guide/start", "children": []}]},
            {"path": "notes", "children": []},
        ])
    );
    for (path, entry) in &expected {
        let page = page_by_path(&release, path);
        assert_eq!(page["format"], entry["format"]);
        assert_eq!(page["content_hash"], entry["content_hash"]);
        assert_eq!(page["trashed"], false);
        assert!(page.get("body").is_none(), "{page}");
        let body = handbook()
            .pages
            .into_iter()
            .find(|(candidate, _, _)| candidate == path)
            .unwrap()
            .2;
        assert_eq!(
            object_with_hash(&dir, page["content_hash"].as_str().unwrap()),
            body.as_bytes()
        );
    }
    assert_eq!(
        current_id(&destination.space_id).await.as_deref(),
        Some(release_id)
    );
}

#[tokio::test]
async fn failed_import_retry_continues_the_same_job() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let source = owned_space(&app, &owner, "synced").await;
    let saved = write_handbook(&app, &source).await;
    let (status, _, exported) = export_space(&app, &source, &uniq("export")).await;
    assert_eq!(status, StatusCode::CREATED, "{exported}");
    let destination = owned_space(&app, &owner, "synced").await;
    let block = install_block("import_jobs", &destination.space_id).await;
    let key = uniq("import");
    let (status, content_type, problem) =
        import_manifest(&app, &destination, &exported["manifest"], &key).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "database_error");
    assert!(!problem.to_string().contains("forced bundle"));
    let import_id = problem["import_id"].as_str().unwrap().to_string();
    assert_uuid_v7(&import_id);
    let release_id = problem["release_id"].as_str().unwrap().to_string();
    assert_eq!(release_rows(&destination.space_id).await, 1);
    assert_eq!(job_rows("import_jobs", &destination.space_id).await, 1);
    assert_eq!(current_id(&destination.space_id).await, None);

    let (status, _, again) = import_manifest(&app, &destination, &exported["manifest"], &key).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{again}");
    assert_eq!(again["import_id"], import_id);
    assert_eq!(again["release_id"], release_id);
    assert_eq!(job_rows("import_jobs", &destination.space_id).await, 1);
    assert_eq!(release_rows(&destination.space_id).await, 1);
    assert_eq!(current_id(&destination.space_id).await, None);

    let (status, _, job) = send(
        &app,
        "GET",
        &format!("{}/{}", imports_uri(&destination), import_id),
        None,
        None,
        Some(&destination.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{job}");
    assert_eq!(job["status"], "failed");
    assert_eq!(job["import_id"], import_id);
    assert_eq!(job["release_id"], release_id);

    drop_block("import_jobs", &block).await;
    let (status, _, retried) = send(
        &app,
        "POST",
        &format!("{}/{import_id}/retry", imports_uri(&destination)),
        None,
        Some(&uniq("retry")),
        Some(&destination.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{retried}");
    assert_eq!(retried["import_id"], import_id);
    assert_eq!(retried["status"], "succeeded");
    assert_eq!(retried["release_id"], release_id);
    assert_eq!(entry_map(&retried["manifest"]), expected_entries(&saved));
    assert_eq!(release_rows(&destination.space_id).await, 1);
    assert_eq!(job_rows("import_jobs", &destination.space_id).await, 1);
    assert_eq!(current_id(&destination.space_id).await, None);

    let promoted = promote(&app, &destination, &release_id).await;
    assert_eq!(promoted["current"], true);
    assert_eq!(
        current_id(&destination.space_id).await.as_deref(),
        Some(release_id.as_str())
    );
    let seen = read_release(&app, &destination, &release_id).await;
    assert_eq!(
        page_by_path(&seen, "guide")["content_hash"],
        saved[0]["content_hash"]
    );
    assert_eq!(page_by_path(&seen, "loose")["path"], "loose");

    let (status, _, second) = send(
        &app,
        "POST",
        &format!("{}/{import_id}/retry", imports_uri(&destination)),
        None,
        Some(&uniq("retry")),
        Some(&destination.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(second["release_id"], release_id);
    assert_eq!(release_rows(&destination.space_id).await, 1);
    assert_eq!(job_rows("import_jobs", &destination.space_id).await, 1);
    assert_eq!(
        current_id(&destination.space_id).await.as_deref(),
        Some(release_id.as_str())
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM release.current_releases WHERE space_id = $1::uuid",
            &destination.space_id,
        )
        .await,
        1
    );
    let _ = dir;
}

#[tokio::test]
async fn failed_export_retry_does_not_publish_again() {
    let dir = workspace();
    let app = service(&dir).await;
    let owner = register(&app, "owner").await;
    let space = owned_space(&app, &owner, "synced").await;
    let saved = write_handbook(&app, &space).await;
    let (status, _, built) = send(
        &app,
        "POST",
        &releases_uri(&space),
        Some(&json!({})),
        Some(&uniq("build")),
        Some(&space.token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{built}");
    let release_id = built["release_id"].as_str().unwrap().to_string();
    let promoted = promote(&app, &space, &release_id).await;
    assert_eq!(promoted["current"], true);
    assert_eq!(release_rows(&space.space_id).await, 1);

    let block = install_block("export_jobs", &space.space_id).await;
    let key = uniq("export");
    let (status, content_type, problem) = export_space(&app, &space, &key).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{problem}");
    assert_problem(status, content_type.as_deref(), &problem, "database_error");
    assert!(!problem.to_string().contains("forced bundle"));
    let export_id = problem["export_id"].as_str().unwrap().to_string();
    assert_uuid_v7(&export_id);
    assert!(problem.get("release_id").is_none() || problem["release_id"].is_null());
    assert_eq!(release_rows(&space.space_id).await, 1);
    assert_eq!(
        current_id(&space.space_id).await.as_deref(),
        Some(release_id.as_str())
    );
    assert_eq!(job_rows("export_jobs", &space.space_id).await, 1);

    let (status, _, again) = export_space(&app, &space, &key).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{again}");
    assert_eq!(again["export_id"], export_id);
    assert_eq!(job_rows("export_jobs", &space.space_id).await, 1);
    assert_eq!(release_rows(&space.space_id).await, 1);
    assert_eq!(
        current_id(&space.space_id).await.as_deref(),
        Some(release_id.as_str())
    );

    drop_block("export_jobs", &block).await;
    let (status, _, retried) = send(
        &app,
        "POST",
        &format!("{}/{export_id}/retry", exports_uri(&space)),
        None,
        Some(&uniq("retry")),
        Some(&space.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{retried}");
    assert_eq!(retried["export_id"], export_id);
    assert_eq!(retried["status"], "succeeded");
    assert_eq!(entry_map(&retried["manifest"]), expected_entries(&saved));
    assert_manifest_bytes(&dir, &retried, &expected_entries(&saved));
    assert_eq!(release_rows(&space.space_id).await, 1);
    assert_eq!(job_rows("export_jobs", &space.space_id).await, 1);
    assert_eq!(
        current_id(&space.space_id).await.as_deref(),
        Some(release_id.as_str())
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM release.current_releases WHERE space_id = $1::uuid",
            &space.space_id,
        )
        .await,
        1
    );

    let other = owned_space(&app, &owner, "synced").await;
    let (status, _, imported) =
        import_manifest(&app, &other, &retried["manifest"], &uniq("import")).await;
    assert_eq!(status, StatusCode::CREATED, "{imported}");
    let imported_id = imported["release_id"].as_str().unwrap();
    promote(&app, &other, imported_id).await;
    let release = read_release(&app, &other, imported_id).await;
    assert_eq!(page_by_path(&release, "notes")["format"], "html");
    assert_eq!(
        page_by_path(&release, "notes")["content_hash"],
        saved[2]["content_hash"]
    );
    assert_eq!(
        object_with_hash(&dir, saved[2]["content_hash"].as_str().unwrap()),
        b"<p>Notes</p>"
    );
}
