use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{get, post};
use sqlx::PgPool;
use tower::ServiceExt;

fn app(pool: PgPool) -> Router {
    Router::new()
        .route(
            "/api/blocks/pages",
            post(devotion_back::api::rest::blocks::create_page)
                .get(devotion_back::api::rest::blocks::list_pages),
        )
        .route(
            "/api/blocks/{id}",
            get(devotion_back::api::rest::blocks::get_block)
                .patch(devotion_back::api::rest::blocks::update_block)
                .delete(devotion_back::api::rest::blocks::delete_block),
        )
        .route(
            "/api/blocks/{page_id}/children",
            post(devotion_back::api::rest::blocks::create_child_block)
                .get(devotion_back::api::rest::blocks::list_children),
        )
        .with_state(pool)
}

async fn create_test_page(pool: &PgPool) -> devotion_back::db::blocks::BlockRow {
    devotion_back::services::block_service::create_page(pool)
        .await
        .unwrap()
}

async fn setup_pool() -> Option<PgPool> {
    let database_url = match std::env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) => {
            eprintln!("⚠ DATABASE_URL not set — SKIPPING blocks integration tests");
            return None;
        }
    };
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .connect(&database_url)
        .await
        .expect("Failed to connect to database");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("Failed to run migrations");
    // Clean up test data (children first to avoid FK issues)
    sqlx::query("DELETE FROM blocks WHERE type != 'page'")
        .execute(&pool)
        .await
        .ok();
    sqlx::query("DELETE FROM blocks WHERE type = 'page'")
        .execute(&pool)
        .await
        .ok();
    Some(pool)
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
                .uri("/api/blocks/pages")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::CREATED);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["data"]["type"], "page");
    assert_eq!(json["data"]["properties"]["title"], "Untitled");
    assert!(json["data"]["id"].is_string());
}

#[tokio::test]
async fn get_block_returns_created_page() {
    let Some(pool) = setup_pool().await else {
        return;
    };

    // Create a page first
    let block = devotion_back::services::block_service::create_page(&pool)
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
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["data"]["id"], block.id.to_string());
}

#[tokio::test]
async fn update_block_changes_title_and_bumps_version() {
    let Some(pool) = setup_pool().await else {
        return;
    };

    let block = devotion_back::services::block_service::create_page(&pool)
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
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["data"]["properties"]["title"], "My Page");
    assert_eq!(json["data"]["version"], original_version + 1);
}

#[tokio::test]
async fn list_pages_includes_created_page() {
    let Some(pool) = setup_pool().await else {
        return;
    };

    let block = devotion_back::services::block_service::create_page(&pool)
        .await
        .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/blocks/pages")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let pages = json["data"].as_array().unwrap();
    assert!(pages.iter().any(|p| p["id"] == block.id.to_string()));
}

#[tokio::test]
async fn create_child_block_returns_201() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let page = create_test_page(&pool).await;

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/blocks/{}/children", page.id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::CREATED);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["data"]["type"], "text");
    assert_eq!(json["data"]["parentId"], page.id.to_string());
    assert_eq!(
        json["data"]["properties"]["rich_text"],
        serde_json::json!([])
    );
}

#[tokio::test]
async fn list_children_returns_ordered_blocks() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let page = create_test_page(&pool).await;

    // Create two child blocks
    devotion_back::services::block_service::create_typed_child_block(&pool, page.id, "text", None)
        .await
        .unwrap();
    devotion_back::services::block_service::create_typed_child_block(&pool, page.id, "text", None)
        .await
        .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/blocks/{}/children", page.id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let children = json["data"].as_array().unwrap();
    assert!(children.len() >= 2);
    // Verify ordered by sort_order
    let s1 = children[0]["sortOrder"].as_f64().unwrap();
    let s2 = children[1]["sortOrder"].as_f64().unwrap();
    assert!(s1 < s2);
}

#[tokio::test]
async fn create_child_under_non_page_returns_400() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let page = create_test_page(&pool).await;

    // Create a text child first
    let text_block = devotion_back::services::block_service::create_typed_child_block(
        &pool, page.id, "text", None,
    )
    .await
    .unwrap();

    // Try to create child under a text block (not a page)
    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/blocks/{}/children", text_block.id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn update_block_with_rich_text_persists() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let page = create_test_page(&pool).await;
    let text_block = devotion_back::services::block_service::create_typed_child_block(
        &pool, page.id, "text", None,
    )
    .await
    .unwrap();

    let rich_text = serde_json::json!({
        "properties": {
            "rich_text": [
                { "type": "text", "text": "hello", "marks": [{ "type": "bold" }] }
            ]
        }
    });

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/blocks/{}", text_block.id))
                .header("content-type", "application/json")
                .body(Body::from(rich_text.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let rt = &json["data"]["properties"]["rich_text"];
    assert!(rt.is_array());
    assert_eq!(rt[0]["text"], "hello");
    assert_eq!(rt[0]["marks"][0]["type"], "bold");
}

#[tokio::test]
async fn create_child_with_type_heading_returns_201() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let page = create_test_page(&pool).await;

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/blocks/{}/children", page.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "type": "heading" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::CREATED);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["data"]["type"], "heading");
    assert_eq!(json["data"]["properties"]["level"], 1);
    assert_eq!(
        json["data"]["properties"]["rich_text"],
        serde_json::json!([])
    );
}

#[tokio::test]
async fn create_child_with_invalid_type_returns_400() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let page = create_test_page(&pool).await;

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/blocks/{}/children", page.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "type": "invalid-type" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn create_child_without_type_defaults_to_text() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let page = create_test_page(&pool).await;

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/blocks/{}/children", page.id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::CREATED);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["data"]["type"], "text");
}

#[tokio::test]
async fn create_child_with_type_page_returns_400() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let page = create_test_page(&pool).await;

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/blocks/{}/children", page.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "type": "page" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}
