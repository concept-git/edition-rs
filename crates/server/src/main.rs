#[tokio::main]
async fn main() {
    log::init();

    let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = db::connect(&database_url).await.expect("postgres");
    server::boot(&pool).await.expect("migrate");
    let _modules = compose();
    let app = server::router(pool);
    let address = std::env::var("BIND_ADDRESS").unwrap_or_else(|_| "127.0.0.1:8080".into());
    let listener = tokio::net::TcpListener::bind(&address).await.expect("bind");
    axum::serve(listener, app).await.expect("serve");
}

fn compose() -> (
    identity::Identity,
    access::Access,
    authoring::Authoring,
    release::Release,
    delivery::Delivery,
    audit::Audit,
) {
    (
        identity::Identity::boot(),
        access::Access::boot(),
        authoring::Authoring::boot(),
        release::Release::boot(),
        delivery::Delivery::boot(),
        audit::Audit::boot(),
    )
}
