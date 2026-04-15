//! Shared helpers for integration tests.
//!
//! Cargo treats files directly under `tests/` as standalone test binaries,
//! so common helpers live in `tests/common/mod.rs` (the `mod.rs` naming is
//! required — Cargo does NOT compile it as a binary the way it does for
//! top-level `tests/*.rs` files).
//!
//! Each test file that needs a helper includes this module with
//! `mod common;` (`#[allow(dead_code)]` because not every binary uses every
//! helper, and Cargo compiles each binary in isolation).

#![allow(dead_code)]

use sqlx::PgPool;

/// Reasonable cap so a runaway streaming response can't OOM the test
/// process. Every response in our tests is a small JSON envelope — 1 MiB
/// is generous.
pub const MAX_TEST_BODY: usize = 1024 * 1024;

/// Connect to the test database, run migrations, and hand back a pool.
/// Returns `None` when `DATABASE_URL` is not set so CI environments
/// without a Postgres instance can mark the suite as *skipped* rather
/// than failed. The `suite_name` only affects the skip log line so a
/// human reading CI output knows which file reported the skip.
///
/// File-specific cleanup (`DELETE FROM blocks WHERE ...`) is NOT done
/// here: blocks_test uses a DELETE-based isolation strategy, whereas
/// collections_test uses freshly-minted UUIDs per test and must NOT
/// wipe in-flight concurrent rows. Each test file handles its own
/// cleanup after calling `connect_pool`.
pub async fn connect_pool(suite_name: &str) -> Option<PgPool> {
    let database_url = match std::env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) => {
            eprintln!("⚠ DATABASE_URL not set — SKIPPING {} integration tests", suite_name);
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
    Some(pool)
}

/// Consume an axum response's body and decode it as JSON. Uses
/// `MAX_TEST_BODY` as the cap so we can't hang forever on a runaway
/// stream. Panics on decode failure — tests are expected to hit known-good
/// JSON envelopes, and a panic here points at a server-side regression.
pub async fn read_json(response: axum::response::Response) -> serde_json::Value {
    let body = axum::body::to_bytes(response.into_body(), MAX_TEST_BODY)
        .await
        .expect("read response body");
    serde_json::from_slice(&body).expect("decode response as JSON")
}
