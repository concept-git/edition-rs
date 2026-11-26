use std::sync::{Arc, Mutex, Once, OnceLock};

use axum::body::Body;
use axum::http::{Request, StatusCode, header::CONTENT_TYPE};
use http_body_util::BodyExt;
use tower::ServiceExt;

fn log_buf() -> &'static Arc<Mutex<Vec<u8>>> {
    static LOGS: OnceLock<Arc<Mutex<Vec<u8>>>> = OnceLock::new();
    LOGS.get_or_init(|| Arc::new(Mutex::new(Vec::new())))
}

fn install_tracing() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let logs = log_buf().clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::INFO)
            .with_ansi(false)
            .with_writer(move || LogWriter(logs.clone()))
            .finish();
        tracing::subscriber::set_global_default(subscriber).expect("tracing subscriber");
    });
}

#[tokio::test]
async fn health_is_ok_when_postgres_answers() {
    install_tracing();
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = chassis::connect(&url).await.expect("postgres");
    let response = app::router(pool)
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["status"], "ok");
}

#[tokio::test]
async fn health_is_unavailable_when_postgres_does_not_answer() {
    install_tracing();
    let pool =
        chassis::connect_lazy("postgres://edition:edition@127.0.0.1:1/edition").expect("lazy pool");
    let response = app::router(pool)
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        response.headers().get(CONTENT_TYPE).map(|v| v.as_bytes()),
        Some(b"application/problem+json".as_slice())
    );
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["status"], 503);
    assert_eq!(body["code"], "database_unavailable");
    assert_eq!(body["title"], "Service Unavailable");
}

#[tokio::test]
async fn health_failure_is_traced() {
    install_tracing();
    let pool =
        chassis::connect_lazy("postgres://edition:edition@127.0.0.1:1/edition").expect("lazy pool");
    let response = app::router(pool)
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);

    let text = String::from_utf8(log_buf().lock().unwrap().clone()).unwrap();
    assert!(
        text.contains("postgres health check failed"),
        "tracing output was {text:?}"
    );
}

struct LogWriter(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for LogWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("log lock").extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
