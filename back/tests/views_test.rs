//! Integration tests for named collection views
//! (`databases/manage-named-views`): several named views per database,
//! each with its own settings, reorderable, duplicable, deletable, and
//! the open one remembered.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{get, post};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::connect_pool;

fn routes() -> Router<PgPool> {
    use devotion_back::api::rest::{blocks, collections};
    Router::new()
        .route(
            "/api/blocks/collections",
            post(collections::create_database),
        )
        .route("/api/blocks/{id}", get(blocks::get_block))
        .route(
            "/api/blocks/{id}/properties",
            post(collections::add_property),
        )
        .route(
            "/api/blocks/{id}/view-config",
            axum::routing::patch(collections::update_view_config),
        )
        .route(
            "/api/blocks/{id}/active-view",
            axum::routing::patch(collections::update_active_view),
        )
        .route("/api/blocks/{id}/views", post(collections::create_view))
        .route(
            "/api/blocks/{id}/view-order",
            axum::routing::patch(collections::reorder_views),
        )
        .route(
            "/api/blocks/{id}/view-name",
            axum::routing::patch(collections::rename_view),
        )
        .route(
            "/api/blocks/{id}/view-duplicate",
            post(collections::duplicate_view),
        )
        .route(
            "/api/blocks/{id}/view",
            axum::routing::delete(collections::delete_view),
        )
}

/// Router whose permission graph is rebuilt from the database on every
/// request (`common::as_test_user`).
fn app(pool: PgPool) -> Router {
    common::as_test_user(routes().with_state(pool.clone()), pool)
}

async fn setup_pool() -> Option<PgPool> {
    // Freshly-minted UUIDs per test; never wipe rows (tests run in
    // parallel).
    connect_pool("views").await
}

fn json_request(method: &str, uri: &str, body: Option<serde_json::Value>) -> Request<Body> {
    let builder = Request::builder().method(method).uri(uri);
    match body {
        Some(b) => builder
            .header("content-type", "application/json")
            .body(Body::from(b.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    }
}

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, serde_json::Value) {
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let body = axum::body::to_bytes(res.into_body(), common::MAX_TEST_BODY)
        .await
        .unwrap();
    let json = if body.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null)
    };
    (status, json)
}

fn id_of(v: &serde_json::Value) -> Uuid {
    v["data"]["id"].as_str().unwrap().parse().unwrap()
}

/// A database with a Title and an Amount (number) column, owned by the
/// test user.
async fn create_database(app: &Router) -> Uuid {
    let (status, body) = send(app, json_request("POST", "/api/blocks/collections", None)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let id = id_of(&body);
    let (status, body) = send(
        app,
        json_request(
            "POST",
            &format!("/api/blocks/{id}/properties"),
            Some(serde_json::json!({ "name": "Amount", "type": "number" })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    id
}

async fn create_view(app: &Router, collection: Uuid, view_type: &str, name: &str) -> Uuid {
    let (status, body) = send(
        app,
        json_request(
            "POST",
            &format!("/api/blocks/{collection}/views"),
            Some(serde_json::json!({ "viewType": view_type, "name": name })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    id_of(&body)
}

async fn list_views(pool: &PgPool, collection: Uuid) -> Vec<devotion_back::db::blocks::BlockRow> {
    let graph = devotion_back::services::permission_service::PermissionGraph::empty();
    devotion_back::services::view_service::list_views(pool, &graph, collection)
        .await
        .unwrap()
}

fn amount_filter(value: i64) -> serde_json::Value {
    serde_json::json!({
        "viewType": "table",
        "filters": [{ "property": "Amount", "operator": "gt", "value": value }]
    })
}

#[tokio::test]
async fn two_tables_keep_their_own_name_and_filters_and_the_open_one_comes_back() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let app = app(pool.clone());
    let db = create_database(&app).await;

    let week = create_view(&app, db, "table", "This week").await;
    let big = create_view(&app, db, "table", "Big spends").await;
    for (view, value) in [(week, 10), (big, 1000)] {
        let (status, body) = send(
            &app,
            json_request(
                "PATCH",
                &format!("/api/blocks/{view}/view-config"),
                Some(amount_filter(value)),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let (status, _) = send(
        &app,
        json_request(
            "PATCH",
            &format!("/api/blocks/{db}/active-view"),
            Some(serde_json::json!({ "activeViewId": big })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // "Coming back": re-read everything from the server.
    let (_, collection) = send(
        &app,
        json_request("GET", &format!("/api/blocks/{db}"), None),
    )
    .await;
    assert_eq!(
        collection["data"]["properties"]["activeViewId"],
        big.to_string()
    );

    let views = list_views(&pool, db).await;
    let names: Vec<&str> = views
        .iter()
        .map(|v| v.properties["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["This week", "Big spends"]);
    assert_eq!(views[0].properties["filters"][0]["value"], 10);
    assert_eq!(views[1].properties["filters"][0]["value"], 1000);
    // Renaming keeps the settings.
    let (status, body) = send(
        &app,
        json_request(
            "PATCH",
            &format!("/api/blocks/{week}/view-name"),
            Some(serde_json::json!({ "name": "  Cette semaine  " })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["properties"]["name"], "Cette semaine");
    assert_eq!(body["data"]["properties"]["filters"][0]["value"], 10);
}

#[tokio::test]
async fn rename_refuses_an_empty_name() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let app = app(pool.clone());
    let db = create_database(&app).await;
    let view = create_view(&app, db, "kanban", "Board").await;
    let (status, _) = send(
        &app,
        json_request(
            "PATCH",
            &format!("/api/blocks/{view}/view-name"),
            Some(serde_json::json!({ "name": "   " })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn reorder_requires_exactly_the_views_of_this_database() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let app = app(pool.clone());
    let db = create_database(&app).await;
    let other_db = create_database(&app).await;
    let a = create_view(&app, db, "table", "A").await;
    let b = create_view(&app, db, "gallery", "B").await;
    let foreign = create_view(&app, other_db, "table", "Foreign").await;

    let reorder = |ids: Vec<Uuid>| {
        json_request(
            "PATCH",
            &format!("/api/blocks/{db}/view-order"),
            Some(serde_json::json!({ "viewIds": ids })),
        )
    };
    for bad in [
        vec![b],
        vec![b, a, a],
        vec![b, foreign],
        vec![b, a, foreign],
    ] {
        let (status, _) = send(&app, reorder(bad.clone())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad:?} must be refused");
    }
    let (status, body) = send(&app, reorder(vec![b, a])).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let order: Vec<Uuid> = list_views(&pool, db).await.iter().map(|v| v.id).collect();
    assert_eq!(order, [b, a]);
    // The other database was not touched.
    let other: Vec<Uuid> = list_views(&pool, other_db)
        .await
        .iter()
        .map(|v| v.id)
        .collect();
    assert_eq!(other, [foreign]);
}

#[tokio::test]
async fn active_view_must_belong_to_the_database() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let app = app(pool.clone());
    let db = create_database(&app).await;
    let other_db = create_database(&app).await;
    let foreign = create_view(&app, other_db, "table", "Foreign").await;
    let (status, _) = send(
        &app,
        json_request(
            "PATCH",
            &format!("/api/blocks/{db}/active-view"),
            Some(serde_json::json!({ "activeViewId": foreign })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn duplicate_copies_the_settings_right_after_the_original() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let app = app(pool.clone());
    let db = create_database(&app).await;
    let first = create_view(&app, db, "table", "Spends").await;
    let last = create_view(&app, db, "calendar", "Agenda").await;
    send(
        &app,
        json_request(
            "PATCH",
            &format!("/api/blocks/{first}/view-config"),
            Some(amount_filter(50)),
        ),
    )
    .await;

    let (status, body) = send(
        &app,
        json_request("POST", &format!("/api/blocks/{first}/view-duplicate"), None),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let copy = id_of(&body);

    let views = list_views(&pool, db).await;
    let order: Vec<Uuid> = views.iter().map(|v| v.id).collect();
    assert_eq!(order, [first, copy, last]);
    assert_eq!(views[1].properties["name"], "Spends (copie)");
    assert_eq!(
        views[1].properties["filters"],
        views[0].properties["filters"]
    );
}

#[tokio::test]
async fn deleting_keeps_at_least_one_view_and_forgets_a_deleted_open_view() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let app = app(pool.clone());
    let db = create_database(&app).await;
    let keep = create_view(&app, db, "table", "Keep").await;
    let gone = create_view(&app, db, "kanban", "Gone").await;
    send(
        &app,
        json_request(
            "PATCH",
            &format!("/api/blocks/{db}/active-view"),
            Some(serde_json::json!({ "activeViewId": gone })),
        ),
    )
    .await;

    let (status, _) = send(
        &app,
        json_request("DELETE", &format!("/api/blocks/{gone}/view"), None),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, collection) = send(
        &app,
        json_request("GET", &format!("/api/blocks/{db}"), None),
    )
    .await;
    assert!(
        collection["data"]["properties"]
            .get("activeViewId")
            .is_none()
    );
    // Schema survived the cleanup.
    assert!(collection["data"]["properties"]["schema"].is_array());

    let (status, _) = send(
        &app,
        json_request("DELETE", &format!("/api/blocks/{keep}/view"), None),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "the last view cannot be deleted"
    );
    let ids: Vec<Uuid> = list_views(&pool, db).await.iter().map(|v| v.id).collect();
    assert_eq!(ids, [keep]);
}

#[tokio::test]
async fn hidden_columns_are_canonicalised_and_never_block_a_save() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let app = app(pool.clone());
    let db = create_database(&app).await;
    let view = create_view(&app, db, "table", "Lean").await;
    let (status, body) = send(
        &app,
        json_request(
            "PATCH",
            &format!("/api/blocks/{view}/view-config"),
            Some(serde_json::json!({
                "viewType": "table",
                // Wrong case, a column that no longer exists, and the
                // title column (which cannot be hidden).
                "hiddenProperties": ["amount", "Ghost", "Title", "AMOUNT"]
            })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["data"]["properties"]["hiddenProperties"],
        serde_json::json!(["Amount"])
    );
    assert_eq!(
        body["data"]["properties"]["name"], "Lean",
        "name survives a config write"
    );
}

#[tokio::test]
async fn a_stranger_cannot_see_or_touch_the_views() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let app = app(pool.clone());
    let db = create_database(&app).await;
    let view = create_view(&app, db, "table", "Mine").await;
    let other = create_view(&app, db, "table", "Also mine").await;

    let stranger = common::user_identity(Uuid::new_v4());
    let as_stranger = |mut req: Request<Body>| {
        req.extensions_mut().insert(stranger.clone());
        req
    };
    let attempts = [
        json_request(
            "POST",
            &format!("/api/blocks/{db}/views"),
            Some(serde_json::json!({ "viewType": "table" })),
        ),
        json_request(
            "PATCH",
            &format!("/api/blocks/{view}/view-name"),
            Some(serde_json::json!({ "name": "Stolen" })),
        ),
        json_request("POST", &format!("/api/blocks/{view}/view-duplicate"), None),
        json_request("DELETE", &format!("/api/blocks/{view}/view"), None),
        json_request(
            "PATCH",
            &format!("/api/blocks/{db}/view-order"),
            Some(serde_json::json!({ "viewIds": [other, view] })),
        ),
        json_request(
            "PATCH",
            &format!("/api/blocks/{db}/active-view"),
            Some(serde_json::json!({ "activeViewId": other })),
        ),
    ];
    for req in attempts {
        let uri = req.uri().to_string();
        let (status, _) = send(&app, as_stranger(req)).await;
        assert_eq!(
            status,
            StatusCode::NOT_FOUND,
            "{uri} must 404 for a stranger"
        );
    }
    let names: Vec<String> = list_views(&pool, db)
        .await
        .iter()
        .map(|v| v.properties["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(names, ["Mine", "Also mine"]);
}

/// The server keeps ONE permission graph for its whole life. A view
/// created at runtime must be reachable through it straight away, not
/// only after the next boot rebuilds the graph from the database.
#[tokio::test]
async fn new_views_are_editable_through_a_long_lived_permission_graph() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    use devotion_back::services::permission_service::{PermissionGraph, PermissionGraphExt};
    let graph: PermissionGraphExt =
        std::sync::Arc::new(PermissionGraph::build_from_db(&pool).await.unwrap());
    let app = common::as_test_user(
        routes()
            .with_state(pool.clone())
            .layer(axum::Extension(graph.clone())),
        pool.clone(),
    );
    let db = create_database(&app).await;

    // The lazy default view, the created one, and a duplicate.
    let default = devotion_back::services::view_service::list_views(&pool, &graph, db)
        .await
        .unwrap()[0]
        .id;
    let created = create_view(&app, db, "table", "Created").await;
    let (_, body) = send(
        &app,
        json_request(
            "POST",
            &format!("/api/blocks/{created}/view-duplicate"),
            None,
        ),
    )
    .await;
    let copy = id_of(&body);

    for view in [default, created, copy] {
        let (status, body) = send(
            &app,
            json_request(
                "PATCH",
                &format!("/api/blocks/{view}/view-config"),
                Some(amount_filter(1)),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "view {view}: {body}");
    }
}

/// Migration 013 on a database created before named views: every view
/// is named after its presentation, gets a distinct position in the old
/// tab order, keeps its filters, and the remembered tab becomes the id
/// of the matching view.
#[tokio::test]
async fn migration_013_names_existing_views_and_keeps_their_settings() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = Uuid::new_v4();
    let kanban = Uuid::new_v4();
    let table = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO blocks (id, type, properties, encryption_tier) VALUES ($1, 'collection', $2, 1)",
    )
    .bind(collection)
    .bind(serde_json::json!({ "schema": [], "activeViewType": "kanban" }))
    .execute(&pool)
    .await
    .unwrap();
    // Kanban created first: the old fixed tab order (table first) must
    // win over creation order.
    for (id, props) in [
        (
            kanban,
            serde_json::json!({ "viewType": "kanban", "groupBy": "Status" }),
        ),
        (
            table,
            serde_json::json!({ "viewType": "table", "sorts": [{ "property": "Amount", "direction": "desc" }] }),
        ),
    ] {
        sqlx::query(
            "INSERT INTO blocks (id, type, parent_id, properties, encryption_tier) \
             VALUES ($1, 'collection-view', $2, $3, 1)",
        )
        .bind(id)
        .bind(collection)
        .bind(props)
        .execute(&pool)
        .await
        .unwrap();
    }

    // Run the migration body scoped to this fixture, so rows of tests
    // running in parallel are left alone.
    let sql = include_str!("../migrations/013_named_collection_views.sql");
    let scoped = sql
        .replace(
            "    FROM blocks\n    WHERE type = 'collection-view'\n",
            &format!("    FROM blocks\n    WHERE type = 'collection-view' AND parent_id = '{collection}'\n"),
        )
        .replace(
            "WHERE c.type = 'collection'\n",
            &format!("WHERE c.type = 'collection' AND c.id = '{collection}'\n"),
        );
    assert_eq!(
        scoped.matches(&collection.to_string()).count(),
        2,
        "fixture scoping must apply"
    );
    sqlx::raw_sql(&scoped).execute(&pool).await.unwrap();

    let views = list_views(&pool, collection).await;
    let summary: Vec<(Uuid, &str, f64)> = views
        .iter()
        .map(|v| (v.id, v.properties["name"].as_str().unwrap(), v.sort_order))
        .collect();
    assert_eq!(summary, [(table, "Table", 0.0), (kanban, "Kanban", 1.0)]);
    assert_eq!(views[1].properties["groupBy"], "Status");
    assert_eq!(views[0].properties["sorts"][0]["direction"], "desc");

    let row = devotion_back::db::blocks::get_block(&pool, collection)
        .await
        .unwrap();
    assert_eq!(row.properties["activeViewId"], kanban.to_string());
    assert!(row.properties.get("activeViewType").is_none());
}
