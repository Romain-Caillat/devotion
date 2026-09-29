//! polish-columns — deleting a database column, and hiding Kanban
//! columns in a view.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{get, patch, post};
use devotion_back::db::blocks;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::connect_pool;

fn routes() -> Router<PgPool> {
    use devotion_back::api::rest::{blocks, collections, linked_views};
    Router::new()
        .route(
            "/api/blocks/collections",
            post(collections::create_database),
        )
        .route("/api/blocks/{id}", get(blocks::get_block))
        .route(
            "/api/blocks/{id}/properties",
            post(collections::add_property).delete(collections::delete_property),
        )
        .route(
            "/api/blocks/{id}/view-config",
            patch(collections::update_view_config),
        )
        .route(
            "/api/blocks/{id}/view-duplicate",
            post(collections::duplicate_view),
        )
        .route(
            "/api/blocks/{id}/linked-view-config",
            patch(linked_views::update_config),
        )
}

fn app(pool: PgPool) -> Router {
    common::as_test_user(routes().with_state(pool.clone()), pool)
}

fn request(method: &str, uri: &str, body: Option<Value>) -> Request<Body> {
    let builder = Request::builder().method(method).uri(uri);
    match body {
        Some(b) => builder
            .header("content-type", "application/json")
            .body(Body::from(b.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    }
}

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, Value) {
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let body = axum::body::to_bytes(res.into_body(), common::MAX_TEST_BODY)
        .await
        .unwrap();
    let json = serde_json::from_slice(&body).unwrap_or(Value::Null);
    (status, json)
}

struct Fixture {
    db: Uuid,
    todo: Uuid,
    done: Uuid,
}

/// A database with Title, Amount (number) and Status (select: Todo,
/// Done), owned by the test user.
async fn database(app: &Router) -> Fixture {
    let (status, body) = send(app, request("POST", "/api/blocks/collections", None)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let db: Uuid = body["data"]["id"].as_str().unwrap().parse().unwrap();
    let (todo, done) = (Uuid::new_v4(), Uuid::new_v4());
    for prop in [
        json!({ "name": "Amount", "type": "number" }),
        json!({ "name": "Status", "type": "select",
                "options": [{ "id": todo, "name": "Todo" }, { "id": done, "name": "Done" }] }),
    ] {
        let (status, body) = send(
            app,
            request("POST", &format!("/api/blocks/{db}/properties"), Some(prop)),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
    }
    Fixture { db, todo, done }
}

async fn entry(pool: &PgPool, db: Uuid, values: Value) -> Uuid {
    blocks::create_block(
        pool,
        "page",
        Some(db),
        json!({ "title": "E", "values": values }),
        0,
    )
    .await
    .unwrap()
    .id
}

async fn props(pool: &PgPool, id: Uuid) -> Value {
    let (p,): (Value,) = sqlx::query_as("SELECT properties FROM blocks WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap();
    p
}

fn schema_names(p: &Value) -> Vec<String> {
    p["schema"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn deleting_a_column_removes_it_everywhere_it_was_named() {
    let Some(pool) = connect_pool("delete_property").await else {
        return;
    };
    let app = app(pool.clone());
    let f = database(&app).await;

    let alive = entry(&pool, f.db, json!({ "Amount": 3, "Status": "Todo" })).await;
    let trashed = entry(&pool, f.db, json!({ "Amount": 9 })).await;
    blocks::soft_delete_block(&pool, trashed).await.unwrap();
    sqlx::query("INSERT INTO block_revisions (block_id, properties) VALUES ($1, $2)")
        .bind(alive)
        .bind(json!({ "title": "E", "values": { "Amount": 1, "Status": "Done" } }))
        .execute(&pool)
        .await
        .unwrap();

    // A view that names Amount everywhere, plus an unrelated stale
    // filter that must not block the delete; a trashed view; a linked
    // view of the database on some page.
    let view = blocks::create_block(
        &pool,
        "collection-view",
        Some(f.db),
        json!({
            "name": "Mine", "viewType": "table",
            "filters": [
                { "property": "amount", "operator": "gt", "value": 1 },
                { "property": "Ghost", "operator": "equals", "value": "x" }
            ],
            "sorts": [{ "property": "Amount", "direction": "asc" },
                      { "property": "Status", "direction": "desc" }],
            "groupBy": "Amount",
            "hiddenProperties": ["Amount", "Status"],
        }),
        0,
    )
    .await
    .unwrap()
    .id;
    let trashed_view = blocks::create_block(
        &pool,
        "collection-view",
        Some(f.db),
        json!({ "name": "Old", "viewType": "table",
                "sorts": [{ "property": "Amount", "direction": "asc" }] }),
        0,
    )
    .await
    .unwrap()
    .id;
    blocks::soft_delete_block(&pool, trashed_view)
        .await
        .unwrap();
    let page = blocks::create_block(&pool, "page", None, json!({ "title": "Host" }), 0)
        .await
        .unwrap()
        .id;
    let linked = blocks::create_block(
        &pool,
        "linked-view",
        Some(page),
        json!({ "sourceCollectionId": f.db.to_string(), "viewType": "table",
                "filters": [{ "property": "Amount", "operator": "gt", "value": 0 }] }),
        0,
    )
    .await
    .unwrap()
    .id;

    let (status, body) = send(
        &app,
        request(
            "DELETE",
            &format!("/api/blocks/{}/properties", f.db),
            Some(json!({ "name": "AMOUNT" })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        schema_names(&body["data"]["properties"]),
        ["Title", "Status"]
    );

    assert_eq!(
        props(&pool, alive).await["values"],
        json!({ "Status": "Todo" })
    );
    assert_eq!(props(&pool, trashed).await["values"], json!({}));
    let (rev,): (Value,) =
        sqlx::query_as("SELECT properties FROM block_revisions WHERE block_id = $1")
            .bind(alive)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(rev["values"], json!({ "Status": "Done" }));

    let v = props(&pool, view).await;
    assert_eq!(
        v["filters"],
        json!([{ "property": "Ghost", "operator": "equals", "value": "x" }])
    );
    assert_eq!(
        v["sorts"],
        json!([{ "property": "Status", "direction": "desc" }])
    );
    assert!(v.get("groupBy").is_none());
    assert_eq!(v["hiddenProperties"], json!(["Status"]));
    assert_eq!(v["name"], "Mine");
    assert_eq!(props(&pool, trashed_view).await["sorts"], json!([]));
    let l = props(&pool, linked).await;
    assert_eq!(l["filters"], json!([]));
    assert_eq!(l["sourceCollectionId"], f.db.to_string());

    // A new column of the same name starts empty.
    let (status, _) = send(
        &app,
        request(
            "POST",
            &format!("/api/blocks/{}/properties", f.db),
            Some(json!({ "name": "Amount", "type": "number" })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(props(&pool, alive).await["values"].get("Amount").is_none());

    // Deleting the grouped select forgets its hidden Kanban columns.
    let board = blocks::create_block(
        &pool,
        "collection-view",
        Some(f.db),
        json!({ "name": "Board", "viewType": "kanban", "groupBy": "Status",
                "hiddenOptions": [f.todo.to_string()] }),
        0,
    )
    .await
    .unwrap()
    .id;
    let (status, _) = send(
        &app,
        request(
            "DELETE",
            &format!("/api/blocks/{}/properties", f.db),
            Some(json!({ "name": "Status" })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let b = props(&pool, board).await;
    assert!(b.get("groupBy").is_none());
    assert_eq!(b["hiddenOptions"], json!([]));
}

#[tokio::test]
async fn the_title_cannot_be_deleted_and_strangers_see_nothing() {
    let Some(pool) = connect_pool("delete_property").await else {
        return;
    };
    let app = app(pool.clone());
    let f = database(&app).await;
    let uri = format!("/api/blocks/{}/properties", f.db);

    let (status, _) = send(
        &app,
        request("DELETE", &uri, Some(json!({ "name": "title" }))),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &app,
        request("DELETE", &uri, Some(json!({ "name": "Ghost" }))),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let mut req = request("DELETE", &uri, Some(json!({ "name": "Amount" })));
    req.extensions_mut()
        .insert(common::user_identity(Uuid::new_v4()));
    let (status, _) = send(&app, req).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        schema_names(&props(&pool, f.db).await),
        ["Title", "Amount", "Status"]
    );
}

#[tokio::test]
async fn hidden_kanban_columns_are_kept_cleaned_and_cleared() {
    let Some(pool) = connect_pool("delete_property").await else {
        return;
    };
    let app = app(pool.clone());
    let f = database(&app).await;
    let view = blocks::create_block(
        &pool,
        "collection-view",
        Some(f.db),
        json!({ "name": "Board", "viewType": "kanban" }),
        0,
    )
    .await
    .unwrap()
    .id;
    let uri = format!("/api/blocks/{view}/view-config");

    let stranger_id = Uuid::new_v4();
    let (status, body) = send(
        &app,
        request(
            "PATCH",
            &uri,
            Some(json!({
                "viewType": "kanban", "groupBy": "Status",
                // Duplicate and an id that is no option: dropped.
                "hiddenOptions": [f.done, f.done, stranger_id]
            })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["properties"]["hiddenOptions"], json!([f.done]));

    // Switching the grouped column keeps the choice for later.
    let (_, body) = send(
        &app,
        request(
            "PATCH",
            &uri,
            Some(json!({ "viewType": "kanban", "hiddenOptions": [f.done] })),
        ),
    )
    .await;
    assert_eq!(body["data"]["properties"]["hiddenOptions"], json!([f.done]));

    // A duplicate keeps it.
    let (status, body) = send(
        &app,
        request("POST", &format!("/api/blocks/{view}/view-duplicate"), None),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["data"]["properties"]["hiddenOptions"], json!([f.done]));

    // Showing the last hidden column clears the key.
    let (_, body) = send(
        &app,
        request(
            "PATCH",
            &uri,
            Some(json!({ "viewType": "kanban", "groupBy": "Status", "hiddenOptions": [] })),
        ),
    )
    .await;
    assert!(
        body["data"]["properties"].get("hiddenOptions").is_none(),
        "{body}"
    );
}
