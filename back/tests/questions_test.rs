//! intelligence/answer-questions — a question to Devotion runs a tool
//! loop on the person's model, strictly with that person's rights, and
//! the obvious columns tag themselves so the search finds them.
//!
//! The model is `FakeProvider` (no network): each test scripts what the
//! "model" asks for, then checks what actually reached it
//! (`fake.requests()`) and what the screen received (the SSE frames).

use devotion_back::services::collection_service;
use devotion_back::services::permission_service::PermissionGraph;
use devotion_back::services::semantic_index_service::auto_tags;
use devotion_shared::models::property::Property;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

mod common;
use common::{TEST_USER_ID, connect_pool};

const SUITE: &str = "questions";

async fn new_collection(pool: &PgPool, owner: Uuid) -> Uuid {
    collection_service::create_database(pool, owner, &PermissionGraph::empty(), None)
        .await
        .unwrap()
        .id
}

async fn schema(pool: &PgPool, id: Uuid) -> Vec<Value> {
    let props: Value = sqlx::query_scalar("SELECT properties FROM blocks WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap();
    props["schema"].as_array().cloned().unwrap_or_default()
}

fn tags_of(schema: &[Value], name: &str) -> Value {
    schema
        .iter()
        .find(|p| p["name"] == name)
        .map(|p| p.get("semanticTags").cloned().unwrap_or(json!([])))
        .unwrap_or(Value::Null)
}

/// Column names the two copies of the rule (Rust at creation, SQL in
/// migration 042) must agree on.
const COLUMNS: &[(&str, &str)] = &[
    ("Échéance", "date"),
    ("DATE LIMITE", "date"),
    ("Due", "date"),
    ("Date de naissance", "date"),
    ("Montant TTC", "number"),
    ("Prix €", "number"),
    ("Coût", "number"),
    ("Quantité", "number"),
    ("Adresse", "text"),
    ("Lieu", "text"),
    ("Placement", "text"),
    ("Notes", "text"),
];

#[tokio::test]
async fn obvious_columns_tag_themselves_at_creation_and_in_the_backfill_alike() {
    let Some(pool) = connect_pool(SUITE).await else { return };

    // At creation: no tag given → the rule's tag.
    let created = new_collection(&pool, TEST_USER_ID).await;
    for (name, ty) in COLUMNS {
        collection_service::add_property(
            &pool, created, name, ty, vec![], vec![], vec![], vec![], None, None, None,
        )
        .await
        .unwrap();
    }
    let created_schema = schema(&pool, created).await;

    // Backfill: the same columns stored untagged (as before the
    // migration), then migration 042 run again.
    let legacy = new_collection(&pool, TEST_USER_ID).await;
    let mut raw: Vec<Value> = schema(&pool, legacy).await;
    raw.extend(COLUMNS.iter().map(|(name, ty)| json!({ "name": name, "type": ty })));
    // A column someone tagged differently is kept as is.
    raw.push(json!({ "name": "Montant payé", "type": "number", "semanticTags": ["is-status"] }));
    sqlx::query("UPDATE blocks SET properties = jsonb_set(properties, '{schema}', $2) WHERE id = $1")
        .bind(legacy)
        .bind(Value::Array(raw))
        .execute(&pool)
        .await
        .unwrap();
    sqlx::raw_sql(include_str!("../migrations/042_auto_semantic_tags.sql"))
        .execute(&pool)
        .await
        .unwrap();
    let legacy_schema = schema(&pool, legacy).await;

    for (name, ty) in COLUMNS {
        let p: Property = serde_json::from_value(json!({ "name": name, "type": ty })).unwrap();
        let expected = serde_json::to_value(auto_tags(&p)).unwrap();
        assert_eq!(tags_of(&created_schema, name), expected, "created: {name}");
        assert_eq!(tags_of(&legacy_schema, name), expected, "backfill: {name}");
    }
    assert_eq!(tags_of(&legacy_schema, "Montant payé"), json!(["is-status"]));
    assert_eq!(tags_of(&created_schema, "Échéance"), json!(["is-deadline"]));
    assert_eq!(tags_of(&created_schema, "Notes"), json!([]));
}
