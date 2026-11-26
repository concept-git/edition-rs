use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use super::PgStore;
use super::http::{caller, database_problem, idempotency_key, load_granted, open_tenant, problem};
use crate::domain::grouping::{CollectionDepth, CollectionName, TagName};
use crate::usecase::Tx;
use crate::usecase::grouping::{
    AddCollectionPage, AddedPage, AttachTag, Collection, CollectionPage, CreateCollection,
    CreateTag, DetachTag, DetachedTag, GroupingError, GroupingStore, ListedTag, PageTag,
    PageTagList, ReadCollection, ReadPageTags, Tag, add_collection_page, attach_tag,
    create_collection, create_tag, detach_tag, read_collection, read_page_tags,
};

const STORE: PgStore = PgStore;

pub(super) fn routes() -> Router<chassis::PgPool> {
    Router::new()
        .route(
            "/tenants/{tenant}/spaces/{space}/tags",
            post(create_tag_route),
        )
        .route(
            "/tenants/{tenant}/spaces/{space}/pages/{page}/tags",
            get(list_page_tags).post(attach_tag_route),
        )
        .route(
            "/tenants/{tenant}/spaces/{space}/pages/{page}/tags/{tag}",
            delete(detach_tag_route),
        )
        .route(
            "/tenants/{tenant}/spaces/{space}/collections",
            post(create_collection_route),
        )
        .route(
            "/tenants/{tenant}/spaces/{space}/collections/{collection}",
            get(read_collection_route),
        )
        .route(
            "/tenants/{tenant}/spaces/{space}/collections/{collection}/pages",
            post(add_collection_page_route),
        )
}

pub(super) fn openapi() -> utoipa::openapi::OpenApi {
    GroupingDoc::openapi()
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Authoring",
        version = "0.1.0",
        description = "Tag pages and group them."
    ),
    paths(
        create_tag_route,
        list_page_tags,
        attach_tag_route,
        detach_tag_route,
        create_collection_route,
        read_collection_route,
        add_collection_page_route
    ),
    components(schemas(
        CreateTagBody,
        TagBody,
        AttachTagBody,
        PageTagBody,
        PageTagListBody,
        ListedTagBody,
        DetachedTagBody,
        CreateCollectionBody,
        CollectionBody,
        CollectionPageBody,
        AddCollectionPageBody,
        AddedPageBody
    ))
)]
struct GroupingDoc;

#[derive(Deserialize, ToSchema)]
struct CreateTagBody {
    name: String,
}

#[derive(Serialize, ToSchema)]
struct TagBody {
    tag_id: Uuid,
    tenant_id: Uuid,
    space_id: Uuid,
    name: String,
}

#[derive(Deserialize, ToSchema)]
struct AttachTagBody {
    tag_id: Uuid,
}

#[derive(Serialize, ToSchema)]
struct PageTagBody {
    page_id: Uuid,
    tag_id: Uuid,
    name: String,
}

#[derive(Serialize, ToSchema)]
struct ListedTagBody {
    tag_id: Uuid,
    name: String,
}

#[derive(Serialize, ToSchema)]
struct PageTagListBody {
    page_id: Uuid,
    tags: Vec<ListedTagBody>,
}

#[derive(Serialize, ToSchema)]
struct DetachedTagBody {
    page_id: Uuid,
    tag_id: Uuid,
    attached: bool,
}

#[derive(Deserialize, ToSchema)]
struct CreateCollectionBody {
    name: String,
    #[serde(default)]
    parent_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
struct CollectionPageBody {
    node_id: Uuid,
    page_id: Uuid,
}

#[derive(Serialize, ToSchema)]
struct CollectionBody {
    collection_id: Uuid,
    tenant_id: Uuid,
    space_id: Uuid,
    parent_id: Option<Uuid>,
    name: String,
    depth: i32,
    pages: Vec<CollectionPageBody>,
}

#[derive(Deserialize, ToSchema)]
struct AddCollectionPageBody {
    page_id: Uuid,
}

#[derive(Serialize, ToSchema)]
struct AddedPageBody {
    node_id: Uuid,
    collection_id: Uuid,
    page_id: Uuid,
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/spaces/{space}/tags",
    tag = "authoring",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Same key and same name returns the first tag")
    ),
    request_body = CreateTagBody,
    responses(
        (status = 201, description = "Tag in this space", body = TagBody),
        (status = 400, description = "Rejected input", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no grant, is an operator, or the tenant is frozen", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 404, description = "Space was not found in this tenant", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 409, description = "Name is taken, or the key was used for a different body", body = crate::adapters::http::Problem, content_type = "application/problem+json")
    )
)]
async fn create_tag_route(
    State(pool): State<chassis::PgPool>,
    Path((tenant, space)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (tenant_id, space_id, key) = match write_ready(&pool, &headers, &tenant, &space).await {
        Ok(ready) => ready,
        Err(response) => return response,
    };
    let CreateTagBody { name } = match parse_json(&body) {
        Ok(parsed) => parsed,
        Err(response) => return response,
    };
    let name = match TagName::parse(&name) {
        Ok(name) => name,
        Err(detail) => return problem(StatusCode::BAD_REQUEST, "validation_error", detail),
    };
    match create_tag(
        &pool,
        &STORE,
        CreateTag {
            idempotency_key: key,
            tenant_id,
            space_id,
            name,
        },
    )
    .await
    {
        Ok(tag) => (StatusCode::CREATED, Json(tag_body(tag))).into_response(),
        Err(err) => grouping_failed(err),
    }
}

#[utoipa::path(
    get,
    path = "/tenants/{tenant}/spaces/{space}/pages/{page}/tags",
    tag = "authoring",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("page" = Uuid, Path, description = "Page id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space")
    ),
    responses(
        (status = 200, description = "Tags on this page", body = PageTagListBody),
        (status = 401, description = "Missing or revoked bearer token", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no grant, or is an operator", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 404, description = "Page was not found in this space", body = crate::adapters::http::Problem, content_type = "application/problem+json")
    )
)]
async fn list_page_tags(
    State(pool): State<chassis::PgPool>,
    Path((tenant, space, page)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    let (tenant_id, space_id) = match granted(&pool, &headers, &tenant, &space).await {
        Ok((tenant_id, _, space_id)) => (tenant_id, space_id),
        Err(response) => return response,
    };
    let Ok(page_id) = parse_id(&page) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "page id must be a uuid",
        );
    };
    match read_page_tags(
        &pool,
        &STORE,
        ReadPageTags {
            tenant_id,
            space_id,
            page_id,
        },
    )
    .await
    {
        Ok(list) => Json(page_tag_list_body(list)).into_response(),
        Err(err) => grouping_failed(err),
    }
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/spaces/{space}/pages/{page}/tags",
    tag = "authoring",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("page" = Uuid, Path, description = "Page id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Same key and same tag returns the first attachment")
    ),
    request_body = AttachTagBody,
    responses(
        (status = 201, description = "Tag attached to this page", body = PageTagBody),
        (status = 400, description = "Rejected input", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no grant, is an operator, or the tenant is frozen", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 404, description = "Page or tag was not found in this space", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key was used for a different body", body = crate::adapters::http::Problem, content_type = "application/problem+json")
    )
)]
async fn attach_tag_route(
    State(pool): State<chassis::PgPool>,
    Path((tenant, space, page)): Path<(String, String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (tenant_id, space_id, key) = match write_ready(&pool, &headers, &tenant, &space).await {
        Ok(ready) => ready,
        Err(response) => return response,
    };
    let Ok(page_id) = parse_id(&page) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "page id must be a uuid",
        );
    };
    let AttachTagBody { tag_id } = match parse_json(&body) {
        Ok(parsed) => parsed,
        Err(response) => return response,
    };
    match attach_tag(
        &pool,
        &STORE,
        AttachTag {
            idempotency_key: key,
            tenant_id,
            space_id,
            page_id,
            tag_id,
        },
    )
    .await
    {
        Ok(attached) => (StatusCode::CREATED, Json(page_tag_body(attached))).into_response(),
        Err(err) => grouping_failed(err),
    }
}

#[utoipa::path(
    delete,
    path = "/tenants/{tenant}/spaces/{space}/pages/{page}/tags/{tag}",
    tag = "authoring",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("page" = Uuid, Path, description = "Page id"),
        ("tag" = Uuid, Path, description = "Tag id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Same key returns the first removal")
    ),
    responses(
        (status = 200, description = "Tag is not on this page", body = DetachedTagBody),
        (status = 400, description = "Rejected input", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no grant, is an operator, or the tenant is frozen", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 404, description = "Page or tag was not found in this space", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key was used for a different request", body = crate::adapters::http::Problem, content_type = "application/problem+json")
    )
)]
async fn detach_tag_route(
    State(pool): State<chassis::PgPool>,
    Path((tenant, space, page, tag)): Path<(String, String, String, String)>,
    headers: HeaderMap,
) -> Response {
    let (tenant_id, space_id, key) = match write_ready(&pool, &headers, &tenant, &space).await {
        Ok(ready) => ready,
        Err(response) => return response,
    };
    let Ok(page_id) = parse_id(&page) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "page id must be a uuid",
        );
    };
    let Ok(tag_id) = parse_id(&tag) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "tag id must be a uuid",
        );
    };
    match detach_tag(
        &pool,
        &STORE,
        DetachTag {
            idempotency_key: key,
            tenant_id,
            space_id,
            page_id,
            tag_id,
        },
    )
    .await
    {
        Ok(detached) => Json(detached_body(detached)).into_response(),
        Err(err) => grouping_failed(err),
    }
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/spaces/{space}/collections",
    tag = "authoring",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Same key and same body returns the first collection")
    ),
    request_body = CreateCollectionBody,
    responses(
        (status = 201, description = "Collection in this space", body = CollectionBody),
        (status = 400, description = "Rejected input", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no grant, is an operator, or the tenant is frozen", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 404, description = "Space or parent collection was not found", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 409, description = "Nesting would pass 3 levels, or the key was used for a different body", body = crate::adapters::http::Problem, content_type = "application/problem+json")
    )
)]
async fn create_collection_route(
    State(pool): State<chassis::PgPool>,
    Path((tenant, space)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (tenant_id, space_id, key) = match write_ready(&pool, &headers, &tenant, &space).await {
        Ok(ready) => ready,
        Err(response) => return response,
    };
    let CreateCollectionBody { name, parent_id } = match parse_json(&body) {
        Ok(parsed) => parsed,
        Err(response) => return response,
    };
    let name = match CollectionName::parse(&name) {
        Ok(name) => name,
        Err(detail) => return problem(StatusCode::BAD_REQUEST, "validation_error", detail),
    };
    match create_collection(
        &pool,
        &STORE,
        CreateCollection {
            idempotency_key: key,
            tenant_id,
            space_id,
            parent_id,
            name,
        },
    )
    .await
    {
        Ok(collection) => (StatusCode::CREATED, Json(collection_body(collection))).into_response(),
        Err(err) => grouping_failed(err),
    }
}

#[utoipa::path(
    get,
    path = "/tenants/{tenant}/spaces/{space}/collections/{collection}",
    tag = "authoring",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("collection" = Uuid, Path, description = "Collection id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space")
    ),
    responses(
        (status = 200, description = "Collection and its pages", body = CollectionBody),
        (status = 401, description = "Missing or revoked bearer token", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no grant, or is an operator", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 404, description = "Collection was not found in this space", body = crate::adapters::http::Problem, content_type = "application/problem+json")
    )
)]
async fn read_collection_route(
    State(pool): State<chassis::PgPool>,
    Path((tenant, space, collection)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    let (tenant_id, space_id) = match granted(&pool, &headers, &tenant, &space).await {
        Ok((tenant_id, _, space_id)) => (tenant_id, space_id),
        Err(response) => return response,
    };
    let Ok(collection_id) = parse_id(&collection) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "collection id must be a uuid",
        );
    };
    match read_collection(
        &pool,
        &STORE,
        ReadCollection {
            tenant_id,
            space_id,
            collection_id,
        },
    )
    .await
    {
        Ok(collection) => Json(collection_body(collection)).into_response(),
        Err(err) => grouping_failed(err),
    }
}

#[utoipa::path(
    post,
    path = "/tenants/{tenant}/spaces/{space}/collections/{collection}/pages",
    tag = "authoring",
    params(
        ("tenant" = Uuid, Path, description = "Tenant id"),
        ("space" = Uuid, Path, description = "Space id"),
        ("collection" = Uuid, Path, description = "Collection id"),
        ("Authorization" = String, Header, description = "Bearer session of a member granted this space"),
        ("Idempotency-Key" = String, Header, description = "Same key and same page returns the first membership")
    ),
    request_body = AddCollectionPageBody,
    responses(
        (status = 201, description = "Page is in this collection", body = AddedPageBody),
        (status = 400, description = "Rejected input", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or revoked bearer token", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 403, description = "Caller has no grant, is an operator, or the tenant is frozen", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 404, description = "Collection or page was not found in this space", body = crate::adapters::http::Problem, content_type = "application/problem+json"),
        (status = 409, description = "Key was used for a different body", body = crate::adapters::http::Problem, content_type = "application/problem+json")
    )
)]
async fn add_collection_page_route(
    State(pool): State<chassis::PgPool>,
    Path((tenant, space, collection)): Path<(String, String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (tenant_id, space_id, key) = match write_ready(&pool, &headers, &tenant, &space).await {
        Ok(ready) => ready,
        Err(response) => return response,
    };
    let Ok(collection_id) = parse_id(&collection) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "collection id must be a uuid",
        );
    };
    let AddCollectionPageBody { page_id } = match parse_json(&body) {
        Ok(parsed) => parsed,
        Err(response) => return response,
    };
    match add_collection_page(
        &pool,
        &STORE,
        AddCollectionPage {
            idempotency_key: key,
            tenant_id,
            space_id,
            collection_id,
            page_id,
        },
    )
    .await
    {
        Ok(added) => (StatusCode::CREATED, Json(added_body(added))).into_response(),
        Err(err) => grouping_failed(err),
    }
}

async fn write_ready(
    pool: &chassis::PgPool,
    headers: &HeaderMap,
    tenant: &str,
    space: &str,
) -> Result<(Uuid, Uuid, String), Response> {
    let (tenant_id, _, space_id) = granted(pool, headers, tenant, space).await?;
    let key = idempotency_key(headers)?;
    open_tenant(pool, tenant_id).await?;
    Ok((tenant_id, space_id, key))
}

async fn granted(
    pool: &chassis::PgPool,
    headers: &HeaderMap,
    tenant: &str,
    space: &str,
) -> Result<(Uuid, Uuid, Uuid), Response> {
    let (tenant_id, user_id) = caller(pool, headers, tenant).await?;
    let Ok(space_id) = parse_id(space) else {
        return Err(problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "space id must be a uuid",
        ));
    };
    load_granted(pool, tenant_id, user_id, space_id).await?;
    Ok((tenant_id, user_id, space_id))
}

fn parse_id(raw: &str) -> Result<Uuid, ()> {
    Uuid::parse_str(raw.trim()).map_err(|_| ())
}

fn parse_json<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Response> {
    serde_json::from_slice(body).map_err(|_| {
        problem(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "request body is invalid",
        )
    })
}

fn tag_body(tag: Tag) -> TagBody {
    TagBody {
        tag_id: tag.tag_id,
        tenant_id: tag.tenant_id,
        space_id: tag.space_id,
        name: tag.name,
    }
}

fn page_tag_body(tag: PageTag) -> PageTagBody {
    PageTagBody {
        page_id: tag.page_id,
        tag_id: tag.tag_id,
        name: tag.name,
    }
}

fn page_tag_list_body(list: PageTagList) -> PageTagListBody {
    PageTagListBody {
        page_id: list.page_id,
        tags: list
            .tags
            .into_iter()
            .map(|tag| ListedTagBody {
                tag_id: tag.tag_id,
                name: tag.name,
            })
            .collect(),
    }
}

fn detached_body(tag: DetachedTag) -> DetachedTagBody {
    DetachedTagBody {
        page_id: tag.page_id,
        tag_id: tag.tag_id,
        attached: tag.attached,
    }
}

fn collection_body(collection: Collection) -> CollectionBody {
    CollectionBody {
        collection_id: collection.collection_id,
        tenant_id: collection.tenant_id,
        space_id: collection.space_id,
        parent_id: collection.parent_id,
        name: collection.name,
        depth: collection.depth,
        pages: collection
            .pages
            .into_iter()
            .map(collection_page_body)
            .collect(),
    }
}

fn collection_page_body(page: CollectionPage) -> CollectionPageBody {
    CollectionPageBody {
        node_id: page.node_id,
        page_id: page.page_id,
    }
}

fn added_body(page: AddedPage) -> AddedPageBody {
    AddedPageBody {
        node_id: page.node_id,
        collection_id: page.collection_id,
        page_id: page.page_id,
    }
}

fn grouping_failed(err: GroupingError) -> Response {
    match err {
        GroupingError::NotFound(detail) => problem(StatusCode::NOT_FOUND, "not_found", detail),
        GroupingError::TooDeep(detail) => {
            problem(StatusCode::CONFLICT, "collection_too_deep", detail)
        }
        GroupingError::TagTaken => problem(
            StatusCode::CONFLICT,
            "tag_taken",
            "a tag with this name already exists",
        ),
        GroupingError::IdempotencyMismatch => problem(
            StatusCode::CONFLICT,
            "idempotency_fingerprint_mismatch",
            "idempotency key was already used with a different request",
        ),
        GroupingError::Database(message) => {
            tracing::warn!(error = %message, "authoring request failed");
            database_problem()
        }
    }
}

impl GroupingStore for PgStore {
    async fn lock(&self, tx: &mut Tx, scope: &str) -> Result<(), GroupingError> {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 2))")
            .bind(scope)
            .fetch_one(&mut **tx)
            .await
            .map_err(db)?;
        Ok(())
    }

    async fn insert_tag(&self, tx: &mut Tx, tag: &Tag) -> Result<(), GroupingError> {
        sqlx::query(
            "INSERT INTO authoring.tags (tag_id, tenant_id, space_id, name)
             VALUES ($1, $2, $3, $4)",
        )
        .bind(tag.tag_id)
        .bind(tag.tenant_id)
        .bind(tag.space_id)
        .bind(&tag.name)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn find_tag(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        tag_id: Uuid,
    ) -> Result<Option<Tag>, GroupingError> {
        let row: Option<(Uuid, Uuid, Uuid, String)> = sqlx::query_as(
            "SELECT tag_id, tenant_id, space_id, name
             FROM authoring.tags
             WHERE tag_id = $1 AND space_id = $2",
        )
        .bind(tag_id)
        .bind(space_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        Ok(row.map(|(tag_id, tenant_id, space_id, name)| Tag {
            tag_id,
            tenant_id,
            space_id,
            name,
        }))
    }

    async fn page_in_space(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        page_id: Uuid,
    ) -> Result<bool, GroupingError> {
        let row: Option<(Uuid,)> = sqlx::query_as(
            "SELECT page_id FROM authoring.pages WHERE page_id = $1 AND space_id = $2",
        )
        .bind(page_id)
        .bind(space_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        Ok(row.is_some())
    }

    async fn attach(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
        space_id: Uuid,
        page_id: Uuid,
        tag_id: Uuid,
    ) -> Result<(), GroupingError> {
        sqlx::query(
            "INSERT INTO authoring.page_tags (tenant_id, space_id, page_id, tag_id)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (page_id, tag_id) DO NOTHING",
        )
        .bind(tenant_id)
        .bind(space_id)
        .bind(page_id)
        .bind(tag_id)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn detach(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        page_id: Uuid,
        tag_id: Uuid,
    ) -> Result<(), GroupingError> {
        sqlx::query(
            "DELETE FROM authoring.page_tags
             WHERE space_id = $1 AND page_id = $2 AND tag_id = $3",
        )
        .bind(space_id)
        .bind(page_id)
        .bind(tag_id)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn list_tags(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        page_id: Uuid,
    ) -> Result<Vec<ListedTag>, GroupingError> {
        let rows: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT t.tag_id, t.name
             FROM authoring.page_tags pt
             JOIN authoring.tags t
               ON t.tag_id = pt.tag_id AND t.space_id = pt.space_id
             WHERE pt.page_id = $1 AND pt.space_id = $2
             ORDER BY t.name, t.tag_id",
        )
        .bind(page_id)
        .bind(space_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db)?;
        Ok(rows
            .into_iter()
            .map(|(tag_id, name)| ListedTag { tag_id, name })
            .collect())
    }

    async fn insert_collection(
        &self,
        tx: &mut Tx,
        collection: &Collection,
    ) -> Result<(), GroupingError> {
        sqlx::query(
            "INSERT INTO authoring.collections
                (collection_id, tenant_id, space_id, parent_id, name, depth)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(collection.collection_id)
        .bind(collection.tenant_id)
        .bind(collection.space_id)
        .bind(collection.parent_id)
        .bind(&collection.name)
        .bind(collection.depth)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn lock_collection(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        collection_id: Uuid,
    ) -> Result<Option<Collection>, GroupingError> {
        collection_row(tx, space_id, collection_id, true).await
    }

    async fn find_collection(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        collection_id: Uuid,
    ) -> Result<Option<Collection>, GroupingError> {
        collection_row(tx, space_id, collection_id, false).await
    }

    async fn insert_member(
        &self,
        tx: &mut Tx,
        tenant_id: Uuid,
        space_id: Uuid,
        member: &AddedPage,
    ) -> Result<AddedPage, GroupingError> {
        let inserted: Option<(Uuid,)> = sqlx::query_as(
            "INSERT INTO authoring.collection_nodes
                (node_id, tenant_id, space_id, collection_id, page_id)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (collection_id, page_id) DO NOTHING
             RETURNING node_id",
        )
        .bind(member.node_id)
        .bind(tenant_id)
        .bind(space_id)
        .bind(member.collection_id)
        .bind(member.page_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        let node_id = if let Some((node_id,)) = inserted {
            node_id
        } else {
            let (node_id,): (Uuid,) = sqlx::query_as(
                "SELECT node_id
                 FROM authoring.collection_nodes
                 WHERE collection_id = $1 AND page_id = $2",
            )
            .bind(member.collection_id)
            .bind(member.page_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(db)?;
            node_id
        };
        Ok(AddedPage {
            node_id,
            collection_id: member.collection_id,
            page_id: member.page_id,
        })
    }

    async fn list_members(
        &self,
        tx: &mut Tx,
        space_id: Uuid,
        collection_id: Uuid,
    ) -> Result<Vec<CollectionPage>, GroupingError> {
        let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT node_id, page_id
             FROM authoring.collection_nodes
             WHERE collection_id = $1 AND space_id = $2
             ORDER BY created_at, node_id",
        )
        .bind(collection_id)
        .bind(space_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db)?;
        Ok(rows
            .into_iter()
            .map(|(node_id, page_id)| CollectionPage { node_id, page_id })
            .collect())
    }
}

async fn collection_row(
    tx: &mut Tx,
    space_id: Uuid,
    collection_id: Uuid,
    lock: bool,
) -> Result<Option<Collection>, GroupingError> {
    let sql = if lock {
        "SELECT collection_id, tenant_id, space_id, parent_id, name, depth
         FROM authoring.collections
         WHERE collection_id = $1 AND space_id = $2
         FOR UPDATE"
    } else {
        "SELECT collection_id, tenant_id, space_id, parent_id, name, depth
         FROM authoring.collections
         WHERE collection_id = $1 AND space_id = $2"
    };
    let row: Option<(Uuid, Uuid, Uuid, Option<Uuid>, String, i32)> = sqlx::query_as(sql)
        .bind(collection_id)
        .bind(space_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
    Ok(row.map(
        |(collection_id, tenant_id, space_id, parent_id, name, depth)| Collection {
            collection_id,
            tenant_id,
            space_id,
            parent_id,
            name,
            depth,
            pages: Vec::new(),
        },
    ))
}

fn db(err: sqlx::Error) -> GroupingError {
    if let sqlx::Error::Database(inner) = &err {
        match inner.constraint() {
            Some("tags_name_unique") => return GroupingError::TagTaken,
            Some("collections_depth_max") => {
                return GroupingError::TooDeep(CollectionDepth::TOO_DEEP);
            }
            _ => {}
        }
    }
    GroupingError::Database(err.to_string())
}
