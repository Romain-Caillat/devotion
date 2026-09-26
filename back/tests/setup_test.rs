//! platform/deploy-self-hosted — first-start setup.
//!
//! Setup only opens while the `users` table is empty, which the shared
//! test database never is. Each test therefore runs against its own
//! throwaway database, created next to the test one and dropped after.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use sqlx::PgPool;
use sqlx::migrate::MigrateDatabase;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::read_json;

use devotion_back::services::auth::AuthState;
use devotion_back::services::setup_service::SetupState;

const CODE: &str = "setup-code-for-tests-0123456789";

struct Fresh {
    pool: PgPool,
    url: String,
}

impl Fresh {
    async fn drop_db(self) {
        self.pool.close().await;
        let _ = sqlx::Postgres::force_drop_database(&self.url).await;
    }
}

async fn fresh_database() -> Option<Fresh> {
    let base = std::env::var("TEST_DATABASE_URL").ok()?;
    let (prefix, _) = base.rsplit_once('/')?;
    let name = format!("devotion_setup_{}", Uuid::new_v4().simple());
    let url = format!("{prefix}/{name}");
    sqlx::Postgres::create_database(&url)
        .await
        .expect("create throwaway db");
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(4)
        .connect(&url)
        .await
        .expect("connect throwaway db");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrate");
    Some(Fresh { pool, url })
}

fn app(pool: PgPool, setup: SetupState) -> Router {
    let auth_state = AuthState {
        pool: pool.clone(),
        hmac_key: vec![7u8; 32],
    };
    Router::new()
        .route(
            "/api/setup",
            get(devotion_back::api::rest::setup::status)
                .post(devotion_back::api::rest::setup::complete),
        )
        .route(
            "/api/auth/login",
            axum::routing::post(devotion_back::api::rest::auth::login),
        )
        .route("/api/ready", get(devotion_back::api::rest::health::ready))
        .route("/api/users", get(|| async { "private" }))
        .with_state(pool)
        .layer(axum::middleware::from_fn(
            devotion_back::middleware::auth::caller_identity_middleware,
        ))
        .layer(axum::Extension(auth_state))
        .layer(axum::Extension(devotion_back::services::throttle_service::SignInThrottle::default()))
        .layer(axum::Extension(setup))
        // A fresh database has no tuples: the empty graph is what boot
        // would build from it.
        .layer(axum::Extension(std::sync::Arc::new(
            devotion_back::services::permission_service::PermissionGraph::empty(),
        )))
}

fn post_setup(token: &str, email: &str, password: &str) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri("/api/setup")
        .header("content-type", "application/json")
        .body(Body::from(
            serde_json::json!({ "token": token, "email": email, "password": password }).to_string(),
        ))
        .unwrap()
}

fn get_req(uri: &str) -> Request<Body> {
    Request::builder().uri(uri).body(Body::empty()).unwrap()
}

#[tokio::test]
async fn fresh_install_reports_setup_needed_without_any_identity() {
    let Some(db) = fresh_database().await else {
        return;
    };
    let setup = SetupState::init(&db.pool, None).await.unwrap();
    assert!(setup.token().is_some(), "an empty users table opens setup");
    let res = app(db.pool.clone(), setup)
        .oneshot(get_req("/api/setup"))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(read_json(res).await["data"]["needs_setup"], true);
    db.drop_db().await;
}

#[tokio::test]
async fn setup_creates_the_owner_once_then_closes() {
    let Some(db) = fresh_database().await else {
        return;
    };
    let setup = SetupState::init(&db.pool, Some(CODE.into())).await.unwrap();
    assert_eq!(
        setup.token().as_deref(),
        Some(CODE),
        "a long pinned code is kept"
    );
    let app = app(db.pool.clone(), setup.clone());

    let res = app
        .clone()
        .oneshot(post_setup(
            CODE,
            "owner@example.test",
            "correct horse battery",
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    assert_eq!(
        read_json(res).await["data"]["user"]["email"],
        "owner@example.test"
    );
    assert!(setup.token().is_none(), "the code is spent");

    // The owner administers the instance at once (audit log), no
    // restart needed.
    let is_admin: bool =
        sqlx::query_scalar("SELECT is_admin FROM users WHERE email = 'owner@example.test'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert!(is_admin);

    // The new owner can sign in.
    let login = Request::builder()
        .method("POST")
        .uri("/api/auth/login")
        .header("content-type", "application/json")
        .body(Body::from(
            r#"{"email":"owner@example.test","password":"correct horse battery"}"#,
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(login).await.unwrap().status(),
        StatusCode::OK
    );

    // Setup is now gone, whatever the code.
    let again = app
        .clone()
        .oneshot(post_setup(
            CODE,
            "intruder@example.test",
            "another password",
        ))
        .await
        .unwrap();
    assert_eq!(again.status(), StatusCode::NOT_FOUND);
    let res = app.clone().oneshot(get_req("/api/setup")).await.unwrap();
    assert_eq!(read_json(res).await["data"]["needs_setup"], false);

    // A restart with an account in place keeps setup closed.
    let reboot = SetupState::init(&db.pool, Some(CODE.into())).await.unwrap();
    assert!(reboot.token().is_none());
    db.drop_db().await;
}

#[tokio::test]
async fn wrong_code_and_bad_input_are_refused() {
    let Some(db) = fresh_database().await else {
        return;
    };
    let setup = SetupState::init(&db.pool, None).await.unwrap();
    let code = setup.token().unwrap();
    let app = app(db.pool.clone(), setup);

    let res = app
        .clone()
        .oneshot(post_setup(
            "not-the-code",
            "owner@example.test",
            "correct horse battery",
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert_eq!(read_json(res).await["error"]["code"], "INVALID_SETUP_TOKEN");

    let res = app
        .clone()
        .oneshot(post_setup(&code, "not-an-email", "correct horse battery"))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    let res = app
        .clone()
        .oneshot(post_setup(&code, "owner@example.test", "short"))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(count, 0, "no refused attempt created an account");
    db.drop_db().await;
}

#[tokio::test]
async fn concurrent_setups_create_exactly_one_owner() {
    let Some(db) = fresh_database().await else {
        return;
    };
    let setup = SetupState::init(&db.pool, Some(CODE.into())).await.unwrap();
    let app = app(db.pool.clone(), setup);
    let a = app.clone().oneshot(post_setup(
        CODE,
        "first@example.test",
        "correct horse battery",
    ));
    let b = app.clone().oneshot(post_setup(
        CODE,
        "second@example.test",
        "correct horse battery",
    ));
    let (a, b) = tokio::join!(a, b);
    let mut statuses = [a.unwrap().status(), b.unwrap().status()];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::CREATED, StatusCode::NOT_FOUND]);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
    db.drop_db().await;
}

#[tokio::test]
async fn short_pinned_code_is_replaced_by_a_random_one() {
    let Some(db) = fresh_database().await else {
        return;
    };
    let setup = SetupState::init(&db.pool, Some("1234".into()))
        .await
        .unwrap();
    let token = setup.token().unwrap();
    assert_ne!(token, "1234");
    assert!(token.len() >= 32);
    db.drop_db().await;
}

#[tokio::test]
async fn setup_routes_do_not_open_other_routes() {
    let Some(db) = fresh_database().await else {
        return;
    };
    let setup = SetupState::init(&db.pool, None).await.unwrap();
    let res = app(db.pool.clone(), setup)
        .oneshot(get_req("/api/users"))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    db.drop_db().await;
}

#[tokio::test]
async fn ready_reports_each_check_without_details() {
    let Some(db) = fresh_database().await else {
        return;
    };
    let res = app(db.pool.clone(), SetupState::closed())
        .oneshot(get_req("/api/ready"))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let json = read_json(res).await;
    assert_eq!(json["data"]["status"], "ready");
    assert_eq!(json["data"]["checks"]["database"], "ok");
    assert_eq!(json["data"]["checks"]["storage"], "ok");
    assert!(json["data"]["version"].is_string());

    // A database that is gone answers 503 and names the failed check.
    db.pool.close().await;
    let res = app(db.pool.clone(), SetupState::closed())
        .oneshot(get_req("/api/ready"))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(read_json(res).await["data"]["checks"]["database"], "error");
    db.drop_db().await;
}
