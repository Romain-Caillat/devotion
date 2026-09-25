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
        "encryption_tier",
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
}
