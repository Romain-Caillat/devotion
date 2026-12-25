use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use sqlx::PgPool;
use tower::ServiceExt;

mod common;
use common::{connect_pool, read_json};

fn app(pool: PgPool) -> Router {
    let router = Router::new()
        .route(
            "/api/blocks",
            axum::routing::post(devotion_back::api::rest::blocks::create_page),
        )
        .route(
            "/api/blocks/dashboards",
            axum::routing::post(devotion_back::api::rest::blocks::create_dashboard),
        )
        .route(
            "/api/blocks/pages/tree",
            get(devotion_back::api::rest::blocks::list_page_tree),
        )
        .route(
            "/api/blocks/{id}",
            get(devotion_back::api::rest::blocks::get_block)
                .patch(devotion_back::api::rest::blocks::update_block)
                .delete(devotion_back::api::rest::blocks::delete_block),
        )
        // Story 3.2: per-dashboard widget endpoints.
        .route(
            "/api/blocks/{id}/widgets",
            axum::routing::post(devotion_back::api::rest::blocks::add_widget),
        )
        .route(
            "/api/blocks/{id}/widgets/{widget_id}",
            axum::routing::patch(devotion_back::api::rest::blocks::patch_widget)
                .delete(devotion_back::api::rest::blocks::remove_widget),
        )
        // Story 3.4 — bulk geometry endpoint for the dashboard layout.
        // The `patch_layout_endpoint_*` integration tests below
        // exercise it end-to-end through this router.
        .route(
            "/api/blocks/{id}/layout",
            axum::routing::patch(devotion_back::api::rest::blocks::patch_layout),
        )
        .with_state(pool.clone());
    common::as_test_user(router, pool)
}

async fn setup_pool() -> Option<PgPool> {
    // NOTE — Story 3.2 update: removed the global `DELETE FROM blocks`
    // truncations that used to live here. Each test in this file
    // creates its own fixtures with fresh UUIDs (per-UUID isolation,
    // matching collections_test's posture), so the truncation was
    // unnecessary AND raced when test count + parallelism grew with
    // Story 3.2's widget tests. Running tests in parallel against a
    // shared pool now stays safe because every test reads/writes only
    // its own UUIDs.
    connect_pool("blocks").await
}

/// Every row of the paged tree: the shared test database outgrows one
/// page, so a freshly created row may sit past the first cursor.
async fn whole_tree(app: Router) -> Vec<serde_json::Value> {
    let mut rows = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let uri = match &cursor {
            Some(c) => format!("/api/blocks/pages/tree?limit=1000&cursor={c}"),
            None => "/api/blocks/pages/tree?limit=1000".to_string(),
        };
        let response = app
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let json = read_json(response).await;
        rows.extend(
            json["data"]
                .as_array()
                .expect("data should be an array")
                .iter()
                .cloned(),
        );
        match json["nextCursor"].as_str() {
            Some(c) => cursor = Some(c.to_string()),
            None => return rows,
        }
    }
}

#[tokio::test]
async fn create_page_returns_201() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let app = app(pool);

    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/blocks")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::CREATED);
    let json = read_json(response).await;
    assert_eq!(json["data"]["type"], "page");
    assert_eq!(json["data"]["properties"]["title"], "");
    assert!(json["data"]["id"].is_string());
}

#[tokio::test]
async fn get_block_returns_created_page() {
    let Some(pool) = setup_pool().await else {
        return;
    };

    let block = devotion_back::services::block_service::create_page(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/blocks/{}", block.id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    assert_eq!(json["data"]["id"], block.id.to_string());
}

#[tokio::test]
async fn update_block_changes_title_and_bumps_version() {
    let Some(pool) = setup_pool().await else {
        return;
    };

    let block = devotion_back::services::block_service::create_page(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let original_version = block.version;

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/blocks/{}", block.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "properties": { "title": "My Page" } }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    assert_eq!(json["data"]["properties"]["title"], "My Page");
    assert_eq!(json["data"]["version"], original_version + 1);
}

// ============================================================
// Story 3.1 — Dashboard block kind
// ============================================================

#[tokio::test]
async fn create_dashboard_returns_dashboard_block_with_default_properties() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let app = app(pool);

    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/blocks/dashboards")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::CREATED);
    let json = read_json(response).await;
    assert_eq!(json["data"]["type"], "dashboard");
    assert_eq!(json["data"]["properties"]["title"], "");
    let layout = json["data"]["properties"]["layout"].as_array();
    assert!(layout.is_some(), "layout should be present");
    assert_eq!(layout.unwrap().len(), 0, "layout should be empty on create");
    assert!(json["data"]["id"].is_string());
}

#[tokio::test]
async fn list_page_tree_includes_dashboards() {
    let Some(pool) = setup_pool().await else {
        return;
    };

    // Create one of each navigable kind so the tree returns three rows.
    let _page = devotion_back::services::block_service::create_page(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let _collection = devotion_back::services::collection_service::create_database(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
        None,
    )
    .await
    .unwrap();
    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();

    let rows = whole_tree(app(pool)).await;
    let kinds: Vec<&str> = rows.iter().filter_map(|r| r["type"].as_str()).collect();
    assert!(
        kinds.contains(&"dashboard"),
        "expected dashboard in list_page_tree, got {kinds:?}"
    );
    let dashboard_row = rows
        .iter()
        .find(|r| r["id"].as_str() == Some(&dashboard.id.to_string()))
        .expect("dashboard should appear in the tree");
    assert_eq!(dashboard_row["type"], "dashboard");
}

#[tokio::test]
async fn dashboard_title_patch_round_trip() {
    let Some(pool) = setup_pool().await else {
        return;
    };

    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let original_version = dashboard.version;

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/blocks/{}", dashboard.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "properties": { "title": "Home" } }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    assert_eq!(json["data"]["properties"]["title"], "Home");
    // The seed `layout: []` MUST survive a title PATCH (merge, not
    // replace).
    let layout = json["data"]["properties"]["layout"].as_array();
    assert!(
        layout.is_some(),
        "layout should be preserved on title PATCH"
    );
    assert_eq!(json["data"]["version"], original_version + 1);
}

#[tokio::test]
async fn dashboard_layout_patch_accepts_array_only() {
    let Some(pool) = setup_pool().await else {
        return;
    };

    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let app = app(pool.clone());

    // Happy path: an array (even empty / placeholder shape) is accepted.
    let ok_response = app
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/blocks/{}", dashboard.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "properties": { "layout": [] } }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_response.status(), StatusCode::OK);

    // Wrong shape: scalar value rejected at the validate_field_values gate.
    let app2 = app_for_pool(pool.clone());
    let bad_response = app2
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/blocks/{}", dashboard.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "properties": { "layout": "oops" } }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_response.status(), StatusCode::BAD_REQUEST);

    // Wrong block kind: setting `layout` on a page is rejected by
    // `validate_type_constraints`.
    let page = devotion_back::services::block_service::create_page(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let app3 = app_for_pool(pool);
    let kind_response = app3
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/blocks/{}", page.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "properties": { "layout": [] } }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(kind_response.status(), StatusCode::BAD_REQUEST);
}

fn app_for_pool(pool: PgPool) -> Router {
    app(pool)
}

// ============================================================
// Story 3.2 — Widget composition endpoints
// ============================================================

/// AC2 — appending a Text widget returns the updated dashboard with
/// `layout` shifted from `[]` to a single entry of the right shape
/// (id minted server-side, geometry seeded at 2x2, dataSourceId null).
#[tokio::test]
async fn add_widget_appends_text_returns_updated_dashboard() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/blocks/{}/widgets", dashboard.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "type": "text" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let json = read_json(response).await;
    let layout = json["data"]["properties"]["layout"]
        .as_array()
        .expect("layout array");
    assert_eq!(layout.len(), 1);
    let entry = &layout[0];
    assert_eq!(entry["type"], "text");
    assert_eq!(entry["dataSourceId"], serde_json::Value::Null);
    assert!(entry["id"].as_str().unwrap().parse::<uuid::Uuid>().is_ok());
    assert_eq!(entry["x"], 0);
    assert_eq!(entry["y"], 0);
    assert_eq!(entry["w"], 2);
    assert_eq!(entry["h"], 2);
}

/// AC2 — appending a List widget against an existing collection.
#[tokio::test]
async fn add_widget_appends_list_with_collection_source() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let coll = devotion_back::services::collection_service::create_database(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
        None,
    )
    .await
    .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/blocks/{}/widgets", dashboard.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "type": "list", "dataSourceId": coll.id }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let json = read_json(response).await;
    let entry = &json["data"]["properties"]["layout"][0];
    assert_eq!(entry["type"], "list");
    assert_eq!(entry["dataSourceId"], coll.id.to_string());
}

/// AC2 — sending `dataSourceId` for a Text widget surfaces the
/// FORBIDDEN code (frontend renders a specific toast).
#[tokio::test]
async fn add_widget_rejects_text_with_data_source() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();

    // A real, readable source: the refusal must come from the widget
    // type, not from the access check.
    let source = devotion_back::services::collection_service::create_database(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
        None,
    )
    .await
    .unwrap();
    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/blocks/{}/widgets", dashboard.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "type": "text",
                        "dataSourceId": source.id
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    assert_eq!(
        json["error"]["code"],
        "VALIDATION_ERROR_WIDGET_DATA_SOURCE_FORBIDDEN"
    );
}

/// AC2 — non-Text widgets MUST carry a `dataSourceId`. The picker
/// guarantees this, but a hand-crafted POST without one falls through
/// to the generic VALIDATION_ERROR (the "required" message uses a
/// distinct prefix from the FORBIDDEN family on purpose).
#[tokio::test]
async fn add_widget_rejects_list_without_data_source() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/blocks/{}/widgets", dashboard.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "type": "list" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

/// AC2 — pointing at a non-existent collection id is refused. Since
/// access/enforce-write-authorization it is a plain 404, the same as an
/// existing database the caller cannot read.
#[tokio::test]
async fn add_widget_rejects_unknown_collection_id() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/blocks/{}/widgets", dashboard.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "type": "list",
                        "dataSourceId": uuid::Uuid::new_v4()
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    // access/enforce-write-authorization — an unknown source answers
    // like an unreadable one (404), so the response never tells which
    // ids exist.
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

/// AC3 — patching a widget's source updates the entry in place.
#[tokio::test]
async fn patch_widget_updates_data_source() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let coll_a = devotion_back::services::collection_service::create_database(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
        None,
    )
    .await
    .unwrap();
    let coll_b = devotion_back::services::collection_service::create_database(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
        None,
    )
    .await
    .unwrap();
    // Seed a List widget pointing at coll_a.
    let after_add = devotion_back::services::widget_service::add_widget(
        &pool,
        dashboard.id,
        devotion_shared::models::widget::WidgetType::List,
        Some(coll_a.id),
        None,
        None,
    )
    .await
    .unwrap();
    let widget_id: uuid::Uuid = after_add.properties["layout"][0]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!(
                    "/api/blocks/{}/widgets/{}",
                    dashboard.id, widget_id
                ))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "dataSourceId": coll_b.id }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    assert_eq!(
        json["data"]["properties"]["layout"][0]["dataSourceId"],
        coll_b.id.to_string()
    );
}

/// AC3.3 — patching an unknown widget id surfaces the structured
/// WIDGET_NOT_FOUND code.
#[tokio::test]
async fn patch_widget_rejects_unknown_widget_id() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!(
                    "/api/blocks/{}/widgets/{}",
                    dashboard.id,
                    uuid::Uuid::new_v4()
                ))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "dataSourceId": null }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    assert_eq!(json["error"]["code"], "VALIDATION_ERROR_WIDGET_NOT_FOUND");
}

/// AC4 — DELETE removes the entry and is idempotent in spirit (a
/// second DELETE on the same id surfaces WIDGET_NOT_FOUND, not 500).
#[tokio::test]
async fn remove_widget_removes_entry_idempotent() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let after_add = devotion_back::services::widget_service::add_widget(
        &pool,
        dashboard.id,
        devotion_shared::models::widget::WidgetType::Text,
        None,
        None,
        None,
    )
    .await
    .unwrap();
    let widget_id: uuid::Uuid = after_add.properties["layout"][0]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    let app = app(pool.clone());
    let first = app
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!(
                    "/api/blocks/{}/widgets/{}",
                    dashboard.id, widget_id
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(first.status(), StatusCode::NO_CONTENT);

    // Second DELETE on the now-removed id surfaces the structured
    // not-found code (no 500). The status is BAD_REQUEST per the
    // relation-target precedent (classify_validation only adjusts
    // codes; AppError::ValidationError stays 400).
    let app2 = app_for_pool(pool.clone());
    let second = app2
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!(
                    "/api/blocks/{}/widgets/{}",
                    dashboard.id, widget_id
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(second.status(), StatusCode::BAD_REQUEST);
    let json = read_json(second).await;
    assert_eq!(json["error"]["code"], "VALIDATION_ERROR_WIDGET_NOT_FOUND");

    // Sanity: GET the dashboard and confirm the layout is empty.
    let app3 = app_for_pool(pool);
    let get = app3
        .oneshot(
            Request::builder()
                .uri(format!("/api/blocks/{}", dashboard.id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get.status(), StatusCode::OK);
    let json = read_json(get).await;
    assert_eq!(
        json["data"]["properties"]["layout"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

/// AC13 / AC2 (concurrency) — three parallel `add_widget` calls on
/// the same dashboard MUST all land. The locked-tx primitive
/// serialises them; without it the JSONB merge would lose at least
/// one append.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn add_widget_concurrent_appends_serialize() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let dashboard_id = dashboard.id;

    let p1 = pool.clone();
    let p2 = pool.clone();
    let p3 = pool.clone();
    let (r1, r2, r3) = tokio::join!(
        devotion_back::services::widget_service::add_widget(
            &p1,
            dashboard_id,
            devotion_shared::models::widget::WidgetType::Text,
            None,
            None,
            None
        ),
        devotion_back::services::widget_service::add_widget(
            &p2,
            dashboard_id,
            devotion_shared::models::widget::WidgetType::Text,
            None,
            None,
            None
        ),
        devotion_back::services::widget_service::add_widget(
            &p3,
            dashboard_id,
            devotion_shared::models::widget::WidgetType::Text,
            None,
            None,
            None
        ),
    );
    assert!(r1.is_ok() && r2.is_ok() && r3.is_ok());

    // Final read sees all three entries with distinct ids.
    let final_block = devotion_back::services::block_service::get_block(&pool, dashboard_id)
        .await
        .unwrap();
    let layout = final_block.properties["layout"].as_array().unwrap();
    assert_eq!(layout.len(), 3, "all 3 concurrent appends must persist");
    let mut ids = std::collections::HashSet::new();
    for entry in layout {
        ids.insert(entry["id"].as_str().unwrap().to_string());
    }
    assert_eq!(ids.len(), 3, "all widget ids must be distinct");
    let spots: Vec<_> = layout.iter().map(|e| (&e["x"], &e["y"])).collect();
    assert_eq!(
        serde_json::json!(spots),
        serde_json::json!([[0, 0], [6, 0], [0, 2]]),
        "each takes the first free spot"
    );
}

/// A widget goes where there is room, at the size its content needs; one
/// put back by Undo returns to its own spot; a full grid says so.
#[tokio::test]
async fn add_widget_never_covers_another_by_itself() {
    use devotion_back::services::widget_service::{Spot, add_widget};
    use devotion_shared::models::widget::WidgetType;

    let Some(pool) = setup_pool().await else {
        return;
    };
    let id = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap()
    .id;
    let add = async |kind, config, spot| add_widget(&pool, id, kind, None, config, spot).await;
    let live = |panel: &str| Some(serde_json::json!({ "panel": panel }));
    let last = |block: devotion_back::db::blocks::BlockRow| {
        let e = block.properties["layout"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()
            .clone();
        serde_json::json!([e["x"], e["y"], e["w"], e["h"]])
    };
    let block = add(WidgetType::Live, live("music"), None).await.unwrap();
    assert_eq!(last(block), serde_json::json!([0, 0, 1, 1]));
    let block = add(WidgetType::Live, live("server"), None).await.unwrap();
    assert_eq!(last(block), serde_json::json!([3, 0, 2, 2]));
    let back = Spot {
        x: 3,
        y: 0,
        w: 4,
        h: 4,
    };
    assert!(
        add(WidgetType::Text, None, Some(back)).await.is_err(),
        "leaves the grid"
    );
    let back = Spot {
        x: 0,
        y: 0,
        w: 4,
        h: 4,
    };
    let block = add(WidgetType::Text, None, Some(back)).await.unwrap();
    assert_eq!(last(block), serde_json::json!([0, 0, 4, 4]));
    // Rows 4 to 11 hold eight notes of 2 × 2.
    for _ in 0..8 {
        add(WidgetType::Text, None, None).await.unwrap();
    }
    let full = add(WidgetType::Text, None, None).await.unwrap_err();
    assert_eq!(
        full.as_refusal().unwrap().code,
        "VALIDATION_ERROR_WIDGET_NO_ROOM"
    );
}

// ============================================================
// Story 3.3 — per-type widget config integration tests
// ============================================================

/// Story 3.3 AC2 — POST without `config` falls back to the per-type seed.
/// A Text widget lands with `config: { markdown: "" }`.
#[tokio::test]
async fn add_widget_text_seeds_default_markdown_config() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/blocks/{}/widgets", dashboard.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "type": "text" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let json = read_json(response).await;
    let entry = &json["data"]["properties"]["layout"][0];
    assert_eq!(entry["config"], serde_json::json!({ "markdown": "" }));
}

/// Story 3.3 AC2 — Metrics POST without explicit config seeds with
/// `{ aggregate: "count", property: null }`. Per-type default geometry
/// also lands at `(w=1, h=2)`.
#[tokio::test]
async fn add_widget_metrics_seeds_default_count_config() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let coll = devotion_back::services::collection_service::create_database(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
        None,
    )
    .await
    .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/blocks/{}/widgets", dashboard.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "type": "metrics",
                        "dataSourceId": coll.id
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let json = read_json(response).await;
    let entry = &json["data"]["properties"]["layout"][0];
    assert_eq!(
        entry["config"],
        serde_json::json!({ "aggregate": "count", "property": null })
    );
    assert_eq!(entry["w"], 1);
    assert_eq!(entry["h"], 2);
}

/// Story 3.3 AC2 — Metrics with `aggregate=sum` MUST point at a Number
/// column on the source. Adding the column first, then POSTing, lands
/// the widget; the round-trip preserves the explicit config.
#[tokio::test]
async fn add_widget_metrics_with_explicit_sum_validates_property() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let coll = devotion_back::services::collection_service::create_database(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
        None,
    )
    .await
    .unwrap();
    // Add a Number column "Amount" to the collection schema.
    devotion_back::services::collection_service::add_property(
        &pool,
        coll.id,
        "Amount",
        "number",
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        None,
        None,
        None,
    )
    .await
    .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/blocks/{}/widgets", dashboard.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "type": "metrics",
                        "dataSourceId": coll.id,
                        "config": { "aggregate": "sum", "property": "Amount" }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let json = read_json(response).await;
    let entry = &json["data"]["properties"]["layout"][0];
    assert_eq!(
        entry["config"],
        serde_json::json!({ "aggregate": "sum", "property": "Amount" })
    );
}

/// Story 3.3 AC2 — Calendar with an unknown `dateProperty` is rejected
/// at creation with the structured WIDGET_CONFIG_CALENDAR code.
#[tokio::test]
async fn add_widget_calendar_with_unknown_date_property_rejects() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let coll = devotion_back::services::collection_service::create_database(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
        None,
    )
    .await
    .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/blocks/{}/widgets", dashboard.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "type": "calendar",
                        "dataSourceId": coll.id,
                        "config": { "dateProperty": "GhostDate" }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    assert_eq!(
        json["error"]["code"],
        "VALIDATION_ERROR_WIDGET_CONFIG_CALENDAR"
    );
}

/// Story 3.3 AC3 — PATCH-ing a Metrics widget's `config.aggregate` from
/// `count` to `sum` re-runs validation against the existing data source.
/// A `sum` config without a matching Number column hard-fails.
#[tokio::test]
async fn patch_widget_metrics_changes_aggregate_revalidates() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let coll = devotion_back::services::collection_service::create_database(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
        None,
    )
    .await
    .unwrap();
    // Seed a default-count Metrics widget against an empty-schema collection.
    let after_add = devotion_back::services::widget_service::add_widget(
        &pool,
        dashboard.id,
        devotion_shared::models::widget::WidgetType::Metrics,
        Some(coll.id),
        None,
        None,
    )
    .await
    .unwrap();
    let widget_id: uuid::Uuid = after_add.properties["layout"][0]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    let app = app(pool);
    // Patching to `aggregate: "sum", property: "Amount"` MUST reject
    // because the collection has no Amount column.
    let response = app
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!(
                    "/api/blocks/{}/widgets/{}",
                    dashboard.id, widget_id
                ))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "config": { "aggregate": "sum", "property": "Amount" }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    assert_eq!(
        json["error"]["code"],
        "VALIDATION_ERROR_WIDGET_CONFIG_METRICS"
    );
}

/// Story 3.3 AC3 — PATCH-ing only the markdown of a Text widget leaves
/// `dataSourceId` untouched (still null) and round-trips the new
/// markdown unchanged.
#[tokio::test]
async fn patch_widget_text_updates_markdown_only() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let after_add = devotion_back::services::widget_service::add_widget(
        &pool,
        dashboard.id,
        devotion_shared::models::widget::WidgetType::Text,
        None,
        None,
        None,
    )
    .await
    .unwrap();
    let widget_id: uuid::Uuid = after_add.properties["layout"][0]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!(
                    "/api/blocks/{}/widgets/{}",
                    dashboard.id, widget_id
                ))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "config": { "markdown": "# Hello\n\nworld" }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    let entry = &json["data"]["properties"]["layout"][0];
    assert_eq!(entry["dataSourceId"], serde_json::Value::Null);
    assert_eq!(
        entry["config"],
        serde_json::json!({ "markdown": "# Hello\n\nworld" })
    );
}

// ============================================================
// Story 3.4 — bulk layout PATCH endpoint
// ============================================================

/// AC1 — bulk PATCH moves widget geometry while preserving every other
/// field on each entry. The response is the full updated dashboard
/// block.
#[tokio::test]
async fn patch_layout_endpoint_moves_geometry() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    // Append a Text widget so we have a real layout entry.
    let after_add = devotion_back::services::widget_service::add_widget(
        &pool,
        dashboard.id,
        devotion_shared::models::widget::WidgetType::Text,
        None,
        None,
        None,
    )
    .await
    .unwrap();
    let widget_id = after_add.properties["layout"][0]["id"]
        .as_str()
        .and_then(|s| s.parse::<uuid::Uuid>().ok())
        .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/blocks/{}/layout", dashboard.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "widgets": [
                            // x + w*3 ≤ 12 (Story 3.4 corrected boundary):
                            // x=3, w=3 → 3 + 9 = 12 ✓.
                            { "id": widget_id, "x": 3, "y": 2, "w": 3, "h": 3 }
                        ]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    let entry = &json["data"]["properties"]["layout"][0];
    assert_eq!(entry["x"], 3);
    assert_eq!(entry["y"], 2);
    assert_eq!(entry["w"], 3);
    assert_eq!(entry["h"], 3);
    assert_eq!(entry["type"], "text");
    assert_eq!(entry["dataSourceId"], serde_json::Value::Null);
    assert_eq!(entry["config"], serde_json::json!({ "markdown": "" }));
}

/// AC1.1 — `deny_unknown_fields` rejects any per-entry field that is
/// not part of the geometry-only contract.
#[tokio::test]
async fn patch_layout_endpoint_rejects_extra_fields_per_entry() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let after_add = devotion_back::services::widget_service::add_widget(
        &pool,
        dashboard.id,
        devotion_shared::models::widget::WidgetType::Text,
        None,
        None,
        None,
    )
    .await
    .unwrap();
    let widget_id = after_add.properties["layout"][0]["id"]
        .as_str()
        .and_then(|s| s.parse::<uuid::Uuid>().ok())
        .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/blocks/{}/layout", dashboard.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "widgets": [
                            {
                                "id": widget_id,
                                "x": 0, "y": 0, "w": 1, "h": 1,
                                "type": "list"
                            }
                        ]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    // axum / serde reject the extra field at deserialisation → 400.
    assert!(
        response.status() == StatusCode::BAD_REQUEST
            || response.status() == StatusCode::UNPROCESSABLE_ENTITY,
        "expected 400 or 422 from deny_unknown_fields, got {:?}",
        response.status()
    );
}

/// AC1.5 — bulk layout PATCH and add_widget concurrently must serialise
/// (both succeed; the final layout reflects both edits).
#[tokio::test]
async fn patch_layout_concurrent_with_add_widget_serializes() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let dashboard_id = dashboard.id;

    // Seed: one Text widget so we have an id to patch.
    let after_add = devotion_back::services::widget_service::add_widget(
        &pool,
        dashboard_id,
        devotion_shared::models::widget::WidgetType::Text,
        None,
        None,
        None,
    )
    .await
    .unwrap();
    let widget_id = after_add.properties["layout"][0]["id"]
        .as_str()
        .and_then(|s| s.parse::<uuid::Uuid>().ok())
        .unwrap();

    let p1 = pool.clone();
    let p2 = pool.clone();
    let (r_patch, r_add) = tokio::join!(
        devotion_back::services::widget_service::patch_layout(
            &p1,
            dashboard_id,
            vec![devotion_back::services::widget_service::PatchedGeometry {
                id: widget_id,
                x: 3,
                y: 3,
                w: 2,
                h: 2,
            }],
        ),
        devotion_back::services::widget_service::add_widget(
            &p2,
            dashboard_id,
            devotion_shared::models::widget::WidgetType::Text,
            None,
            None,
            None
        ),
    );
    assert!(r_patch.is_ok(), "patch_layout failed: {:?}", r_patch.err());
    assert!(r_add.is_ok(), "add_widget failed: {:?}", r_add.err());

    // Final state: both widgets present, the patched one at (3, 3, 2, 2).
    let final_block = devotion_back::services::block_service::get_block(&pool, dashboard_id)
        .await
        .unwrap();
    let layout = final_block.properties["layout"].as_array().unwrap();
    assert_eq!(layout.len(), 2);
    let patched = layout
        .iter()
        .find(|e| e["id"].as_str().and_then(|s| s.parse::<uuid::Uuid>().ok()) == Some(widget_id))
        .expect("patched widget present");
    assert_eq!(patched["x"], 3);
    assert_eq!(patched["y"], 3);
    assert_eq!(patched["w"], 2);
    assert_eq!(patched["h"], 2);
}

/// AC1.5 — bulk layout PATCH and a generic-PATCH on `properties.title`
/// concurrently must compose: both succeed, both edits land.
#[tokio::test]
async fn patch_layout_preserves_concurrent_title_patch() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let dashboard_id = dashboard.id;
    let after_add = devotion_back::services::widget_service::add_widget(
        &pool,
        dashboard_id,
        devotion_shared::models::widget::WidgetType::Text,
        None,
        None,
        None,
    )
    .await
    .unwrap();
    let widget_id = after_add.properties["layout"][0]["id"]
        .as_str()
        .and_then(|s| s.parse::<uuid::Uuid>().ok())
        .unwrap();

    let p1 = pool.clone();
    let p2 = pool.clone();
    let (r_layout, r_title) = tokio::join!(
        devotion_back::services::widget_service::patch_layout(
            &p1,
            dashboard_id,
            vec![devotion_back::services::widget_service::PatchedGeometry {
                id: widget_id,
                x: 4,
                y: 4,
                w: 1,
                h: 1,
            }],
        ),
        devotion_back::services::block_service::update_block_properties(
            &p2,
            dashboard_id,
            serde_json::json!({ "title": "Renamed dashboard" }),
            uuid::Uuid::new_v4(),
        ),
    );
    assert!(
        r_layout.is_ok(),
        "patch_layout failed: {:?}",
        r_layout.err()
    );
    assert!(r_title.is_ok(), "title PATCH failed: {:?}", r_title.err());

    let final_block = devotion_back::services::block_service::get_block(&pool, dashboard_id)
        .await
        .unwrap();
    assert_eq!(final_block.properties["title"], "Renamed dashboard");
    let entry = &final_block.properties["layout"][0];
    assert_eq!(entry["x"], 4);
    assert_eq!(entry["y"], 4);
    assert_eq!(entry["w"], 1);
    assert_eq!(entry["h"], 1);
}

/// AC1 + Story 3.2 P9 review patch — a bulk PATCH against a corrupted
/// on-disk layout (manually-written non-array) does not 500. The
/// `read_layout` helper treats it as empty for recovery; every patch
/// fails with WIDGET_NOT_FOUND and the user retries via the UI flow.
#[tokio::test]
async fn patch_layout_rejects_500_via_corrupted_layout() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let dashboard = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    // Corrupt the layout key by writing a scalar via raw SQL — bypasses
    // every validator.
    sqlx::query("UPDATE blocks SET properties = jsonb_set(properties, '{layout}', '\"oops\"'::jsonb) WHERE id = $1")
        .bind(dashboard.id)
        .execute(&pool)
        .await
        .unwrap();

    // Any patch lands on an empty layout → WIDGET_NOT_FOUND.
    let stranger = uuid::Uuid::new_v4();
    let err = devotion_back::services::widget_service::patch_layout(
        &pool,
        dashboard.id,
        vec![devotion_back::services::widget_service::PatchedGeometry {
            id: stranger,
            x: 0,
            y: 0,
            w: 1,
            h: 1,
        }],
    )
    .await
    .unwrap_err();
    match err {
        devotion_back::error::AppError::ValidationError(msg) => {
            assert!(msg.contains("not found in dashboard"), "got {msg:?}");
        }
        other => panic!("expected ValidationError, got {other:?}"),
    }
}

/// Story 3.5 — multi-dashboard layout isolation contract test.
///
/// Each dashboard owns its own `properties.layout` array by construction
/// (separate row in `blocks`, separate JSONB blob, separate URL). This
/// test gates the property against any future regression — for example,
/// a hypothetical "shared layout cache" optimisation that aliased state
/// across dashboards would fail this test loudly.
#[tokio::test]
async fn two_dashboards_have_independent_layouts() {
    let Some(pool) = setup_pool().await else {
        return;
    };

    // Mint two dashboards.
    let dash_a = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let dash_b = devotion_back::services::block_service::create_dashboard(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    assert_ne!(dash_a.id, dash_b.id);

    // Append one Text widget to A (no data source needed).
    let after_add_a = devotion_back::services::widget_service::add_widget(
        &pool,
        dash_a.id,
        devotion_shared::models::widget::WidgetType::Text,
        None,
        None,
        None,
    )
    .await
    .unwrap();
    let widget_a_id: uuid::Uuid = after_add_a.properties["layout"][0]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    // Append one List widget to B pointing at a fresh collection.
    let coll_b = devotion_back::services::collection_service::create_database(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
        None,
    )
    .await
    .unwrap();
    let after_add_b = devotion_back::services::widget_service::add_widget(
        &pool,
        dash_b.id,
        devotion_shared::models::widget::WidgetType::List,
        Some(coll_b.id),
        None,
        None,
    )
    .await
    .unwrap();
    let widget_b_id: uuid::Uuid = after_add_b.properties["layout"][0]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    // Distinct widget UUIDs.
    assert_ne!(widget_a_id, widget_b_id);

    // Refetch both dashboards via get_block; assert each carries ONLY
    // its own widget.
    let fetched_a = devotion_back::db::blocks::get_block(&pool, dash_a.id)
        .await
        .unwrap();
    let fetched_b = devotion_back::db::blocks::get_block(&pool, dash_b.id)
        .await
        .unwrap();

    let layout_a = fetched_a.properties["layout"].as_array().unwrap();
    let layout_b = fetched_b.properties["layout"].as_array().unwrap();
    assert_eq!(layout_a.len(), 1);
    assert_eq!(layout_b.len(), 1);
    assert_eq!(layout_a[0]["id"].as_str().unwrap(), widget_a_id.to_string());
    assert_eq!(layout_a[0]["type"], "text");
    assert_eq!(layout_b[0]["id"].as_str().unwrap(), widget_b_id.to_string());
    assert_eq!(layout_b[0]["type"], "list");

    // Removing A's widget must not affect B's layout.
    devotion_back::services::widget_service::remove_widget(&pool, dash_a.id, widget_a_id)
        .await
        .unwrap();
    let after_remove_a = devotion_back::db::blocks::get_block(&pool, dash_a.id)
        .await
        .unwrap();
    let after_remove_b = devotion_back::db::blocks::get_block(&pool, dash_b.id)
        .await
        .unwrap();
    assert!(
        after_remove_a.properties["layout"]
            .as_array()
            .unwrap()
            .is_empty(),
        "dashboard A's layout should be empty after removing its widget"
    );
    let layout_b_after = after_remove_b.properties["layout"].as_array().unwrap();
    assert_eq!(
        layout_b_after.len(),
        1,
        "dashboard B's layout must be unchanged when A is mutated"
    );
    assert_eq!(
        layout_b_after[0]["id"].as_str().unwrap(),
        widget_b_id.to_string(),
        "dashboard B's widget id must be preserved"
    );
}

// -------------------- databases/nest-in-pages --------------------

#[tokio::test]
async fn move_page_accepts_collection_block_under_page() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let target_page = devotion_back::services::block_service::create_page(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let collection = devotion_back::services::collection_service::create_database(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
        None,
    )
    .await
    .unwrap();

    let moved = devotion_back::services::block_service::move_page(
        &pool,
        collection.id,
        Some(target_page.id),
        0.0,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .expect("move_page should accept a collection block as the subject");

    assert_eq!(moved.parent_id, Some(target_page.id));
}

#[tokio::test]
async fn move_page_still_requires_a_page_target_parent() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let other_collection = devotion_back::services::collection_service::create_database(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
        None,
    )
    .await
    .unwrap();
    let page = devotion_back::services::block_service::create_page(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();

    let err = devotion_back::services::block_service::move_page(
        &pool,
        page.id,
        Some(other_collection.id),
        0.0,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .expect_err("a collection cannot be a move target parent");
    assert_eq!(
        err.as_refusal().map(|r| r.code),
        Some("VALIDATION_ERROR_MOVE_TARGET")
    );
}

#[tokio::test]
async fn trashing_a_page_cascades_to_its_nested_database() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let page = devotion_back::services::block_service::create_page(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let collection = devotion_back::services::collection_service::create_database(
        &pool,
        uuid::Uuid::new_v4(),
        &devotion_back::services::permission_service::PermissionGraph::empty(),
        Some(page.id),
    )
    .await
    .unwrap();

    devotion_back::services::block_service::delete_block(&pool, page.id)
        .await
        .unwrap();

    let err = devotion_back::db::blocks::get_block(&pool, collection.id)
        .await
        .expect_err("the nested database must be trashed along with its page");
    assert!(matches!(err, devotion_back::error::AppError::NotFound(_)));
}

#[tokio::test]
async fn restoring_a_page_brings_back_its_cascade_trashed_database() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let page = devotion_back::services::block_service::create_page(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let collection = devotion_back::services::collection_service::create_database(
        &pool,
        uuid::Uuid::new_v4(),
        &devotion_back::services::permission_service::PermissionGraph::empty(),
        Some(page.id),
    )
    .await
    .unwrap();
    devotion_back::services::block_service::delete_block(&pool, page.id)
        .await
        .unwrap();

    devotion_back::services::block_service::restore_page(
        &pool,
        page.id,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .expect("restore should succeed");

    let restored_collection = devotion_back::db::blocks::get_block(&pool, collection.id)
        .await
        .expect("cascade-trashed database must come back with its page");
    assert!(restored_collection.alive);
}

#[tokio::test]
async fn restoring_a_page_does_not_resurrect_a_separately_trashed_child() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let page = devotion_back::services::block_service::create_page(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let collection = devotion_back::services::collection_service::create_database(
        &pool,
        uuid::Uuid::new_v4(),
        &devotion_back::services::permission_service::PermissionGraph::empty(),
        Some(page.id),
    )
    .await
    .unwrap();
    // The database is trashed on its own, BEFORE the page is trashed —
    // it must stay in the trash even after the page is trashed and
    // restored again.
    devotion_back::services::block_service::delete_block(&pool, collection.id)
        .await
        .unwrap();
    devotion_back::services::block_service::delete_block(&pool, page.id)
        .await
        .unwrap();

    devotion_back::services::block_service::restore_page(
        &pool,
        page.id,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .expect("restore should succeed");

    let err = devotion_back::db::blocks::get_block(&pool, collection.id)
        .await
        .expect_err("independently-trashed database must not be resurrected by the page restore");
    assert!(matches!(err, devotion_back::error::AppError::NotFound(_)));
}

#[tokio::test]
async fn list_trashed_pages_omits_cascade_trashed_subpages() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let parent = devotion_back::services::block_service::create_page(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let child = devotion_back::services::block_service::create_page(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    sqlx::query("UPDATE blocks SET parent_id = $1 WHERE id = $2")
        .bind(parent.id)
        .bind(child.id)
        .execute(&pool)
        .await
        .unwrap();

    devotion_back::services::block_service::delete_block(&pool, parent.id)
        .await
        .unwrap();

    let trashed = devotion_back::services::block_service::list_trashed_pages(&pool, None, 100_000)
        .await
        .unwrap();
    assert!(
        trashed.iter().any(|b| b.id == parent.id),
        "the trashed root page must be listed"
    );
    assert!(
        !trashed.iter().any(|b| b.id == child.id),
        "a sub-page swept in by the cascade must not appear as its own trash entry"
    );
}

#[tokio::test]
async fn permanently_deleting_a_page_removes_its_nested_database_and_entries() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let page = devotion_back::services::block_service::create_page(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let collection = devotion_back::services::collection_service::create_database(
        &pool,
        uuid::Uuid::new_v4(),
        &devotion_back::services::permission_service::PermissionGraph::empty(),
        Some(page.id),
    )
    .await
    .unwrap();
    let entry = devotion_back::services::collection_service::create_entry(
        &pool,
        collection.id,
        Some("Row".to_string()),
        serde_json::Map::new(),
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();

    devotion_back::services::block_service::delete_block(&pool, page.id)
        .await
        .unwrap();
    devotion_back::services::block_service::permanent_delete_block(
        &pool,
        page.id,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();

    // Before the trash cascade landed, `ON DELETE SET NULL` left the
    // nested database alive at the root — ugly but recoverable. With the
    // cascade it would be left `alive = false`, `parent_id = NULL` and
    // stamped with a `cascade_root_id` pointing at a row that no longer
    // exists: invisible in the sidebar, absent from the trash list, and
    // impossible to restore with its content. So the subtree must go.
    for gone in [collection.id, entry.id] {
        let count: (i64,) = sqlx::query_as("SELECT count(*) FROM blocks WHERE id = $1")
            .bind(gone)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(
            count.0, 0,
            "block {gone} must not survive the hard delete of its ancestor page"
        );
    }
}

#[tokio::test]
async fn permanently_deleting_a_page_drops_permission_tuples_of_the_whole_subtree() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let page = devotion_back::services::block_service::create_page(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let collection = devotion_back::services::collection_service::create_database(
        &pool,
        uuid::Uuid::new_v4(),
        &devotion_back::services::permission_service::PermissionGraph::empty(),
        Some(page.id),
    )
    .await
    .unwrap();
    // There is no FK from `permissions` to `blocks`, so a tuple on a
    // descendant survives the row delete unless the service walks the
    // subtree. A leftover tuple is a live grant nobody can see.
    let subject = uuid::Uuid::new_v4();
    sqlx::query(
        "INSERT INTO permissions (object_type, object_id, relation, subject_type, subject_id) \
         VALUES ('block', $1, 'owner', 'user', $2)",
    )
    .bind(collection.id)
    .bind(subject)
    .execute(&pool)
    .await
    .unwrap();

    devotion_back::services::block_service::delete_block(&pool, page.id)
        .await
        .unwrap();
    let graph = devotion_back::services::permission_service::PermissionGraph::empty();
    devotion_back::services::block_service::permanent_delete_block(&pool, page.id, &graph)
        .await
        .unwrap();

    let count: (i64,) = sqlx::query_as("SELECT count(*) FROM permissions WHERE object_id = $1")
        .bind(collection.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        count.0, 0,
        "the nested database's permission tuples must go with the hard-deleted subtree"
    );
}

// ---- databases/nest-in-pages — review fixes ----

/// Create a page and hang it under `parent`. `create_page` always makes a
/// root block, so nesting goes through `move_page` (the same path the
/// sidebar drag uses).
async fn nested_page(pool: &PgPool, parent: uuid::Uuid) -> devotion_back::db::blocks::BlockRow {
    let page = devotion_back::services::block_service::create_page(
        pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    devotion_back::services::block_service::move_page(
        pool,
        page.id,
        Some(parent),
        0.0,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn trashing_a_database_directly_lists_it_in_the_trash_and_restore_returns_its_entries() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    // The sidebar offers "Delete" on a database node the same way it does
    // on a page. Since the trash cascade takes a collection's entries down
    // with it, a collection missing from the trash list is not a cosmetic
    // gap: it is the only door back to those entries.
    let page = devotion_back::services::block_service::create_page(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let collection = devotion_back::services::collection_service::create_database(
        &pool,
        uuid::Uuid::new_v4(),
        &devotion_back::services::permission_service::PermissionGraph::empty(),
        Some(page.id),
    )
    .await
    .unwrap();
    let entry = devotion_back::services::collection_service::create_entry(
        &pool,
        collection.id,
        Some("Row".to_string()),
        serde_json::Map::new(),
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();

    devotion_back::services::block_service::delete_block(&pool, collection.id)
        .await
        .unwrap();

    let trashed = devotion_back::services::block_service::list_trashed_pages(&pool, None, 100_000)
        .await
        .unwrap();
    assert!(
        trashed.iter().any(|b| b.id == collection.id),
        "a database trashed on its own must be listed in the trash"
    );
    assert!(
        !trashed.iter().any(|b| b.id == entry.id),
        "its entries were swept in by the cascade, so they are not their own trash entries"
    );

    devotion_back::services::block_service::restore_page(
        &pool,
        collection.id,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let back = devotion_back::services::block_service::get_block(&pool, entry.id)
        .await
        .expect("the entry must be readable again after restoring its database");
    assert_eq!(back.parent_id, Some(collection.id));
}

#[tokio::test]
async fn permanently_deleting_a_page_spares_a_descendant_that_was_restored_on_its_own() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    // Trash the child first, then the parent, then restore only the child:
    // the child is alive again (a sidebar root, since its parent is gone),
    // while the parent still sits in the trash. Emptying the trash must not
    // reach out and destroy that living block — the confirm dialog never
    // named it, and nothing puts it back.
    let page = devotion_back::services::block_service::create_page(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let child = nested_page(&pool, page.id).await;
    let grandchild = nested_page(&pool, child.id).await;

    devotion_back::services::block_service::delete_block(&pool, child.id)
        .await
        .unwrap();
    devotion_back::services::block_service::delete_block(&pool, page.id)
        .await
        .unwrap();
    devotion_back::services::block_service::restore_page(
        &pool,
        child.id,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();

    devotion_back::services::block_service::permanent_delete_block(
        &pool,
        page.id,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();

    let survivor = devotion_back::services::block_service::get_block(&pool, child.id)
        .await
        .expect("a living descendant must survive the hard delete of its trashed ancestor");
    assert!(survivor.alive);
    assert_eq!(
        survivor.parent_id, None,
        "the survivor is re-rooted, mirroring parent_id ON DELETE SET NULL"
    );
    // Its own subtree is spared with it, or the survivor would come back
    // hollow.
    let kept = devotion_back::services::block_service::get_block(&pool, grandchild.id)
        .await
        .expect("the survivor's own subtree must be spared too");
    assert_eq!(kept.parent_id, Some(child.id));
}

#[tokio::test]
async fn permanently_deleting_a_page_does_not_strip_tuples_off_a_spared_descendant() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    // The id list returned by the hard delete drives tuple cleanup. Naming
    // a spared block there would silently unown a block that still exists.
    let page = devotion_back::services::block_service::create_page(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let child = nested_page(&pool, page.id).await;
    let subject = uuid::Uuid::new_v4();
    sqlx::query(
        "INSERT INTO permissions (object_type, object_id, relation, subject_type, subject_id) \
         VALUES ('block', $1, 'owner', 'user', $2)",
    )
    .bind(child.id)
    .bind(subject)
    .execute(&pool)
    .await
    .unwrap();

    devotion_back::services::block_service::delete_block(&pool, child.id)
        .await
        .unwrap();
    devotion_back::services::block_service::delete_block(&pool, page.id)
        .await
        .unwrap();
    devotion_back::services::block_service::restore_page(
        &pool,
        child.id,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let graph = devotion_back::services::permission_service::PermissionGraph::empty();
    devotion_back::services::block_service::permanent_delete_block(&pool, page.id, &graph)
        .await
        .unwrap();

    // The child also carries its creator's owner tuple (the test user);
    // what matters is that the extra grant survives.
    let count: (i64,) =
        sqlx::query_as("SELECT count(*) FROM permissions WHERE object_id = $1 AND subject_id = $2")
            .bind(child.id)
            .bind(subject)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        count.0, 1,
        "a spared, still-alive block must keep its ownership tuple"
    );
}

#[tokio::test]
async fn restoring_a_page_re_adds_its_whole_cascade_subtree_to_the_permission_graph() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    // A restart taken while the subtree sits in the trash rebuilds the
    // graph from alive rows only, so every cascade-trashed descendant is
    // unknown to it. A database's entries carry no tuple of their own —
    // they inherit from the collection — so an entry the graph has never
    // heard of is an entry `can_access` refuses.
    let user: (uuid::Uuid,) = sqlx::query_as("INSERT INTO users (email) VALUES ($1) RETURNING id")
        .bind(format!("nest-{}@example.test", uuid::Uuid::new_v4()))
        .fetch_one(&pool)
        .await
        .unwrap();
    let user = user.0;
    let graph = devotion_back::services::permission_service::PermissionGraph::empty();
    let page = devotion_back::services::block_service::create_page(&pool, user, &graph)
        .await
        .unwrap();
    let collection = devotion_back::services::collection_service::create_database(
        &pool,
        user,
        &graph,
        Some(page.id),
    )
    .await
    .unwrap();
    let entry = devotion_back::services::collection_service::create_entry(
        &pool,
        collection.id,
        Some("Row".to_string()),
        serde_json::Map::new(),
        &graph,
    )
    .await
    .unwrap();

    devotion_back::services::block_service::delete_block(&pool, page.id)
        .await
        .unwrap();
    // The restart.
    let graph = devotion_back::services::permission_service::PermissionGraph::build_from_db(&pool)
        .await
        .unwrap();
    devotion_back::services::block_service::restore_page(&pool, page.id, &graph)
        .await
        .unwrap();

    use devotion_back::services::permission_service::Relation;
    assert!(
        graph.can_access(user, page.id, Relation::Viewer).await,
        "the restored page must be readable"
    );
    assert!(
        graph
            .can_access(user, collection.id, Relation::Viewer)
            .await,
        "the restored nested database must be readable"
    );
    assert!(
        graph.can_access(user, entry.id, Relation::Viewer).await,
        "the restored database's entries must be readable"
    );
}

#[tokio::test]
async fn duplicating_a_page_that_owns_a_nested_database_is_refused() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    // A shallow duplicate would hand the copy the ORIGINAL's collection
    // id (the in-body marker is copied verbatim, no child is cloned), so
    // both pages would write into one database and trashing the original
    // would empty the copy. Refuse where the user can see it.
    let page = devotion_back::services::block_service::create_page(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    devotion_back::services::collection_service::create_database(
        &pool,
        uuid::Uuid::new_v4(),
        &devotion_back::services::permission_service::PermissionGraph::empty(),
        Some(page.id),
    )
    .await
    .unwrap();

    let err = devotion_back::services::block_service::duplicate_page(
        &pool,
        page.id,
        uuid::Uuid::new_v4(),
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .expect_err("a page owning a nested database must not duplicate shallowly");
    assert!(
        matches!(err, devotion_back::error::AppError::Refused(ref r) if r.code == "VALIDATION_ERROR_DUPLICATE_HAS_DATABASE"),
        "expected the coded refusal the screen translates, got {err:?}"
    );
}

#[tokio::test]
async fn duplicating_a_page_without_a_nested_database_still_works() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    // The refusal above must not cost the ordinary duplicate: a plain
    // page, and a page with a nested SUB-PAGE (not a database), both
    // still copy.
    let page = devotion_back::services::block_service::create_page(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let copy = devotion_back::services::block_service::duplicate_page(
        &pool,
        page.id,
        uuid::Uuid::new_v4(),
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .expect("a plain page must still duplicate");
    assert_ne!(copy.id, page.id);

    let host = devotion_back::services::block_service::create_page(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    nested_page(&pool, host.id).await;
    devotion_back::services::block_service::duplicate_page(
        &pool,
        host.id,
        uuid::Uuid::new_v4(),
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .expect("a page with a nested sub-page must still duplicate");
}

#[tokio::test]
async fn duplicating_a_page_works_again_once_its_database_is_trashed() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    // The guard reads ALIVE children only, so it lifts as soon as the
    // nested database is gone — the copied marker then renders the
    // "Database deleted" placeholder, which is honest, not corruption.
    let page = devotion_back::services::block_service::create_page(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let collection = devotion_back::services::collection_service::create_database(
        &pool,
        uuid::Uuid::new_v4(),
        &devotion_back::services::permission_service::PermissionGraph::empty(),
        Some(page.id),
    )
    .await
    .unwrap();
    devotion_back::services::block_service::delete_block(&pool, collection.id)
        .await
        .unwrap();
    devotion_back::services::block_service::duplicate_page(
        &pool,
        page.id,
        uuid::Uuid::new_v4(),
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .expect("with the nested database trashed there is nothing left to alias");
}

// ============================================================
// access/enforce-write-authorization — one household member's page is
// invisible to another until it is shared.
// ============================================================

#[tokio::test]
async fn another_user_can_neither_see_nor_change_my_page() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let mine = devotion_back::services::block_service::create_page(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    let stranger = common::user_identity(uuid::Uuid::new_v4());
    let as_stranger = || app(pool.clone()).layer(axum::Extension(stranger.clone()));

    let get = as_stranger()
        .oneshot(
            Request::builder()
                .uri(format!("/api/blocks/{}", mine.id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        get.status(),
        StatusCode::NOT_FOUND,
        "no existence leak: 404, not 403"
    );

    let patch = as_stranger()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/blocks/{}", mine.id))
                .header("content-type", "application/json")
                .body(Body::from(r#"{"properties":{"title":"pwned"}}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(patch.status(), StatusCode::NOT_FOUND);

    let tree = as_stranger()
        .oneshot(
            Request::builder()
                .uri("/api/blocks/pages/tree")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let json = read_json(tree).await;
    let ids: Vec<&str> = json["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|b| b["id"].as_str())
        .collect();
    assert!(
        !ids.contains(&mine.id.to_string().as_str()),
        "the sidebar never lists it"
    );

    // The owner still can.
    let own = app(pool.clone())
        .oneshot(
            Request::builder()
                .uri(format!("/api/blocks/{}", mine.id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(own.status(), StatusCode::OK);
}

/// editor/anchor-live-editing-server-side — a body PATCH that says which
/// body it was edited from only brings its own changes into a page
/// edited live.
#[tokio::test]
async fn update_block_merges_a_body_from_its_base_on_a_live_page() {
    use devotion_back::services::live_doc_service::LiveDocs;
    let Some(pool) = setup_pool().await else {
        return;
    };
    let p = |t: &str| serde_json::json!({ "type": "p", "children": [{ "text": t }] });
    let graph = devotion_back::services::permission_service::PermissionGraph::empty();
    let page =
        devotion_back::services::block_service::create_page(&pool, common::TEST_USER_ID, &graph)
            .await
            .unwrap();
    let base = vec![p("a"), p("b")];
    // Edited live once, then someone else changes "b".
    let docs = LiveDocs::global();
    docs.write_body(&pool, page.id, None, &base, common::TEST_USER_ID)
        .await
        .unwrap();
    docs.join(&pool, page.id).await.unwrap();
    docs.leave(page.id).await;
    docs.write_body(
        &pool,
        page.id,
        None,
        &[p("a"), p("b, by someone else")],
        common::TEST_USER_ID,
    )
    .await
    .unwrap();

    let response = app(pool)
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/blocks/{}", page.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "properties": { "content": [p("a, by me"), p("b")] },
                        "base": { "content": base },
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    assert_eq!(
        json["data"]["properties"]["content"],
        serde_json::json!([p("a, by me"), p("b, by someone else")])
    );
}

#[tokio::test]
async fn an_untitled_page_is_copied_under_the_untitled_word_of_the_copier() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = devotion_back::services::permission_service::PermissionGraph::empty();
    let page =
        devotion_back::services::block_service::create_page(&pool, common::TEST_USER_ID, &graph)
            .await
            .unwrap();
    assert_eq!(
        page.properties["title"], "",
        "a new page stores no English default"
    );

    let french = common::create_user(
        &pool,
        &format!("fr-{}@test.local", uuid::Uuid::new_v4()),
        false,
    )
    .await;
    let english = common::create_user(
        &pool,
        &format!("en-{}@test.local", uuid::Uuid::new_v4()),
        false,
    )
    .await;
    sqlx::query("UPDATE users SET language = 'en' WHERE id = $1")
        .bind(english)
        .execute(&pool)
        .await
        .unwrap();

    let copy =
        devotion_back::services::block_service::duplicate_page(&pool, page.id, french, &graph)
            .await
            .unwrap();
    assert_eq!(copy.properties["title"], "Sans titre (copie)");
    let copy =
        devotion_back::services::block_service::duplicate_page(&pool, page.id, english, &graph)
            .await
            .unwrap();
    assert_eq!(copy.properties["title"], "Untitled (Copy)");
}
