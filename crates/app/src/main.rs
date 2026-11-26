use axum::{routing::get, Json, Router};
use serde::Serialize;

#[derive(Serialize)]
struct Health {
    status: &'static str,
}

#[tokio::main]
async fn main() {
    let _modules = compose();
    let app = Router::new().route("/health", get(health));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:8080")
        .await
        .expect("bind");
    axum::serve(listener, app).await.expect("serve");
}

async fn health() -> Json<Health> {
    Json(Health { status: "ok" })
}

fn compose() -> (
    platform::Platform,
    identity::Identity,
    access::Access,
    authoring::Authoring,
    release::Release,
    delivery::Delivery,
) {
    (
        platform::Platform::boot(),
        identity::Identity::boot(),
        access::Access::boot(),
        authoring::Authoring::boot(),
        release::Release::boot(),
        delivery::Delivery::boot(),
    )
}
