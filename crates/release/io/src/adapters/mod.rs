mod bundle_http;
mod drift;
mod http;
mod jobs;
mod objects;
mod postgres;

use axum::Router;

pub use objects::BundleObjects;
pub(crate) use postgres::{PgStore, migrate};

pub(crate) fn routes() -> Router<db::PgPool> {
    http::routes().merge(bundle_http::routes())
}

pub(crate) fn openapi_json() -> String {
    let mut spec = http::openapi();
    spec.merge(bundle_http::openapi());
    spec.info.license = None;
    let mut json = spec.to_pretty_json().expect("openapi json");
    if !json.ends_with('\n') {
        json.push('\n');
    }
    json
}

mod gateways;
