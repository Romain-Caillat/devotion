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
            post(devotion_back::api::rest::collections::add_property)
                .patch(devotion_back::api::rest::collections::update_property_tags),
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
    let collection = devotion_back::services::collection_service::create_database(&pool)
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
            vec![],
            vec![],
            vec![],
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
                vec![],
                vec![],
                vec![],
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
    let collection = devotion_back::services::collection_service::create_database(&pool)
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

// ---------------------------------------------------------------------------
// Story 2.2 — Semantic Tags, Decorators, Behavioral Tags
// ---------------------------------------------------------------------------

#[tokio::test]
async fn create_property_with_semantic_tag_persists() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(&pool)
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
    let collection = devotion_back::services::collection_service::create_database(&pool)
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
    let collection = devotion_back::services::collection_service::create_database(&pool)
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
    let collection = devotion_back::services::collection_service::create_database(&pool)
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
    let collection = devotion_back::services::collection_service::create_database(&pool)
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
    let collection = devotion_back::services::collection_service::create_database(&pool)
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
    let collection = devotion_back::services::collection_service::create_database(&pool)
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
    let collection = devotion_back::services::collection_service::create_database(&pool)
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
    let collection = devotion_back::services::collection_service::create_database(&pool)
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
    let collection = devotion_back::services::collection_service::create_database(&pool)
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
    let collection = devotion_back::services::collection_service::create_database(&pool)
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
    let collection = devotion_back::services::collection_service::create_database(&pool)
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
