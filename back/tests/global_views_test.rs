//! global-query/save-global-views — a cross-database query saved as a
//! view: owned, private until shared, reopened with the same answer,
//! answered for whoever opens it, and refused a wall.
//!
//! Each test works in its own far-future year so parallel suites never
//! see each other's index rows.

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::routing::{get, post};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{connect_pool, read_json, user_identity};

use devotion_back::api::rest;
use devotion_back::middleware::auth::{DeviceRoute, device_route};
use devotion_back::services::permission_service::{PermissionGraph, PermissionGraphExt};

/// The caller is named by `x-test-user`; the permission graph is
/// rebuilt from the database for every request.
fn app(pool: PgPool) -> Router {
    use axum::extract::Request as AxumRequest;
    use axum::middleware::Next;
    let graph_pool = pool.clone();
    Router::new()
        .route("/api/global-views", post(rest::global_views::create))
        .route(
            "/api/global-views/{id}/results",
            get(rest::global_views::results),
        )
        .route(
            "/api/global-views/{id}/query",
            axum::routing::put(rest::global_views::set_query),
        )
        .route("/api/pages", get(rest::blocks::list_page_tree))
        .route("/api/blocks/trash", get(rest::blocks::list_trashed_pages))
        .route(
            "/api/blocks/{id}",
            get(rest::blocks::get_block)
                .patch(rest::blocks::update_block)
                .delete(rest::blocks::delete_block),
        )
        .route("/api/blocks/{id}/restore", post(rest::blocks::restore_page))
        .route(
            "/api/blocks/{id}/permanent",
            axum::routing::delete(rest::blocks::permanent_delete_block),
        )
        .with_state(pool)
        .layer(axum::middleware::from_fn(
            move |mut req: AxumRequest, next: Next| {
                let pool = graph_pool.clone();
                async move {
                    let user = req
                        .headers()
                        .get("x-test-user")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.parse::<Uuid>().ok());
                    if let Some(user) = user {
                        req.extensions_mut().insert(user_identity(user));
                    }
                    let graph = PermissionGraph::build_from_db(&pool).await.expect("graph");
                    req.extensions_mut()
                        .insert::<PermissionGraphExt>(std::sync::Arc::new(graph));
                    next.run(req).await
                }
            },
        ))
}

async fn call(
    pool: &PgPool,
    user: Uuid,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("x-test-user", user.to_string());
    let req = match body {
        Some(b) => req
            .header("content-type", "application/json")
            .body(Body::from(b.to_string()))
            .unwrap(),
        None => req.body(Body::empty()).unwrap(),
    };
    let res = app(pool.clone()).oneshot(req).await.unwrap();
    let status = res.status();
    if status == StatusCode::NO_CONTENT {
        return (status, Value::Null);
    }
    (status, read_json(res).await)
}

async fn grant(pool: &PgPool, block: Uuid, relation: &str, user: Uuid) {
    sqlx::query(
        "INSERT INTO permissions (object_type, object_id, relation, subject_type, subject_id) \
         VALUES ('block', $1, $2, 'user', $3)",
    )
    .bind(block)
    .bind(relation)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
}

async fn database(pool: &PgPool, owner: Uuid, title: &str, schema: Value) -> Uuid {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO blocks (type, properties) VALUES ('collection', $1) RETURNING id",
    )
    .bind(json!({ "title": title, "schema": schema }))
    .fetch_one(pool)
    .await
    .unwrap();
    grant(pool, id, "owner", owner).await;
    id
}

async fn entry(pool: &PgPool, db: Uuid, title: &str, values: Value) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO blocks (type, parent_id, properties) VALUES ('page', $1, $2) RETURNING id",
    )
    .bind(db)
    .bind(json!({ "title": title, "values": values }))
    .fetch_one(pool)
    .await
    .unwrap()
}

fn deadline_schema() -> Value {
    json!([{ "name": "Due", "type": "date", "semanticTags": ["is-deadline"] }])
}

fn year_query(y: u32) -> Value {
    json!({
        "tags": ["is-deadline"],
        "conditions": [
            { "kind": "date", "op": "gte", "value": format!("{y}-01-01T00:00:00Z") },
            { "kind": "date", "op": "lt", "value": format!("{}-01-01T00:00:00Z", y + 1) },
        ],
    })
}

async fn create_view(pool: &PgPool, user: Uuid, body: Value) -> Uuid {
    let (status, res) = call(pool, user, Method::POST, "/api/global-views", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{res}");
    res["data"]["id"].as_str().unwrap().parse().unwrap()
}

async fn results(pool: &PgPool, user: Uuid, view: Uuid) -> (StatusCode, Vec<String>) {
    let (status, res) = call(
        pool,
        user,
        Method::GET,
        &format!("/api/global-views/{view}/results"),
        None,
    )
    .await;
    let titles = res["data"]["matches"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|m| m["entryTitle"].as_str().unwrap().to_string())
                .collect()
        })
        .unwrap_or_default();
    (status, titles)
}

/// Every id of a paged list, following the cursor.
async fn all_ids(pool: &PgPool, user: Uuid, path: &str) -> Vec<String> {
    let mut ids = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let uri = match &cursor {
            Some(c) => format!("{path}?cursor={c}"),
            None => path.to_string(),
        };
        let (status, res) = call(pool, user, Method::GET, &uri, None).await;
        assert_eq!(status, StatusCode::OK, "{res}");
        for b in res["data"].as_array().unwrap() {
            ids.push(b["id"].as_str().unwrap().to_string());
        }
        match res["nextCursor"].as_str() {
            Some(c) => cursor = Some(c.to_string()),
            None => return ids,
        }
    }
}

#[tokio::test]
async fn a_saved_view_reopens_with_the_same_answer_and_follows_the_data() {
    let Some(pool) = connect_pool("global_views").await else {
        return;
    };
    let me = Uuid::new_v4();
    let bills = database(&pool, me, "Bills", deadline_schema()).await;
    let admin = database(&pool, me, "Admin", deadline_schema()).await;
    entry(
        &pool,
        bills,
        "Electricity",
        json!({ "Due": "2401-03-10T00:00:00Z" }),
    )
    .await;
    entry(
        &pool,
        admin,
        "Passport",
        json!({ "Due": "2401-02-01T00:00:00Z" }),
    )
    .await;
    entry(
        &pool,
        bills,
        "Another year",
        json!({ "Due": "2402-01-01T00:00:00Z" }),
    )
    .await;

    let view = create_view(
        &pool,
        me,
        json!({ "title": "Deadlines 2401", "query": year_query(2401) }),
    )
    .await;
    let (status, first) = results(&pool, me, view).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(first, vec!["Passport", "Electricity"]);
    // Reopened later: same answer.
    assert_eq!(results(&pool, me, view).await.1, first);

    // A matching entry changes: the next open reflects it.
    let tax = entry(
        &pool,
        admin,
        "Taxes",
        json!({ "Due": "2401-01-15T00:00:00Z" }),
    )
    .await;
    assert_eq!(
        results(&pool, me, view).await.1,
        vec!["Taxes", "Passport", "Electricity"]
    );
    sqlx::query("UPDATE blocks SET properties = properties || $2 WHERE id = $1")
        .bind(tax)
        .bind(json!({ "values": { "Due": "2402-06-01T00:00:00Z" } }))
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        results(&pool, me, view).await.1,
        vec!["Passport", "Electricity"]
    );

    // Changing the saved question changes the answer and keeps the name.
    let (status, res) = call(
        &pool,
        me,
        Method::PUT,
        &format!("/api/global-views/{view}/query"),
        Some(year_query(2402)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{res}");
    assert_eq!(res["data"]["properties"]["title"], "Deadlines 2401");
    assert_eq!(
        results(&pool, me, view).await.1,
        vec!["Another year", "Taxes"]
    );
}

#[tokio::test]
async fn a_view_is_private_and_answers_with_the_readers_access_once_shared() {
    let Some(pool) = connect_pool("global_views").await else {
        return;
    };
    let alice = Uuid::new_v4();
    let bob = Uuid::new_v4();
    let hers = database(&pool, alice, "Alice's", deadline_schema()).await;
    let his = database(&pool, bob, "Bob's", deadline_schema()).await;
    entry(
        &pool,
        hers,
        "Alice secret",
        json!({ "Due": "2403-05-01T00:00:00Z" }),
    )
    .await;
    entry(
        &pool,
        his,
        "Bob thing",
        json!({ "Due": "2403-06-01T00:00:00Z" }),
    )
    .await;
    let view = create_view(&pool, alice, json!({ "query": year_query(2403) })).await;

    // Bob cannot tell the view exists: 404 everywhere, like a random id.
    let (status, _) = results(&pool, bob, view).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (unknown, _) = results(&pool, bob, Uuid::new_v4()).await;
    assert_eq!(unknown, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &pool,
        bob,
        Method::GET,
        &format!("/api/blocks/{view}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &pool,
        bob,
        Method::PUT,
        &format!("/api/global-views/{view}/query"),
        Some(year_query(2403)),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(
        !all_ids(&pool, bob, "/api/pages")
            .await
            .contains(&view.to_string())
    );
    assert!(
        all_ids(&pool, alice, "/api/pages")
            .await
            .contains(&view.to_string())
    );

    // Shared with Bob: he gets his own answer, never Alice's entries.
    grant(&pool, view, "viewer", bob).await;
    assert_eq!(results(&pool, bob, view).await.1, vec!["Bob thing"]);
    assert_eq!(results(&pool, alice, view).await.1, vec!["Alice secret"]);
    // A viewer cannot rewrite the question.
    let (status, _) = call(
        &pool,
        bob,
        Method::PUT,
        &format!("/api/global-views/{view}/query"),
        Some(year_query(2404)),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_malformed_question_is_refused_on_create_and_on_update_and_the_generic_patch_refuses_it()
{
    let Some(pool) = connect_pool("global_views").await else {
        return;
    };
    let me = Uuid::new_v4();
    let bad = [
        json!({ "tags": [] }),
        json!({ "tags": ["is-nonsense"] }),
        json!({ "tags": ["is-deadline"], "conditions": [{ "kind": "date", "op": "contains", "value": "2400-01-01T00:00:00Z" }] }),
        json!({ "tags": ["is-amount"], "conditions": [{ "kind": "number", "op": "gt", "value": "ten" }] }),
        json!({ "tags": ["is-deadline"], "extra": true }),
    ];
    for q in &bad {
        let (status, res) = call(
            &pool,
            me,
            Method::POST,
            "/api/global-views",
            Some(json!({ "query": q })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "create {q}: {res}");
    }
    let view = create_view(&pool, me, json!({})).await;
    for q in &bad {
        let (status, res) = call(
            &pool,
            me,
            Method::PUT,
            &format!("/api/global-views/{view}/query"),
            Some(q.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "update {q}: {res}");
    }
    let (status, _) = call(
        &pool,
        me,
        Method::PATCH,
        &format!("/api/blocks/{view}"),
        Some(json!({ "properties": { "query": { "tags": ["is-nonsense"] } } })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // The stored question is still the default one, and still runs.
    let (status, _) = results(&pool, me, view).await;
    assert_eq!(status, StatusCode::OK);

    // Renaming through the generic route still works.
    let (status, res) = call(
        &pool,
        me,
        Method::PATCH,
        &format!("/api/blocks/{view}"),
        Some(json!({ "properties": { "title": "Renamed" } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{res}");
    assert_eq!(res["data"]["properties"]["title"], "Renamed");
    assert!(res["data"]["properties"]["query"].is_object());

    // The results route only answers for views.
    let page: Uuid = sqlx::query_scalar(
        "INSERT INTO blocks (type, properties) VALUES ('page', '{}') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    grant(&pool, page, "owner", me).await;
    let (status, _) = results(&pool, me, page).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_trashed_view_leaves_the_sidebar_for_the_trash() {
    let Some(pool) = connect_pool("global_views").await else {
        return;
    };
    let me = Uuid::new_v4();
    let view = create_view(&pool, me, json!({ "title": "Gone soon" })).await;
    let (status, _) = call(
        &pool,
        me,
        Method::DELETE,
        &format!("/api/blocks/{view}"),
        None,
    )
    .await;
    assert!(status.is_success(), "{status}");
    let id = view.to_string();
    assert!(!all_ids(&pool, me, "/api/pages").await.contains(&id));
    assert!(all_ids(&pool, me, "/api/blocks/trash").await.contains(&id));
    let (status, _) = results(&pool, me, view).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Restored: back in the sidebar with its question, and answering.
    let (status, res) = call(
        &pool,
        me,
        Method::POST,
        &format!("/api/blocks/{view}/restore"),
        None,
    )
    .await;
    assert!(status.is_success(), "{status} {res}");
    assert!(all_ids(&pool, me, "/api/pages").await.contains(&id));
    let (status, _) = results(&pool, me, view).await;
    assert_eq!(status, StatusCode::OK);

    // Trashed again and deleted for good: its grants go with it.
    call(
        &pool,
        me,
        Method::DELETE,
        &format!("/api/blocks/{view}"),
        None,
    )
    .await;
    let (status, res) = call(
        &pool,
        me,
        Method::DELETE,
        &format!("/api/blocks/{view}/permanent"),
        None,
    )
    .await;
    assert!(status.is_success(), "{status} {res}");
    let tuples: i64 = sqlx::query_scalar("SELECT count(*) FROM permissions WHERE object_id = $1")
        .bind(view)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(tuples, 0);
    assert!(!all_ids(&pool, me, "/api/blocks/trash").await.contains(&id));
}

#[test]
fn a_wall_reaches_no_saved_view_route() {
    let id = Uuid::new_v4();
    assert_eq!(
        device_route(&Method::POST, "/api/global-views"),
        DeviceRoute::Hidden
    );
    assert_eq!(
        device_route(&Method::GET, &format!("/api/global-views/{id}/results")),
        DeviceRoute::Hidden
    );
    assert_eq!(
        device_route(&Method::PUT, &format!("/api/global-views/{id}/query")),
        DeviceRoute::Hidden
    );
}
