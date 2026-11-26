use axum::Extension;
use axum::Json;
use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde::Serialize;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use super::http::{failed, problem, reader};
use super::postgres::PgStore;
use super::search::Search;
use crate::usecase::{DeliveryError, PageBytes};

const STORE: PgStore = PgStore;

pub fn routes() -> Router<chassis::PgPool> {
    Router::new().route("/api/content/search", get(search_content))
}

pub fn openapi() -> utoipa::openapi::OpenApi {
    SearchApi::openapi()
}

struct ReleasedBytes(authoring::Objects);

impl PageBytes for ReleasedBytes {
    async fn read(&self, hash: &str) -> Result<Vec<u8>, DeliveryError> {
        self.0
            .read_bytes(hash)
            .await
            .map_err(DeliveryError::ObjectStore)
    }
}

#[derive(OpenApi)]
#[openapi(
    paths(search_content),
    components(schemas(SearchResponse, SearchHitBody, Problem)),
    tags((name = "reader", description = "Reading a site by its hostname"))
)]
struct SearchApi;

#[derive(Serialize, ToSchema)]
struct SearchHitBody {
    path: String,
    revision: i64,
    body: String,
}

#[derive(Serialize, ToSchema)]
struct SearchResponse {
    release_id: Option<Uuid>,
    hits: Vec<SearchHitBody>,
}

#[derive(Serialize, ToSchema)]
struct Problem {
    #[serde(rename = "type")]
    r#type: &'static str,
    title: &'static str,
    status: u16,
    detail: &'static str,
    code: &'static str,
}

#[utoipa::path(
    get,
    path = "/api/content/search",
    tag = "reader",
    params(
        ("q" = String, Query, description = "Text to find in the current release"),
        ("Host" = String, Header, description = "Platform hostname of the private site"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this site")
    ),
    responses(
        (status = 200, description = "Pages in the current release whose text matches", body = SearchResponse),
        (status = 400, description = "Rejected query", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing bearer token", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no site grant", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Host is not a site", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "Search or object storage is unavailable", body = Problem, content_type = "application/problem+json")
    )
)]
async fn search_content(
    State(pool): State<chassis::PgPool>,
    Extension(objects): Extension<authoring::Objects>,
    Extension(search): Extension<Search>,
    RawQuery(raw): RawQuery,
    headers: HeaderMap,
) -> Response {
    let (subject, host) = match reader(&pool, &headers).await {
        Ok(ready) => ready,
        Err(response) => return response,
    };
    let query = match query_text(raw.as_deref()) {
        Ok(query) => query,
        Err(response) => return response,
    };
    match search
        .find(
            &pool,
            &STORE,
            &ReleasedBytes(objects),
            subject,
            &host,
            &query,
        )
        .await
    {
        Ok(answer) => Json(SearchResponse {
            release_id: answer.release_id,
            hits: answer
                .hits
                .into_iter()
                .map(|hit| SearchHitBody {
                    path: hit.path,
                    revision: hit.revision,
                    body: hit.body,
                })
                .collect(),
        })
        .into_response(),
        Err(err) => failed(err, "page was not found"),
    }
}

fn query_text(raw: Option<&str>) -> Result<String, Response> {
    let Some(raw) = raw else {
        return Err(problem(
            axum::http::StatusCode::BAD_REQUEST,
            "validation_error",
            "query is required",
        ));
    };
    let mut query = None;
    for pair in raw.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        if key == "q" {
            query = Some(percent_decode(value));
        }
    }
    let Some(query) = query else {
        return Err(problem(
            axum::http::StatusCode::BAD_REQUEST,
            "validation_error",
            "query is required",
        ));
    };
    let query = query.trim();
    if query.is_empty() {
        return Err(problem(
            axum::http::StatusCode::BAD_REQUEST,
            "validation_error",
            "query is required",
        ));
    }
    if query.chars().count() > 200 {
        return Err(problem(
            axum::http::StatusCode::BAD_REQUEST,
            "validation_error",
            "query is too long",
        ));
    }
    Ok(query.to_string())
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'+' {
            out.push(b' ');
            index += 1;
        } else if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = &input[index + 1..index + 3];
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                out.push(byte);
                index += 3;
            } else {
                out.push(bytes[index]);
                index += 1;
            }
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
