mod documents;
mod domain_http;
mod domains;
mod http;
mod mount_http;
mod mount_store;
mod postgres;
mod probe;
mod redirect_http;
mod redirect_store;
mod search;
mod search_http;

use axum::Router;

use crate::usecase::{CertificateCheck, DnsLookup};
pub(crate) use postgres::{PgStore, migrate};
pub use probe::{HickoryDns, RustlsCertificates};
pub use search::Search;

pub(crate) fn routes() -> Router<db::PgPool> {
    routes_with(HickoryDns, RustlsCertificates)
}

pub(crate) fn routes_with<D, C>(dns: D, certificates: C) -> Router<db::PgPool>
where
    D: DnsLookup + Clone + Send + Sync + 'static,
    C: CertificateCheck + Clone + Send + Sync + 'static,
{
    http::routes().merge(domain_http::routes(dns, certificates))
}

pub(crate) fn openapi_json() -> String {
    let mut spec = http::openapi();
    spec.merge(domain_http::openapi());
    spec.info.license = None;
    let mut json = spec.to_pretty_json().expect("openapi json");
    if !json.ends_with('\n') {
        json.push('\n');
    }
    json
}

mod gateways;
