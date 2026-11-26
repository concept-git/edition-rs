#[tokio::main]
async fn main() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = chassis::connect(&database_url).await.expect("postgres");
    app::boot(&pool).await.expect("migrate");
    let _modules = compose();
    let app = app::router(pool);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:8080")
        .await
        .expect("bind");
    axum::serve(listener, app).await.expect("serve");
}

fn compose() -> (
    chassis::Chassis,
    identity::Identity,
    access::Access,
    authoring::Authoring,
    release::Release,
    delivery::Delivery,
    audit::Audit,
) {
    (
        chassis::Chassis::boot(),
        identity::Identity::boot(),
        access::Access::boot(),
        authoring::Authoring::boot(),
        release::Release::boot(),
        delivery::Delivery::boot(),
        audit::Audit::boot(),
    )
}
