use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use sqlx::PgPool;
use tower::ServiceExt;

mod common;
use common::{connect_pool, read_json};

fn app(pool: PgPool) -> Router {
    Router::new()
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
        .with_state(pool)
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
    assert_eq!(json["data"]["properties"]["title"], "Untitled");
    assert!(json["data"]["id"].is_string());
}

#[tokio::test]
async fn get_block_returns_created_page() {
    let Some(pool) = setup_pool().await else {
        return;
    };

    let block = devotion_back::services::block_service::create_page(&pool, None, None)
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

    let block = devotion_back::services::block_service::create_page(&pool, None, None)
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
    assert_eq!(json["data"]["properties"]["title"], "Untitled dashboard");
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
    let _page = devotion_back::services::block_service::create_page(&pool, None, None)
        .await
        .unwrap();
    let _collection = devotion_back::services::collection_service::create_database(&pool, None, None)
        .await
        .unwrap();
    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
        .await
        .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/blocks/pages/tree")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    let rows = json["data"].as_array().expect("data should be an array");
    let kinds: Vec<&str> = rows
        .iter()
        .filter_map(|r| r["type"].as_str())
        .collect();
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

    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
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
    assert!(layout.is_some(), "layout should be preserved on title PATCH");
    assert_eq!(json["data"]["version"], original_version + 1);
}

#[tokio::test]
async fn dashboard_layout_patch_accepts_array_only() {
    let Some(pool) = setup_pool().await else {
        return;
    };

    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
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
    let page = devotion_back::services::block_service::create_page(&pool, None, None)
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
    let Some(pool) = setup_pool().await else { return };
    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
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
    let Some(pool) = setup_pool().await else { return };
    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
        .await
        .unwrap();
    let coll = devotion_back::services::collection_service::create_database(&pool, None, None)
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
    let Some(pool) = setup_pool().await else { return };
    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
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
                        "dataSourceId": uuid::Uuid::new_v4()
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
    let Some(pool) = setup_pool().await else { return };
    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
        .await
        .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/blocks/{}/widgets", dashboard.id))
                .header("content-type", "application/json")
                .body(Body::from(serde_json::json!({ "type": "list" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

/// AC2 — pointing at a non-existent collection id surfaces the
/// INVALID code so the frontend says "Selected database not found".
#[tokio::test]
async fn add_widget_rejects_unknown_collection_id() {
    let Some(pool) = setup_pool().await else { return };
    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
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
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    assert_eq!(
        json["error"]["code"],
        "VALIDATION_ERROR_WIDGET_DATA_SOURCE_INVALID"
    );
}

/// AC3 — patching a widget's source updates the entry in place.
#[tokio::test]
async fn patch_widget_updates_data_source() {
    let Some(pool) = setup_pool().await else { return };
    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
        .await
        .unwrap();
    let coll_a = devotion_back::services::collection_service::create_database(&pool, None, None)
        .await
        .unwrap();
    let coll_b = devotion_back::services::collection_service::create_database(&pool, None, None)
        .await
        .unwrap();
    // Seed a List widget pointing at coll_a.
    let after_add = devotion_back::services::widget_service::add_widget(
        &pool,
        dashboard.id,
        devotion_shared::models::widget::WidgetType::List,
        Some(coll_a.id),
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
    let Some(pool) = setup_pool().await else { return };
    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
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
                    serde_json::json!({ "dataSourceId": uuid::Uuid::new_v4() }).to_string(),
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
    let Some(pool) = setup_pool().await else { return };
    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
        .await
        .unwrap();
    let after_add = devotion_back::services::widget_service::add_widget(
        &pool,
        dashboard.id,
        devotion_shared::models::widget::WidgetType::Text,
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
    let Some(pool) = setup_pool().await else { return };
    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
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
        ),
        devotion_back::services::widget_service::add_widget(
            &p2,
            dashboard_id,
            devotion_shared::models::widget::WidgetType::Text,
            None,
            None,
        ),
        devotion_back::services::widget_service::add_widget(
            &p3,
            dashboard_id,
            devotion_shared::models::widget::WidgetType::Text,
            None,
            None,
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
}

// ============================================================
// Story 3.3 — per-type widget config integration tests
// ============================================================

/// Story 3.3 AC2 — POST without `config` falls back to the per-type seed.
/// A Text widget lands with `config: { markdown: "" }`.
#[tokio::test]
async fn add_widget_text_seeds_default_markdown_config() {
    let Some(pool) = setup_pool().await else { return };
    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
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
    let Some(pool) = setup_pool().await else { return };
    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
        .await
        .unwrap();
    let coll = devotion_back::services::collection_service::create_database(&pool, None, None)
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
    let Some(pool) = setup_pool().await else { return };
    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
        .await
        .unwrap();
    let coll = devotion_back::services::collection_service::create_database(&pool, None, None)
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
    let Some(pool) = setup_pool().await else { return };
    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
        .await
        .unwrap();
    let coll = devotion_back::services::collection_service::create_database(&pool, None, None)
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
    let Some(pool) = setup_pool().await else { return };
    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
        .await
        .unwrap();
    let coll = devotion_back::services::collection_service::create_database(&pool, None, None)
        .await
        .unwrap();
    // Seed a default-count Metrics widget against an empty-schema collection.
    let after_add = devotion_back::services::widget_service::add_widget(
        &pool,
        dashboard.id,
        devotion_shared::models::widget::WidgetType::Metrics,
        Some(coll.id),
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
    let Some(pool) = setup_pool().await else { return };
    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
        .await
        .unwrap();
    let after_add = devotion_back::services::widget_service::add_widget(
        &pool,
        dashboard.id,
        devotion_shared::models::widget::WidgetType::Text,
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
    let Some(pool) = setup_pool().await else { return };
    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
        .await
        .unwrap();
    // Append a Text widget so we have a real layout entry.
    let after_add = devotion_back::services::widget_service::add_widget(
        &pool,
        dashboard.id,
        devotion_shared::models::widget::WidgetType::Text,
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
    let Some(pool) = setup_pool().await else { return };
    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
        .await
        .unwrap();
    let after_add = devotion_back::services::widget_service::add_widget(
        &pool,
        dashboard.id,
        devotion_shared::models::widget::WidgetType::Text,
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
    let Some(pool) = setup_pool().await else { return };
    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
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
        .find(|e| {
            e["id"].as_str().and_then(|s| s.parse::<uuid::Uuid>().ok()) == Some(widget_id)
        })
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
    let Some(pool) = setup_pool().await else { return };
    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
        .await
        .unwrap();
    let dashboard_id = dashboard.id;
    let after_add = devotion_back::services::widget_service::add_widget(
        &pool,
        dashboard_id,
        devotion_shared::models::widget::WidgetType::Text,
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
        ),
    );
    assert!(r_layout.is_ok(), "patch_layout failed: {:?}", r_layout.err());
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
    let Some(pool) = setup_pool().await else { return };
    let dashboard = devotion_back::services::block_service::create_dashboard(&pool, None, None)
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
    let dash_a = devotion_back::services::block_service::create_dashboard(&pool, None, None)
        .await
        .unwrap();
    let dash_b = devotion_back::services::block_service::create_dashboard(&pool, None, None)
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
    )
    .await
    .unwrap();
    let widget_a_id: uuid::Uuid = after_add_a.properties["layout"][0]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    // Append one List widget to B pointing at a fresh collection.
    let coll_b = devotion_back::services::collection_service::create_database(&pool, None, None)
        .await
        .unwrap();
    let after_add_b = devotion_back::services::widget_service::add_widget(
        &pool,
        dash_b.id,
        devotion_shared::models::widget::WidgetType::List,
        Some(coll_b.id),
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
