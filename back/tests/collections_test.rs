//! Integration tests for the collection (database) REST surface.
//!
//! Follows the same DATABASE_URL skip pattern as `blocks_test.rs` so CI
//! environments without a Postgres instance report as skipped (not failed).

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{get, post};
use sqlx::PgPool;
use tower::ServiceExt;

mod common;
use common::{connect_pool, read_json};

fn app(pool: PgPool) -> Router {
    Router::new()
        .route(
            "/api/blocks/collections",
            post(devotion_back::api::rest::collections::create_database),
        )
        .route(
            "/api/blocks/{id}/properties",
            post(devotion_back::api::rest::collections::add_property),
        )
        .route(
            "/api/blocks/{id}",
            get(devotion_back::api::rest::blocks::get_block),
        )
        .route(
            "/api/blocks/pages",
            post(devotion_back::api::rest::blocks::create_page),
        )
        .with_state(pool)
    // Note: we don't wire block::update_block / delete_block here because
    // the collection tests don't exercise them — keep the surface minimal.
}

async fn setup_pool() -> Option<PgPool> {
    // NOTE: Do NOT DELETE any rows after connecting. Tests run in
    // parallel by default via `cargo test`, and a bulk `DELETE FROM
    // blocks` would race against concurrent tests that have just
    // INSERTed their fixtures — the round-trip test would see its
    // freshly-created collection vanish mid-test. Each test uses
    // freshly-minted UUIDs so cross-test contamination is impossible;
    // stale data from previous runs is harmless because no test queries
    // "all collections".
    connect_pool("collections").await
}

fn add_property_request(id: &str, name: &str, property_type: &str) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(format!("/api/blocks/{id}/properties"))
        .header("content-type", "application/json")
        .body(Body::from(
            serde_json::json!({ "name": name, "type": property_type }).to_string(),
        ))
        .unwrap()
}

#[tokio::test]
async fn create_database_returns_201_with_default_title_schema() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let app = app(pool);

    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/blocks/collections")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::CREATED);
    let json = read_json(response).await;
    assert_eq!(json["data"]["type"], "collection");
    let schema = json["data"]["properties"]["schema"]
        .as_array()
        .expect("schema should be an array");
    assert_eq!(schema.len(), 1);
    assert_eq!(schema[0]["name"], "Title");
    assert_eq!(schema[0]["type"], "text");
    assert!(json["data"]["id"].is_string());
}

#[tokio::test]
async fn add_property_round_trip_preserves_order() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool)
        .await
        .unwrap();

    let app = app(pool);

    // Add Amount (number)
    let response = app
        .clone()
        .oneshot(add_property_request(
            &collection.id.to_string(),
            "Amount",
            "number",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);

    // Add Due Date (date)
    let response = app
        .clone()
        .oneshot(add_property_request(
            &collection.id.to_string(),
            "Due Date",
            "date",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);

    // GET /api/blocks/{id} to verify persistence and order
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/blocks/{}", collection.id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    let schema = json["data"]["properties"]["schema"]
        .as_array()
        .expect("schema");
    assert_eq!(schema.len(), 3);
    assert_eq!(schema[0]["name"], "Title");
    assert_eq!(schema[0]["type"], "text");
    assert_eq!(schema[1]["name"], "Amount");
    assert_eq!(schema[1]["type"], "number");
    assert_eq!(schema[2]["name"], "Due Date");
    assert_eq!(schema[2]["type"], "date");
}

/// Regression test for AC5-1: the reload path that the frontend uses
/// goes through GraphQL (`block(id)`), not REST. The REST round-trip
/// above proves the storage layer; this test proves the GraphQL
/// resolver returns the schema with the expected shape so the frontend
/// `parseSchema` doesn't tip into its error UI on a fresh load.
///
/// We execute the schema in-process rather than wiring an HTTP route
/// for `/api/graphql` — the resolver is the thing under test, and the
/// HTTP layer is exercised by the existing graphql.test.ts on the
/// frontend.
#[tokio::test]
async fn graphql_block_query_returns_collection_schema() {
    let Some(pool) = setup_pool().await else {
        return;
    };

    // Seed: collection with two properties (Title default + Amount).
    let collection = devotion_back::services::collection_service::create_database(&pool)
        .await
        .unwrap();
    devotion_back::services::collection_service::add_property(
        &pool,
        collection.id,
        "Amount",
        "number",
    )
    .await
    .unwrap();

    // Build a minimal schema for the test. The broadcast sender is
    // unused by the `block` query but is required by `build_schema`.
    let (event_sender, _rx) = tokio::sync::broadcast::channel(16);
    let schema = devotion_back::api::graphql::build_schema(pool, event_sender);

    let query = format!(
        r#"
        query {{
            block(id: "{}") {{
                id
                type
                properties
            }}
        }}
        "#,
        collection.id
    );

    let response = schema.execute(query).await;
    assert!(
        response.errors.is_empty(),
        "GraphQL query should not error: {:?}",
        response.errors
    );

    let data = response.data.into_json().expect("serialize data to json");
    let block = &data["block"];
    assert_eq!(block["type"], "collection", "type field returned");
    let schema_arr = block["properties"]["schema"]
        .as_array()
        .expect("schema array on the GraphQL response");
    assert_eq!(schema_arr.len(), 2, "Title + Amount round-trip via GraphQL");
    assert_eq!(schema_arr[0]["name"], "Title");
    assert_eq!(schema_arr[0]["type"], "text");
    assert_eq!(schema_arr[1]["name"], "Amount");
    assert_eq!(schema_arr[1]["type"], "number");
}

#[tokio::test]
async fn add_property_rejects_case_insensitive_duplicate() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool)
        .await
        .unwrap();

    let app = app(pool);

    // Default schema already has "Title" — try to add "title".
    let response = app
        .oneshot(add_property_request(
            &collection.id.to_string(),
            "title",
            "text",
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    assert_eq!(json["error"]["code"], "VALIDATION_ERROR");
    assert!(
        json["error"]["message"]
            .as_str()
            .unwrap()
            .contains("already exists")
    );
}

#[tokio::test]
async fn add_property_rejects_empty_name() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool)
        .await
        .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(add_property_request(&collection.id.to_string(), "   ", "text"))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    assert_eq!(json["error"]["code"], "VALIDATION_ERROR");
}

#[tokio::test]
async fn add_property_rejects_unknown_type() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool)
        .await
        .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(add_property_request(
            &collection.id.to_string(),
            "Foo",
            "unknown",
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    assert_eq!(json["error"]["code"], "VALIDATION_ERROR");
}

#[tokio::test]
async fn add_property_rejects_disabled_type() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool)
        .await
        .unwrap();

    let app = app(pool);
    for disabled in ["formula", "rollup", "api-embed"] {
        let response = app
            .clone()
            .oneshot(add_property_request(
                &collection.id.to_string(),
                "Foo",
                disabled,
            ))
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "disabled type {disabled} should be rejected"
        );
        let json = read_json(response).await;
        assert_eq!(json["error"]["code"], "VALIDATION_ERROR");
        assert!(
            json["error"]["message"]
                .as_str()
                .unwrap()
                .contains("not yet supported"),
            "expected 'not yet supported' message for {disabled}"
        );
    }
}

#[tokio::test]
async fn add_property_returns_404_on_page_block() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let page = devotion_back::services::block_service::create_page(&pool)
        .await
        .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(add_property_request(&page.id.to_string(), "Foo", "text"))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let json = read_json(response).await;
    assert_eq!(json["error"]["code"], "NOT_FOUND");
}

#[tokio::test]
async fn add_property_returns_404_on_missing_block() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let app = app(pool);

    let bogus = uuid::Uuid::new_v4();
    let response = app
        .oneshot(add_property_request(&bogus.to_string(), "Foo", "text"))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn add_property_rejects_nul_bytes_in_name() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool)
        .await
        .unwrap();
    let app = app(pool);
    let response = app
        .oneshot(add_property_request(
            &collection.id.to_string(),
            "Bad\0Name",
            "text",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    assert_eq!(json["error"]["code"], "VALIDATION_ERROR");
    assert!(
        json["error"]["message"]
            .as_str()
            .unwrap()
            .contains("invalid control")
    );
}

#[tokio::test]
async fn add_property_rejects_unicode_case_insensitive_duplicate() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool)
        .await
        .unwrap();
    let app = app(pool);

    // Add "Título" first.
    let response = app
        .clone()
        .oneshot(add_property_request(
            &collection.id.to_string(),
            "Título",
            "text",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);

    // Now try lowercase — should fail thanks to Unicode-aware comparison.
    let response = app
        .oneshot(add_property_request(
            &collection.id.to_string(),
            "título",
            "text",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    assert!(
        json["error"]["message"]
            .as_str()
            .unwrap()
            .contains("already exists")
    );
}

/// Slow scale test — adds 99 sequential properties to verify the
/// schema-cap rule. Gated with `#[ignore]` so it's excluded from the
/// default `cargo test` run; opt in explicitly with
/// `cargo test -- --ignored add_property_rejects_when_schema_full`.
///
/// As Story 2.2+ adds property kinds that are slower to validate, the
/// runtime here will grow linearly. Hiding it behind `--ignored` keeps
/// the inner loop fast without losing the safety net entirely.
#[tokio::test]
#[ignore = "slow: adds 99 properties sequentially; run with --ignored"]
async fn add_property_rejects_when_schema_full() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool)
        .await
        .unwrap();

    // Default schema starts with `Title`, so we can add 99 more before the cap.
    // Use the service directly to skip the HTTP overhead — this is a scale
    // test, not a contract test.
    for i in 0..99 {
        devotion_back::services::collection_service::add_property(
            &pool,
            collection.id,
            &format!("Col{i}"),
            "text",
        )
        .await
        .unwrap();
    }

    let app = app(pool);
    // The 101st property MUST be rejected.
    let response = app
        .oneshot(add_property_request(
            &collection.id.to_string(),
            "Overflow",
            "text",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    assert!(
        json["error"]["message"]
            .as_str()
            .unwrap()
            .contains("maximum")
    );
}

#[tokio::test]
async fn add_property_concurrent_calls_serialize_via_for_update_lock() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool)
        .await
        .unwrap();
    let collection_id = collection.id;

    // Fire ten concurrent add_property calls. Without `SELECT ... FOR
    // UPDATE` wrapping the read+validate+write, two of these would race
    // and the second `jsonb_set` would silently overwrite the first,
    // leaving fewer than 10 new properties in the schema.
    let mut handles = Vec::new();
    for i in 0..10 {
        let pool = pool.clone();
        let name = format!("Concurrent{i}");
        handles.push(tokio::spawn(async move {
            devotion_back::services::collection_service::add_property(
                &pool,
                collection_id,
                &name,
                "text",
            )
            .await
        }));
    }

    let mut successes = 0;
    for h in handles {
        if h.await.unwrap().is_ok() {
            successes += 1;
        }
    }
    assert_eq!(successes, 10, "all 10 concurrent adds should succeed");

    // Fetch the final state. Default Title + 10 concurrent = 11 entries.
    // The set of names must contain ALL ten Concurrent{i} — proves no
    // lost-update happened.
    let final_block = devotion_back::db::blocks::get_block(&pool, collection_id)
        .await
        .unwrap();
    let schema = final_block.properties["schema"].as_array().expect("schema");
    assert_eq!(schema.len(), 11, "expected 1 default + 10 concurrent adds");

    let names: std::collections::HashSet<String> = schema
        .iter()
        .map(|p| p["name"].as_str().unwrap().to_string())
        .collect();
    for i in 0..10 {
        assert!(
            names.contains(&format!("Concurrent{i}")),
            "missing property Concurrent{i} — lost-update detected"
        );
    }
}

#[tokio::test]
async fn add_property_with_malformed_body_is_rejected() {
    // Axum's `Json` extractor rejects missing required fields with 422.
    // This test pins the current behaviour so a future change to the
    // extractor (e.g., wrapping in a custom rejection that uses our
    // {error:{code,message}} envelope) is a deliberate, observable change.
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool)
        .await
        .unwrap();
    let app = app(pool);

    // Missing `type`
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/blocks/{}/properties", collection.id))
                .header("content-type", "application/json")
                .body(Body::from(r#"{"name": "Foo"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn schema_cannot_be_patched_through_generic_block_endpoint() {
    // Pin the guard added to block_service::update_block_properties:
    // the generic PATCH path must reject any attempt to overwrite the
    // schema key, since it would bypass the SELECT FOR UPDATE lock that
    // collection_service::add_property holds.
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool)
        .await
        .unwrap();
    let result = devotion_back::services::block_service::update_block_properties(
        &pool,
        collection.id,
        serde_json::json!({ "schema": [{ "name": "Bypass", "type": "text" }] }),
    )
    .await;
    assert!(matches!(
        result,
        Err(devotion_back::error::AppError::ValidationError(_))
    ));
}
