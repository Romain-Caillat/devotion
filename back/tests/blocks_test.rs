use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{get, post};
use axum::Router;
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
                .patch(devotion_back::api::rest::blocks::update_block),
        )
        .with_state(pool)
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
    // Clean up test data
    sqlx::query("DELETE FROM blocks WHERE type = 'page'")
        .execute(&pool)
        .await
        .ok();
    Some(pool)
}

#[tokio::test]
async fn create_page_returns_201() {
    let Some(pool) = setup_pool().await else { return };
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
    let Some(pool) = setup_pool().await else { return };

    // Create a page first
    let block = devotion_back::services::block_service::create_page(&pool)
        .await
        .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .uri(&format!("/api/blocks/{}", block.id))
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
    let Some(pool) = setup_pool().await else { return };

    let block = devotion_back::services::block_service::create_page(&pool)
        .await
        .unwrap();
    let original_version = block.version;

    let app = app(pool);
    let response = app
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(&format!("/api/blocks/{}", block.id))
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
    let Some(pool) = setup_pool().await else { return };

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
