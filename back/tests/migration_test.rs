/// Integration test: verifies blocks table exists after migration.
/// Requires a running PostgreSQL instance (set DATABASE_URL env var).
/// Skipped (not failed) when DATABASE_URL is unset — CI must set it explicitly.
/// Run with: DATABASE_URL=postgres://devotion:devotion_dev@localhost:5432/devotion cargo test --test migration_test
#[tokio::test]
async fn blocks_table_exists_after_migration() {
    let database_url = match std::env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) => {
            eprintln!("⚠ DATABASE_URL not set — SKIPPING migration_test (not a pass!)");
            eprintln!("  Set DATABASE_URL to run this integration test.");
            return;
        }
    };

    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&database_url)
        .await
        .expect("Failed to connect to database");

    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("Failed to run migrations");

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
