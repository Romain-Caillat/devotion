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
/// process. The shared test database keeps every run's rows, and list
/// endpoints (the page tree) return all of the test user's blocks, so
/// the cap leaves room for that growth.
pub const MAX_TEST_BODY: usize = 32 * 1024 * 1024;

/// Connect to the dedicated test database, run migrations, and hand
/// back a pool. The URL comes from `TEST_DATABASE_URL` only — never
/// `DATABASE_URL` — so a `cargo test` run with the dev `.env` loaded
/// (bacon's test job, a shell that sourced it) cannot write into the
/// developer's workspace. The database is created on first use.
///
/// Returns `None` when `TEST_DATABASE_URL` is not set so environments
/// without a Postgres instance mark the suite as *skipped* rather than
/// failed. The `suite_name` only affects the skip log line so a human
/// reading the output knows which file reported the skip.
///
/// File-specific cleanup (`DELETE FROM blocks WHERE ...`) is NOT done
/// here: blocks_test uses a DELETE-based isolation strategy, whereas
/// collections_test uses freshly-minted UUIDs per test and must NOT
/// wipe in-flight concurrent rows. Each test file handles its own
/// cleanup after calling `connect_pool`.
pub async fn connect_pool(suite_name: &str) -> Option<PgPool> {
    let database_url = match std::env::var("TEST_DATABASE_URL") {
        Ok(url) => url,
        Err(_) => {
            eprintln!(
                "⚠ TEST_DATABASE_URL not set — SKIPPING {} integration tests",
                suite_name
            );
            return None;
        }
    };
    ensure_database(&database_url).await;
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .connect(&database_url)
        .await
        .expect("Failed to connect to test database");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("Failed to run migrations");
    Some(pool)
}

/// Create the test database if it does not exist yet. Tests inside one
/// binary run in parallel, so a concurrent creator may win the race:
/// a failed CREATE is fine as long as the database exists afterwards.
async fn ensure_database(url: &str) {
    use sqlx::migrate::MigrateDatabase;
    if sqlx::Postgres::database_exists(url).await.unwrap_or(false) {
        return;
    }
    if let Err(e) = sqlx::Postgres::create_database(url).await {
        let exists = sqlx::Postgres::database_exists(url).await.unwrap_or(false);
        assert!(exists, "Failed to create test database: {e}");
    }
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

/// access/enforce-write-authorization — the fixed identity integration
/// tests act as. Blocks created through the API are owned by it (the
/// real auto-owner-on-create path), so ordinary tests exercise the real
/// gates without each one minting a user.
pub const TEST_USER_ID: uuid::Uuid =
    uuid::Uuid::from_u128(0x7e57_0000_0000_4000_8000_0000_0000_0001);

pub fn test_user() -> devotion_back::services::auth::CallerIdentity {
    user_identity(TEST_USER_ID)
}

pub fn user_identity(id: uuid::Uuid) -> devotion_back::services::auth::CallerIdentity {
    use devotion_back::services::auth::{CallerIdentity, DeviceLevel, SubjectType};
    CallerIdentity {
        subject_id: id,
        subject_type: SubjectType::User,
        device_id: None,
        device_level: DeviceLevel::Trusted,
        allowed_databases: None,
        allowed_dashboards: None,
        allowed_actions: None,
        scoped_blocks: None,
        expires_at: None,
        agent: None,
    }
}

/// compute-columns — `test_user()` as a reader of computed columns, with
/// a permission graph rebuilt from the database.
pub async fn test_viewer(pool: &PgPool) -> devotion_back::services::compute_service::Viewer {
    use devotion_back::services::permission_service::PermissionGraph;
    let graph = PermissionGraph::build_from_db(pool)
        .await
        .expect("build permission graph");
    devotion_back::services::compute_service::Viewer::new(std::sync::Arc::new(graph), test_user())
}

/// Wrap a test router so every request carries `test_user()` (unless the
/// test set its own identity) and a permission graph rebuilt from the
/// database — so ownership written by one request is seen by the next,
/// exactly like the server's long-lived graph.
pub fn as_test_user(router: axum::Router, pool: PgPool) -> axum::Router {
    use axum::extract::Request;
    use axum::middleware::Next;
    use devotion_back::services::auth::CallerIdentity;
    use devotion_back::services::permission_service::{PermissionGraph, PermissionGraphExt};
    router.layer(axum::middleware::from_fn(
        move |mut req: Request, next: Next| {
            let pool = pool.clone();
            async move {
                if req.extensions().get::<CallerIdentity>().is_none() {
                    req.extensions_mut().insert(test_user());
                }
                if req.extensions().get::<PermissionGraphExt>().is_none() {
                    let graph = PermissionGraph::build_from_db(&pool)
                        .await
                        .expect("build permission graph");
                    req.extensions_mut()
                        .insert::<PermissionGraphExt>(std::sync::Arc::new(graph));
                }
                next.run(req).await
            }
        },
    ))
}

/// access/sign-in-without-password — insert an account. There are no
/// passwords: a test that needs the account signed in opens a session
/// with `session`; one that exercises passkeys uses the software
/// authenticator of `passkeys_test`.
pub async fn create_user(pool: &PgPool, email: &str, is_admin: bool) -> uuid::Uuid {
    sqlx::query_scalar("INSERT INTO users (email, is_admin) VALUES ($1, $2) RETURNING id")
        .bind(email)
        .bind(is_admin)
        .fetch_one(pool)
        .await
        .expect("insert user")
}

/// Open a real session for `user_id` (the same rows a passkey sign-in
/// writes), hashed under `hmac_key`: the router under test must use the
/// same key in its `AuthState`.
pub async fn session(
    pool: &PgPool,
    hmac_key: &[u8],
    user_id: uuid::Uuid,
) -> devotion_back::services::auth::LoginOutput {
    devotion_back::services::auth::open_session(pool, hmac_key, user_id, None)
        .await
        .expect("open session")
}
