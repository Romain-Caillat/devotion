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
            "/api/blocks/{id}",
            get(devotion_back::api::rest::blocks::get_block)
                .patch(devotion_back::api::rest::blocks::update_block)
                .delete(devotion_back::api::rest::blocks::delete_block),
        )
        .with_state(pool)
}

async fn setup_pool() -> Option<PgPool> {
    let pool = connect_pool("blocks").await?;
    // NOTE: file-specific — do NOT move to `common::connect_pool`.
    // collections_test uses per-UUID isolation and must not DELETE
    // concurrent in-flight fixtures.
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
    let json = read_json(response).await;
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
    let json = read_json(response).await;
    assert_eq!(json["data"]["properties"]["title"], "My Page");
    assert_eq!(json["data"]["version"], original_version + 1);
}
