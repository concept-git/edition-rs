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

async fn scalar(sql: &str, bind: &str) -> i64 {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query_scalar(sql)
        .bind(bind)
        .fetch_one(&pool)
        .await
        .expect("count")
}

async fn exec(sql: &str, bind: &str) {
    let pool = chassis::connect(&superuser()).await.expect("superuser");
    sqlx::query(sql)
        .bind(bind)
        .execute(&pool)
        .await
        .expect("statement");
}

struct Owner {
    tenant_id: String,
    user_id: String,
    email: String,
    token: String,
}

async fn register_owner(app: &Router) -> Owner {
    let email = format!("{}@example.com", uniq("owner"));
    let (status, _, body) = send(
        app,
        "POST",
        "/auth/register",
        Some(&json!({
            "tenant_name": uniq("acme"),
            "email": email,
            "password": "correct-horse",
        })),
        Some(&uniq("idem")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    Owner {
        tenant_id: body["tenant_id"].as_str().unwrap().to_string(),
        user_id: body["user_id"].as_str().unwrap().to_string(),
        email,
        token: body["token"].as_str().unwrap().to_string(),
    }
}

fn teams(tenant: &str) -> String {
    format!("/tenants/{tenant}/teams")
}

fn members(tenant: &str, team: &str) -> String {
    format!("/tenants/{tenant}/teams/{team}/members")
}

fn invitations(tenant: &str) -> String {
    format!("/tenants/{tenant}/invitations")
}

fn ownership(tenant: &str) -> String {
    format!("/tenants/{tenant}/teams/ownership")
}

fn owner_path(tenant: &str, user: &str) -> String {
    format!("/tenants/{tenant}/teams/owners/{user}")
}

fn accept_path(message: &str) -> String {
    let link = message
        .split_whitespace()
        .find(|word| {
            word.contains("/tenants/") && word.contains("/invitations/") && word.contains("/accept")
        })
        .unwrap_or_else(|| panic!("accept link missing from invitation message: {message}"));
    let start = link.find("/tenants/").unwrap();
    link[start..].trim_end_matches('.').to_string()
}

fn mail_for(email: &str) -> Vec<identity::RecordedMail> {
    identity::recorded_mail()
        .into_iter()
        .filter(|message| message.to == email)
        .collect()
}

async fn create_team(app: &Router, owner: &Owner, name: &str) -> Value {
    let (status, content_type, body) = send(
        app,
        "POST",
        &teams(&owner.tenant_id),
        Some(&json!({ "name": name })),
        Some(&uniq("idem")),
        Some(&owner.token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(body["name"], name);
    assert_uuid_v7(body["team_id"].as_str().unwrap());
    body
}

async fn invite(app: &Router, owner: &Owner, team_id: &str, email: &str, key: &str) -> Value {
    let (status, _, body) = send(
        app,
        "POST",
        &invitations(&owner.tenant_id),
        Some(&json!({ "team_id": team_id, "email": email })),
        Some(key),
        Some(&owner.token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["email"], email);
    assert_eq!(body["team_id"], team_id);
    assert_uuid_v7(body["invitation_id"].as_str().unwrap());
    assert!(
        body.get("token").is_none(),
        "accept token stays in the message"
    );
    body
}

#[tokio::test]
async fn owner_creates_a_team_and_the_invitation_records_an_accept_link() {
    assert!(
        std::env::var_os("SMTP_URL").is_none(),
        "SMTP_URL is unset, so the invitation is recorded in this process"
    );
    let app = service().await;
    let owner = register_owner(&app).await;
    let name = uniq("editors");

    let (status, content_type, problem) = send(
        &app,
        "POST",
        &teams(&owner.tenant_id),
        Some(&json!({ "name": name })),
        None,
        Some(&owner.token),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(content_type.as_deref(), Some("application/problem+json"));
    assert_eq!(problem["code"], "idempotency_key_required");

    let team = create_team(&app, &owner, &name).await;
    let team_id = team["team_id"].as_str().unwrap();
    let email = format!("{}@example.com", uniq("invitee"));
    let key = uniq("idem");
    let first = invite(&app, &owner, team_id, &email, &key).await;
    let second = invite(&app, &owner, team_id, &email, &key).await;
    assert_eq!(first, second);

    let (status, content_type, problem) = send(
        &app,
        "POST",
        &invitations(&owner.tenant_id),
        Some(&json!({
            "team_id": team_id,
            "email": format!("{}@example.com", uniq("other")),
        })),
        Some(&key),
        Some(&owner.token),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(content_type.as_deref(), Some("application/problem+json"));
    assert_eq!(problem["code"], "idempotency_fingerprint_mismatch");

    let messages = mail_for(&email);
    assert_eq!(
        messages.len(),
        1,
        "replay must not send a second invitation"
    );
    assert_eq!(messages[0].to, email);
    let path = accept_path(&messages[0].body);
    assert!(path.starts_with(&format!("/tenants/{}/invitations/", owner.tenant_id)));
    assert!(path.ends_with("/accept"), "{path}");

    let (status, _, members) = send(
        &app,
        "GET",
        &members(&owner.tenant_id, team_id),
        None,
        None,
        Some(&owner.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(members["members"], json!([]));
    assert_eq!(
        scalar(
            "SELECT count(*) FROM identity.memberships WHERE team_id = $1::uuid",
            team_id
        )
        .await,
        0
    );
}

#[tokio::test]
async fn accepting_adds_a_member_and_a_pending_invitee_stays_out() {
    let app = service().await;
    let owner = register_owner(&app).await;
    let team = create_team(&app, &owner, &uniq("editors")).await;
    let team_id = team["team_id"].as_str().unwrap();
    let accepted_email = format!("{}@example.com", uniq("accepted"));
    let pending_email = format!("{}@example.com", uniq("pending"));
    invite(&app, &owner, team_id, &accepted_email, &uniq("idem")).await;
    invite(&app, &owner, team_id, &pending_email, &uniq("idem")).await;
    let path = accept_path(&mail_for(&accepted_email)[0].body);
    let password = "member-secret";

    let (status, content_type, accepted) = send(
        &app,
        "POST",
        &path,
        Some(&json!({ "password": password })),
        Some(&uniq("idem")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{accepted}");
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(accepted["email"], accepted_email);
    assert_eq!(accepted["team_id"], team_id);
    assert_eq!(accepted["role"], "member");
    assert_uuid_v7(accepted["user_id"].as_str().unwrap());

    let (status, _, session) = send(
        &app,
        "POST",
        "/auth/login",
        Some(&json!({
            "tenant_id": owner.tenant_id,
            "email": accepted_email,
            "password": password,
        })),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let (status, _, me) = send(
        &app,
        "GET",
        "/me",
        None,
        None,
        Some(session["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["role"], "member");
    assert_eq!(me["user_id"], accepted["user_id"]);

    let (status, _, listed) = send(
        &app,
        "GET",
        &members(&owner.tenant_id, team_id),
        None,
        None,
        Some(&owner.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let emails: Vec<&str> = listed["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|member| member["email"].as_str().unwrap())
        .collect();
    assert_eq!(emails, vec![accepted_email.as_str()]);
    assert!(!emails.contains(&pending_email.as_str()));
    assert_eq!(
        scalar(
            "SELECT count(*) FROM identity.users WHERE email = $1",
            &pending_email
        )
        .await,
        0
    );
}

#[tokio::test]
async fn a_person_cannot_join_a_team_without_an_invitation() {
    let app = service().await;
    let owner = register_owner(&app).await;
    let team = create_team(&app, &owner, &uniq("editors")).await;
    let team_id = team["team_id"].as_str().unwrap();

    let (status, content_type, problem) = send(
        &app,
        "POST",
        &members(&owner.tenant_id, team_id),
        Some(&json!({ "user_id": owner.user_id })),
        Some(&uniq("idem")),
        Some(&owner.token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(content_type.as_deref(), Some("application/problem+json"));
    assert_eq!(problem["status"], 403);
    assert_eq!(problem["code"], "invitation_required");

    let (status, _, listed) = send(
        &app,
        "GET",
        &members(&owner.tenant_id, team_id),
        None,
        None,
        Some(&owner.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed["members"], json!([]));
    assert_eq!(
        scalar(
            "SELECT count(*) FROM identity.memberships WHERE team_id = $1::uuid",
            team_id
        )
        .await,
        0
    );
}

#[tokio::test]
async fn the_last_owner_cannot_be_deleted_until_ownership_is_transferred() {
    let app = service().await;
    let owner = register_owner(&app).await;
    let team = create_team(&app, &owner, &uniq("editors")).await;
    let team_id = team["team_id"].as_str().unwrap();
    let successor_email = format!("{}@example.com", uniq("successor"));
    let successor_password = "successor-secret";
    invite(&app, &owner, team_id, &successor_email, &uniq("idem")).await;
    let path = accept_path(&mail_for(&successor_email)[0].body);
    let (status, _, successor) = send(
        &app,
        "POST",
        &path,
        Some(&json!({ "password": successor_password })),
        Some(&uniq("idem")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{successor}");
    let successor_id = successor["user_id"].as_str().unwrap();

    let (status, content_type, problem) = send(
        &app,
        "DELETE",
        &owner_path(&owner.tenant_id, &owner.user_id),
        None,
        Some(&uniq("idem")),
        Some(&owner.token),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(content_type.as_deref(), Some("application/problem+json"));
    assert_eq!(problem["code"], "last_owner");
    let (status, _, me) = send(&app, "GET", "/me", None, None, Some(&owner.token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["role"], "owner");
    assert_eq!(
        scalar(
            "SELECT count(*) FROM identity.users WHERE email = $1",
            &owner.email
        )
        .await,
        1
    );

    let (status, _, transferred) = send(
        &app,
        "POST",
        &ownership(&owner.tenant_id),
        Some(&json!({ "user_id": successor_id })),
        Some(&uniq("idem")),
        Some(&owner.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{transferred}");
    assert_eq!(transferred["owner_id"], successor_id);
    assert_eq!(transferred["previous_owner_id"], owner.user_id);
    let (status, _, me) = send(&app, "GET", "/me", None, None, Some(&owner.token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["role"], "member");

    let (status, _, logged_in) = send(
        &app,
        "POST",
        "/auth/login",
        Some(&json!({
            "tenant_id": owner.tenant_id,
            "email": successor_email,
            "password": successor_password,
        })),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{logged_in}");
    let successor_token = logged_in["token"].as_str().unwrap();
    let (status, _, me) = send(&app, "GET", "/me", None, None, Some(successor_token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["role"], "owner");

    let (status, _, body) = send(
        &app,
        "DELETE",
        &owner_path(&owner.tenant_id, &owner.user_id),
        None,
        Some(&uniq("idem")),
        Some(successor_token),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let (status, content_type, problem) =
        send(&app, "GET", "/me", None, None, Some(&owner.token)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(content_type.as_deref(), Some("application/problem+json"));
    assert_eq!(problem["code"], "unauthenticated");
    assert_eq!(
        scalar(
            "SELECT count(*) FROM identity.users WHERE email = $1",
            &owner.email
        )
        .await,
        0
    );

    let (status, content_type, problem) = send(
        &app,
        "DELETE",
        &owner_path(&owner.tenant_id, successor_id),
        None,
        Some(&uniq("idem")),
        Some(successor_token),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(content_type.as_deref(), Some("application/problem+json"));
    assert_eq!(problem["code"], "last_owner");
    let (status, _, me) = send(&app, "GET", "/me", None, None, Some(successor_token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["email"], successor_email);
}

#[tokio::test]
async fn an_expired_invitation_cannot_be_accepted() {
    let app = service().await;
    let owner = register_owner(&app).await;
    let team = create_team(&app, &owner, &uniq("editors")).await;
    let team_id = team["team_id"].as_str().unwrap();
    let email = format!("{}@example.com", uniq("expired"));
    let created = invite(&app, &owner, team_id, &email, &uniq("idem")).await;
    let invitation_id = created["invitation_id"].as_str().unwrap();
    let path = accept_path(&mail_for(&email)[0].body);
    exec(
        "UPDATE identity.invitations SET expires_at = clock_timestamp() - interval '1 minute' WHERE invitation_id = $1::uuid",
        invitation_id,
    )
    .await;

    let (status, content_type, problem) = send(
        &app,
        "POST",
        &path,
        Some(&json!({ "password": "expired-secret" })),
        Some(&uniq("idem")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(content_type.as_deref(), Some("application/problem+json"));
    assert_eq!(problem["code"], "invitation_expired");
    assert_eq!(
        scalar(
            "SELECT count(*) FROM identity.users WHERE email = $1",
            &email
        )
        .await,
        0
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM identity.memberships WHERE team_id = $1::uuid",
            team_id
        )
        .await,
        0
    );
}

#[tokio::test]
async fn an_accepted_invitation_cannot_be_accepted_again() {
    let app = service().await;
    let owner = register_owner(&app).await;
    let team = create_team(&app, &owner, &uniq("editors")).await;
    let team_id = team["team_id"].as_str().unwrap();
    let email = format!("{}@example.com", uniq("once"));
    invite(&app, &owner, team_id, &email, &uniq("idem")).await;
    let path = accept_path(&mail_for(&email)[0].body);
    let body = json!({ "password": "once-secret" });

    let (status, _, first) =
        send(&app, "POST", &path, Some(&body), Some(&uniq("idem")), None).await;
    assert_eq!(status, StatusCode::CREATED, "{first}");

    let (status, content_type, problem) =
        send(&app, "POST", &path, Some(&body), Some(&uniq("idem")), None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(content_type.as_deref(), Some("application/problem+json"));
    assert_eq!(problem["code"], "invitation_already_accepted");
    assert_eq!(
        scalar(
            "SELECT count(*) FROM identity.users WHERE email = $1",
            &email
        )
        .await,
        1
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM identity.memberships WHERE team_id = $1::uuid",
            team_id
        )
        .await,
        1
    );
}
