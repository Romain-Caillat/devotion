//! platform/deploy-self-hosted — first-start setup, which creates the
//! owner with a passkey (access/sign-in-without-password).
//!
//! Setup only opens while the `users` table is empty, which the shared
//! test database never is. Each test therefore runs against its own
//! throwaway database, created next to the test one and dropped after.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{get, post};
use serde_json::{Value, json};
use sqlx::PgPool;
use sqlx::migrate::MigrateDatabase;
use tower::ServiceExt;
use uuid::Uuid;
use webauthn_authenticator_rs::WebauthnAuthenticator;
use webauthn_authenticator_rs::softpasskey::SoftPasskey;
use webauthn_rs::prelude::{CreationChallengeResponse, Url};

mod common;
use common::read_json;

use devotion_back::services::auth::AuthState;
use devotion_back::services::passkey_service::PasskeyState;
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

const ORIGIN: &str = "http://localhost:3334";

fn app(pool: PgPool, setup: SetupState) -> Router {
    let auth_state = AuthState {
        pool: pool.clone(),
        hmac_key: vec![7u8; 32],
    };
    let passkeys = PasskeyState::new("localhost", &[ORIGIN.to_string()]).expect("relying party");
    Router::new()
        .route(
            "/api/setup",
            get(devotion_back::api::rest::setup::status)
                .post(devotion_back::api::rest::setup::complete),
        )
        .route(
            "/api/setup/options",
            post(devotion_back::api::rest::setup::options),
        )
        .route(
            "/api/auth/refresh",
            post(devotion_back::api::rest::auth::refresh),
        )
        .route("/api/devices", get(devotion_back::api::rest::devices::list))
        .route("/api/ready", get(devotion_back::api::rest::health::ready))
        .route("/api/users", get(|| async { "private" }))
        .with_state(pool)
        .layer(axum::middleware::from_fn(
            devotion_back::middleware::auth::caller_identity_middleware,
        ))
        .layer(axum::Extension(auth_state))
        .layer(axum::Extension(
            devotion_back::services::throttle_service::SignInThrottle::default(),
        ))
        .layer(axum::Extension(setup))
        .layer(axum::Extension(passkeys))
        // A fresh database has no tuples: the empty graph is what boot
        // would build from it.
        .layer(axum::Extension(std::sync::Arc::new(
            devotion_back::services::permission_service::PermissionGraph::empty(),
        )))
}

fn post_json(uri: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn get_req(uri: &str) -> Request<Body> {
    Request::builder().uri(uri).body(Body::empty()).unwrap()
}

/// The owner's authenticator answering a registration challenge (the
/// software passkey cannot store a discoverable credential; that flag
/// is outside what the signature covers).
fn register(options: &Value) -> Value {
    let mut ccr: CreationChallengeResponse = serde_json::from_value(options.clone()).unwrap();
    let sel = ccr
        .public_key
        .authenticator_selection
        .as_mut()
        .expect("authenticator selection");
    sel.require_resident_key = false;
    sel.resident_key = None;
    let mut key = WebauthnAuthenticator::new(SoftPasskey::new(true));
    let reg = key
        .do_registration(Url::parse(ORIGIN).unwrap(), ccr)
        .expect("register");
    serde_json::to_value(&reg).unwrap()
}

/// Step 1 (code + email) then step 2 (the passkey), as the setup screen does.
async fn begin(app: &Router, code: &str, email: &str) -> (StatusCode, Value) {
    let res = app
        .clone()
        .oneshot(post_json(
            "/api/setup/options",
            json!({ "token": code, "email": email }),
        ))
        .await
        .unwrap();
    let status = res.status();
    (status, read_json(res).await)
}

fn finish_req(challenge: &Value) -> Request<Body> {
    let credential = register(&challenge["data"]["options"]);
    post_json(
        "/api/setup",
        json!({ "ceremonyId": challenge["data"]["ceremonyId"], "credential": credential }),
    )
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
    let json = read_json(res).await;
    assert_eq!(json["data"]["needs_setup"], true);
    assert_eq!(json["data"]["passkeys"], true);
    db.drop_db().await;
}

#[tokio::test]
async fn setup_creates_the_owner_with_a_passkey_once_then_closes() {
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

    let (status, challenge) = begin(&app, CODE, "owner@example.test").await;
    assert_eq!(status, StatusCode::OK, "{challenge}");
    assert!(
        setup.token().is_some(),
        "the code is spent only once the passkey is in"
    );
    let res = app.clone().oneshot(finish_req(&challenge)).await.unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let cookie = res
        .headers()
        .get("set-cookie")
        .expect("the owner is signed in")
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let json = read_json(res).await;
    assert_eq!(json["user"]["email"], "owner@example.test");
    assert!(setup.token().is_none(), "the code is spent");

    // The owner administers the instance at once (audit log), no
    // restart needed.
    let is_admin: bool =
        sqlx::query_scalar("SELECT is_admin FROM users WHERE email = 'owner@example.test'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert!(is_admin);

    // The session is a real one: it refreshes, and this first browser
    // is listed as a trusted device of the owner.
    let refresh = Request::builder()
        .method("POST")
        .uri("/api/auth/refresh")
        .header("cookie", &cookie)
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(refresh).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let access = read_json(res).await["access_token"]
        .as_str()
        .unwrap()
        .to_string();
    let devices = Request::builder()
        .uri("/api/devices")
        .header("authorization", format!("Bearer {access}"))
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(devices).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let list = read_json(res).await;
    let list = list["data"].as_array().unwrap().clone();
    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!(list[0]["kind"], "trusted");

    // Setup is now gone, whatever the code.
    let (status, _) = begin(&app, CODE, "intruder@example.test").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let res = app.clone().oneshot(get_req("/api/setup")).await.unwrap();
    assert_eq!(read_json(res).await["data"]["needs_setup"], false);

    // A restart with an account in place keeps setup closed.
    let reboot = SetupState::init(&db.pool, Some(CODE.into())).await.unwrap();
    assert!(reboot.token().is_none());
    db.drop_db().await;
}

#[tokio::test]
async fn wrong_code_bad_email_and_forged_passkeys_are_refused() {
    let Some(db) = fresh_database().await else {
        return;
    };
    let setup = SetupState::init(&db.pool, None).await.unwrap();
    let code = setup.token().unwrap();
    let app = app(db.pool.clone(), setup);

    let (status, json) = begin(&app, "not-the-code", "owner@example.test").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(json["error"]["code"], "INVALID_SETUP_TOKEN");

    let (status, _) = begin(&app, &code, "not-an-email").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // An answer to a challenge nobody issued creates nothing.
    let (status, challenge) = begin(&app, &code, "owner@example.test").await;
    assert_eq!(status, StatusCode::OK);
    let credential = register(&challenge["data"]["options"]);
    let res = app
        .clone()
        .oneshot(post_json(
            "/api/setup",
            json!({ "ceremonyId": "made-up", "credential": credential }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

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
    let (_, first) = begin(&app, CODE, "first@example.test").await;
    let (_, second) = begin(&app, CODE, "second@example.test").await;
    let a = app.clone().oneshot(finish_req(&first));
    let b = app.clone().oneshot(finish_req(&second));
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
