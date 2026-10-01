mod common;

/// Integration test: verifies blocks table exists after migration.
/// Runs against the dedicated test database (`TEST_DATABASE_URL`);
/// skipped (not failed) when it is unset. `bun run test:back` sets it.
#[tokio::test]
async fn blocks_table_exists_after_migration() {
    let Some(pool) = common::connect_pool("migration_test").await else {
        return;
    };

    let row: (bool,) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM information_schema.tables WHERE table_name = 'blocks')",
    )
    .fetch_one(&pool)
    .await
    .expect("Failed to query information_schema");

    assert!(row.0, "blocks table should exist after migration");

    // Verify key columns exist
    let columns: Vec<(String,)> = sqlx::query_as(
        "SELECT column_name::text FROM information_schema.columns WHERE table_name = 'blocks' ORDER BY ordinal_position",
    )
    .fetch_all(&pool)
    .await
    .expect("Failed to query columns");

    let column_names: Vec<&str> = columns.iter().map(|c| c.0.as_str()).collect();
    let expected = [
        "id",
        "type",
        "parent_id",
        "sort_order",
        "version",
        "properties",
        "alive",
        "created_by",
        "updated_by",
        "created_at",
        "updated_at",
    ];
    for col in &expected {
        assert!(
            column_names.contains(col),
            "blocks table should have column '{col}', found: {column_names:?}"
        );
    }
    // access/enforce-encryption-tiers — migration 045 drops the per-block
    // tier, which nothing read: protection is chosen per value.
    assert!(
        !column_names.contains(&"encryption_tier"),
        "blocks.encryption_tier should be gone, found: {column_names:?}"
    );
}

/// access/enforce-encryption-tiers — the column is gone, but an installed
/// app built before migration 045 still asks GraphQL for `encryptionTier`
/// in every block query: it keeps getting an answer (always 4), not an
/// "unknown field" error that would fail the whole query.
#[tokio::test]
async fn an_app_built_before_still_gets_the_block_tier_field() {
    let Some(pool) = common::connect_pool("migration_test").await else {
        return;
    };
    let collection = devotion_back::services::collection_service::create_database(
        &pool,
        common::TEST_USER_ID,
        &devotion_back::services::permission_service::PermissionGraph::empty(),
        None,
    )
    .await
    .unwrap();
    let (event_sender, _rx) = tokio::sync::broadcast::channel(16);
    let graph = std::sync::Arc::new(
        devotion_back::services::permission_service::PermissionGraph::build_from_db(&pool)
            .await
            .unwrap(),
    );
    let schema = devotion_back::api::graphql::build_schema(pool, event_sender, graph);
    let query = format!(
        r#"query {{ block(id: "{}") {{ id encryptionTier }} }}"#,
        collection.id
    );
    let response = schema
        .execute(async_graphql::Request::new(query).data(common::test_user()))
        .await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let data = response.data.into_json().unwrap();
    assert_eq!(data["block"]["encryptionTier"], 4);
}
