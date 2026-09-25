//! access/build-audit-log — an audited action shows up in the journal,
//! the filters narrow it, only administrators read it, and nothing can
//! edit or delete an event.
//!
//! The table is append-only and shared by every test of the run, so
//! each test filters on the fresh ids it minted; nothing counts rows
//! globally.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{get, post};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{connect_pool, read_json, user_identity};

use devotion_back::services::audit_service::{self, Actor, AuditConfig, AuditEvent};
use devotion_back::services::auth::{AuthState, CallerIdentity, DeviceLevel, SubjectType};
use devotion_back::services::permission_service::{
    self, PermissionGraph, PermissionGraphExt, PermissionSubjectType, Relation,
};
use devotion_back::services::{block_service, share_token_service};

const TEST_KEY: &[u8] = &[7u8; 32];
const PASSWORD: &str = "correctbatteryhorsestaple";

async fn setup() -> Option<(PgPool, PermissionGraphExt)> {
    let pool = connect_pool("audit").await?;
    let graph = Arc::new(PermissionGraph::build_from_db(&pool).await.expect("graph"));
    Some((pool, graph))
}

async fn fresh_user(pool: &PgPool, admin: bool) -> (Uuid, String) {
    use argon2::password_hash::rand_core::OsRng;
    use argon2::password_hash::{PasswordHasher, SaltString};
    use argon2::{Algorithm, Argon2, Params, Version};
    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::new(19456, 2, 1, None).unwrap())
        .hash_password(PASSWORD.as_bytes(), &salt)
        .unwrap()
        .to_string();
    let email = format!("audit-{}@example.test", Uuid::new_v4());
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO users (email, password_hash, is_admin) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(&email)
    .bind(&hash)
    .bind(admin)
    .fetch_one(pool)
    .await
    .expect("insert user");
    (id, email)
}

async fn page_owned_by(pool: &PgPool, graph: &PermissionGraph, owner: Uuid) -> Uuid {
    block_service::create_page(pool, Some(owner), Some(graph)).await.unwrap().id
}

fn app(pool: &PgPool, graph: &PermissionGraphExt, caller: CallerIdentity) -> Router {
    Router::new()
        .route("/api/audit", get(devotion_back::api::rest::audit::list))
        .route("/api/auth/login", post(devotion_back::api::rest::auth::login))
        .route(
            "/api/blocks/{id}/permanent",
            axum::routing::delete(devotion_back::api::rest::blocks::permanent_delete_block),
        )
        .with_state(pool.clone())
        .layer(axum::Extension(caller))
        .layer(axum::Extension::<PermissionGraphExt>(graph.clone()))
        .layer(axum::Extension(AuthState { pool: pool.clone(), hmac_key: TEST_KEY.to_vec() }))
        .layer(axum::Extension(devotion_back::services::throttle_service::SignInThrottle::default()))
}

async fn get_audit(pool: &PgPool, graph: &PermissionGraphExt, caller: CallerIdentity, query: &str) -> (StatusCode, Value) {
    let res = app(pool, graph, caller)
        .oneshot(Request::builder().uri(format!("/api/audit?{query}")).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let body = if status == StatusCode::OK { read_json(res).await } else { Value::Null };
    (status, body)
}

fn entries(body: &Value) -> Vec<Value> {
    body["data"]["entries"].as_array().cloned().unwrap_or_default()
}

#[tokio::test]
async fn a_grant_appears_in_the_journal_and_the_filters_narrow_it() {
    let Some((pool, graph)) = setup().await else { return };
    let (admin, _) = fresh_user(&pool, true).await;
    let (owner, owner_email) = fresh_user(&pool, false).await;
    let (friend, friend_email) = fresh_user(&pool, false).await;
    let page = page_owned_by(&pool, &graph, owner).await;

    permission_service::grant(&pool, &graph, owner, page, Relation::Viewer, PermissionSubjectType::User, friend)
        .await
        .unwrap();

    let as_admin = || user_identity(admin);
    let (status, body) = get_audit(&pool, &graph, as_admin(), &format!("object={page}")).await;
    assert_eq!(status, StatusCode::OK);
    let found = entries(&body);
    assert_eq!(found.len(), 1, "{body}");
    let e = &found[0];
    assert_eq!(e["event"], "permission_granted");
    assert_eq!(e["category"], "permissions");
    assert_eq!(e["actorId"], json!(owner));
    assert_eq!(e["actorLabel"], json!(owner_email));
    assert_eq!(e["details"]["subjectLabel"], json!(friend_email));
    assert_eq!(e["details"]["relation"], "viewer");
    // The administrator cannot read the page: no title leaks through
    // the journal.
    assert!(e["objectTitle"].is_null(), "{e}");

    for (query, expected) in [
        (format!("object={page}&category=permissions"), 1),
        (format!("object={page}&category=sharing"), 0),
        (format!("object={page}&event=permission_granted"), 1),
        (format!("object={page}&event=permission_revoked"), 0),
        (format!("object={page}&actor={owner}"), 1),
        (format!("object={page}&actor={admin}"), 0),
        (format!("object={page}&from=2999-01-01T00:00:00Z"), 0),
        (format!("object={page}&to=2000-01-01T00:00:00Z"), 0),
    ] {
        let (status, body) = get_audit(&pool, &graph, as_admin(), &query).await;
        assert_eq!(status, StatusCode::OK, "{query}");
        assert_eq!(entries(&body).len(), expected, "{query}: {body}");
    }

    let (status, _) = get_audit(&pool, &graph, as_admin(), "category=nope").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = get_audit(&pool, &graph, as_admin(), "limit=500").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn the_administrator_sees_titles_only_of_what_they_can_read() {
    let Some((pool, graph)) = setup().await else { return };
    let (admin, _) = fresh_user(&pool, true).await;
    let (owner, _) = fresh_user(&pool, false).await;
    let page = page_owned_by(&pool, &graph, owner).await;
    devotion_back::db::blocks::merge_block_properties(&pool, page, json!({ "title": "Taxes 2025" }))
        .await
        .unwrap();
    permission_service::grant(&pool, &graph, owner, page, Relation::Viewer, PermissionSubjectType::User, admin)
        .await
        .unwrap();

    let (_, body) = get_audit(&pool, &graph, user_identity(admin), &format!("object={page}")).await;
    let found = entries(&body);
    assert_eq!(found.len(), 1, "{body}");
    assert_eq!(found[0]["objectTitle"], "Taxes 2025");
}

#[tokio::test]
async fn only_administrators_read_the_journal() {
    let Some((pool, graph)) = setup().await else { return };
    let (user, _) = fresh_user(&pool, false).await;
    let (status, _) = get_audit(&pool, &graph, user_identity(user), "").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a non-admin must not learn the journal exists");
    let (status, _) = get_audit(&pool, &graph, user_identity(user), "bogus=1&actor=x").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "not even through a malformed query");

    let guest = CallerIdentity {
        subject_id: Uuid::new_v4(),
        subject_type: SubjectType::Guest,
        device_id: None,
        device_level: DeviceLevel::Guest,
        allowed_databases: None,
        allowed_dashboards: None,
        allowed_actions: None,
        scoped_blocks: Some(vec![]),
        expires_at: None,
    };
    let (status, _) = get_audit(&pool, &graph, guest, "").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn nothing_edits_or_deletes_an_event() {
    let Some((pool, _graph)) = setup().await else { return };
    let object = Uuid::new_v4();
    audit_service::record(&pool, AuditEvent::DataExported, Actor::system(), Some(object), json!({})).await;

    let update = sqlx::query("UPDATE audit_events SET event = 'sign_in' WHERE object_id = $1")
        .bind(object)
        .execute(&pool)
        .await;
    assert!(update.is_err(), "UPDATE must be refused");

    let delete = sqlx::query("DELETE FROM audit_events WHERE object_id = $1")
        .bind(object)
        .execute(&pool)
        .await;
    assert!(delete.is_err(), "DELETE must be refused");

    // Even with the purge flag raised, a young event stays, and a
    // retention under the floor is not honoured.
    for days in ["0", "30", "90"] {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("SELECT set_config('devotion.audit_purge', 'on', true), set_config('devotion.audit_retention_days', $1, true)")
            .bind(days)
            .execute(&mut *tx)
            .await
            .unwrap();
        let delete = sqlx::query("DELETE FROM audit_events WHERE object_id = $1")
            .bind(object)
            .execute(&mut *tx)
            .await;
        assert!(delete.is_err(), "DELETE with retention {days} must be refused");
    }

    // A TRUNCATE inside a transaction we roll back: if the trigger ever
    // failed to fire, the rollback still protects the shared table.
    let mut tx = pool.begin().await.unwrap();
    let truncate = sqlx::query("TRUNCATE audit_events").execute(&mut *tx).await;
    assert!(truncate.is_err(), "TRUNCATE must be refused");
    drop(tx);

    let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM audit_events WHERE object_id = $1")
        .bind(object)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn the_purge_drops_only_events_past_the_retention_and_says_so() {
    let Some((pool, _graph)) = setup().await else { return };
    let old = Uuid::new_v4();
    let young = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO audit_events (occurred_at, event, actor_type, object_id) VALUES (now() - interval '400 days', 'data_exported', 'system', $1)",
    )
    .bind(old)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO audit_events (occurred_at, event, actor_type, object_id) VALUES (now() - interval '100 days', 'data_exported', 'system', $1)",
    )
    .bind(young)
    .execute(&pool)
    .await
    .unwrap();

    let deleted = audit_service::purge(&pool, &AuditConfig { retention_days: Some(365) }).await.unwrap();
    assert!(deleted >= 1);

    let count = |id: Uuid| {
        let pool = pool.clone();
        async move {
            let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM audit_events WHERE object_id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap();
            n
        }
    };
    assert_eq!(count(old).await, 0);
    assert_eq!(count(young).await, 1);
    let (purges,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM audit_events WHERE event = 'audit_purged' AND occurred_at > now() - interval '1 minute'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(purges >= 1, "the purge itself is journaled");

    // Retention off: nothing goes.
    assert_eq!(audit_service::purge(&pool, &AuditConfig { retention_days: None }).await.unwrap(), 0);
}

#[test]
fn retention_is_off_by_default_and_never_under_the_floor() {
    assert_eq!(AuditConfig::parse(None).retention_days, None);
    assert_eq!(AuditConfig::parse(Some("0")).retention_days, None);
    assert_eq!(AuditConfig::parse(Some("abc")).retention_days, None);
    assert_eq!(AuditConfig::parse(Some("7")).retention_days, Some(90));
    assert_eq!(AuditConfig::parse(Some("365")).retention_days, Some(365));
}

#[tokio::test]
async fn sign_ins_are_journaled_and_a_failure_names_no_user() {
    let Some((pool, graph)) = setup().await else { return };
    let (user, email) = fresh_user(&pool, false).await;
    let login = |email: String, password: &'static str| {
        let router = app(&pool, &graph, user_identity(Uuid::new_v4()));
        async move {
            router
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/auth/login")
                        .header("content-type", "application/json")
                        .body(Body::from(json!({ "email": email, "password": password }).to_string()))
                        .unwrap(),
                )
                .await
                .unwrap()
                .status()
        }
    };

    let unknown = format!("nobody-{}@example.test", Uuid::new_v4());
    assert_eq!(login(unknown.clone(), PASSWORD).await, StatusCode::UNAUTHORIZED);
    assert_eq!(login(email.clone(), "wrong-password-here").await, StatusCode::UNAUTHORIZED);
    assert_eq!(login(email.clone(), PASSWORD).await, StatusCode::OK);

    let rows: Vec<(String, String, Option<Uuid>)> = sqlx::query_as(
        "SELECT event, actor_type, actor_id FROM audit_events WHERE actor_label IN ($1, $2) ORDER BY id",
    )
    .bind(&unknown)
    .bind(&email)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![
            ("sign_in_failed".into(), "anonymous".into(), None),
            ("sign_in_failed".into(), "anonymous".into(), None),
            ("sign_in".into(), "user".into(), Some(user)),
        ]
    );

    // A password typed into the email field is not kept.
    let typed = format!("hunter2secret{}", Uuid::new_v4().simple());
    assert_eq!(login(typed.clone(), PASSWORD).await, StatusCode::UNAUTHORIZED);
    let (leaks,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM audit_events WHERE actor_label LIKE '%' || $1 || '%' OR details::text LIKE '%' || $1 || '%'",
    )
    .bind(&typed)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(leaks, 0);
}

#[tokio::test]
async fn a_guest_link_opening_is_journaled_once_per_visit() {
    let Some((pool, graph)) = setup().await else { return };
    let (owner, _) = fresh_user(&pool, false).await;
    let page = page_owned_by(&pool, &graph, owner).await;
    let minted = share_token_service::mint(&pool, TEST_KEY, &graph, owner, page, vec![], 3600)
        .await
        .unwrap();

    let opens = (0..4).map(|_| share_token_service::validate(&pool, TEST_KEY, &minted.raw_token));
    for ctx in futures_util::future::join_all(opens).await {
        assert!(ctx.unwrap().is_some());
    }

    let events: Vec<(String,)> =
        sqlx::query_as("SELECT event FROM audit_events WHERE object_id = $1 ORDER BY id")
            .bind(page)
            .fetch_all(&pool)
            .await
            .unwrap();
    let events: Vec<&str> = events.iter().map(|(e,)| e.as_str()).collect();
    assert_eq!(events, vec!["share_link_created", "share_link_opened"]);

    share_token_service::revoke(&pool, &graph, owner, minted.id).await.unwrap();
    // Revoking again changes nothing and journals nothing.
    share_token_service::revoke(&pool, &graph, owner, minted.id).await.unwrap();
    let (revokes,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM audit_events WHERE object_id = $1 AND event = 'share_link_revoked'",
    )
    .bind(page)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(revokes, 1);
}

#[tokio::test]
async fn a_permanent_delete_is_journaled_with_ids_only() {
    let Some((pool, graph)) = setup().await else { return };
    let (admin, _) = fresh_user(&pool, true).await;
    let page = page_owned_by(&pool, &graph, admin).await;
    devotion_back::db::blocks::merge_block_properties(&pool, page, json!({ "title": "Secret plans" }))
        .await
        .unwrap();
    block_service::delete_block(&pool, page).await.unwrap();

    let res = app(&pool, &graph, user_identity(admin))
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/blocks/{page}/permanent"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);

    let (_, body) = get_audit(&pool, &graph, user_identity(admin), &format!("object={page}")).await;
    let found = entries(&body);
    assert_eq!(found.len(), 1, "{body}");
    assert_eq!(found[0]["event"], "permanently_deleted");
    assert_eq!(found[0]["details"]["deletedIds"], json!([page]));
    assert!(!body.to_string().contains("Secret plans"));
}

#[tokio::test]
async fn pages_walk_back_in_time_without_overlap() {
    let Some((pool, graph)) = setup().await else { return };
    let (admin, _) = fresh_user(&pool, true).await;
    let object = Uuid::new_v4();
    for _ in 0..3 {
        audit_service::record(&pool, AuditEvent::DataExported, Actor::user(admin), Some(object), json!({})).await;
    }
    let (_, first) = get_audit(&pool, &graph, user_identity(admin), &format!("object={object}&limit=2")).await;
    let first_ids: Vec<i64> = entries(&first).iter().map(|e| e["id"].as_i64().unwrap()).collect();
    assert_eq!(first_ids.len(), 2);
    assert!(first_ids[0] > first_ids[1], "newest first");
    let before = first["data"]["nextBefore"].as_i64().expect("a next page");

    let (_, second) =
        get_audit(&pool, &graph, user_identity(admin), &format!("object={object}&limit=2&before={before}")).await;
    let second_ids: Vec<i64> = entries(&second).iter().map(|e| e["id"].as_i64().unwrap()).collect();
    assert_eq!(second_ids.len(), 1);
    assert!(second_ids[0] < first_ids[1]);
    assert!(second["data"]["nextBefore"].is_null());
}
