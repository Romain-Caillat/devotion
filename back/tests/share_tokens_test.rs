//! Story 4.4 — guest sharing-link integration tests.
//!
//! Covers the security-critical core: `share_token_service`
//! mint/validate/list/revoke (role + scope + TTL + HMAC-hash posture),
//! `PermissionGraph::can_guest_access`, the `ensure_can_read/write`
//! subject-type branch, `auth::caller_identity_for_share_token`, the
//! `?st=` / `X-Share-Token` middleware extraction (+ Bearer
//! precedence), and the GraphQL guest gating + `shareTokenContext`.
//! Each test mints fresh UUIDs so the suite is parallel-safe.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::routing::get;
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{connect_pool, read_json};

use devotion_back::services::auth::{self, AuthState, CallerIdentity, SubjectType};
use devotion_back::services::permission_service::{
    self, PermissionGraph, PermissionSubjectType, PermissionTuple, Relation,
};
use devotion_back::services::share_token_service;

const TEST_KEY: &[u8] = &[42u8; 32];

async fn setup_pool() -> Option<PgPool> {
    connect_pool("share_tokens").await
}

async fn fresh_user(pool: &PgPool) -> Uuid {
    use argon2::password_hash::rand_core::OsRng;
    use argon2::password_hash::{PasswordHasher, SaltString};
    use argon2::{Algorithm, Argon2, Params, Version};
    let salt = SaltString::generate(&mut OsRng);
    let argon2 = Argon2::new(
        Algorithm::Argon2id,
        Version::V0x13,
        Params::new(19456, 2, 1, None).unwrap(),
    );
    let hash = argon2
        .hash_password(b"correctbatteryhorsestaple", &salt)
        .unwrap()
        .to_string();
    let email = format!("share-test-{}@example.test", Uuid::new_v4());
    let (id,): (Uuid,) =
        sqlx::query_as("INSERT INTO users (email, password_hash) VALUES ($1, $2) RETURNING id")
            .bind(&email)
            .bind(&hash)
            .fetch_one(pool)
            .await
            .expect("insert user");
    id
}

/// Seed a user with a known password and return `(id, email)` so a
/// real `auth::login` can be exercised (Bearer-precedence test).
async fn fresh_user_with_password(pool: &PgPool, password: &str) -> (Uuid, String) {
    use argon2::password_hash::rand_core::OsRng;
    use argon2::password_hash::{PasswordHasher, SaltString};
    use argon2::{Algorithm, Argon2, Params, Version};
    let salt = SaltString::generate(&mut OsRng);
    let argon2 = Argon2::new(
        Algorithm::Argon2id,
        Version::V0x13,
        Params::new(19456, 2, 1, None).unwrap(),
    );
    let hash = argon2
        .hash_password(password.as_bytes(), &salt)
        .unwrap()
        .to_string();
    let email = format!("share-login-{}@example.test", Uuid::new_v4());
    let (id,): (Uuid,) =
        sqlx::query_as("INSERT INTO users (email, password_hash) VALUES ($1, $2) RETURNING id")
            .bind(&email)
            .bind(&hash)
            .fetch_one(pool)
            .await
            .expect("insert user");
    (id, email)
}

async fn insert_block(pool: &PgPool, kind: &str, parent_id: Option<Uuid>) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO blocks (id, type, parent_id, properties) VALUES ($1, $2, $3, '{}'::jsonb)",
    )
    .bind(id)
    .bind(kind)
    .bind(parent_id)
    .execute(pool)
    .await
    .expect("insert block");
    id
}

fn user_tuple(relation: Relation, user_id: Uuid) -> PermissionTuple {
    PermissionTuple {
        id: Uuid::new_v4(),
        relation,
        subject_type: PermissionSubjectType::User,
        subject_id: user_id,
        granted_by: Some(user_id),
    }
}

/// Build an in-memory graph giving `user` `relation` on `block`
/// (parent chain wired so `descendants` works).
async fn graph_with_role(
    block: Uuid,
    parent: Option<Uuid>,
    user: Uuid,
    relation: Relation,
) -> PermissionGraph {
    let g = PermissionGraph::empty();
    g.add_block(block, parent).await;
    g.add_tuple(block, user_tuple(relation, user)).await;
    g
}

// =====================================================================
// AC2 — mint
// =====================================================================

#[tokio::test]
async fn mint_as_owner_succeeds_returns_raw_token_once() {
    let Some(pool) = setup_pool().await else { return };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let graph = graph_with_role(block, None, user, Relation::Owner).await;
    let out = share_token_service::mint(&pool, TEST_KEY, &graph, user, block, vec![], 172_800)
        .await
        .expect("mint");
    assert!(!out.raw_token.is_empty());
    assert!(out.expires_at > chrono::Utc::now());
}

#[tokio::test]
async fn mint_as_admin_succeeds() {
    let Some(pool) = setup_pool().await else { return };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let graph = graph_with_role(block, None, user, Relation::Admin).await;
    let out = share_token_service::mint(&pool, TEST_KEY, &graph, user, block, vec![], 3600).await;
    assert!(out.is_ok());
}

#[tokio::test]
async fn mint_as_editor_returns_403_insufficient_role_to_share() {
    let Some(pool) = setup_pool().await else { return };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let graph = graph_with_role(block, None, user, Relation::Editor).await;
    let err = share_token_service::mint(&pool, TEST_KEY, &graph, user, block, vec![], 3600)
        .await
        .unwrap_err();
    assert!(matches!(err, devotion_back::error::AppError::Forbidden(ref c) if c == "INSUFFICIENT_ROLE_TO_SHARE"));
}

#[tokio::test]
async fn mint_caller_no_view_returns_404() {
    let Some(pool) = setup_pool().await else { return };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    // Graph knows the block but the user has NO tuple.
    let graph = PermissionGraph::empty();
    graph.add_block(block, None).await;
    let err = share_token_service::mint(&pool, TEST_KEY, &graph, user, block, vec![], 3600)
        .await
        .unwrap_err();
    assert!(matches!(err, devotion_back::error::AppError::NotFound(_)));
}

#[tokio::test]
async fn mint_scope_escaping_anchor_returns_400() {
    let Some(pool) = setup_pool().await else { return };
    let user = fresh_user(&pool).await;
    let anchor = insert_block(&pool, "page", None).await;
    let unrelated = insert_block(&pool, "page", None).await;
    let graph = graph_with_role(anchor, None, user, Relation::Owner).await;
    let err =
        share_token_service::mint(&pool, TEST_KEY, &graph, user, anchor, vec![unrelated], 3600)
            .await
            .unwrap_err();
    assert!(matches!(err, devotion_back::error::AppError::ValidationError(ref m) if m.starts_with("Share scope escapes anchor")));
}

#[tokio::test]
async fn mint_scope_descendant_of_anchor_succeeds() {
    let Some(pool) = setup_pool().await else { return };
    let user = fresh_user(&pool).await;
    let anchor = insert_block(&pool, "collection", None).await;
    let child = insert_block(&pool, "page", Some(anchor)).await;
    let graph = graph_with_role(anchor, None, user, Relation::Owner).await;
    graph.add_block(child, Some(anchor)).await;
    let out =
        share_token_service::mint(&pool, TEST_KEY, &graph, user, anchor, vec![child], 3600).await;
    assert!(out.is_ok(), "descendant scope should be allowed: {out:?}");
}

#[tokio::test]
async fn mint_empty_scope_defaults_to_anchor() {
    let Some(pool) = setup_pool().await else { return };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let graph = graph_with_role(block, None, user, Relation::Owner).await;
    let out = share_token_service::mint(&pool, TEST_KEY, &graph, user, block, vec![], 3600)
        .await
        .expect("mint");
    let (scoped,): (Vec<Uuid>,) =
        sqlx::query_as("SELECT scoped_blocks FROM share_tokens WHERE id = $1")
            .bind(out.id)
            .fetch_one(&pool)
            .await
            .expect("select scoped_blocks");
    assert_eq!(scoped, vec![block]);
}

#[tokio::test]
async fn mint_ttl_below_min_returns_400() {
    let Some(pool) = setup_pool().await else { return };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let graph = graph_with_role(block, None, user, Relation::Owner).await;
    let err = share_token_service::mint(&pool, TEST_KEY, &graph, user, block, vec![], 60)
        .await
        .unwrap_err();
    assert!(matches!(err, devotion_back::error::AppError::ValidationError(ref m) if m.starts_with("Share TTL out of range")));
}

#[tokio::test]
async fn mint_ttl_above_max_returns_400() {
    let Some(pool) = setup_pool().await else { return };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let graph = graph_with_role(block, None, user, Relation::Owner).await;
    let err =
        share_token_service::mint(&pool, TEST_KEY, &graph, user, block, vec![], 99_999_999)
            .await
            .unwrap_err();
    assert!(matches!(err, devotion_back::error::AppError::ValidationError(ref m) if m.starts_with("Share TTL out of range")));
}

#[tokio::test]
async fn mint_persists_only_hash_not_raw_token() {
    let Some(pool) = setup_pool().await else { return };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let graph = graph_with_role(block, None, user, Relation::Owner).await;
    let out = share_token_service::mint(&pool, TEST_KEY, &graph, user, block, vec![], 3600)
        .await
        .expect("mint");
    let (hash,): (String,) =
        sqlx::query_as("SELECT token_hash FROM share_tokens WHERE id = $1")
            .bind(out.id)
            .fetch_one(&pool)
            .await
            .expect("select token_hash");
    assert_ne!(hash, out.raw_token, "hash must differ from the raw token");
    // No row anywhere holds the raw token verbatim.
    let (n,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM share_tokens WHERE token_hash = $1")
            .bind(&out.raw_token)
            .fetch_one(&pool)
            .await
            .expect("count");
    assert_eq!(n, 0, "raw token must never appear in token_hash column");
}

// =====================================================================
// AC2 — validate
// =====================================================================

#[tokio::test]
async fn validate_valid_token_returns_guest_context() {
    let Some(pool) = setup_pool().await else { return };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let graph = graph_with_role(block, None, user, Relation::Owner).await;
    let out = share_token_service::mint(&pool, TEST_KEY, &graph, user, block, vec![], 3600)
        .await
        .expect("mint");
    let ctx = share_token_service::validate(&pool, TEST_KEY, &out.raw_token)
        .await
        .expect("validate")
        .expect("some ctx");
    assert_eq!(ctx.share_token_id, out.id);
    assert_eq!(ctx.scoped_blocks, vec![block]);
}

#[tokio::test]
async fn validate_unknown_token_returns_none() {
    let Some(pool) = setup_pool().await else { return };
    let ctx = share_token_service::validate(&pool, TEST_KEY, "totally-not-a-real-token")
        .await
        .expect("validate");
    assert!(ctx.is_none());
}

#[tokio::test]
async fn validate_expired_token_returns_none() {
    let Some(pool) = setup_pool().await else { return };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let graph = graph_with_role(block, None, user, Relation::Owner).await;
    let out = share_token_service::mint(&pool, TEST_KEY, &graph, user, block, vec![], 3600)
        .await
        .expect("mint");
    // Force expiry into the past.
    sqlx::query("UPDATE share_tokens SET expires_at = now() - interval '1 hour' WHERE id = $1")
        .bind(out.id)
        .execute(&pool)
        .await
        .expect("expire token");
    let ctx = share_token_service::validate(&pool, TEST_KEY, &out.raw_token)
        .await
        .expect("validate");
    assert!(ctx.is_none(), "expired token must validate to None");
}

#[tokio::test]
async fn validate_revoked_token_returns_none() {
    let Some(pool) = setup_pool().await else { return };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let graph = graph_with_role(block, None, user, Relation::Owner).await;
    let out = share_token_service::mint(&pool, TEST_KEY, &graph, user, block, vec![], 3600)
        .await
        .expect("mint");
    share_token_service::revoke(&pool, &graph, user, out.id)
        .await
        .expect("revoke");
    let ctx = share_token_service::validate(&pool, TEST_KEY, &out.raw_token)
        .await
        .expect("validate");
    assert!(ctx.is_none(), "revoked token must validate to None");
}

#[tokio::test]
async fn validate_touches_last_used_at() {
    let Some(pool) = setup_pool().await else { return };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let graph = graph_with_role(block, None, user, Relation::Owner).await;
    let out = share_token_service::mint(&pool, TEST_KEY, &graph, user, block, vec![], 3600)
        .await
        .expect("mint");
    let _ = share_token_service::validate(&pool, TEST_KEY, &out.raw_token).await;
    let (last_used,): (Option<chrono::DateTime<chrono::Utc>>,) =
        sqlx::query_as("SELECT last_used_at FROM share_tokens WHERE id = $1")
            .bind(out.id)
            .fetch_one(&pool)
            .await
            .expect("select last_used_at");
    assert!(last_used.is_some(), "validate should touch last_used_at");
}

// =====================================================================
// AC2 — list + revoke
// =====================================================================

#[tokio::test]
async fn list_by_object_as_admin_returns_active_links() {
    let Some(pool) = setup_pool().await else { return };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let graph = graph_with_role(block, None, user, Relation::Owner).await;
    share_token_service::mint(&pool, TEST_KEY, &graph, user, block, vec![], 3600)
        .await
        .expect("mint");
    let rows = share_token_service::list_by_object(&pool, &graph, user, block)
        .await
        .expect("list");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].scoped_blocks, vec![block]);
}

#[tokio::test]
async fn list_by_object_excludes_revoked() {
    let Some(pool) = setup_pool().await else { return };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let graph = graph_with_role(block, None, user, Relation::Owner).await;
    let out = share_token_service::mint(&pool, TEST_KEY, &graph, user, block, vec![], 3600)
        .await
        .expect("mint");
    share_token_service::revoke(&pool, &graph, user, out.id)
        .await
        .expect("revoke");
    let rows = share_token_service::list_by_object(&pool, &graph, user, block)
        .await
        .expect("list");
    assert!(rows.is_empty(), "revoked links excluded from list");
}

#[tokio::test]
async fn list_by_object_as_editor_returns_403() {
    let Some(pool) = setup_pool().await else { return };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let graph = graph_with_role(block, None, user, Relation::Editor).await;
    let err = share_token_service::list_by_object(&pool, &graph, user, block)
        .await
        .unwrap_err();
    assert!(matches!(err, devotion_back::error::AppError::Forbidden(ref c) if c == "INSUFFICIENT_ROLE_TO_SHARE"));
}

#[tokio::test]
async fn revoke_as_admin_succeeds() {
    let Some(pool) = setup_pool().await else { return };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let graph = graph_with_role(block, None, user, Relation::Admin).await;
    let out = share_token_service::mint(&pool, TEST_KEY, &graph, user, block, vec![], 3600)
        .await
        .expect("mint");
    assert!(share_token_service::revoke(&pool, &graph, user, out.id).await.is_ok());
}

#[tokio::test]
async fn revoke_unknown_token_returns_404() {
    let Some(pool) = setup_pool().await else { return };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let graph = graph_with_role(block, None, user, Relation::Owner).await;
    let err = share_token_service::revoke(&pool, &graph, user, Uuid::new_v4())
        .await
        .unwrap_err();
    assert!(matches!(err, devotion_back::error::AppError::NotFound(_)));
}

#[tokio::test]
async fn revoke_already_revoked_is_idempotent() {
    let Some(pool) = setup_pool().await else { return };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let graph = graph_with_role(block, None, user, Relation::Owner).await;
    let out = share_token_service::mint(&pool, TEST_KEY, &graph, user, block, vec![], 3600)
        .await
        .expect("mint");
    share_token_service::revoke(&pool, &graph, user, out.id).await.expect("first revoke");
    // Second revoke is still Ok (idempotent).
    assert!(share_token_service::revoke(&pool, &graph, user, out.id).await.is_ok());
}

#[tokio::test]
async fn revoke_as_editor_returns_403() {
    let Some(pool) = setup_pool().await else { return };
    let owner = fresh_user(&pool).await;
    let editor = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let graph = graph_with_role(block, None, owner, Relation::Owner).await;
    graph.add_tuple(block, user_tuple(Relation::Editor, editor)).await;
    let out = share_token_service::mint(&pool, TEST_KEY, &graph, owner, block, vec![], 3600)
        .await
        .expect("mint");
    let err = share_token_service::revoke(&pool, &graph, editor, out.id)
        .await
        .unwrap_err();
    assert!(matches!(err, devotion_back::error::AppError::Forbidden(ref c) if c == "INSUFFICIENT_ROLE_TO_REVOKE_SHARE"));
}

// =====================================================================
// AC4 — can_guest_access + ensure_can_read/write
// =====================================================================

#[tokio::test]
async fn can_guest_access_target_in_scope_true() {
    let g = PermissionGraph::empty();
    let block = Uuid::new_v4();
    g.add_block(block, None).await;
    assert!(g.can_guest_access(&[block], block).await);
}

#[tokio::test]
async fn can_guest_access_descendant_of_scope_true() {
    let g = PermissionGraph::empty();
    let anchor = Uuid::new_v4();
    let child = Uuid::new_v4();
    g.add_block(anchor, None).await;
    g.add_block(child, Some(anchor)).await;
    assert!(g.can_guest_access(&[anchor], child).await);
}

#[tokio::test]
async fn can_guest_access_sibling_outside_scope_false() {
    let g = PermissionGraph::empty();
    let anchor = Uuid::new_v4();
    let sibling = Uuid::new_v4();
    g.add_block(anchor, None).await;
    g.add_block(sibling, None).await;
    assert!(!g.can_guest_access(&[anchor], sibling).await);
}

#[tokio::test]
async fn can_guest_access_ancestor_of_scope_false() {
    let g = PermissionGraph::empty();
    let parent = Uuid::new_v4();
    let child = Uuid::new_v4();
    g.add_block(parent, None).await;
    g.add_block(child, Some(parent)).await;
    // Guest scoped to the CHILD cannot read the PARENT.
    assert!(!g.can_guest_access(&[child], parent).await);
}

#[tokio::test]
async fn can_guest_access_empty_scope_false() {
    let g = PermissionGraph::empty();
    let block = Uuid::new_v4();
    g.add_block(block, None).await;
    assert!(!g.can_guest_access(&[], block).await);
}

fn guest_identity(token_id: Uuid, scope: Vec<Uuid>, expires_in: i64) -> CallerIdentity {
    CallerIdentity {
        subject_id: token_id,
        subject_type: SubjectType::Guest,
        device_id: None,
        device_level: devotion_back::services::auth::DeviceLevel::Guest,
        allowed_databases: None,
        allowed_dashboards: None,
        allowed_actions: None,
        scoped_blocks: Some(scope),
        expires_at: Some(chrono::Utc::now() + chrono::Duration::seconds(expires_in)),
    }
}

#[tokio::test]
async fn ensure_can_read_guest_in_scope_ok() {
    let g = PermissionGraph::empty();
    let block = Uuid::new_v4();
    g.add_block(block, None).await;
    let guest = guest_identity(Uuid::new_v4(), vec![block], 3600);
    assert!(permission_service::ensure_can_read(&g, &guest, block).await.is_ok());
}

#[tokio::test]
async fn ensure_can_read_guest_out_of_scope_404() {
    let g = PermissionGraph::empty();
    let block = Uuid::new_v4();
    let other = Uuid::new_v4();
    g.add_block(block, None).await;
    g.add_block(other, None).await;
    let guest = guest_identity(Uuid::new_v4(), vec![block], 3600);
    assert!(matches!(
        permission_service::ensure_can_read(&g, &guest, other).await,
        Err(devotion_back::error::AppError::NotFound(_))
    ));
}

#[tokio::test]
async fn ensure_can_read_guest_expired_404() {
    let g = PermissionGraph::empty();
    let block = Uuid::new_v4();
    g.add_block(block, None).await;
    // Already-expired guest identity.
    let guest = guest_identity(Uuid::new_v4(), vec![block], -10);
    assert!(matches!(
        permission_service::ensure_can_read(&g, &guest, block).await,
        Err(devotion_back::error::AppError::NotFound(_))
    ));
}

#[tokio::test]
async fn ensure_can_write_guest_always_404() {
    let g = PermissionGraph::empty();
    let block = Uuid::new_v4();
    g.add_block(block, None).await;
    let guest = guest_identity(Uuid::new_v4(), vec![block], 3600);
    assert!(matches!(
        permission_service::ensure_can_write(&g, &guest, block).await,
        Err(devotion_back::error::AppError::NotFound(_))
    ));
}

// =====================================================================
// AC3 — caller_identity_for_share_token + middleware
// =====================================================================

#[tokio::test]
async fn caller_identity_for_valid_share_token_is_guest() {
    let Some(pool) = setup_pool().await else { return };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let graph = graph_with_role(block, None, user, Relation::Owner).await;
    let out = share_token_service::mint(&pool, TEST_KEY, &graph, user, block, vec![], 3600)
        .await
        .expect("mint");
    let identity = auth::caller_identity_for_share_token(&pool, TEST_KEY, &out.raw_token)
        .await
        .expect("resolve")
        .expect("some identity");
    assert_eq!(identity.subject_type, SubjectType::Guest);
    assert_eq!(identity.subject_id, out.id);
    assert_eq!(identity.scoped_blocks, Some(vec![block]));
}

#[tokio::test]
async fn caller_identity_for_unknown_share_token_is_none() {
    let Some(pool) = setup_pool().await else { return };
    let identity = auth::caller_identity_for_share_token(&pool, TEST_KEY, "nope")
        .await
        .expect("resolve");
    assert!(identity.is_none());
}

async fn whoami(
    caller: Option<axum::Extension<CallerIdentity>>,
) -> axum::Json<serde_json::Value> {
    match caller {
        Some(axum::Extension(c)) => axum::Json(serde_json::json!({
            "subject_id": c.subject_id,
            "subject_type": format!("{:?}", c.subject_type),
        })),
        None => axum::Json(serde_json::json!({ "anonymous": true })),
    }
}

fn guest_router(pool: PgPool) -> Router {
    let state = AuthState {
        pool: pool.clone(),
        hmac_key: TEST_KEY.to_vec(),
    };
    Router::new()
        .route("/api/whoami", get(whoami))
        .layer(axum::middleware::from_fn(
            devotion_back::middleware::auth::caller_identity_middleware,
        ))
        .layer(axum::Extension(state))
        .with_state(pool)
}

async fn mint_for_router(pool: &PgPool) -> (Uuid, String) {
    let user = fresh_user(pool).await;
    let block = insert_block(pool, "page", None).await;
    let graph = graph_with_role(block, None, user, Relation::Owner).await;
    let out = share_token_service::mint(pool, TEST_KEY, &graph, user, block, vec![], 3600)
        .await
        .expect("mint");
    (out.id, out.raw_token)
}

#[tokio::test]
async fn middleware_valid_share_token_query_param_injects_guest_identity() {
    let Some(pool) = setup_pool().await else { return };
    let (_id, raw) = mint_for_router(&pool).await;
    let app = guest_router(pool);
    let res = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/whoami?st={raw}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let json = read_json(res).await;
    assert_eq!(json["subject_type"], "Guest");
}

#[tokio::test]
async fn middleware_valid_share_token_header_injects_guest_identity() {
    let Some(pool) = setup_pool().await else { return };
    let (_id, raw) = mint_for_router(&pool).await;
    let app = guest_router(pool);
    let res = app
        .oneshot(
            Request::builder()
                .uri("/api/whoami")
                .header("x-share-token", raw)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let json = read_json(res).await;
    assert_eq!(json["subject_type"], "Guest");
}

#[tokio::test]
async fn middleware_invalid_share_token_returns_401() {
    let Some(pool) = setup_pool().await else { return };
    let app = guest_router(pool);
    let res = app
        .oneshot(
            Request::builder()
                .uri("/api/whoami?st=garbage-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn middleware_no_token_proceeds_loose() {
    let Some(pool) = setup_pool().await else { return };
    let app = guest_router(pool);
    let res = app
        .oneshot(Request::builder().uri("/api/whoami").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let json = read_json(res).await;
    assert_eq!(json["anonymous"], true);
}

#[tokio::test]
async fn middleware_bearer_user_takes_precedence_over_share_token() {
    let Some(pool) = setup_pool().await else { return };
    // Real user + login → access token.
    let (_uid, email) = fresh_user_with_password(&pool, "correctbatteryhorsestaple").await;
    let login = auth::login(&pool, TEST_KEY, &email, "correctbatteryhorsestaple")
        .await
        .expect("login");
    // Also mint a share token.
    let (_tid, raw) = mint_for_router(&pool).await;
    let app = guest_router(pool);
    let res = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/whoami?st={raw}"))
                .header(header::AUTHORIZATION, format!("Bearer {}", login.access_token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let json = read_json(res).await;
    assert_eq!(json["subject_type"], "User", "Bearer user wins over share token");
}

// =====================================================================
// AC6 — GraphQL guest gating
// =====================================================================

fn build_test_schema(pool: PgPool, graph: std::sync::Arc<PermissionGraph>) -> devotion_back::api::graphql::DevotionSchema {
    let (event_sender, _rx) = tokio::sync::broadcast::channel(16);
    devotion_back::api::graphql::build_schema(pool, event_sender, graph)
}

#[tokio::test]
async fn gql_share_token_context_returns_anchor_for_guest() {
    let Some(pool) = setup_pool().await else { return };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let graph = std::sync::Arc::new(graph_with_role(block, None, user, Relation::Owner).await);
    let out = share_token_service::mint(&pool, TEST_KEY, graph.as_ref(), user, block, vec![], 3600)
        .await
        .expect("mint");
    let guest = auth::caller_identity_for_share_token(&pool, TEST_KEY, &out.raw_token)
        .await
        .expect("resolve")
        .expect("some");
    let schema = build_test_schema(pool, graph);
    let req = async_graphql::Request::new("query { shareTokenContext { objectId blockType scopedBlocks } }")
        .data::<Option<CallerIdentity>>(Some(guest));
    let res = schema.execute(req).await;
    assert!(res.errors.is_empty(), "errors: {:?}", res.errors);
    let data = res.data.into_json().unwrap();
    assert_eq!(data["shareTokenContext"]["objectId"], block.to_string());
    assert_eq!(data["shareTokenContext"]["blockType"], "page");
}

#[tokio::test]
async fn gql_share_token_context_non_guest_errors() {
    let Some(pool) = setup_pool().await else { return };
    let graph = std::sync::Arc::new(PermissionGraph::empty());
    let schema = build_test_schema(pool, graph);
    // No caller (None) → require_caller errors.
    let req = async_graphql::Request::new("query { shareTokenContext { objectId } }")
        .data::<Option<CallerIdentity>>(None);
    let res = schema.execute(req).await;
    assert!(!res.errors.is_empty(), "non-guest must error");
}

#[tokio::test]
async fn gql_block_guest_in_scope_returns_block() {
    let Some(pool) = setup_pool().await else { return };
    let block = insert_block(&pool, "page", None).await;
    let graph = std::sync::Arc::new(PermissionGraph::empty());
    graph.add_block(block, None).await;
    let guest = guest_identity(Uuid::new_v4(), vec![block], 3600);
    let schema = build_test_schema(pool, graph);
    let req = async_graphql::Request::new(format!("query {{ block(id: \"{block}\") {{ id type }} }}"))
        .data::<Option<CallerIdentity>>(Some(guest));
    let res = schema.execute(req).await;
    assert!(res.errors.is_empty(), "errors: {:?}", res.errors);
    let data = res.data.into_json().unwrap();
    assert_eq!(data["block"]["id"], block.to_string());
}

#[tokio::test]
async fn gql_block_guest_out_of_scope_returns_not_found() {
    let Some(pool) = setup_pool().await else { return };
    let in_scope = insert_block(&pool, "page", None).await;
    let out_scope = insert_block(&pool, "page", None).await;
    let graph = std::sync::Arc::new(PermissionGraph::empty());
    graph.add_block(in_scope, None).await;
    graph.add_block(out_scope, None).await;
    let guest = guest_identity(Uuid::new_v4(), vec![in_scope], 3600);
    let schema = build_test_schema(pool, graph);
    let req =
        async_graphql::Request::new(format!("query {{ block(id: \"{out_scope}\") {{ id }} }}"))
            .data::<Option<CallerIdentity>>(Some(guest));
    let res = schema.execute(req).await;
    assert!(!res.errors.is_empty(), "out-of-scope block must 404 for guest");
}

#[tokio::test]
async fn gql_blocks_by_ids_guest_filters_out_of_scope() {
    let Some(pool) = setup_pool().await else { return };
    let in_scope = insert_block(&pool, "page", None).await;
    let out_scope = insert_block(&pool, "page", None).await;
    let graph = std::sync::Arc::new(PermissionGraph::empty());
    graph.add_block(in_scope, None).await;
    graph.add_block(out_scope, None).await;
    let guest = guest_identity(Uuid::new_v4(), vec![in_scope], 3600);
    let schema = build_test_schema(pool, graph);
    let req = async_graphql::Request::new(format!(
        "query {{ blocksByIds(ids: [\"{in_scope}\", \"{out_scope}\"]) {{ id }} }}"
    ))
    .data::<Option<CallerIdentity>>(Some(guest));
    let res = schema.execute(req).await;
    assert!(res.errors.is_empty(), "errors: {:?}", res.errors);
    let data = res.data.into_json().unwrap();
    let arr = data["blocksByIds"].as_array().unwrap();
    assert_eq!(arr.len(), 1, "only the in-scope block survives the filter");
    assert_eq!(arr[0]["id"], in_scope.to_string());
}
