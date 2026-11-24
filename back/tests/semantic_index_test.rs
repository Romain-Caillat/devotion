//! global-query/maintain-semantic-index + global-query/rebuild-index.
//!
//! The index is derived from the blocks by a trigger, so every test
//! writes through the real write paths and then checks the index
//! against what the entries say. Each test works on its own
//! collections: the test database is shared by parallel tests, and
//! the rebuild tests only compare rows of their own entries.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use devotion_back::db::semantic_index::{CmpOp, Condition, IndexRow};
use devotion_back::services::collection_service;
use devotion_back::services::compute_service::Viewer;
use devotion_back::services::permission_service::PermissionGraph;
use devotion_back::services::semantic_index_service::{self, SemanticQuery};
use devotion_shared::models::property::{Decorator, SemanticTag};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

mod common;
use common::{TEST_USER_ID, connect_pool, user_identity};

async fn new_collection(pool: &PgPool, owner: Uuid) -> Uuid {
    let graph = PermissionGraph::empty();
    collection_service::create_database(pool, owner, &graph, None)
        .await
        .unwrap()
        .id
}

async fn add_prop(pool: &PgPool, c: Uuid, name: &str, ty: &str, tags: Vec<SemanticTag>) {
    add_prop_decorated(pool, c, name, ty, tags, vec![]).await;
}

async fn add_prop_decorated(
    pool: &PgPool,
    c: Uuid,
    name: &str,
    ty: &str,
    tags: Vec<SemanticTag>,
    decorators: Vec<Decorator>,
) {
    collection_service::add_property(
        pool,
        c,
        name,
        ty,
        tags,
        decorators,
        vec![],
        vec![],
        None,
        None,
        None,
    )
    .await
    .unwrap();
}

async fn new_entry(pool: &PgPool, c: Uuid, values: serde_json::Value) -> Uuid {
    collection_service::create_entry(
        pool,
        c,
        Some("Entry".into()),
        values.as_object().unwrap().clone(),
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap()
    .id
}

async fn set_values(pool: &PgPool, id: Uuid, values: serde_json::Value) {
    collection_service::update_entry_values(
        pool,
        id,
        values.as_object().unwrap().clone(),
        uuid::Uuid::new_v4(),
    )
    .await
    .unwrap();
}

async fn rows(pool: &PgPool, ids: &[Uuid]) -> Vec<IndexRow> {
    semantic_index_service::rows_for_entries(pool, ids)
        .await
        .unwrap()
}

fn date(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

/// (property, tag, text, number, date) — the part a test asserts on.
fn summary(
    rows: &[IndexRow],
) -> Vec<(
    String,
    String,
    Option<String>,
    Option<String>,
    Option<DateTime<Utc>>,
)> {
    rows.iter()
        .map(|r| {
            (
                r.property.clone(),
                r.tag.clone(),
                r.value_text.clone(),
                r.value_number.clone(),
                r.value_date,
            )
        })
        .collect()
}

async fn viewer(pool: &PgPool, user: Uuid) -> Viewer {
    let graph = PermissionGraph::build_from_db(pool).await.unwrap();
    Viewer::new(Arc::new(graph), user_identity(user))
}

fn deadlines_between(from: &str, before: &str) -> SemanticQuery {
    SemanticQuery {
        tags: vec![SemanticTag::IsDeadline],
        conditions: vec![
            Condition::Date(CmpOp::Gte, date(from)),
            Condition::Date(CmpOp::Lt, date(before)),
        ],
        limit: 1000,
    }
}

#[tokio::test]
async fn entry_writes_keep_the_index_in_step() {
    let Some(pool) = connect_pool("semantic_index").await else {
        return;
    };
    let c = new_collection(&pool, TEST_USER_ID).await;
    add_prop(&pool, c, "Due", "date", vec![SemanticTag::IsDeadline]).await;
    add_prop(&pool, c, "Cost", "number", vec![SemanticTag::IsAmount]).await;
    add_prop(
        &pool,
        c,
        "Tags",
        "multi-select",
        vec![SemanticTag::IsStatus],
    )
    .await;
    add_prop(&pool, c, "Notes", "text", vec![]).await;

    let e = new_entry(
        &pool,
        c,
        json!({ "Due": "2026-10-01T09:00:00+02:00", "Cost": 12.5, "Tags": ["a", "b"], "Notes": "x" }),
    )
    .await;
    assert_eq!(
        summary(&rows(&pool, &[e]).await),
        vec![
            (
                "Cost".into(),
                "is-amount".into(),
                None,
                Some("12.5".into()),
                None
            ),
            (
                "Due".into(),
                "is-deadline".into(),
                None,
                None,
                Some(date("2026-10-01T07:00:00Z"))
            ),
            (
                "Tags".into(),
                "is-status".into(),
                Some("a".into()),
                None,
                None
            ),
            (
                "Tags".into(),
                "is-status".into(),
                Some("b".into()),
                None,
                None
            ),
        ],
        "one row per tagged value; the untagged column is not indexed"
    );
    assert!(rows(&pool, &[e]).await.iter().all(|r| r.collection_id == c));

    // Edit one cell, clear another: the index follows.
    set_values(&pool, e, json!({ "Cost": 40, "Tags": null })).await;
    assert_eq!(
        summary(&rows(&pool, &[e]).await),
        vec![
            (
                "Cost".into(),
                "is-amount".into(),
                None,
                Some("40".into()),
                None
            ),
            (
                "Due".into(),
                "is-deadline".into(),
                None,
                None,
                Some(date("2026-10-01T07:00:00Z"))
            ),
        ]
    );

    // Trash, restore, permanently delete.
    devotion_back::services::block_service::delete_block(&pool, e)
        .await
        .unwrap();
    assert!(
        rows(&pool, &[e]).await.is_empty(),
        "a trashed entry leaves the index"
    );
    devotion_back::services::block_service::restore_page(
        &pool,
        e,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    assert_eq!(
        rows(&pool, &[e]).await.len(),
        2,
        "a restored entry comes back"
    );
    devotion_back::services::block_service::delete_block(&pool, e)
        .await
        .unwrap();
    devotion_back::services::block_service::permanent_delete_block(
        &pool,
        e,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    assert!(rows(&pool, &[e]).await.is_empty());
}

#[tokio::test]
async fn schema_changes_and_collection_trash_reindex_every_entry() {
    let Some(pool) = connect_pool("semantic_index").await else {
        return;
    };
    let c = new_collection(&pool, TEST_USER_ID).await;
    add_prop(&pool, c, "When", "date", vec![]).await;
    // A date column tags itself (auto_tags); clear it to start untagged.
    collection_service::update_property_tags(&pool, c, "When", vec![], vec![], vec![])
        .await
        .unwrap();
    let a = new_entry(&pool, c, json!({ "When": "2026-01-01T00:00:00Z" })).await;
    let b = new_entry(&pool, c, json!({ "When": "2026-02-01T00:00:00Z" })).await;
    assert!(
        rows(&pool, &[a, b]).await.is_empty(),
        "no tag, nothing indexed"
    );

    // Tagging the column indexes the existing entries.
    collection_service::update_property_tags(
        &pool,
        c,
        "When",
        vec![SemanticTag::IsEvent],
        vec![],
        vec![],
    )
    .await
    .unwrap();
    assert_eq!(rows(&pool, &[a, b]).await.len(), 2);

    // A second tag doubles the rows; removing both empties them.
    collection_service::update_property_tags(
        &pool,
        c,
        "When",
        vec![SemanticTag::IsEvent, SemanticTag::IsDeadline],
        vec![],
        vec![],
    )
    .await
    .unwrap();
    assert_eq!(rows(&pool, &[a, b]).await.len(), 4);

    // Trashing the collection (which cascades to its entries) and
    // restoring it.
    devotion_back::services::block_service::delete_block(&pool, c)
        .await
        .unwrap();
    assert!(rows(&pool, &[a, b]).await.is_empty());
    devotion_back::services::block_service::restore_page(
        &pool,
        c,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap();
    assert_eq!(rows(&pool, &[a, b]).await.len(), 4);

    collection_service::update_property_tags(&pool, c, "When", vec![], vec![], vec![])
        .await
        .unwrap();
    assert!(rows(&pool, &[a, b]).await.is_empty());
}

#[tokio::test]
async fn protected_and_malformed_values_are_never_indexed_nor_block_a_save() {
    let Some(pool) = connect_pool("semantic_index").await else {
        return;
    };
    let c = new_collection(&pool, TEST_USER_ID).await;
    add_prop(&pool, c, "Due", "date", vec![SemanticTag::IsDeadline]).await;
    add_prop_decorated(
        &pool,
        c,
        "Secret",
        "text",
        vec![SemanticTag::IsPerson],
        vec![Decorator::ZeroKnowledge],
    )
    .await;
    let e = new_entry(
        &pool,
        c,
        json!({ "Due": "2026-03-01T00:00:00Z", "Secret": "Alice" }),
    )
    .await;
    assert_eq!(
        summary(&rows(&pool, &[e]).await)
            .iter()
            .map(|r| r.0.clone())
            .collect::<Vec<_>>(),
        vec!["Due".to_string()],
        "a zero-knowledge column's plaintext is not copied into the index"
    );

    // A stored value the validator would never produce today (legacy
    // or hand-edited) must not fail the write, and is simply skipped.
    for bad in [
        json!("2026-02-30T00:00:00Z"),
        json!("next week"),
        json!(42),
        json!({ "x": 1 }),
    ] {
        sqlx::query("UPDATE blocks SET properties = jsonb_set(properties, '{values,Due}', $2) WHERE id = $1")
            .bind(e)
            .bind(&bad)
            .execute(&pool)
            .await
            .unwrap_or_else(|err| panic!("a malformed {bad} failed the write: {err}"));
        assert!(
            rows(&pool, &[e]).await.is_empty(),
            "malformed {bad} indexed"
        );
    }
}

#[tokio::test]
async fn moving_an_entry_between_databases_moves_its_rows() {
    let Some(pool) = connect_pool("semantic_index").await else {
        return;
    };
    let c1 = new_collection(&pool, TEST_USER_ID).await;
    let c2 = new_collection(&pool, TEST_USER_ID).await;
    add_prop(&pool, c1, "Due", "date", vec![SemanticTag::IsDeadline]).await;
    add_prop(&pool, c2, "Due", "date", vec![]).await;
    // A date column tags itself (auto_tags); clear it to start untagged.
    collection_service::update_property_tags(&pool, c2, "Due", vec![], vec![], vec![])
        .await
        .unwrap();
    let e = new_entry(&pool, c1, json!({ "Due": "2026-03-01T00:00:00Z" })).await;
    assert_eq!(rows(&pool, &[e]).await.len(), 1);

    // Into a database whose same-named column is not tagged: gone.
    devotion_back::db::blocks::move_block(&pool, e, Some(c2), 0.0)
        .await
        .unwrap();
    assert!(rows(&pool, &[e]).await.is_empty());
    collection_service::update_property_tags(
        &pool,
        c2,
        "Due",
        vec![SemanticTag::IsDeadline],
        vec![],
        vec![],
    )
    .await
    .unwrap();
    assert_eq!(rows(&pool, &[e]).await[0].collection_id, c2);
    // Out of any database: gone.
    devotion_back::db::blocks::move_block(&pool, e, None, 0.0)
        .await
        .unwrap();
    assert!(rows(&pool, &[e]).await.is_empty());
}

#[tokio::test]
async fn a_query_never_returns_what_the_reader_cannot_read() {
    let Some(pool) = connect_pool("semantic_index").await else {
        return;
    };
    let alice = Uuid::new_v4();
    let bob = Uuid::new_v4();
    let mine = new_collection(&pool, alice).await;
    let theirs = new_collection(&pool, bob).await;
    // A year nobody else's test uses, so the query sees only these.
    for c in [mine, theirs] {
        add_prop(&pool, c, "Due", "date", vec![SemanticTag::IsDeadline]).await;
    }
    let a = new_entry(&pool, mine, json!({ "Due": "2391-05-01T00:00:00Z" })).await;
    let b = new_entry(&pool, theirs, json!({ "Due": "2391-05-02T00:00:00Z" })).await;
    let q = deadlines_between("2391-01-01T00:00:00Z", "2392-01-01T00:00:00Z");

    let for_alice = semantic_index_service::query(&pool, &viewer(&pool, alice).await, &q)
        .await
        .unwrap();
    assert_eq!(
        for_alice.iter().map(|r| r.block_id).collect::<Vec<_>>(),
        vec![a]
    );

    let for_bob = semantic_index_service::query(&pool, &viewer(&pool, bob).await, &q)
        .await
        .unwrap();
    assert_eq!(
        for_bob.iter().map(|r| r.block_id).collect::<Vec<_>>(),
        vec![b]
    );

    let stranger = semantic_index_service::query(&pool, &viewer(&pool, Uuid::new_v4()).await, &q)
        .await
        .unwrap();
    assert!(stranger.is_empty());
}

#[tokio::test]
async fn rebuild_repairs_a_corrupted_index_to_exactly_the_same_rows() {
    let Some(pool) = connect_pool("semantic_index").await else {
        return;
    };
    let c = new_collection(&pool, TEST_USER_ID).await;
    add_prop(&pool, c, "Due", "date", vec![SemanticTag::IsDeadline]).await;
    add_prop(&pool, c, "Kind", "select", vec![SemanticTag::IsStatus]).await;
    let mut ids = Vec::new();
    for i in 0..30 {
        ids.push(
            new_entry(
                &pool,
                c,
                json!({ "Due": format!("2026-04-{:02}T00:00:00Z", i % 28 + 1), "Kind": format!("k{i}") }),
            )
            .await,
        );
    }
    let gone = new_entry(&pool, c, json!({ "Due": "2026-04-01T00:00:00Z" })).await;
    let before = rows(&pool, &ids).await;
    assert_eq!(before.len(), 60);

    // Corrupt it: lose some rows, alter one, plant one for a trashed entry.
    sqlx::query("DELETE FROM semantic_index WHERE block_id = ANY($1)")
        .bind(&ids[..10])
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE semantic_index SET value_text = 'wrong' WHERE block_id = $1")
        .bind(ids[20])
        .execute(&pool)
        .await
        .unwrap();
    devotion_back::services::block_service::delete_block(&pool, gone)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO semantic_index (block_id, collection_id, property, tag, value_text) \
         VALUES ($1, $2, 'Kind', 'is-status', 'stale')",
    )
    .bind(gone)
    .bind(c)
    .execute(&pool)
    .await
    .unwrap();

    let mut seen = Vec::new();
    semantic_index_service::rebuild(&pool, |p| {
        seen.push(p);
        async {}
    })
    .await
    .unwrap();
    assert_eq!(
        rows(&pool, &ids).await,
        before,
        "rebuild gives back exactly the same rows"
    );
    assert!(
        rows(&pool, &[gone]).await.is_empty(),
        "rows of a trashed entry are swept"
    );
    assert_eq!(seen.last(), Some(&1.0));
    assert!(
        seen.windows(2).all(|w| w[0] <= w[1]),
        "progress only moves forward"
    );
}

#[tokio::test]
async fn queries_stay_correct_while_a_rebuild_runs() {
    let Some(pool) = connect_pool("semantic_index").await else {
        return;
    };
    let owner = Uuid::new_v4();
    let c = new_collection(&pool, owner).await;
    add_prop(&pool, c, "Due", "date", vec![SemanticTag::IsDeadline]).await;
    let mut expected = Vec::new();
    for i in 0..40 {
        expected.push(
            new_entry(
                &pool,
                c,
                json!({ "Due": format!("2392-06-{:02}T00:00:00Z", i % 28 + 1) }),
            )
            .await,
        );
    }
    expected.sort();
    let v = viewer(&pool, owner).await;
    let q = deadlines_between("2392-01-01T00:00:00Z", "2393-01-01T00:00:00Z");

    let rebuild_pool = pool.clone();
    let rebuild = tokio::spawn(async move {
        for _ in 0..3 {
            semantic_index_service::rebuild(&rebuild_pool, |_| async {})
                .await
                .unwrap();
        }
    });
    let mut checks = 0;
    while !rebuild.is_finished() || checks == 0 {
        let mut got: Vec<Uuid> = semantic_index_service::query(&pool, &v, &q)
            .await
            .unwrap()
            .into_iter()
            .map(|r| r.block_id)
            .collect();
        got.sort();
        assert_eq!(
            got, expected,
            "a query during a rebuild saw a partial index"
        );
        checks += 1;
    }
    rebuild.await.unwrap();
}

/// Ticket bar: a query over 100 000 entries answers in under half a
/// second. Seeded and measured inside a transaction that is rolled
/// back, so the shared test database does not keep 100 000 rows.
#[tokio::test]
async fn a_query_over_100k_entries_uses_the_index_and_is_fast() {
    let Some(pool) = connect_pool("semantic_index").await else {
        return;
    };
    let mut tx = pool.begin().await.unwrap();
    let c: Uuid = sqlx::query_scalar(
        "INSERT INTO blocks (type, properties) VALUES ('collection', \
         '{\"title\":\"perf\",\"schema\":[{\"name\":\"Due\",\"type\":\"date\"},\
         {\"name\":\"Cost\",\"type\":\"number\"}]}') RETURNING id",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // Entries first, tags second: one set-based collection refresh.
    sqlx::query(
        "INSERT INTO blocks (type, parent_id, properties) \
         SELECT 'page', $1, jsonb_build_object('title', 'e' || g, 'values', jsonb_build_object( \
             'Due', to_char((timestamptz '2393-01-01Z' + (g % 3650) * interval '1 day') AT TIME ZONE 'UTC', \
                            'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
             'Cost', g)) \
         FROM generate_series(1, 100000) g",
    )
    .bind(c)
    .execute(&mut *tx)
    .await
    .unwrap();
    let seeded = std::time::Instant::now();
    sqlx::query(
        "UPDATE blocks SET properties = jsonb_set(properties, '{schema}', \
         '[{\"name\":\"Due\",\"type\":\"date\",\"semanticTags\":[\"is-deadline\"]},\
           {\"name\":\"Cost\",\"type\":\"number\",\"semanticTags\":[\"is-amount\"]}]') WHERE id = $1",
    )
    .bind(c)
    .execute(&mut *tx)
    .await
    .unwrap();
    let reindex_ms = seeded.elapsed().as_millis();
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM semantic_index WHERE collection_id = $1")
            .bind(c)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(count, 200_000);
    sqlx::query("ANALYZE semantic_index")
        .execute(&mut *tx)
        .await
        .unwrap();

    let bounds = [
        Condition::Date(CmpOp::Gte, date("2394-03-01T00:00:00Z")),
        Condition::Date(CmpOp::Lt, date("2394-04-01T00:00:00Z")),
    ];
    let started = std::time::Instant::now();
    let hits =
        devotion_back::db::semantic_index::query(&mut *tx, &["is-deadline"], &[c], &bounds, 1000)
            .await
            .unwrap();
    let query_ms = started.elapsed().as_millis();
    // 31 days × (100 000 / 3 650) entries per day.
    assert!(hits.len() > 800 && hits.len() <= 1000, "got {}", hits.len());

    let plan: Vec<String> = sqlx::query_scalar(
        "EXPLAIN SELECT block_id FROM semantic_index WHERE tag = ANY(ARRAY['is-deadline']) \
         AND collection_id = ANY($1) AND value_date >= $2 AND value_date < $3",
    )
    .bind(vec![c])
    .bind(date("2394-03-01T00:00:00Z"))
    .bind(date("2394-04-01T00:00:00Z"))
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    let plan = plan.join("\n");
    assert!(
        plan.contains("idx_semantic_index_tag_date"),
        "the date query must use the index:\n{plan}"
    );
    eprintln!("semantic index 100k: reindex {reindex_ms} ms, query {query_ms} ms");
    // Generous bound: the machine running the suite is shared.
    assert!(query_ms < 2000, "query took {query_ms} ms");
    tx.rollback().await.unwrap();
}

/// A cell save holds its entry's row lock before its trigger runs.
/// Trashing the database at that moment must wait for the save, not
/// deadlock against it.
#[tokio::test]
async fn trashing_a_database_during_a_cell_save_does_not_deadlock() {
    let Some(pool) = connect_pool("semantic_index").await else {
        return;
    };
    let c = new_collection(&pool, TEST_USER_ID).await;
    add_prop(&pool, c, "Due", "date", vec![SemanticTag::IsDeadline]).await;
    let e = new_entry(&pool, c, json!({ "Due": "2026-03-01T00:00:00Z" })).await;

    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM blocks WHERE id = $1 FOR UPDATE")
        .bind(e)
        .execute(&mut *tx)
        .await
        .unwrap();
    let trash_pool = pool.clone();
    let trash = tokio::spawn(async move {
        devotion_back::services::block_service::delete_block(&trash_pool, c).await
    });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    sqlx::query("UPDATE blocks SET properties = jsonb_set(properties, '{values,Due}', '\"2026-04-01T00:00:00Z\"') WHERE id = $1")
        .bind(e)
        .execute(&mut *tx)
        .await
        .expect("the cell save must not be the deadlock victim");
    tx.commit().await.unwrap();
    trash
        .await
        .unwrap()
        .expect("the trash must not be the deadlock victim");
    assert!(
        rows(&pool, &[e]).await.is_empty(),
        "the trashed entry left the index"
    );
}

/// Same shape for a rebuild and for a change of the indexed schema:
/// both used to hold the collection's exclusive index lock while their
/// index INSERT waited on the entry the save holds (a foreign key), and
/// the save waited on that lock.
#[tokio::test]
async fn a_rebuild_or_a_schema_change_during_a_cell_save_does_not_deadlock() {
    let Some(pool) = connect_pool("semantic_index").await else {
        return;
    };
    let c = new_collection(&pool, TEST_USER_ID).await;
    add_prop(&pool, c, "Due", "date", vec![SemanticTag::IsDeadline]).await;
    let e = new_entry(&pool, c, json!({ "Due": "2026-03-01T00:00:00Z" })).await;

    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM blocks WHERE id = $1 FOR UPDATE")
        .bind(e)
        .execute(&mut *tx)
        .await
        .unwrap();
    let rebuild_pool = pool.clone();
    let rebuild =
        tokio::spawn(
            async move { semantic_index_service::rebuild(&rebuild_pool, |_| async {}).await },
        );
    let schema_pool = pool.clone();
    let schema = tokio::spawn(async move {
        collection_service::add_property(
            &schema_pool,
            c,
            "Amount",
            "number",
            vec![SemanticTag::IsAmount],
            vec![],
            vec![],
            vec![],
            None,
            None,
            None,
        )
        .await
    });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    sqlx::query("UPDATE blocks SET properties = jsonb_set(properties, '{values}', '{\"Due\":\"2026-04-01T00:00:00Z\",\"Amount\":12.5}') WHERE id = $1")
        .bind(e)
        .execute(&mut *tx)
        .await
        .expect("the cell save must not be the deadlock victim");
    tx.commit().await.unwrap();
    schema
        .await
        .unwrap()
        .expect("the schema change must not be the deadlock victim");
    rebuild
        .await
        .unwrap()
        .expect("the rebuild must not be the deadlock victim");
    let got = summary(&rows(&pool, &[e]).await);
    assert_eq!(
        got,
        vec![
            (
                "Amount".into(),
                "is-amount".into(),
                None,
                Some("12.5".into()),
                None
            ),
            (
                "Due".into(),
                "is-deadline".into(),
                None,
                None,
                Some(date("2026-04-01T00:00:00Z"))
            ),
        ]
    );
}

fn guest(scope: Vec<Uuid>) -> devotion_back::services::auth::CallerIdentity {
    use devotion_back::services::auth::{CallerIdentity, DeviceLevel, SubjectType};
    CallerIdentity {
        subject_id: Uuid::new_v4(),
        subject_type: SubjectType::Guest,
        device_id: None,
        device_level: DeviceLevel::Guest,
        allowed_databases: None,
        allowed_dashboards: None,
        allowed_actions: None,
        scoped_blocks: Some(scope),
        expires_at: Some(Utc::now() + chrono::Duration::hours(1)),
        agent: None,
    }
}

#[tokio::test]
async fn a_guest_link_only_queries_the_databases_it_shares() {
    let Some(pool) = connect_pool("semantic_index").await else {
        return;
    };
    let owner = Uuid::new_v4();
    let shared = new_collection(&pool, owner).await;
    let private = new_collection(&pool, owner).await;
    for c in [shared, private] {
        add_prop(&pool, c, "Due", "date", vec![SemanticTag::IsDeadline]).await;
    }
    let a = new_entry(&pool, shared, json!({ "Due": "2394-05-01T00:00:00Z" })).await;
    new_entry(&pool, private, json!({ "Due": "2394-05-02T00:00:00Z" })).await;
    let graph = PermissionGraph::build_from_db(&pool).await.unwrap();
    let v = Viewer::new(Arc::new(graph), guest(vec![shared]));
    let q = deadlines_between("2394-01-01T00:00:00Z", "2395-01-01T00:00:00Z");
    let got = semantic_index_service::query(&pool, &v, &q).await.unwrap();
    assert_eq!(got.iter().map(|r| r.block_id).collect::<Vec<_>>(), vec![a]);
}

fn rebuild_app(pool: PgPool) -> axum::Router {
    use axum::routing::{get, post};
    let router = axum::Router::new()
        .route(
            "/api/semantic-index/status",
            get(devotion_back::api::rest::semantic_index::status),
        )
        .route(
            "/api/semantic-index/rebuild",
            post(devotion_back::api::rest::semantic_index::rebuild),
        )
        .with_state(pool.clone())
        .layer(axum::Extension(
            semantic_index_service::RebuildTracker::new(),
        ));
    common::as_test_user(router, pool)
}

async fn call(
    router: axum::Router,
    method: &str,
    uri: &str,
) -> (axum::http::StatusCode, serde_json::Value) {
    use tower::ServiceExt;
    let response = router
        .oneshot(
            axum::http::Request::builder()
                .method(method)
                .uri(uri)
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    (status, common::read_json(response).await)
}

#[tokio::test]
async fn a_signed_in_user_starts_a_rebuild_and_sees_it_finish_and_a_guest_cannot() {
    let Some(pool) = connect_pool("semantic_index").await else {
        return;
    };
    let router = rebuild_app(pool.clone());

    let as_guest = router.clone().layer(axum::Extension(guest(vec![])));
    for (method, uri) in [
        ("POST", "/api/semantic-index/rebuild"),
        ("GET", "/api/semantic-index/status"),
    ] {
        let (status, _) = call(as_guest.clone(), method, uri).await;
        assert_eq!(
            status,
            axum::http::StatusCode::UNAUTHORIZED,
            "{method} {uri}"
        );
    }

    let (status, body) = call(router.clone(), "POST", "/api/semantic-index/rebuild").await;
    assert_eq!(status, axum::http::StatusCode::ACCEPTED);
    assert!(body["data"]["startedAt"].is_string());
    let mut last = serde_json::Value::Null;
    for _ in 0..600 {
        let (status, body) = call(router.clone(), "GET", "/api/semantic-index/status").await;
        assert_eq!(status, axum::http::StatusCode::OK);
        last = body["data"].clone();
        if last["running"] == false {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(last["running"], false, "rebuild never finished: {last}");
    assert_eq!(last["failed"], false);
    assert_eq!(last["progress"], 1.0);
    assert!(last["finishedAt"].is_string());
}

/// A rebuild that had to give up on an entry a writer kept locked must
/// not report success: the entry's rows may be stale.
#[tokio::test]
async fn a_rebuild_that_skips_a_locked_entry_reports_failure() {
    let Some(pool) = connect_pool("semantic_index").await else {
        return;
    };
    let c = new_collection(&pool, TEST_USER_ID).await;
    add_prop(&pool, c, "Due", "date", vec![SemanticTag::IsDeadline]).await;
    let e = new_entry(&pool, c, json!({ "Due": "2026-03-01T00:00:00Z" })).await;

    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM blocks WHERE id = $1 FOR UPDATE")
        .bind(e)
        .execute(&mut *tx)
        .await
        .unwrap();
    let outcome = semantic_index_service::rebuild_with_retries(&pool, 2, |_| async {}).await;
    tx.rollback().await.unwrap();
    assert!(
        outcome.is_err(),
        "a rebuild that left an entry behind claimed success"
    );

    semantic_index_service::rebuild(&pool, |_| async {})
        .await
        .expect("once the writer is gone the rebuild succeeds");
}
