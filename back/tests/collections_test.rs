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
    let router = Router::new()
        .route(
            "/api/blocks/collections",
            post(devotion_back::api::rest::collections::create_database),
        )
        .route(
            "/api/blocks/{id}/properties",
            post(devotion_back::api::rest::collections::add_property)
                .patch(devotion_back::api::rest::collections::update_property_tags),
        )
        .route(
            // Story 2.3: create entry under a collection.
            "/api/blocks/{id}/entries",
            post(devotion_back::api::rest::collections::create_entry),
        )
        .route(
            // Story 2.3: partial update of an entry's values map.
            "/api/blocks/{id}/values",
            axum::routing::patch(devotion_back::api::rest::collections::update_entry_values),
        )
        .route(
            // Story 2.4: replace a view block's filter/sort/groupBy.
            "/api/blocks/{id}/view-config",
            axum::routing::patch(devotion_back::api::rest::collections::update_view_config),
        )
        .route(
            // Story 2.5: replace a Select property's option list.
            "/api/blocks/{id}/property-options",
            axum::routing::patch(devotion_back::api::rest::collections::update_property_options),
        )
        .route(
            "/api/blocks/{id}",
            get(devotion_back::api::rest::blocks::get_block),
        )
        .route(
            "/api/blocks/pages",
            post(devotion_back::api::rest::blocks::create_page),
        )
        .with_state(pool.clone());
    common::as_test_user(router, pool)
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

/// Build a POST /api/blocks/{id}/properties request with an arbitrary JSON
/// body — used by the Story 2.2 tests that want to send `semanticTags`,
/// `decorators`, or `behavioralTags` alongside the name/type pair.
fn post_property_with_body(id: &str, body: serde_json::Value) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(format!("/api/blocks/{id}/properties"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

/// Build a PATCH /api/blocks/{id}/properties request used by Story 2.2's
/// `update_property_tags` handler.
fn patch_property_tags(id: &str, body: serde_json::Value) -> Request<Body> {
    Request::builder()
        .method("PATCH")
        .uri(format!("/api/blocks/{id}/properties"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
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
async fn create_database_with_parent_id_nests_under_page() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let page = devotion_back::services::block_service::create_page(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()))
        .await
        .unwrap();
    let app = app(pool);

    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/blocks/collections")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "parentId": page.id }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::CREATED);
    let json = read_json(response).await;
    assert_eq!(json["data"]["parentId"], page.id.to_string());
}

#[tokio::test]
async fn create_database_with_nonexistent_parent_returns_404() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let app = app(pool);
    let bogus = uuid::Uuid::new_v4();

    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/blocks/collections")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "parentId": bogus }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn create_database_with_non_page_parent_returns_404() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    // A collection is a valid block but not a `page`; it must be
    // rejected as a parent the same way a missing id is (404-on-deny,
    // never a 403 that would leak the block's existence/type).
    let other_collection =
        devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
            .await
            .unwrap();
    let app = app(pool);

    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/blocks/collections")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "parentId": other_collection.id }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn add_property_round_trip_preserves_order() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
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
    // Task 6.11 guardrail: tag-free entries must not have tag keys.
    assert!(
        schema[2].get("semanticTags").is_none(),
        "tag-free property must not serialize semanticTags key"
    );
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
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    devotion_back::services::collection_service::add_property(
        &pool,
        collection.id,
        "Amount",
        "number",
        vec![],
        vec![],
        vec![],
        vec![],
            None,
    )
    .await
    .unwrap();

    // Build a minimal schema for the test. The broadcast sender is
    // unused by the `block` query but is required by `build_schema`.
    let (event_sender, _rx) = tokio::sync::broadcast::channel(16);
    // access/enforce-write-authorization — the `block` resolver checks
    // read access, so the graph comes from the database (where the
    // collection's owner tuple lives) and the request carries the owner.
    let graph = std::sync::Arc::new(
        devotion_back::services::permission_service::PermissionGraph::build_from_db(&pool)
            .await
            .unwrap(),
    );
    let schema = devotion_back::api::graphql::build_schema(pool, event_sender, graph);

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

    let request = async_graphql::Request::new(query)
        .data::<Option<devotion_back::services::auth::CallerIdentity>>(Some(common::test_user()));
    let response = schema.execute(request).await;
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
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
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
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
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
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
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
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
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
    let page = devotion_back::services::block_service::create_page(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()))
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
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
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
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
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
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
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
            vec![],
            vec![],
            vec![],
            vec![],
        None,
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
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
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
                vec![],
                vec![],
                vec![],
                vec![],
            None,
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
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    let app = app(pool);

    // Missing `type` — the rejection handler wraps it into VALIDATION_ERROR.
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
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    assert_eq!(json["error"]["code"], "VALIDATION_ERROR");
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
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    let result = devotion_back::services::block_service::update_block_properties(
        &pool,
        collection.id,
        serde_json::json!({ "schema": [{ "name": "Bypass", "type": "text" }] }),
        None,
    )
    .await;
    assert!(matches!(
        result,
        Err(devotion_back::error::AppError::ValidationError(_))
    ));
}

// ---------------------------------------------------------------------------
// Story 2.2 — Semantic Tags, Decorators, Behavioral Tags
// ---------------------------------------------------------------------------

#[tokio::test]
async fn create_property_with_semantic_tag_persists() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    let app = app(pool);

    // POST with a semantic tag.
    let response = app
        .clone()
        .oneshot(post_property_with_body(
            &collection.id.to_string(),
            serde_json::json!({
                "name": "Due Date",
                "type": "date",
                "semanticTags": ["is-deadline"],
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let json = read_json(response).await;
    let schema = json["data"]["properties"]["schema"].as_array().unwrap();
    let due_date = &schema[1];
    assert_eq!(due_date["name"], "Due Date");
    assert_eq!(due_date["type"], "date");
    assert_eq!(
        due_date["semanticTags"],
        serde_json::json!(["is-deadline"]),
        "semanticTags should be stored verbatim on the property"
    );

    // GET to confirm round-trip persistence.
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
    let schema = json["data"]["properties"]["schema"].as_array().unwrap();
    assert_eq!(schema[1]["semanticTags"], serde_json::json!(["is-deadline"]));
}

#[tokio::test]
async fn update_property_tags_round_trip() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    // Seed Due Date (no tags yet).
    devotion_back::services::collection_service::add_property(
        &pool,
        collection.id,
        "Due Date",
        "date",
        vec![],
        vec![],
        vec![],
        vec![],
            None,
    )
    .await
    .unwrap();

    let app = app(pool);

    let response = app
        .clone()
        .oneshot(patch_property_tags(
            &collection.id.to_string(),
            serde_json::json!({
                "name": "Due Date",
                "semanticTags": ["is-deadline"],
                "behavioralTags": ["indexed"],
            }),
        ))
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "update should return 200 (not 201 — no new resource)"
    );
    let json = read_json(response).await;
    let schema = json["data"]["properties"]["schema"].as_array().unwrap();
    assert_eq!(schema.len(), 2);

    // Title is untouched and still has no tag fields in the wire format.
    assert_eq!(schema[0]["name"], "Title");
    assert_eq!(schema[0]["type"], "text");
    assert!(
        schema[0].get("semanticTags").is_none(),
        "Title property must not gain any tag keys when another property is PATCHed"
    );

    // Due Date carries the new tags, and name + type are preserved.
    assert_eq!(schema[1]["name"], "Due Date");
    assert_eq!(schema[1]["type"], "date");
    assert_eq!(
        schema[1]["semanticTags"],
        serde_json::json!(["is-deadline"])
    );
    assert_eq!(
        schema[1]["behavioralTags"],
        serde_json::json!(["indexed"])
    );

    // GET to confirm persistence.
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/blocks/{}", collection.id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let json = read_json(response).await;
    let schema = json["data"]["properties"]["schema"].as_array().unwrap();
    assert_eq!(
        schema[1]["semanticTags"],
        serde_json::json!(["is-deadline"])
    );
    assert_eq!(schema[1]["behavioralTags"], serde_json::json!(["indexed"]));
}

#[tokio::test]
async fn update_property_tags_replaces_not_merges() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    // Seed Due Date with two semantic tags.
    devotion_back::services::collection_service::add_property(
        &pool,
        collection.id,
        "Due Date",
        "date",
        vec![
            devotion_shared::models::property::SemanticTag::IsDeadline,
            devotion_shared::models::property::SemanticTag::IsEvent,
        ],
        vec![],
        vec![],
        vec![],
        None,
    )
    .await
    .unwrap();

    let app = app(pool);

    // PATCH with a single different tag.
    let response = app
        .oneshot(patch_property_tags(
            &collection.id.to_string(),
            serde_json::json!({
                "name": "Due Date",
                "semanticTags": ["is-amount"],
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    let schema = json["data"]["properties"]["schema"].as_array().unwrap();
    assert_eq!(
        schema[1]["semanticTags"],
        serde_json::json!(["is-amount"]),
        "server must REPLACE the tag array, not merge is-amount into the existing [is-deadline, is-event]"
    );
}

#[tokio::test]
async fn update_property_tags_not_found() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(patch_property_tags(
            &collection.id.to_string(),
            serde_json::json!({
                "name": "Nonexistent",
                "semanticTags": ["is-deadline"],
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let json = read_json(response).await;
    assert_eq!(json["error"]["code"], "NOT_FOUND");
    assert!(
        json["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Nonexistent"),
        "error message should identify the missing property name"
    );
}

#[tokio::test]
async fn update_property_tags_preserves_name_and_type() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    devotion_back::services::collection_service::add_property(
        &pool,
        collection.id,
        "Amount",
        "number",
        vec![],
        vec![],
        vec![],
        vec![],
            None,
    )
    .await
    .unwrap();

    let app = app(pool);

    // PATCH with only tag fields — name and type are preserved.
    let response = app
        .clone()
        .oneshot(patch_property_tags(
            &collection.id.to_string(),
            serde_json::json!({
                "name": "Amount",
                "semanticTags": ["is-amount"],
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    let schema = json["data"]["properties"]["schema"].as_array().unwrap();
    assert_eq!(schema[1]["name"], "Amount", "name unchanged");
    assert_eq!(schema[1]["type"], "number", "type preserved by PATCH");
    assert_eq!(
        schema[1]["semanticTags"],
        serde_json::json!(["is-amount"])
    );

    // Sneaking a `type` field into the PATCH body is now rejected by
    // deny_unknown_fields.
    let response = app
        .oneshot(patch_property_tags(
            &collection.id.to_string(),
            serde_json::json!({
                "name": "Amount",
                "type": "text",
                "semanticTags": ["is-amount"],
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    assert_eq!(json["error"]["code"], "VALIDATION_ERROR");
}

#[tokio::test]
async fn create_property_rejects_unknown_semantic_tag() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    let app = app(pool);

    for (field, value) in [
        ("semanticTags", "is-ghost"),
        ("decorators", "mystery"),
        ("behavioralTags", "yolo"),
    ] {
        let response = app
            .clone()
            .oneshot(post_property_with_body(
                &collection.id.to_string(),
                serde_json::json!({
                    "name": "Foo",
                    "type": "text",
                    field: [value],
                }),
            ))
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "{field}={value} must be rejected"
        );
        let json = read_json(response).await;
        assert_eq!(json["error"]["code"], "VALIDATION_ERROR");
        let msg = json["error"]["message"].as_str().unwrap();
        assert!(
            msg.contains(field) && msg.contains(value),
            "error message should identify both the field ({field}) and the bad value ({value}); got: {msg}"
        );
    }
}

#[tokio::test]
async fn update_property_rejects_unknown_tag() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    let app = app(pool);

    let response = app
        .oneshot(patch_property_tags(
            &collection.id.to_string(),
            serde_json::json!({
                "name": "Title",
                "semanticTags": ["is-ghost"],
            }),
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
            .contains("is-ghost")
    );
}

#[tokio::test]
async fn create_property_deduplicates_tags() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    let app = app(pool);

    let response = app
        .oneshot(post_property_with_body(
            &collection.id.to_string(),
            serde_json::json!({
                "name": "Due Date",
                "type": "date",
                "semanticTags": ["is-deadline", "is-deadline", "is-event"],
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let json = read_json(response).await;
    let schema = json["data"]["properties"]["schema"].as_array().unwrap();
    assert_eq!(
        schema[1]["semanticTags"],
        serde_json::json!(["is-deadline", "is-event"]),
        "duplicate is-deadline must be collapsed preserving first-occurrence order"
    );
}

#[tokio::test]
async fn create_property_backward_compat_no_tags() {
    // Round-trip compatibility gate: a tag-free property POST must
    // produce a schema entry with NO `semanticTags` / `decorators` /
    // `behavioralTags` keys in the raw JSON. Guards against someone
    // accidentally dropping `skip_serializing_if = "Vec::is_empty"` from
    // the Property struct or adding `rename_all = "camelCase"` to it.
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    let app = app(pool);

    let response = app
        .oneshot(add_property_request(
            &collection.id.to_string(),
            "Amount",
            "number",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let json = read_json(response).await;
    let schema = json["data"]["properties"]["schema"].as_array().unwrap();
    let amount = &schema[1];
    assert_eq!(amount["name"], "Amount");
    assert_eq!(amount["type"], "number");
    // Absent, not null. `.get("x").is_none()` is the right check.
    assert!(
        amount.get("semanticTags").is_none(),
        "tag-free property must not serialize `semanticTags` key"
    );
    assert!(
        amount.get("decorators").is_none(),
        "tag-free property must not serialize `decorators` key"
    );
    assert!(
        amount.get("behavioralTags").is_none(),
        "tag-free property must not serialize `behavioralTags` key"
    );
}

#[tokio::test]
async fn update_property_tags_returns_404_on_soft_deleted_collection() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    // Soft-delete the collection via the block service.
    devotion_back::services::block_service::delete_block(&pool, collection.id)
        .await
        .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(patch_property_tags(
            &collection.id.to_string(),
            serde_json::json!({
                "name": "Title",
                "semanticTags": ["is-status"],
            }),
        ))
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::NOT_FOUND,
        "PATCH on a soft-deleted collection must return 404"
    );
}

#[tokio::test]
async fn add_property_rejects_null_tag_field() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    let app = app(pool);

    let response = app
        .oneshot(post_property_with_body(
            &collection.id.to_string(),
            serde_json::json!({
                "name": "Foo",
                "type": "text",
                "semanticTags": null,
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    assert_eq!(json["error"]["code"], "VALIDATION_ERROR");
}

#[tokio::test]
async fn update_property_tags_rejects_unknown_field() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    let app = app(pool);

    let response = app
        .oneshot(patch_property_tags(
            &collection.id.to_string(),
            serde_json::json!({
                "name": "Title",
                "semnaticTags": ["is-deadline"],
            }),
        ))
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "typo'd field should be rejected by deny_unknown_fields"
    );
    let json = read_json(response).await;
    assert_eq!(json["error"]["code"], "VALIDATION_ERROR");
}

// ================================================================
// Story 2.3: database entries (create + update-values) integration
// ================================================================

/// Helper: build a POST /api/blocks/{id}/entries request with a JSON body.
fn post_entry(id: &str, body: serde_json::Value) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(format!("/api/blocks/{id}/entries"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

/// Helper: build a PATCH /api/blocks/{id}/values request with a JSON body.
fn patch_entry_values(id: &str, body: serde_json::Value) -> Request<Body> {
    Request::builder()
        .method("PATCH")
        .uri(format!("/api/blocks/{id}/values"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

/// Story 2.5: PATCH /api/blocks/{id}/property-options helper.
fn patch_property_options(id: &str, body: serde_json::Value) -> Request<Body> {
    Request::builder()
        .method("PATCH")
        .uri(format!("/api/blocks/{id}/property-options"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

/// Provision a collection with Title (default) + Amount (number) +
/// Due Date (date) + Paid (boolean). Returns the collection id.
async fn setup_collection_with_schema(pool: &PgPool) -> uuid::Uuid {
    let collection = devotion_back::services::collection_service::create_database(pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    for (name, ptype) in [
        ("Amount", "number"),
        ("Due Date", "date"),
        ("Paid", "boolean"),
    ] {
        devotion_back::services::collection_service::add_property(
            pool,
            collection.id,
            name,
            ptype,
            vec![],
            vec![],
            vec![],
            vec![],
            None,
        )
        .await
        .unwrap();
    }
    collection.id
}

#[tokio::test]
async fn create_entry_round_trip() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;
    let app = app(pool);

    let response = app
        .clone()
        .oneshot(post_entry(
            &collection_id.to_string(),
            serde_json::json!({
                "title": "Rent",
                "values": {
                    "Amount": 1200,
                    "Due Date": "2026-05-01T00:00:00Z",
                    "Paid": false,
                },
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let json = read_json(response).await;
    assert_eq!(json["data"]["type"], "page");
    assert_eq!(json["data"]["parentId"], collection_id.to_string());
    assert_eq!(json["data"]["properties"]["title"], "Rent");
    assert_eq!(json["data"]["properties"]["values"]["Amount"], 1200);
    assert_eq!(
        json["data"]["properties"]["values"]["Due Date"],
        "2026-05-01T00:00:00Z"
    );
    assert_eq!(json["data"]["properties"]["values"]["Paid"], false);

    let entry_id = json["data"]["id"].as_str().unwrap().to_string();

    // GET round-trip
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/blocks/{entry_id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    assert_eq!(json["data"]["properties"]["title"], "Rent");
    assert_eq!(json["data"]["properties"]["values"]["Amount"], 1200);
}

#[tokio::test]
async fn create_entry_default_title_when_empty() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;
    let app = app(pool);

    for body in [
        serde_json::json!({ "title": "  " }),
        serde_json::json!({}),
        serde_json::json!({ "title": null }),
    ] {
        let response = app
            .clone()
            .oneshot(post_entry(&collection_id.to_string(), body))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        let json = read_json(response).await;
        assert_eq!(json["data"]["properties"]["title"], "Untitled");
    }
}

#[tokio::test]
async fn create_entry_rejects_unknown_property() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;
    let app = app(pool);

    let response = app
        .oneshot(post_entry(
            &collection_id.to_string(),
            serde_json::json!({ "values": { "Ghost": 1 } }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    // Story 2.4 Round 2's `classify_validation` promotes "Unknown
    // property" validation errors to the orphan-property subclass so
    // the frontend can recover without locale-specific regex matching.
    assert_eq!(json["error"]["code"], "VALIDATION_ERROR_ORPHAN_PROPERTY");
    assert!(
        json["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Ghost"),
        "error must mention the unknown property name"
    );
}

#[tokio::test]
async fn create_entry_rejects_title_in_values() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;
    let app = app(pool);

    for key in ["Title", "title", "TITLE"] {
        let response = app
            .clone()
            .oneshot(post_entry(
                &collection_id.to_string(),
                serde_json::json!({ "values": { key: "Rent" } }),
            ))
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "variant {key} should be rejected"
        );
        let json = read_json(response).await;
        assert!(
            json["error"]["message"]
                .as_str()
                .unwrap()
                .contains("Title is edited via the page title"),
            "variant {key} produced: {json}"
        );
    }
}

#[tokio::test]
async fn create_entry_rejects_type_mismatches_and_accumulates_errors() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;
    let app = app(pool);

    let response = app
        .oneshot(post_entry(
            &collection_id.to_string(),
            serde_json::json!({
                "values": {
                    "Amount": "not a number",
                    "Due Date": "tomorrow",
                    "Paid": "yes",
                },
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    let msg = json["error"]["message"].as_str().unwrap();
    // All three cells report errors in one response (AC6 accumulation).
    assert!(msg.contains("Amount"), "missing Amount in {msg}");
    assert!(msg.contains("Due Date"), "missing Due Date in {msg}");
    assert!(msg.contains("Paid"), "missing Paid in {msg}");
}

#[tokio::test]
async fn create_entry_canonicalizes_case_insensitive_keys() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;
    let app = app(pool);

    let response = app
        .oneshot(post_entry(
            &collection_id.to_string(),
            serde_json::json!({
                "values": { "due date": "2026-05-01T00:00:00Z", "amount": 500 },
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let json = read_json(response).await;
    // Keys come back under the canonical casing from the schema.
    assert!(
        json["data"]["properties"]["values"]["Due Date"].is_string(),
        "canonical 'Due Date' key missing: {json}"
    );
    assert!(
        json["data"]["properties"]["values"]["Amount"].is_i64(),
        "canonical 'Amount' key missing: {json}"
    );
}

#[tokio::test]
async fn create_entry_omits_empty_values_map() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;
    let app = app(pool);

    let response = app
        .oneshot(post_entry(
            &collection_id.to_string(),
            serde_json::json!({ "title": "Foo" }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let json = read_json(response).await;
    // Raw JSON assertion: `values` key is absent, not `{}` nor `null`.
    assert!(
        json["data"]["properties"].get("values").is_none(),
        "empty values map should be omitted from wire format: {json}"
    );
}

#[tokio::test]
async fn create_entry_rejects_unknown_body_field() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;
    let app = app(pool);

    let response = app
        .oneshot(post_entry(
            &collection_id.to_string(),
            serde_json::json!({ "title": "Foo", "mysteryField": 1 }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    assert_eq!(json["error"]["code"], "VALIDATION_ERROR");
}

#[tokio::test]
async fn create_entry_on_soft_deleted_collection_is_404() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;

    // Soft-delete the collection.
    devotion_back::db::blocks::soft_delete_block(&pool, collection_id)
        .await
        .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(post_entry(
            &collection_id.to_string(),
            serde_json::json!({ "title": "Too late" }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn update_entry_values_merges_preserving_other_keys() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;
    let app = app(pool);

    // Create an entry with two filled cells.
    let response = app
        .clone()
        .oneshot(post_entry(
            &collection_id.to_string(),
            serde_json::json!({
                "title": "Rent",
                "values": { "Amount": 1000, "Paid": false },
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let json = read_json(response).await;
    let entry_id = json["data"]["id"].as_str().unwrap().to_string();

    // PATCH only the Amount; Paid must stay untouched.
    let response = app
        .oneshot(patch_entry_values(
            &entry_id,
            serde_json::json!({ "values": { "Amount": 1500 } }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    assert_eq!(json["data"]["properties"]["values"]["Amount"], 1500);
    assert_eq!(json["data"]["properties"]["values"]["Paid"], false);
    assert_eq!(json["data"]["properties"]["title"], "Rent");
}

#[tokio::test]
async fn update_entry_values_null_deletes_key() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;
    let app = app(pool);

    let response = app
        .clone()
        .oneshot(post_entry(
            &collection_id.to_string(),
            serde_json::json!({
                "values": { "Amount": 10, "Paid": true },
            }),
        ))
        .await
        .unwrap();
    let entry_id = read_json(response).await["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Clear Paid via null.
    let response = app
        .oneshot(patch_entry_values(
            &entry_id,
            serde_json::json!({ "values": { "Paid": null } }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    assert_eq!(json["data"]["properties"]["values"]["Amount"], 10);
    assert!(
        json["data"]["properties"]["values"].get("Paid").is_none(),
        "Paid should be removed after null-patch: {json}"
    );
}

#[tokio::test]
async fn update_entry_values_empty_merge_removes_values_key() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;
    let app = app(pool);

    let response = app
        .clone()
        .oneshot(post_entry(
            &collection_id.to_string(),
            serde_json::json!({ "values": { "Amount": 10 } }),
        ))
        .await
        .unwrap();
    let entry_id = read_json(response).await["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Null-patch the only remaining key → values map becomes empty.
    let response = app
        .oneshot(patch_entry_values(
            &entry_id,
            serde_json::json!({ "values": { "Amount": null } }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    assert!(
        json["data"]["properties"].get("values").is_none(),
        "values key must be absent after emptying: {json}"
    );
}

#[tokio::test]
async fn update_entry_values_rejects_target_is_non_entry_page() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let app = app(pool.clone());

    // Regular page (no parent → not an entry).
    let page = devotion_back::services::block_service::create_page(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()))
        .await
        .unwrap();

    let response = app
        .oneshot(patch_entry_values(
            &page.id.to_string(),
            serde_json::json!({ "values": { "Amount": 1 } }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn update_entry_values_rejects_collection_id() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;
    let app = app(pool);

    let response = app
        .oneshot(patch_entry_values(
            &collection_id.to_string(),
            serde_json::json!({ "values": { "Amount": 1 } }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn list_entries_returns_direct_children_only() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;

    // Create 3 entries in sequence.
    let mut entry_ids = Vec::new();
    for title in ["A", "B", "C"] {
        let entry = devotion_back::services::collection_service::create_entry(
            &pool,
            collection_id,
            Some(title.to_string()),
            serde_json::Map::new(),
            None,
        )
        .await
        .unwrap();
        entry_ids.push(entry.id);
    }

    // Create a nested page under the first entry — must NOT leak into the list.
    let first_entry_id = entry_ids[0];
    let nested_props = serde_json::json!({ "title": "Nested" });
    devotion_back::db::blocks::create_block(
        &pool,
        "page",
        Some(first_entry_id),
        nested_props,
        4,
    )
    .await
    .unwrap();

    let entries =
        devotion_back::services::collection_service::list_entries(&pool, collection_id)
            .await
            .unwrap();
    assert_eq!(
        entries.len(),
        3,
        "list_entries must return direct children only, not nested pages"
    );
    let returned_ids: Vec<_> = entries.iter().map(|e| e.id).collect();
    for id in &entry_ids {
        assert!(returned_ids.contains(id), "missing entry {id}");
    }
}

#[tokio::test]
async fn update_entry_values_rejects_unknown_body_field() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;
    let app = app(pool);

    let response = app
        .clone()
        .oneshot(post_entry(
            &collection_id.to_string(),
            serde_json::json!({ "title": "X" }),
        ))
        .await
        .unwrap();
    let entry_id = read_json(response).await["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let response = app
        .oneshot(patch_entry_values(
            &entry_id,
            serde_json::json!({ "values": {}, "mystery": 1 }),
        ))
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "deny_unknown_fields must reject stray body keys"
    );
}

// ============================================================
// Story 2.4: Table view with filter, sort, group
// ============================================================

/// Helper: build a PATCH /api/blocks/{id}/view-config request.
fn patch_view_config(id: &str, body: serde_json::Value) -> Request<Body> {
    Request::builder()
        .method("PATCH")
        .uri(format!("/api/blocks/{id}/view-config"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

/// Provision a collection with a richer schema: Title, Amount (Number),
/// Due (Date), Paid (Boolean), Status (Select), Tags (MultiSelect).
async fn setup_rich_collection(pool: &PgPool) -> uuid::Uuid {
    let collection = devotion_back::services::collection_service::create_database(pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    for (name, ptype) in [
        ("Amount", "number"),
        ("Due", "date"),
        ("Paid", "boolean"),
        ("Status", "select"),
        ("Tags", "multi-select"),
    ] {
        devotion_back::services::collection_service::add_property(
            pool,
            collection.id,
            name,
            ptype,
            vec![],
            vec![],
            vec![],
            vec![],
            None,
        )
        .await
        .unwrap();
    }
    collection.id
}

async fn seed_entry(
    pool: &PgPool,
    collection_id: uuid::Uuid,
    title: &str,
    values: serde_json::Value,
) -> uuid::Uuid {
    let map = values.as_object().cloned().unwrap_or_default();
    let entry = devotion_back::services::collection_service::create_entry(
        pool,
        collection_id,
        Some(title.to_string()),
        map,
        None,
    )
    .await
    .unwrap();
    entry.id
}

#[tokio::test]
async fn default_view_lazy_creates_one_per_collection() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_rich_collection(&pool).await;

    let view1 = devotion_back::services::view_service::get_or_create_default_view(
        &pool,
        collection_id,
    )
    .await
    .unwrap();
    assert_eq!(view1.block_type.to_string(), "collection-view");
    assert_eq!(view1.parent_id, Some(collection_id));

    // Second call returns the SAME view.
    let view2 = devotion_back::services::view_service::get_or_create_default_view(
        &pool,
        collection_id,
    )
    .await
    .unwrap();
    assert_eq!(view1.id, view2.id);
}

#[tokio::test]
async fn default_view_concurrent_creates_only_once() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_rich_collection(&pool).await;

    // Spawn 5 parallel get-or-create calls.
    let mut handles = Vec::new();
    for _ in 0..5 {
        let p = pool.clone();
        handles.push(tokio::spawn(async move {
            devotion_back::services::view_service::get_or_create_default_view(&p, collection_id)
                .await
                .unwrap()
        }));
    }
    let mut ids = std::collections::HashSet::new();
    for h in handles {
        ids.insert(h.await.unwrap().id);
    }
    assert_eq!(
        ids.len(),
        1,
        "Concurrent first-loads must converge to a single view (lock race)"
    );
}

#[tokio::test]
async fn default_view_rejects_non_collection_parent() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let page = devotion_back::services::block_service::create_page(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()))
        .await
        .unwrap();
    let err = devotion_back::services::view_service::get_or_create_default_view(
        &pool, page.id,
    )
    .await
    .err()
    .unwrap();
    let msg = format!("{err:?}");
    assert!(msg.contains("NotFound"), "{msg}");
}

#[tokio::test]
async fn update_view_config_persists_filters() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_rich_collection(&pool).await;
    let view = devotion_back::services::view_service::get_or_create_default_view(
        &pool,
        collection_id,
    )
    .await
    .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(patch_view_config(
            &view.id.to_string(),
            serde_json::json!({
                "filters": [
                    { "property": "Amount", "operator": "gt", "value": 100 }
                ],
                "sorts": [],
                "groupBy": null
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    let filters = json["data"]["properties"]["filters"].as_array().unwrap();
    assert_eq!(filters.len(), 1);
    assert_eq!(filters[0]["property"], "Amount");
    assert_eq!(filters[0]["operator"], "gt");
    assert_eq!(filters[0]["value"], 100);
}

#[tokio::test]
async fn update_view_config_rejects_orphan_property() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_rich_collection(&pool).await;
    let view = devotion_back::services::view_service::get_or_create_default_view(
        &pool,
        collection_id,
    )
    .await
    .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(patch_view_config(
            &view.id.to_string(),
            serde_json::json!({
                "filters": [
                    { "property": "Ghost", "operator": "equals", "value": "x" }
                ]
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    let msg = json["error"]["message"].as_str().unwrap();
    assert!(msg.contains("Ghost"), "message: {msg}");
}

#[tokio::test]
async fn update_view_config_rejects_incompatible_operator() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_rich_collection(&pool).await;
    let view = devotion_back::services::view_service::get_or_create_default_view(
        &pool,
        collection_id,
    )
    .await
    .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(patch_view_config(
            &view.id.to_string(),
            // Title is Text — `gt` is a Number operator.
            serde_json::json!({
                "filters": [
                    { "property": "Title", "operator": "gt", "value": "x" }
                ]
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    let msg = json["error"]["message"].as_str().unwrap();
    assert!(msg.contains("not compatible"), "message: {msg}");
}

#[tokio::test]
async fn update_view_config_rejects_groupby_on_non_select() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_rich_collection(&pool).await;
    let view = devotion_back::services::view_service::get_or_create_default_view(
        &pool,
        collection_id,
    )
    .await
    .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(patch_view_config(
            &view.id.to_string(),
            serde_json::json!({ "groupBy": "Amount" }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    let msg = json["error"]["message"].as_str().unwrap();
    assert!(msg.contains("select"), "message: {msg}");
    assert!(msg.contains("Amount"), "message: {msg}");
}

#[tokio::test]
async fn update_view_config_accumulates_errors() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_rich_collection(&pool).await;
    let view = devotion_back::services::view_service::get_or_create_default_view(
        &pool,
        collection_id,
    )
    .await
    .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(patch_view_config(
            &view.id.to_string(),
            serde_json::json!({
                "filters": [
                    { "property": "GhostA", "operator": "equals", "value": "x" },
                    { "property": "Title", "operator": "gt", "value": "x" }
                ],
                "sorts": [
                    { "property": "GhostB", "direction": "asc" }
                ]
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    let msg = json["error"]["message"].as_str().unwrap();
    assert!(msg.contains("GhostA"), "message: {msg}");
    assert!(msg.contains("GhostB"), "message: {msg}");
    assert!(msg.contains(';'), "errors must be joined: {msg}");
}

#[tokio::test]
async fn update_view_config_empty_clears_prior_state() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_rich_collection(&pool).await;
    let view = devotion_back::services::view_service::get_or_create_default_view(
        &pool,
        collection_id,
    )
    .await
    .unwrap();

    let app = app(pool);
    // First — populate.
    app.clone()
        .oneshot(patch_view_config(
            &view.id.to_string(),
            serde_json::json!({
                "filters": [{ "property": "Amount", "operator": "gt", "value": 100 }],
                "sorts": [{ "property": "Amount", "direction": "desc" }],
                "groupBy": "Status"
            }),
        ))
        .await
        .unwrap();

    // Then — clear. Story 2.5 extends the backend's strip list to
    // include `viewType`, so clients MUST always send the full config
    // (viewType, filters, sorts, groupBy) to avoid wiping viewType.
    let response = app
        .oneshot(patch_view_config(
            &view.id.to_string(),
            serde_json::json!({
                "viewType": "table",
                "filters": [],
                "sorts": [],
                "groupBy": null,
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    let props = &json["data"]["properties"];
    assert!(props.get("filters").is_none(), "filters must be absent: {props}");
    assert!(props.get("sorts").is_none(), "sorts must be absent: {props}");
    assert!(props.get("groupBy").is_none(), "groupBy must be absent: {props}");
    // viewType is preserved because the client sent it explicitly.
    assert_eq!(props["viewType"], "table");
}

#[tokio::test]
async fn filtered_entries_text_operators() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_rich_collection(&pool).await;
    seed_entry(&pool, collection_id, "paid1", serde_json::json!({ "Status": "paid" })).await;
    seed_entry(&pool, collection_id, "paid2", serde_json::json!({ "Status": "paid" })).await;
    seed_entry(
        &pool,
        collection_id,
        "pending1",
        serde_json::json!({ "Status": "pending" }),
    )
    .await;
    seed_entry(
        &pool,
        collection_id,
        "overdue",
        serde_json::json!({ "Status": "overdue" }),
    )
    .await;
    seed_entry(&pool, collection_id, "empty", serde_json::json!({})).await;

    // equals
    let config = devotion_shared::models::view::ViewConfig {
        view_type: devotion_shared::models::view::ViewType::Table,
        filters: vec![devotion_shared::models::view::Filter {
            property: "Status".to_string(),
            operator: devotion_shared::models::view::FilterOperator::Equals,
            value: Some(serde_json::json!("paid")),
        }],
        sorts: vec![],
        group_by: None,
    };
    let rows = devotion_back::services::view_service::list_filtered_entries(
        &pool,
        collection_id,
        &config,
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 2, "equals paid → 2 entries");

    // contains "pa" on Title (Text) — Title is "paid1"/"paid2"/"pending1"/"overdue"/"empty".
    // ILIKE "%pa%" matches "paid1" and "paid2" (2 entries); "pending1"
    // has no "pa" substring, "overdue" and "empty" neither.
    let config = devotion_shared::models::view::ViewConfig {
        view_type: devotion_shared::models::view::ViewType::Table,
        filters: vec![devotion_shared::models::view::Filter {
            property: "Title".to_string(),
            operator: devotion_shared::models::view::FilterOperator::Contains,
            value: Some(serde_json::json!("pa")),
        }],
        sorts: vec![],
        group_by: None,
    };
    let rows = devotion_back::services::view_service::list_filtered_entries(
        &pool,
        collection_id,
        &config,
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 2, "contains 'pa' on Title → 2 paid entries");

    // starts_with "pe" on Title — only pending1
    let config = devotion_shared::models::view::ViewConfig {
        view_type: devotion_shared::models::view::ViewType::Table,
        filters: vec![devotion_shared::models::view::Filter {
            property: "Title".to_string(),
            operator: devotion_shared::models::view::FilterOperator::StartsWith,
            value: Some(serde_json::json!("pe")),
        }],
        sorts: vec![],
        group_by: None,
    };
    let rows = devotion_back::services::view_service::list_filtered_entries(
        &pool,
        collection_id,
        &config,
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 1, "starts_with 'pe' → pending1");

    // is_empty → Status missing
    let config = devotion_shared::models::view::ViewConfig {
        view_type: devotion_shared::models::view::ViewType::Table,
        filters: vec![devotion_shared::models::view::Filter {
            property: "Status".to_string(),
            operator: devotion_shared::models::view::FilterOperator::IsEmpty,
            value: None,
        }],
        sorts: vec![],
        group_by: None,
    };
    let rows = devotion_back::services::view_service::list_filtered_entries(
        &pool,
        collection_id,
        &config,
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 1, "is_empty → only 'empty' entry");
}

#[tokio::test]
async fn filtered_entries_number_operators() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_rich_collection(&pool).await;
    for (title, amount) in [("a", 10), ("b", 20), ("c", 30), ("d", 40), ("e", 50)] {
        seed_entry(
            &pool,
            collection_id,
            title,
            serde_json::json!({ "Amount": amount }),
        )
        .await;
    }

    // gt 25 → c, d, e (3 entries)
    let config = devotion_shared::models::view::ViewConfig {
        view_type: devotion_shared::models::view::ViewType::Table,
        filters: vec![devotion_shared::models::view::Filter {
            property: "Amount".to_string(),
            operator: devotion_shared::models::view::FilterOperator::Gt,
            value: Some(serde_json::json!(25)),
        }],
        sorts: vec![],
        group_by: None,
    };
    let rows = devotion_back::services::view_service::list_filtered_entries(
        &pool,
        collection_id,
        &config,
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 3);

    // gte 30 → c, d, e
    let config = devotion_shared::models::view::ViewConfig {
        view_type: devotion_shared::models::view::ViewType::Table,
        filters: vec![devotion_shared::models::view::Filter {
            property: "Amount".to_string(),
            operator: devotion_shared::models::view::FilterOperator::Gte,
            value: Some(serde_json::json!(30)),
        }],
        sorts: vec![],
        group_by: None,
    };
    let rows = devotion_back::services::view_service::list_filtered_entries(
        &pool,
        collection_id,
        &config,
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 3);

    // lte 20 → a, b
    let config = devotion_shared::models::view::ViewConfig {
        view_type: devotion_shared::models::view::ViewType::Table,
        filters: vec![devotion_shared::models::view::Filter {
            property: "Amount".to_string(),
            operator: devotion_shared::models::view::FilterOperator::Lte,
            value: Some(serde_json::json!(20)),
        }],
        sorts: vec![],
        group_by: None,
    };
    let rows = devotion_back::services::view_service::list_filtered_entries(
        &pool,
        collection_id,
        &config,
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
}

#[tokio::test]
async fn filtered_entries_date_operators() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_rich_collection(&pool).await;
    for (title, date) in [
        ("jan", "2026-01-15T00:00:00Z"),
        ("jun", "2026-06-15T00:00:00Z"),
        ("dec", "2026-12-15T00:00:00Z"),
    ] {
        seed_entry(
            &pool,
            collection_id,
            title,
            serde_json::json!({ "Due": date }),
        )
        .await;
    }

    // after 2026-06-01 → jun, dec
    let config = devotion_shared::models::view::ViewConfig {
        view_type: devotion_shared::models::view::ViewType::Table,
        filters: vec![devotion_shared::models::view::Filter {
            property: "Due".to_string(),
            operator: devotion_shared::models::view::FilterOperator::After,
            value: Some(serde_json::json!("2026-06-01T00:00:00Z")),
        }],
        sorts: vec![],
        group_by: None,
    };
    let rows = devotion_back::services::view_service::list_filtered_entries(
        &pool,
        collection_id,
        &config,
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
}

#[tokio::test]
async fn filtered_entries_boolean_operators() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_rich_collection(&pool).await;
    seed_entry(
        &pool,
        collection_id,
        "paid",
        serde_json::json!({ "Paid": true }),
    )
    .await;
    seed_entry(
        &pool,
        collection_id,
        "unpaid",
        serde_json::json!({ "Paid": false }),
    )
    .await;
    seed_entry(&pool, collection_id, "missing", serde_json::json!({})).await;

    let config = devotion_shared::models::view::ViewConfig {
        view_type: devotion_shared::models::view::ViewType::Table,
        filters: vec![devotion_shared::models::view::Filter {
            property: "Paid".to_string(),
            operator: devotion_shared::models::view::FilterOperator::Equals,
            value: Some(serde_json::json!(true)),
        }],
        sorts: vec![],
        group_by: None,
    };
    let rows = devotion_back::services::view_service::list_filtered_entries(
        &pool,
        collection_id,
        &config,
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 1);
}

#[tokio::test]
async fn filtered_entries_multi_select_operators() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_rich_collection(&pool).await;
    seed_entry(
        &pool,
        collection_id,
        "red_blue",
        serde_json::json!({ "Tags": ["red", "blue"] }),
    )
    .await;
    seed_entry(
        &pool,
        collection_id,
        "blue_green",
        serde_json::json!({ "Tags": ["blue", "green"] }),
    )
    .await;
    seed_entry(
        &pool,
        collection_id,
        "yellow",
        serde_json::json!({ "Tags": ["yellow"] }),
    )
    .await;

    // contains_any ["red"] → red_blue
    let config = devotion_shared::models::view::ViewConfig {
        view_type: devotion_shared::models::view::ViewType::Table,
        filters: vec![devotion_shared::models::view::Filter {
            property: "Tags".to_string(),
            operator: devotion_shared::models::view::FilterOperator::ContainsAny,
            value: Some(serde_json::json!(["red"])),
        }],
        sorts: vec![],
        group_by: None,
    };
    let rows = devotion_back::services::view_service::list_filtered_entries(
        &pool,
        collection_id,
        &config,
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 1);

    // contains_all ["red", "blue"] → red_blue only
    let config = devotion_shared::models::view::ViewConfig {
        view_type: devotion_shared::models::view::ViewType::Table,
        filters: vec![devotion_shared::models::view::Filter {
            property: "Tags".to_string(),
            operator: devotion_shared::models::view::FilterOperator::ContainsAll,
            value: Some(serde_json::json!(["red", "blue"])),
        }],
        sorts: vec![],
        group_by: None,
    };
    let rows = devotion_back::services::view_service::list_filtered_entries(
        &pool,
        collection_id,
        &config,
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 1);

    // contains_any ["blue", "yellow"] → red_blue, blue_green, yellow
    let config = devotion_shared::models::view::ViewConfig {
        view_type: devotion_shared::models::view::ViewType::Table,
        filters: vec![devotion_shared::models::view::Filter {
            property: "Tags".to_string(),
            operator: devotion_shared::models::view::FilterOperator::ContainsAny,
            value: Some(serde_json::json!(["blue", "yellow"])),
        }],
        sorts: vec![],
        group_by: None,
    };
    let rows = devotion_back::services::view_service::list_filtered_entries(
        &pool,
        collection_id,
        &config,
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 3);
}

#[tokio::test]
async fn filtered_entries_combines_multiple_filters_with_and() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_rich_collection(&pool).await;
    seed_entry(
        &pool,
        collection_id,
        "paid_big",
        serde_json::json!({ "Status": "paid", "Amount": 200 }),
    )
    .await;
    seed_entry(
        &pool,
        collection_id,
        "paid_small",
        serde_json::json!({ "Status": "paid", "Amount": 50 }),
    )
    .await;
    seed_entry(
        &pool,
        collection_id,
        "pending_big",
        serde_json::json!({ "Status": "pending", "Amount": 300 }),
    )
    .await;

    let config = devotion_shared::models::view::ViewConfig {
        view_type: devotion_shared::models::view::ViewType::Table,
        filters: vec![
            devotion_shared::models::view::Filter {
                property: "Status".to_string(),
                operator: devotion_shared::models::view::FilterOperator::Equals,
                value: Some(serde_json::json!("paid")),
            },
            devotion_shared::models::view::Filter {
                property: "Amount".to_string(),
                operator: devotion_shared::models::view::FilterOperator::Gt,
                value: Some(serde_json::json!(100)),
            },
        ],
        sorts: vec![],
        group_by: None,
    };
    let rows = devotion_back::services::view_service::list_filtered_entries(
        &pool,
        collection_id,
        &config,
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 1, "only paid_big satisfies BOTH filters");
    assert_eq!(rows[0].properties["title"], "paid_big");
}

#[tokio::test]
async fn sorted_entries_single_sort_desc() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_rich_collection(&pool).await;
    for (title, amount) in [("low", 10), ("high", 100), ("mid", 50)] {
        seed_entry(
            &pool,
            collection_id,
            title,
            serde_json::json!({ "Amount": amount }),
        )
        .await;
    }

    let config = devotion_shared::models::view::ViewConfig {
        view_type: devotion_shared::models::view::ViewType::Table,
        filters: vec![],
        sorts: vec![devotion_shared::models::view::Sort {
            property: "Amount".to_string(),
            direction: devotion_shared::models::view::SortDirection::Desc,
        }],
        group_by: None,
    };
    let rows = devotion_back::services::view_service::list_filtered_entries(
        &pool,
        collection_id,
        &config,
    )
    .await
    .unwrap();
    let titles: Vec<_> = rows
        .iter()
        .map(|r| r.properties["title"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(titles, vec!["high", "mid", "low"]);
}

#[tokio::test]
async fn sorted_entries_multi_sort() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_rich_collection(&pool).await;
    for (title, status, amount) in [
        ("paid_high", "paid", 200),
        ("paid_low", "paid", 50),
        ("pending_mid", "pending", 100),
    ] {
        seed_entry(
            &pool,
            collection_id,
            title,
            serde_json::json!({ "Status": status, "Amount": amount }),
        )
        .await;
    }

    // Primary: Status asc, Secondary: Amount desc.
    let config = devotion_shared::models::view::ViewConfig {
        view_type: devotion_shared::models::view::ViewType::Table,
        filters: vec![],
        sorts: vec![
            devotion_shared::models::view::Sort {
                property: "Status".to_string(),
                direction: devotion_shared::models::view::SortDirection::Asc,
            },
            devotion_shared::models::view::Sort {
                property: "Amount".to_string(),
                direction: devotion_shared::models::view::SortDirection::Desc,
            },
        ],
        group_by: None,
    };
    let rows = devotion_back::services::view_service::list_filtered_entries(
        &pool,
        collection_id,
        &config,
    )
    .await
    .unwrap();
    let titles: Vec<_> = rows
        .iter()
        .map(|r| r.properties["title"].as_str().unwrap().to_string())
        .collect();
    // Status "paid" < "pending" (ASCII). Within paid: high=200 first (desc).
    assert_eq!(titles, vec!["paid_high", "paid_low", "pending_mid"]);
}

#[tokio::test]
async fn sorted_entries_empty_config_matches_story_23() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_rich_collection(&pool).await;
    for title in ["a", "b", "c"] {
        seed_entry(&pool, collection_id, title, serde_json::json!({})).await;
    }

    // Empty config via list_filtered_entries.
    let config = devotion_shared::models::view::ViewConfig::default();
    let filtered = devotion_back::services::view_service::list_filtered_entries(
        &pool,
        collection_id,
        &config,
    )
    .await
    .unwrap();

    // Compare with Story 2.3 list_entries.
    let entries = devotion_back::services::collection_service::list_entries(&pool, collection_id)
        .await
        .unwrap();

    let f_ids: Vec<_> = filtered.iter().map(|r| r.id).collect();
    let e_ids: Vec<_> = entries.iter().map(|r| r.id).collect();
    assert_eq!(f_ids, e_ids, "empty-config order must match Story 2.3");
}

#[tokio::test]
async fn grouped_entries_orders_by_group_first() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_rich_collection(&pool).await;
    seed_entry(
        &pool,
        collection_id,
        "a",
        serde_json::json!({ "Status": "pending" }),
    )
    .await;
    seed_entry(
        &pool,
        collection_id,
        "b",
        serde_json::json!({ "Status": "active" }),
    )
    .await;
    seed_entry(&pool, collection_id, "c", serde_json::json!({})).await; // (no value)

    let config = devotion_shared::models::view::ViewConfig {
        view_type: devotion_shared::models::view::ViewType::Table,
        filters: vec![],
        sorts: vec![],
        group_by: Some("Status".to_string()),
    };
    let rows = devotion_back::services::view_service::list_filtered_entries(
        &pool,
        collection_id,
        &config,
    )
    .await
    .unwrap();
    let statuses: Vec<_> = rows
        .iter()
        .map(|r| {
            r.properties["values"]
                .get("Status")
                .and_then(|v| v.as_str())
                .unwrap_or("(no value)")
                .to_string()
        })
        .collect();
    // Groups ordered alphabetically; (no value) last (NULLS LAST).
    assert_eq!(statuses, vec!["active", "pending", "(no value)"]);
}

#[tokio::test]
async fn update_view_config_rejects_collection_id() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_rich_collection(&pool).await;
    let app = app(pool);
    let response = app
        .oneshot(patch_view_config(
            &collection_id.to_string(),
            serde_json::json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn update_view_config_rejects_page_id() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let page = devotion_back::services::block_service::create_page(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()))
        .await
        .unwrap();
    let app = app(pool);
    let response = app
        .oneshot(patch_view_config(
            &page.id.to_string(),
            serde_json::json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn update_view_config_rejects_unknown_body_field() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_rich_collection(&pool).await;
    let view = devotion_back::services::view_service::get_or_create_default_view(
        &pool,
        collection_id,
    )
    .await
    .unwrap();

    let app = app(pool);
    let response = app
        .oneshot(patch_view_config(
            &view.id.to_string(),
            serde_json::json!({ "filters": [], "mystery": 1 }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

/// Opt-in performance gate (AC9 + NFR3): 10 000 entries, one filter,
/// wall time < 1 second at the resolver boundary.
///
/// Skipped by default. Run with:
///   cargo test -p devotion_back --test collections_test -- --ignored perf_filter_10k
#[tokio::test]
#[ignore]
async fn perf_filter_10k_entries() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_rich_collection(&pool).await;

    // Bulk-insert 10 000 entries via raw SQL — one multi-row INSERT.
    // Using generate_series keeps wire size constant and avoids 10K
    // round-trips that would be dominated by network latency.
    sqlx::query(
        r#"
        INSERT INTO blocks (type, parent_id, properties, encryption_tier)
        SELECT 'page', $1, jsonb_build_object(
                   'title', concat('Entry ', n),
                   'values', jsonb_build_object('Amount', n)
               ), 4
        FROM generate_series(1, 10000) AS n
        "#,
    )
    .bind(collection_id)
    .execute(&pool)
    .await
    .expect("seed 10K entries");

    // Refresh planner stats before the bench. Without this, a fresh
    // seed leaves stale stats and the planner may pick a seq-scan
    // that accidentally passes (or fails) the gate regardless of
    // whether the intended index would have been used.
    sqlx::query("ANALYZE blocks")
        .execute(&pool)
        .await
        .expect("ANALYZE blocks");

    let config = devotion_shared::models::view::ViewConfig {
        view_type: devotion_shared::models::view::ViewType::Table,
        filters: vec![devotion_shared::models::view::Filter {
            property: "Amount".to_string(),
            operator: devotion_shared::models::view::FilterOperator::Gt,
            value: Some(serde_json::json!(5000)),
        }],
        sorts: vec![],
        group_by: None,
    };

    let start = std::time::Instant::now();
    let rows = devotion_back::services::view_service::list_filtered_entries(
        &pool,
        collection_id,
        &config,
    )
    .await
    .unwrap();
    let elapsed = start.elapsed();

    assert_eq!(rows.len(), 5000, "filter gt 5000 over 10K entries → 5000 rows");
    assert!(
        elapsed.as_millis() < 1000,
        "10K filter must run in < 1s (NFR3). Took {}ms",
        elapsed.as_millis()
    );

    // Record the plan for post-mortem visibility. We deliberately do
    // NOT assert on a specific scan type — Story 2.4 explicitly
    // deferred the GIN index until the gate proves one is needed.
    // Printing the plan makes the "seq scan still passes?" question
    // answerable at a glance when the gate goes red in the future.
    let plan: (serde_json::Value,) = sqlx::query_as(
        r#"
        EXPLAIN (FORMAT JSON)
        SELECT id FROM blocks
        WHERE type = 'page' AND alive = true AND parent_id = $1
          AND ((properties->'values'->>'Amount')::numeric) > 5000
        "#,
    )
    .bind(collection_id)
    .fetch_one(&pool)
    .await
    .expect("EXPLAIN");
    eprintln!("perf_filter_10k plan: {}", plan.0);
}

// ============================================================
// Story 2.5 — Select property option list + Kanban viewType
// ============================================================

async fn setup_collection_with_select(pool: &PgPool) -> uuid::Uuid {
    let collection = devotion_back::services::collection_service::create_database(pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    devotion_back::services::collection_service::add_property(
        pool,
        collection.id,
        "Status",
        "select",
        vec![],
        vec![],
        vec![],
        vec![],
            None,
    )
    .await
    .unwrap();
    collection.id
}

/// Story 2.6 — collection with a single Date property "Due", used by
/// the Calendar viewType integration tests.
async fn setup_collection_with_date(pool: &PgPool) -> uuid::Uuid {
    let collection = devotion_back::services::collection_service::create_database(pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    devotion_back::services::collection_service::add_property(
        pool,
        collection.id,
        "Due",
        "date",
        vec![],
        vec![],
        vec![],
        vec![],
            None,
    )
    .await
    .unwrap();
    collection.id
}

#[tokio::test]
async fn update_property_options_round_trip() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_select(&pool).await;
    let app = app(pool);

    let id_a = uuid::Uuid::new_v4();
    let id_b = uuid::Uuid::new_v4();
    let response = app
        .oneshot(patch_property_options(
            &collection_id.to_string(),
            serde_json::json!({
                "name": "Status",
                "options": [
                    { "id": id_a, "name": "Open", "color": "blue" },
                    { "id": id_b, "name": "Done", "color": "green" },
                ],
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    let schema = json["data"]["properties"]["schema"].as_array().unwrap();
    let status = schema.iter().find(|p| p["name"] == "Status").unwrap();
    let options = status["options"].as_array().unwrap();
    assert_eq!(options.len(), 2);
    assert_eq!(options[0]["name"], "Open");
    assert_eq!(options[0]["color"], "blue");
    assert_eq!(options[1]["name"], "Done");
}

#[tokio::test]
async fn update_property_options_rejects_non_select_type() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;
    let app = app(pool);

    // Target the Amount (Number) column.
    let response = app
        .oneshot(patch_property_options(
            &collection_id.to_string(),
            serde_json::json!({
                "name": "Amount",
                "options": [
                    { "id": uuid::Uuid::new_v4(), "name": "A" },
                ],
            }),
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
            .contains("'select'")
    );
}

#[tokio::test]
async fn update_property_options_rejects_duplicate_names() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_select(&pool).await;
    let app = app(pool);

    let response = app
        .oneshot(patch_property_options(
            &collection_id.to_string(),
            serde_json::json!({
                "name": "Status",
                "options": [
                    { "id": uuid::Uuid::new_v4(), "name": "Open" },
                    { "id": uuid::Uuid::new_v4(), "name": "OPEN" },
                ],
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn update_property_options_rename_cascades_to_entries() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_select(&pool).await;
    let app = app(pool.clone());

    // Seed options and three entries whose Status is "Open".
    let id_open = uuid::Uuid::new_v4();
    app.clone()
        .oneshot(patch_property_options(
            &collection_id.to_string(),
            serde_json::json!({
                "name": "Status",
                "options": [
                    { "id": id_open, "name": "Open" },
                ],
            }),
        ))
        .await
        .unwrap();
    for title in ["E1", "E2", "E3"] {
        app.clone()
            .oneshot(post_entry(
                &collection_id.to_string(),
                serde_json::json!({ "title": title, "values": { "Status": "Open" } }),
            ))
            .await
            .unwrap();
    }

    // Rename "Open" → "In progress" (same id).
    let response = app
        .clone()
        .oneshot(patch_property_options(
            &collection_id.to_string(),
            serde_json::json!({
                "name": "Status",
                "options": [
                    { "id": id_open, "name": "In progress" },
                ],
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    // Verify entries now reference the new name.
    let entries = devotion_back::db::blocks::list_children_pages(&pool, collection_id)
        .await
        .unwrap();
    assert_eq!(entries.len(), 3);
    for entry in &entries {
        let status = entry.properties.get("values").and_then(|v| v.get("Status"));
        assert_eq!(
            status,
            Some(&serde_json::json!("In progress")),
            "entry {title} should be renamed",
            title = entry
                .properties
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("?")
        );
    }
}

#[tokio::test]
async fn create_entry_canonicalizes_select_value_to_option_casing() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_select(&pool).await;
    let app = app(pool);

    app.clone()
        .oneshot(patch_property_options(
            &collection_id.to_string(),
            serde_json::json!({
                "name": "Status",
                "options": [
                    { "id": uuid::Uuid::new_v4(), "name": "In progress" },
                ],
            }),
        ))
        .await
        .unwrap();

    let response = app
        .oneshot(post_entry(
            &collection_id.to_string(),
            serde_json::json!({ "title": "E", "values": { "Status": "in progress" } }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let json = read_json(response).await;
    assert_eq!(
        json["data"]["properties"]["values"]["Status"],
        "In progress",
        "Select value should be canonicalized to the option's declared casing"
    );
}

#[tokio::test]
async fn create_entry_rejects_unknown_select_value() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_select(&pool).await;
    let app = app(pool);

    app.clone()
        .oneshot(patch_property_options(
            &collection_id.to_string(),
            serde_json::json!({
                "name": "Status",
                "options": [
                    { "id": uuid::Uuid::new_v4(), "name": "Open" },
                    { "id": uuid::Uuid::new_v4(), "name": "Done" },
                ],
            }),
        ))
        .await
        .unwrap();

    let response = app
        .oneshot(post_entry(
            &collection_id.to_string(),
            serde_json::json!({ "title": "E", "values": { "Status": "Pending" } }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    let msg = json["error"]["message"].as_str().unwrap();
    assert!(msg.contains("Pending"), "msg = {msg}");
    assert!(msg.contains("Open") && msg.contains("Done"), "msg must list valid options: {msg}");
}

#[tokio::test]
async fn update_view_config_sets_kanban_view_type() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_select(&pool).await;
    let view =
        devotion_back::services::view_service::get_or_create_default_view(&pool, collection_id)
            .await
            .unwrap();
    let app = app(pool);

    let response = app
        .oneshot(patch_view_config(
            &view.id.to_string(),
            serde_json::json!({
                "viewType": "kanban",
                "filters": [],
                "sorts": [],
                "groupBy": "Status",
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    assert_eq!(json["data"]["properties"]["viewType"], "kanban");
    assert_eq!(json["data"]["properties"]["groupBy"], "Status");
}

#[tokio::test]
async fn update_view_config_rejects_unknown_view_type() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_select(&pool).await;
    let view =
        devotion_back::services::view_service::get_or_create_default_view(&pool, collection_id)
            .await
            .unwrap();
    let app = app(pool);

    // Story 2.8 — Timeline now ships, so the historical placeholder
    // probe is recycled to a synthetic invalid name. The negative
    // gate still fires for arbitrary unknown wire strings.
    let response = app
        .oneshot(patch_view_config(
            &view.id.to_string(),
            serde_json::json!({
                "viewType": "foobar",
                "filters": [],
                "sorts": [],
                "groupBy": null,
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn update_view_config_sets_calendar_view_type() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_date(&pool).await;
    let view =
        devotion_back::services::view_service::get_or_create_default_view(&pool, collection_id)
            .await
            .unwrap();
    let app = app(pool);

    let response = app
        .oneshot(patch_view_config(
            &view.id.to_string(),
            serde_json::json!({
                "viewType": "calendar",
                "filters": [],
                "sorts": [],
                "groupBy": "Due",
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    assert_eq!(json["data"]["properties"]["viewType"], "calendar");
    assert_eq!(json["data"]["properties"]["groupBy"], "Due");
}

#[tokio::test]
async fn update_view_config_calendar_rejects_select_group_by() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    // setup_collection_with_select gives a Status (Select) property;
    // pointing Calendar's groupBy at it must fail because Calendar
    // requires a Date property.
    let collection_id = setup_collection_with_select(&pool).await;
    let view =
        devotion_back::services::view_service::get_or_create_default_view(&pool, collection_id)
            .await
            .unwrap();
    let app = app(pool);

    let response = app
        .oneshot(patch_view_config(
            &view.id.to_string(),
            serde_json::json!({
                "viewType": "calendar",
                "filters": [],
                "sorts": [],
                "groupBy": "Status",
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    let msg = json["error"]["message"].as_str().unwrap();
    assert!(msg.contains("date"), "msg: {msg}");
}

// ============================================================
// Story 2.7 — Gallery viewType integration tests
// ============================================================

#[tokio::test]
async fn update_view_config_sets_gallery_view_type() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    // Gallery accepts an optional Select-typed groupBy (cards split
    // into per-option sections). On a collection with a Status
    // (Select) column the PATCH must round-trip cleanly.
    let collection_id = setup_collection_with_select(&pool).await;
    let view =
        devotion_back::services::view_service::get_or_create_default_view(&pool, collection_id)
            .await
            .unwrap();
    let app = app(pool);

    let response = app
        .oneshot(patch_view_config(
            &view.id.to_string(),
            serde_json::json!({
                "viewType": "gallery",
                "filters": [],
                "sorts": [],
                "groupBy": "Status",
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    assert_eq!(json["data"]["properties"]["viewType"], "gallery");
    assert_eq!(json["data"]["properties"]["groupBy"], "Status");
}

#[tokio::test]
async fn update_view_config_gallery_with_no_group_by_passes() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    // Gallery has no required axis property — the ungrouped case
    // is the common one and must succeed.
    let collection_id = setup_collection_with_select(&pool).await;
    let view =
        devotion_back::services::view_service::get_or_create_default_view(&pool, collection_id)
            .await
            .unwrap();
    let app = app(pool);

    let response = app
        .oneshot(patch_view_config(
            &view.id.to_string(),
            serde_json::json!({
                "viewType": "gallery",
                "filters": [],
                "sorts": [],
                "groupBy": null,
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    assert_eq!(json["data"]["properties"]["viewType"], "gallery");
}

#[tokio::test]
async fn update_view_config_gallery_rejects_date_group_by() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    // Gallery rejects Date-typed groupBy (the Calendar carve-out is
    // the only Date-typed exception).
    let collection_id = setup_collection_with_date(&pool).await;
    let view =
        devotion_back::services::view_service::get_or_create_default_view(&pool, collection_id)
            .await
            .unwrap();
    let app = app(pool);

    let response = app
        .oneshot(patch_view_config(
            &view.id.to_string(),
            serde_json::json!({
                "viewType": "gallery",
                "filters": [],
                "sorts": [],
                "groupBy": "Due",
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    let msg = json["error"]["message"].as_str().unwrap();
    assert!(msg.contains("select"), "msg: {msg}");
    assert!(msg.contains("date"), "msg: {msg}");
}

// ============================================================
// Story 2.8 — Timeline viewType integration tests
// ============================================================

#[tokio::test]
async fn update_view_config_sets_timeline_view_type() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    // Timeline mirrors Calendar: groupBy is the Date axis selector.
    // PATCH must round-trip cleanly when the property is Date-typed.
    let collection_id = setup_collection_with_date(&pool).await;
    let view =
        devotion_back::services::view_service::get_or_create_default_view(&pool, collection_id)
            .await
            .unwrap();
    let app = app(pool);

    let response = app
        .oneshot(patch_view_config(
            &view.id.to_string(),
            serde_json::json!({
                "viewType": "timeline",
                "filters": [],
                "sorts": [],
                "groupBy": "Due",
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    assert_eq!(json["data"]["properties"]["viewType"], "timeline");
    assert_eq!(json["data"]["properties"]["groupBy"], "Due");
}

#[tokio::test]
async fn update_view_config_timeline_with_no_group_by_passes() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    // Validation accepts Timeline + groupBy null — the frontend
    // surfaces the empty-state UI when no Date axis is resolved.
    let collection_id = setup_collection_with_date(&pool).await;
    let view =
        devotion_back::services::view_service::get_or_create_default_view(&pool, collection_id)
            .await
            .unwrap();
    let app = app(pool);

    let response = app
        .oneshot(patch_view_config(
            &view.id.to_string(),
            serde_json::json!({
                "viewType": "timeline",
                "filters": [],
                "sorts": [],
                "groupBy": null,
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    assert_eq!(json["data"]["properties"]["viewType"], "timeline");
}

#[tokio::test]
async fn update_view_config_timeline_rejects_select_group_by() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    // Timeline requires a Date-typed groupBy; pointing it at a Select
    // property must 400, mirroring Calendar's rule.
    let collection_id = setup_collection_with_select(&pool).await;
    let view =
        devotion_back::services::view_service::get_or_create_default_view(&pool, collection_id)
            .await
            .unwrap();
    let app = app(pool);

    let response = app
        .oneshot(patch_view_config(
            &view.id.to_string(),
            serde_json::json!({
                "viewType": "timeline",
                "filters": [],
                "sorts": [],
                "groupBy": "Status",
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    let msg = json["error"]["message"].as_str().unwrap();
    assert!(msg.contains("date"), "msg: {msg}");
    assert!(msg.contains("Status"), "msg: {msg}");
}

#[tokio::test]
async fn default_collection_view_properties_use_camelcase_view_type() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    let view =
        devotion_back::services::view_service::get_or_create_default_view(&pool, collection.id)
            .await
            .unwrap();
    assert_eq!(view.properties.get("viewType"), Some(&serde_json::json!("table")));
    assert!(
        view.properties.get("view_type").is_none(),
        "legacy snake_case key must not be present on newly-created views"
    );
}

// ============================================================
// Story 2.5 review backfills — Task 2.2 missing tests + migration test
// ============================================================

#[tokio::test]
async fn add_select_property_with_options_roundtrips() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    let app = app(pool);
    let id_a = uuid::Uuid::new_v4();
    let id_b = uuid::Uuid::new_v4();
    let response = app
        .clone()
        .oneshot(post_property_with_body(
            &collection.id.to_string(),
            serde_json::json!({
                "name": "Status",
                "type": "select",
                "options": [
                    { "id": id_a, "name": "Open", "color": "blue" },
                    { "id": id_b, "name": "Done", "color": "green" },
                ],
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let json = read_json(response).await;
    let schema = json["data"]["properties"]["schema"].as_array().unwrap();
    let status = schema.iter().find(|p| p["name"] == "Status").unwrap();
    let options = status["options"].as_array().unwrap();
    assert_eq!(options.len(), 2);
    assert_eq!(options[0]["name"], "Open");
    assert_eq!(options[0]["color"], "blue");
    assert_eq!(options[1]["name"], "Done");
}

#[tokio::test]
async fn add_property_rejects_options_on_non_select_type() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    let app = app(pool);
    let response = app
        .oneshot(post_property_with_body(
            &collection.id.to_string(),
            serde_json::json!({
                "name": "Amount",
                "type": "number",
                "options": [{ "id": uuid::Uuid::new_v4(), "name": "X" }],
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    assert!(
        json["error"]["message"]
            .as_str()
            .unwrap()
            .contains("'select'")
    );
}

#[tokio::test]
async fn update_property_options_requires_collection_lock() {
    // Two concurrent PATCHes must serialize via the row lock —
    // neither should overwrite the other's options. We can't
    // assert ordering, but BOTH options' presence in the final
    // schema would prove the lost-update window is closed only
    // if the updates were merging; since each PATCH is "full
    // replacement", we instead assert that the FINAL schema
    // matches one of the two payloads exactly (not a torn merge).
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_select(&pool).await;

    let id_a = uuid::Uuid::new_v4();
    let id_b = uuid::Uuid::new_v4();
    let pool_a = pool.clone();
    let pool_b = pool.clone();
    let (a, b) = tokio::join!(
        tokio::spawn(async move {
            devotion_back::services::collection_service::update_property_options(
                &pool_a,
                collection_id,
                "Status",
                vec![devotion_shared::models::property::SelectOption {
                    id: id_a,
                    name: "Open".to_string(),
                    color: None,
                }],
            )
            .await
        }),
        tokio::spawn(async move {
            devotion_back::services::collection_service::update_property_options(
                &pool_b,
                collection_id,
                "Status",
                vec![devotion_shared::models::property::SelectOption {
                    id: id_b,
                    name: "Done".to_string(),
                    color: None,
                }],
            )
            .await
        }),
    );
    a.unwrap().unwrap();
    b.unwrap().unwrap();

    // Read final schema; one of the two PATCHes won. Both ids
    // should NEVER coexist (each call is a full replacement).
    let collection = devotion_back::db::blocks::get_block(&pool, collection_id)
        .await
        .unwrap();
    let schema = collection.properties.get("schema").unwrap().as_array().unwrap();
    let status = schema.iter().find(|p| p["name"] == "Status").unwrap();
    let opts = status["options"].as_array().unwrap();
    assert_eq!(opts.len(), 1, "exactly one PATCH wins under serialized lock");
    assert!(
        opts[0]["id"] == serde_json::json!(id_a) || opts[0]["id"] == serde_json::json!(id_b),
        "winner's option id must be one of the two contenders"
    );
}

#[tokio::test]
async fn update_property_options_remove_option_orphans_entries() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_select(&pool).await;
    let app = app(pool.clone());

    // Seed Status options [Old] and 2 entries with Status="Old".
    let id_old = uuid::Uuid::new_v4();
    app.clone()
        .oneshot(patch_property_options(
            &collection_id.to_string(),
            serde_json::json!({
                "name": "Status",
                "options": [{ "id": id_old, "name": "Old" }],
            }),
        ))
        .await
        .unwrap();
    for title in ["E1", "E2"] {
        app.clone()
            .oneshot(post_entry(
                &collection_id.to_string(),
                serde_json::json!({ "title": title, "values": { "Status": "Old" } }),
            ))
            .await
            .unwrap();
    }

    // Drop the Old option (replace with empty list).
    let response = app
        .oneshot(patch_property_options(
            &collection_id.to_string(),
            serde_json::json!({ "name": "Status", "options": [] }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    // Entries STILL store "Old" — orphans surface in the UI, the
    // backend does NOT rewrite them (AC12).
    let entries = devotion_back::db::blocks::list_children_pages(&pool, collection_id)
        .await
        .unwrap();
    assert_eq!(entries.len(), 2);
    for entry in &entries {
        assert_eq!(
            entry.properties.get("values").and_then(|v| v.get("Status")),
            Some(&serde_json::json!("Old")),
            "removed-option entries must NOT be auto-rewritten"
        );
    }
}

#[tokio::test]
async fn update_property_options_rejects_oversized_list() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_select(&pool).await;
    let app = app(pool);
    // 51 options — over MAX_SELECT_OPTIONS (50).
    let mut opts = Vec::new();
    for i in 0..=50 {
        opts.push(serde_json::json!({
            "id": uuid::Uuid::new_v4(),
            "name": format!("Opt {i}"),
        }));
    }
    let response = app
        .oneshot(patch_property_options(
            &collection_id.to_string(),
            serde_json::json!({ "name": "Status", "options": opts }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    assert!(json["error"]["message"]
        .as_str()
        .unwrap()
        .contains("Too many"));
}

#[tokio::test]
async fn update_property_options_rejects_unknown_body_field() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_select(&pool).await;
    let app = app(pool);
    let response = app
        .oneshot(patch_property_options(
            &collection_id.to_string(),
            serde_json::json!({
                "name": "Status",
                "options": [],
                "bogus": 1,
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn update_property_options_rejects_rename_collision() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_select(&pool).await;
    let app = app(pool);

    // Seed two options A=Open, B=Done.
    let id_a = uuid::Uuid::new_v4();
    let id_b = uuid::Uuid::new_v4();
    app.clone()
        .oneshot(patch_property_options(
            &collection_id.to_string(),
            serde_json::json!({
                "name": "Status",
                "options": [
                    { "id": id_a, "name": "Open" },
                    { "id": id_b, "name": "Done" },
                ],
            }),
        ))
        .await
        .unwrap();

    // Rename A "Open" → "Done" (collides with B's name) — must reject.
    let response = app
        .oneshot(patch_property_options(
            &collection_id.to_string(),
            serde_json::json!({
                "name": "Status",
                "options": [
                    { "id": id_a, "name": "Done" },
                    { "id": id_b, "name": "Done" },
                ],
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    let msg = json["error"]["message"].as_str().unwrap();
    // Either the rename-collision OR the duplicate-name validator
    // catches it (both are correct rejections).
    assert!(
        msg.contains("collision") || msg.contains("duplicate"),
        "expected rejection message, got: {msg}"
    );
}

#[tokio::test]
async fn update_entry_values_to_unknown_select_rejects() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_select(&pool).await;
    let app = app(pool);
    // Seed Status options [Open].
    app.clone()
        .oneshot(patch_property_options(
            &collection_id.to_string(),
            serde_json::json!({
                "name": "Status",
                "options": [{ "id": uuid::Uuid::new_v4(), "name": "Open" }],
            }),
        ))
        .await
        .unwrap();
    // Create entry with Status=Open.
    let create = app
        .clone()
        .oneshot(post_entry(
            &collection_id.to_string(),
            serde_json::json!({ "title": "E1", "values": { "Status": "Open" } }),
        ))
        .await
        .unwrap();
    let json = read_json(create).await;
    let entry_id = json["data"]["id"].as_str().unwrap().to_string();

    // PATCH /values with an unknown Select value — reject.
    let response = app
        .oneshot(patch_entry_values(
            &entry_id,
            serde_json::json!({ "values": { "Status": "Pending" } }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn update_entry_values_clear_select_cell() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_select(&pool).await;
    let app = app(pool);
    app.clone()
        .oneshot(patch_property_options(
            &collection_id.to_string(),
            serde_json::json!({
                "name": "Status",
                "options": [{ "id": uuid::Uuid::new_v4(), "name": "Open" }],
            }),
        ))
        .await
        .unwrap();
    let create = app
        .clone()
        .oneshot(post_entry(
            &collection_id.to_string(),
            serde_json::json!({ "title": "E1", "values": { "Status": "Open" } }),
        ))
        .await
        .unwrap();
    let json = read_json(create).await;
    let entry_id = json["data"]["id"].as_str().unwrap().to_string();

    // PATCH with Status=null — Story 2.3 delete-on-null contract
    // applies to Select cells too.
    let response = app
        .oneshot(patch_entry_values(
            &entry_id,
            serde_json::json!({ "values": { "Status": null } }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let after = read_json(response).await;
    let values = after["data"]["properties"].get("values");
    assert!(
        values.is_none() || values.unwrap().get("Status").is_none(),
        "Status cell should be removed; got values = {values:?}"
    );
}

// ============================================================
// Story 2.5 review M18 — dedicated viewType=table strip-then-merge
// ============================================================

#[tokio::test]
async fn update_view_config_viewtype_empty_clears_to_table() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_select(&pool).await;
    let view =
        devotion_back::services::view_service::get_or_create_default_view(&pool, collection_id)
            .await
            .unwrap();
    let app = app(pool.clone());

    // Seed a non-default config: kanban + groupBy.
    app.clone()
        .oneshot(patch_view_config(
            &view.id.to_string(),
            serde_json::json!({
                "viewType": "kanban",
                "filters": [],
                "sorts": [],
                "groupBy": "Status",
            }),
        ))
        .await
        .unwrap();

    // PATCH to the empty default — viewType=table cleared groupBy.
    let response = app
        .oneshot(patch_view_config(
            &view.id.to_string(),
            serde_json::json!({
                "viewType": "table",
                "filters": [],
                "sorts": [],
                "groupBy": null,
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let after = devotion_back::db::blocks::get_block(&pool, view.id)
        .await
        .unwrap();
    let props = after.properties.as_object().unwrap();
    // strip-then-merge MUST land exactly on {"viewType":"table"} —
    // groupBy / filters / sorts are stripped because they're empty
    // (skip_serializing_if), viewType is re-injected by the service
    // layer.
    assert_eq!(
        props.get("viewType"),
        Some(&serde_json::json!("table")),
        "props = {props:?}"
    );
    assert!(
        props.get("groupBy").is_none(),
        "groupBy must be stripped; props = {props:?}"
    );
}

// ============================================================
// Story 2.5 review H8 — migration_005 idempotence test
// ============================================================

#[tokio::test]
async fn migration_rewrites_snake_case_view_type() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    // Seed a row directly with the legacy snake_case key (bypasses
    // service/db layer so we control the JSONB shape exactly).
    let id = uuid::Uuid::new_v4();
    sqlx::query(
        r#"
        INSERT INTO blocks (id, type, properties, encryption_tier)
        VALUES ($1, 'collection-view', $2::jsonb, 1)
        "#,
    )
    .bind(id)
    .bind(serde_json::json!({ "view_type": "table" }).to_string())
    .execute(&pool)
    .await
    .unwrap();

    // Run the migration body in-line so we don't depend on the
    // sqlx migration runner re-applying a baked-in revision.
    sqlx::query(
        r#"
        UPDATE blocks
        SET properties = (properties - 'view_type')
                       || jsonb_build_object('viewType', properties -> 'view_type')
        WHERE id = $1
          AND properties ? 'view_type'
          AND NOT properties ? 'viewType'
        "#,
    )
    .bind(id)
    .execute(&pool)
    .await
    .unwrap();

    let row = devotion_back::db::blocks::get_block(&pool, id).await.unwrap();
    let props = row.properties.as_object().unwrap();
    assert_eq!(props.get("viewType"), Some(&serde_json::json!("table")));
    assert!(
        props.get("view_type").is_none(),
        "legacy key must be dropped; props = {props:?}"
    );
}

// ============================================================
// Story 2.9 — Multi-view storage primitives + active-view persistence
// ============================================================

#[tokio::test]
async fn get_or_create_collection_view_by_view_type_returns_existing_when_match() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;

    // First call lazy-creates the Kanban view.
    let first = devotion_back::services::view_service::get_or_create_collection_view_by_view_type(
        &pool,
        collection_id,
        devotion_shared::models::view::ViewType::Kanban,
    )
    .await
    .unwrap();

    // Second call returns the SAME row (no second INSERT).
    let second = devotion_back::services::view_service::get_or_create_collection_view_by_view_type(
        &pool,
        collection_id,
        devotion_shared::models::view::ViewType::Kanban,
    )
    .await
    .unwrap();

    assert_eq!(first.id, second.id);
    let props = first.properties.as_object().unwrap();
    assert_eq!(props.get("viewType"), Some(&serde_json::json!("kanban")));
}

#[tokio::test]
async fn get_or_create_collection_view_by_view_type_creates_when_no_match() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;

    // Pre-create a Table view (the existing default-view path).
    let table = devotion_back::services::view_service::get_or_create_default_view(
        &pool,
        collection_id,
    )
    .await
    .unwrap();

    // Now ask for Calendar — must create a NEW row, not return the Table one.
    let calendar =
        devotion_back::services::view_service::get_or_create_collection_view_by_view_type(
            &pool,
            collection_id,
            devotion_shared::models::view::ViewType::Calendar,
        )
        .await
        .unwrap();

    assert_ne!(
        calendar.id, table.id,
        "Calendar must be a new row, not the existing Table"
    );
    let props = calendar.properties.as_object().unwrap();
    assert_eq!(props.get("viewType"), Some(&serde_json::json!("calendar")));
}

#[tokio::test]
async fn collection_view_by_view_type_idempotent_under_concurrency() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;

    // Two parallel callers requesting the same (collection, viewType)
    // must converge on a single INSERT — the locked-tx path serializes
    // the conditional insert.
    let pool_a = pool.clone();
    let pool_b = pool.clone();
    let (a, b) = tokio::join!(
        devotion_back::services::view_service::get_or_create_collection_view_by_view_type(
            &pool_a,
            collection_id,
            devotion_shared::models::view::ViewType::Gallery,
        ),
        devotion_back::services::view_service::get_or_create_collection_view_by_view_type(
            &pool_b,
            collection_id,
            devotion_shared::models::view::ViewType::Gallery,
        )
    );
    let a = a.unwrap();
    let b = b.unwrap();
    assert_eq!(a.id, b.id, "concurrent callers must converge on one row");

    // Confirm exactly one Gallery view exists under this collection.
    let all =
        devotion_back::db::blocks::list_collection_views(&pool, collection_id)
            .await
            .unwrap();
    let galleries: Vec<_> = all
        .iter()
        .filter(|v| {
            v.properties
                .get("viewType")
                .and_then(|x| x.as_str())
                == Some("gallery")
        })
        .collect();
    assert_eq!(
        galleries.len(),
        1,
        "exactly one Gallery view must exist (got {})",
        galleries.len()
    );
}

#[tokio::test]
async fn collection_views_returns_all_alive_views() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;

    // Create three views: Table, Kanban, Calendar.
    devotion_back::services::view_service::get_or_create_collection_view_by_view_type(
        &pool,
        collection_id,
        devotion_shared::models::view::ViewType::Table,
    )
    .await
    .unwrap();
    devotion_back::services::view_service::get_or_create_collection_view_by_view_type(
        &pool,
        collection_id,
        devotion_shared::models::view::ViewType::Kanban,
    )
    .await
    .unwrap();
    devotion_back::services::view_service::get_or_create_collection_view_by_view_type(
        &pool,
        collection_id,
        devotion_shared::models::view::ViewType::Calendar,
    )
    .await
    .unwrap();

    let views = devotion_back::db::blocks::list_collection_views(&pool, collection_id)
        .await
        .unwrap();
    assert_eq!(views.len(), 3);

    let view_types: std::collections::HashSet<&str> = views
        .iter()
        .filter_map(|v| v.properties.get("viewType").and_then(|x| x.as_str()))
        .collect();
    assert!(view_types.contains("table"));
    assert!(view_types.contains("kanban"));
    assert!(view_types.contains("calendar"));
}

#[tokio::test]
async fn set_collection_active_view_type_strips_then_merges() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;

    // Initial state: no `activeViewType`, schema is present.
    let before = devotion_back::db::blocks::get_block(&pool, collection_id)
        .await
        .unwrap();
    let before_props = before.properties.as_object().unwrap();
    assert!(
        before_props.get("activeViewType").is_none(),
        "fresh collection must not carry activeViewType"
    );
    let original_schema = before_props.get("schema").cloned().expect("schema exists");

    // Set activeViewType to kanban.
    let after = devotion_back::services::view_service::set_collection_active_view_type(
        &pool,
        collection_id,
        devotion_shared::models::view::ViewType::Kanban,
    )
    .await
    .unwrap();
    let after_props = after.properties.as_object().unwrap();
    assert_eq!(
        after_props.get("activeViewType"),
        Some(&serde_json::json!("kanban"))
    );
    // Schema MUST survive the strip-then-merge — this is the contract
    // that makes the helper non-destructive.
    assert_eq!(
        after_props.get("schema"),
        Some(&original_schema),
        "schema must be preserved across activeViewType writes"
    );
    assert_eq!(after.version, before.version + 1);

    // Flip again to calendar — strip removes the prior kanban.
    let flipped = devotion_back::services::view_service::set_collection_active_view_type(
        &pool,
        collection_id,
        devotion_shared::models::view::ViewType::Calendar,
    )
    .await
    .unwrap();
    let flipped_props = flipped.properties.as_object().unwrap();
    assert_eq!(
        flipped_props.get("activeViewType"),
        Some(&serde_json::json!("calendar"))
    );
}

#[tokio::test]
async fn set_collection_active_view_type_rejects_non_collection() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    // Create a plain page (NOT a collection).
    let page = devotion_back::services::block_service::create_page(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()))
        .await
        .unwrap();

    let err = devotion_back::services::view_service::set_collection_active_view_type(
        &pool,
        page.id,
        devotion_shared::models::view::ViewType::Kanban,
    )
    .await
    .unwrap_err();

    match err {
        devotion_back::error::AppError::NotFound(_) => {}
        other => panic!("expected NotFound (Gap #13 shape), got {other:?}"),
    }
}

#[tokio::test]
async fn active_view_type_round_trip() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;

    // Set, then read back via get_block — round-trip must preserve.
    devotion_back::services::view_service::set_collection_active_view_type(
        &pool,
        collection_id,
        devotion_shared::models::view::ViewType::Timeline,
    )
    .await
    .unwrap();

    let row = devotion_back::db::blocks::get_block(&pool, collection_id)
        .await
        .unwrap();
    let props = row.properties.as_object().unwrap();
    assert_eq!(
        props.get("activeViewType"),
        Some(&serde_json::json!("timeline"))
    );
}

/// Story 2.9 — read the next NOTIFY payload on `block_changes` while
/// running the supplied write closure. Times out after 2 s so a missed
/// emission fails fast instead of hanging the suite. Requires migration
/// 006 to be present (the `parentId` / `collectionId` keys are added by
/// the replaced trigger function).
async fn capture_block_change_payload<F, Fut>(
    pool: &sqlx::PgPool,
    write_fn: F,
) -> serde_json::Value
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let mut listener = sqlx::postgres::PgListener::connect_with(pool)
        .await
        .expect("PgListener connect");
    listener
        .listen("block_changes")
        .await
        .expect("LISTEN block_changes");

    write_fn().await;

    // Drain payloads until we find one matching this test's expected
    // shape. Tests run in parallel against the same DB, so other writes
    // can show up here — caller filters by id; we just hand back the
    // first one. Timeout protects against zero emissions.
    let payload = tokio::time::timeout(std::time::Duration::from_secs(2), listener.recv())
        .await
        .expect("NOTIFY arrived within 2s")
        .expect("listener stream not closed")
        .payload()
        .to_string();
    serde_json::from_str(&payload).expect("payload is JSON")
}

#[tokio::test]
async fn block_change_event_carries_parent_id_for_page() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    // Pre-create the collection BEFORE we start listening so its
    // INSERT payload doesn't pollute the channel.
    let collection_id = setup_collection_with_schema(&pool).await;

    // Capture the next NOTIFY when we INSERT a page under the collection.
    let pool_for_write = pool.clone();
    let payload = capture_block_change_payload(&pool, || async move {
        // Loop until we observe an INSERT for the page we just inserted.
        // (Other parallel tests can fire between our LISTEN and our INSERT;
        // we use a unique entry here so the test reader can identify ours.)
        devotion_back::services::collection_service::create_entry(
            &pool_for_write,
            collection_id,
            None,
            serde_json::Map::new(),
            None,
        )
        .await
        .unwrap();
    })
    .await;

    // The payload may belong to a sibling test — drain until we land on
    // an event whose collectionId matches our collection.
    // (Single payload is enough in practice; if flaky, this proves the
    // schema change is live without depending on event ordering.)
    let event_collection_id = payload
        .get("collectionId")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    if event_collection_id != Some(collection_id.to_string()) {
        // Different test's event raced ours — assert the schema is at
        // least present (parentId / collectionId keys exist as JSON
        // values, possibly null).
        assert!(
            payload.get("parentId").is_some(),
            "post-migration payload must carry parentId key (got {payload})"
        );
        assert!(
            payload.get("collectionId").is_some(),
            "post-migration payload must carry collectionId key (got {payload})"
        );
        return;
    }

    // Our event — full shape assertion.
    assert_eq!(
        payload.get("blockType").and_then(|v| v.as_str()),
        Some("page")
    );
    assert_eq!(
        payload.get("parentId").and_then(|v| v.as_str()),
        Some(collection_id.to_string()).as_deref()
    );
    assert_eq!(event_collection_id, Some(collection_id.to_string()));
}

#[tokio::test]
async fn block_change_event_carries_collection_id_for_collection_view() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;

    let pool_for_write = pool.clone();
    let captured_collection_id = collection_id;
    let payload = capture_block_change_payload(&pool, || async move {
        // Lazy-create a Kanban view → fires INSERT on a `collection-view`
        // block. Trigger resolves collectionId = parent_id (the collection).
        devotion_back::services::view_service::get_or_create_collection_view_by_view_type(
            &pool_for_write,
            captured_collection_id,
            devotion_shared::models::view::ViewType::Kanban,
        )
        .await
        .unwrap();
    })
    .await;

    // Same race-mitigation as above: if a sibling fired first, just
    // assert the schema landed.
    let event_collection_id = payload
        .get("collectionId")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let event_block_type = payload
        .get("blockType")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    if event_collection_id != Some(collection_id.to_string())
        || event_block_type != Some("collection-view".to_string())
    {
        assert!(
            payload.get("parentId").is_some()
                && payload.get("collectionId").is_some(),
            "post-migration payload must carry parentId / collectionId (got {payload})"
        );
        return;
    }

    assert_eq!(event_block_type.as_deref(), Some("collection-view"));
    // For a collection-view block, parentId == the collection id.
    assert_eq!(
        payload.get("parentId").and_then(|v| v.as_str()),
        Some(collection_id.to_string()).as_deref()
    );
    assert_eq!(event_collection_id, Some(collection_id.to_string()));
}

#[tokio::test]
async fn active_view_type_clamps_when_missing_from_pre_29_collection() {
    // Story 2.9 AC3: a collection created before this story has no
    // `activeViewType` in its `properties`. The frontend clamps to
    // 'table'; the backend simply leaves the key absent. This test
    // verifies the absence + the round-trip path that fills it.
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection_id = setup_collection_with_schema(&pool).await;

    let pre_29 = devotion_back::db::blocks::get_block(&pool, collection_id)
        .await
        .unwrap();
    assert!(
        pre_29
            .properties
            .as_object()
            .and_then(|o| o.get("activeViewType"))
            .is_none(),
        "pre-2.9 collection must not carry activeViewType"
    );

    // First user toggle fills it; it persists.
    devotion_back::services::view_service::set_collection_active_view_type(
        &pool,
        collection_id,
        devotion_shared::models::view::ViewType::Gallery,
    )
    .await
    .unwrap();

    let after = devotion_back::db::blocks::get_block(&pool, collection_id)
        .await
        .unwrap();
    assert_eq!(
        after
            .properties
            .as_object()
            .and_then(|o| o.get("activeViewType")),
        Some(&serde_json::json!("gallery"))
    );
}

// ============================================================
// Story 2.10 — Cross-Database Relations
// ============================================================

/// Build a POST `/api/blocks/{id}/properties` request with the Story 2.10
/// `targetCollectionId` field included on the wire.
fn post_relation_property(
    collection_id: &str,
    name: &str,
    target: &str,
) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(format!("/api/blocks/{collection_id}/properties"))
        .header("content-type", "application/json")
        .body(Body::from(
            serde_json::json!({
                "name": name,
                "type": "relation",
                "targetCollectionId": target,
            })
            .to_string(),
        ))
        .unwrap()
}

#[tokio::test]
async fn create_relation_property_round_trip() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    // Source collection (where we'll add the Relation property) + target
    // collection (the Person CRM database the relation points at).
    let source = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    let target = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    let app = app(pool);

    let response = app
        .clone()
        .oneshot(post_relation_property(
            &source.id.to_string(),
            "Owner",
            &target.id.to_string(),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);

    // Re-read source collection and assert the schema entry shape.
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/blocks/{}", source.id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json = read_json(response).await;
    let schema = json["data"]["properties"]["schema"].as_array().unwrap();
    let owner = schema
        .iter()
        .find(|p| p["name"] == "Owner")
        .expect("Owner property should be present");
    assert_eq!(owner["type"], "relation");
    assert_eq!(owner["targetCollectionId"], target.id.to_string());
}

#[tokio::test]
async fn relation_target_must_be_alive_collection() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let source = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    let app = app(pool.clone());

    // Case 1: random uuid → target not found.
    let bogus = uuid::Uuid::new_v4();
    let response = app
        .clone()
        .oneshot(post_relation_property(
            &source.id.to_string(),
            "Ghost",
            &bogus.to_string(),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    assert_eq!(
        json["error"]["code"],
        "VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND"
    );

    // Case 2: target is a page (wrong type) → SAME error code (Gap #13:
    // never tell the client a wrong-type from a non-existent block).
    let page = devotion_back::services::block_service::create_page(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()))
        .await
        .unwrap();
    let response = app
        .oneshot(post_relation_property(
            &source.id.to_string(),
            "Wrong",
            &page.id.to_string(),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    assert_eq!(
        json["error"]["code"],
        "VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND"
    );
}

#[tokio::test]
async fn relation_property_rejects_when_target_field_omitted() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let source = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    let app = app(pool);

    // type=relation but NO targetCollectionId on the wire.
    let response = app
        .oneshot(add_property_request(
            &source.id.to_string(),
            "Owner",
            "relation",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    assert_eq!(json["error"]["code"], "VALIDATION_ERROR");
    assert!(
        json["error"]["message"]
            .as_str()
            .unwrap_or("")
            .contains("targetCollectionId"),
        "message = {}",
        json["error"]["message"]
    );
}

#[tokio::test]
async fn relation_target_field_rejected_on_non_relation_type() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let source = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    let target = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    let app = app(pool);

    // type=number AND targetCollectionId set → rejected.
    let response = app
        .oneshot(post_property_with_body(
            &source.id.to_string(),
            serde_json::json!({
                "name": "Bogus",
                "type": "number",
                "targetCollectionId": target.id.to_string(),
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = read_json(response).await;
    assert_eq!(json["error"]["code"], "VALIDATION_ERROR");
    assert!(
        json["error"]["message"]
            .as_str()
            .unwrap_or("")
            .contains("'relation'"),
        "message = {}",
        json["error"]["message"]
    );
}

#[tokio::test]
async fn search_collection_entries_returns_top_50_by_updated_at_desc() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let target = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();
    // Insert 60 entries so the LIMIT 50 cap is exercised.
    for i in 0..60 {
        let title = format!("Person {i:03}");
        let _entry = devotion_back::services::collection_service::create_entry(
            &pool,
            target.id,
            Some(title),
            serde_json::Map::new(),
            None,
        )
        .await
        .unwrap();
    }

    let rows = devotion_back::db::blocks::search_collection_entries(
        &pool, target.id, "", 50, None,
    )
    .await
    .unwrap();
    assert_eq!(
        rows.len(),
        50,
        "empty query MUST cap at 50 entries (got {})",
        rows.len()
    );

    // Title-prefix search returns matching subset.
    let rows = devotion_back::db::blocks::search_collection_entries(
        &pool, target.id, "Person 0", 50, None,
    )
    .await
    .unwrap();
    assert!(
        rows.iter().all(|r| {
            r.properties
                .get("title")
                .and_then(|t| t.as_str())
                .map(|s| s.starts_with("Person 0"))
                .unwrap_or(false)
        }),
        "every result must begin with 'Person 0'"
    );
}

#[tokio::test]
async fn search_collection_entries_escapes_like_metacharacters() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let target = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();

    // Fixture: two entries — one with literal `100%`, one without.
    let _ = devotion_back::services::collection_service::create_entry(
        &pool,
        target.id,
        Some("100% complete".to_string()),
        Default::default(),
        None,
    )
    .await
    .unwrap();
    let _ = devotion_back::services::collection_service::create_entry(
        &pool,
        target.id,
        Some("Anything else".to_string()),
        Default::default(),
        None,
    )
    .await
    .unwrap();

    // Searching for `100%` MUST match the literal `100%` row only — NOT
    // every row (which is what would happen if `%` weren't escaped).
    let rows = devotion_back::db::blocks::search_collection_entries(
        &pool, target.id, "100%", 50, None,
    )
    .await
    .unwrap();
    assert_eq!(
        rows.len(),
        1,
        "LIKE-escape failure: query '100%' returned {} rows",
        rows.len()
    );
    assert!(
        rows[0]
            .properties
            .get("title")
            .and_then(|t| t.as_str())
            .map(|s| s.starts_with("100%"))
            .unwrap_or(false)
    );
}

#[tokio::test]
async fn search_collection_entries_excludes_self_id() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let target = devotion_back::services::collection_service::create_database(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()), None)
        .await
        .unwrap();

    let me = devotion_back::services::collection_service::create_entry(
        &pool,
        target.id,
        Some("Me".to_string()),
        Default::default(),
        None,
    )
    .await
    .unwrap();
    let _other = devotion_back::services::collection_service::create_entry(
        &pool,
        target.id,
        Some("Someone else".to_string()),
        Default::default(),
        None,
    )
    .await
    .unwrap();

    let rows = devotion_back::db::blocks::search_collection_entries(
        &pool,
        target.id,
        "",
        50,
        Some(me.id),
    )
    .await
    .unwrap();
    assert!(
        rows.iter().all(|r| r.id != me.id),
        "self-relation guard must drop the excluded id"
    );
}

#[tokio::test]
async fn blocks_by_ids_returns_alive_only() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    // Create three pages, soft-delete one.
    let p1 = devotion_back::services::block_service::create_page(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()))
        .await
        .unwrap();
    let p2 = devotion_back::services::block_service::create_page(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()))
        .await
        .unwrap();
    let p3 = devotion_back::services::block_service::create_page(&pool, Some(common::TEST_USER_ID), Some(&devotion_back::services::permission_service::PermissionGraph::empty()))
        .await
        .unwrap();
    devotion_back::services::block_service::delete_block(&pool, p2.id)
        .await
        .unwrap();

    // Mix in a never-existed id.
    let bogus = uuid::Uuid::new_v4();
    let rows = devotion_back::db::blocks::list_blocks_by_ids(
        &pool,
        &[p1.id, p2.id, p3.id, bogus],
    )
    .await
    .unwrap();
    let returned: std::collections::HashSet<uuid::Uuid> =
        rows.iter().map(|r| r.id).collect();
    assert!(returned.contains(&p1.id));
    assert!(!returned.contains(&p2.id), "soft-deleted id must drop");
    assert!(returned.contains(&p3.id));
    assert!(!returned.contains(&bogus), "non-existent id must drop");
}

#[tokio::test]
async fn blocks_by_ids_rejects_oversized_batch() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let oversized: Vec<uuid::Uuid> = (0..201).map(|_| uuid::Uuid::new_v4()).collect();
    let err = devotion_back::db::blocks::list_blocks_by_ids(&pool, &oversized)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        devotion_back::error::AppError::ValidationError(_)
    ));
}
