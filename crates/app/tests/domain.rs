use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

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

#[derive(Clone)]
struct ScriptedDns(Arc<AtomicBool>);

impl delivery::DnsLookup for ScriptedDns {
    async fn points_at(&self, _hostname: &str, _target: &str) -> Result<bool, String> {
        Ok(self.0.load(Ordering::SeqCst))
    }
}

#[derive(Clone)]
struct ScriptedCertificate(Arc<AtomicBool>);

impl delivery::CertificateCheck for ScriptedCertificate {
    async fn trusted(&self, _hostname: &str) -> Result<bool, String> {
        Ok(self.0.load(Ordering::SeqCst))
    }
}

async fn service(dns: ScriptedDns, certificate: ScriptedCertificate) -> Router {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = chassis::connect(&url).await.expect("postgres");
    app::boot(&pool).await.expect("schema");
    app::router_with_domain_checks(pool, &workspace(), dns, certificate)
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

async fn flag(sql: &str, bind: &str) -> bool {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar(sql)
        .bind(bind)
        .fetch_one(&pool)
        .await
        .expect("flag")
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

#[tokio::test]
async fn an_unverified_domain_cannot_become_the_primary_hostname() {
    let dns_passed = Arc::new(AtomicBool::new(false));
    let certificate_passed = Arc::new(AtomicBool::new(false));
    let app = service(
        ScriptedDns(Arc::clone(&dns_passed)),
        ScriptedCertificate(Arc::clone(&certificate_passed)),
    )
    .await;
    let owner = register(&app, "owner").await;
    let tenant_id = owner["tenant_id"].as_str().unwrap();
    let owner_token = owner["token"].as_str().unwrap();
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
    let platform = site["hostname"].as_str().unwrap().to_string();
    let custom = format!("{}.example.test", uniq("docs"));

    let colleague = add_member(&app, &owner, "colleague").await;
    let colleague_token = login(&app, tenant_id, colleague["email"].as_str().unwrap()).await;
    let (status, content_type, denied) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/sites/{site_id}/domains"),
        Some(&json!({ "hostname": custom })),
        Some(&uniq("idem")),
        Some(&colleague_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
    assert_problem(status, content_type.as_deref(), &denied, "forbidden");

    let (status, _, added) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/sites/{site_id}/domains"),
        Some(&json!({ "hostname": custom })),
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{added}");
    assert_eq!(added["hostname"], custom);
    assert_eq!(added["site_id"], site_id);
    assert_eq!(added["primary"], false);
    let domain_id = added["domain_id"].as_str().unwrap();
    assert_eq!(
        text(
            "SELECT hostname FROM delivery.sites WHERE site_id = $1::uuid",
            site_id
        )
        .await,
        platform
    );

    let (status, content_type, early) = send(
        &app,
        "GET",
        "/api/content/site",
        None,
        None,
        Some(owner_token),
        Some(&custom),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{early}");
    assert_problem(status, content_type.as_deref(), &early, "site_not_found");

    let promote = format!("/tenants/{tenant_id}/sites/{site_id}/domains/{domain_id}/primary");
    let (status, content_type, denied) = send(
        &app,
        "POST",
        &promote,
        None,
        Some(&uniq("idem")),
        Some(&colleague_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
    assert_problem(status, content_type.as_deref(), &denied, "forbidden");
    assert_eq!(
        text(
            "SELECT hostname FROM delivery.sites WHERE site_id = $1::uuid",
            site_id
        )
        .await,
        platform
    );

    certificate_passed.store(true, Ordering::SeqCst);
    let (status, content_type, dns_failed) = send(
        &app,
        "POST",
        &promote,
        None,
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{dns_failed}");
    assert_problem(
        status,
        content_type.as_deref(),
        &dns_failed,
        "domain_not_verified",
    );
    assert_eq!(
        text(
            "SELECT hostname FROM delivery.sites WHERE site_id = $1::uuid",
            site_id
        )
        .await,
        platform
    );
    assert!(
        !flag(
            "SELECT is_primary FROM delivery.domains WHERE domain_id = $1::uuid",
            domain_id
        )
        .await
    );

    dns_passed.store(true, Ordering::SeqCst);
    certificate_passed.store(false, Ordering::SeqCst);
    let (status, content_type, certificate_failed) = send(
        &app,
        "POST",
        &promote,
        None,
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{certificate_failed}");
    assert_problem(
        status,
        content_type.as_deref(),
        &certificate_failed,
        "domain_not_verified",
    );
    assert_eq!(
        text(
            "SELECT hostname FROM delivery.sites WHERE site_id = $1::uuid",
            site_id
        )
        .await,
        platform
    );

    certificate_passed.store(true, Ordering::SeqCst);
    let (status, _, promoted) = send(
        &app,
        "POST",
        &promote,
        None,
        Some(&uniq("idem")),
        Some(owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{promoted}");
    assert_eq!(promoted["primary"], true);
    assert_eq!(promoted["hostname"], custom);
    assert_eq!(
        text(
            "SELECT hostname FROM delivery.sites WHERE site_id = $1::uuid",
            site_id
        )
        .await,
        custom
    );

    let (status, _, grant) = send(
        &app,
        "POST",
        &format!("/tenants/{tenant_id}/site-grants"),
        Some(&json!({
            "site_id": site_id,
            "user_id": colleague["user_id"],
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
            "email": colleague["email"],
            "password": "member-secret",
        })),
        None,
        None,
        Some(&custom),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let (status, _, seen) = send(
        &app,
        "GET",
        "/api/content/site",
        None,
        None,
        Some(session["token"].as_str().unwrap()),
        Some(&custom),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{seen}");
    assert_eq!(seen["site_id"], site_id);
    assert_eq!(seen["hostname"], custom);
}
