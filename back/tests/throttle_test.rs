//! access/rate-limit-sign-in — the doors that take a guessable secret
//! (setup code, device pairing, recovery links, CalDAV app passwords)
//! refuse a burst of wrong guesses with 429 + `Retry-After`, and the
//! journal gets one short trace per lockout, not one line per attempt.
//! (Passkey sign-in and new-device requests: see `passkeys_test`.)
//!
//! Each test builds its own router (so its own in-memory throttle) and
//! uses a random client address, so parallel tests and earlier runs on
//! the shared database never share a bucket or an audit row.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use axum::Router;
use axum::body::Body;
use axum::extract::{ConnectInfo, Request};
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::routing::post;
use base64::Engine;
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{connect_pool, create_user, read_json};

use devotion_back::services::auth::AuthState;
use devotion_back::services::passkey_service::PasskeyState;
use devotion_back::services::recovery_service;
use devotion_back::services::setup_service::SetupState;
use devotion_back::services::throttle_service::{
    ACCOUNT_POLICY, ADDRESS_POLICY, Policy, SignInThrottle,
};

const KEY: [u8; 32] = [7u8; 32];
const ORIGIN: &str = "http://localhost:3334";

fn random_ip() -> IpAddr {
    let b = Uuid::new_v4().into_bytes();
    // 100.64.0.0/10 (shared address space): never a real client here.
    IpAddr::V4(Ipv4Addr::new(100, 64 + (b[0] & 0x3f), b[1], b[2].max(1)))
}

/// A three-failure address budget, to keep the loops short.
const SMALL: u32 = 3;

fn small_address_budget(trusted: Option<&str>) -> SignInThrottle {
    SignInThrottle::with_policies(
        trusted,
        ACCOUNT_POLICY,
        Policy {
            free: SMALL,
            ..ADDRESS_POLICY
        },
        std::sync::Arc::new(std::time::Instant::now),
    )
}

/// The routes under test, served as `main.rs` serves them: every request
/// carries the socket peer (`peer`) as `ConnectInfo`.
fn app(pool: PgPool, throttle: SignInThrottle, peer: IpAddr) -> Router {
    Router::new()
        .route(
            "/api/auth/recover/options",
            post(devotion_back::api::rest::recovery::options),
        )
        .route(
            "/api/setup/options",
            post(devotion_back::api::rest::setup::options),
        )
        .route(
            "/api/devices/pair",
            post(devotion_back::api::rest::devices::pair),
        )
        .merge(devotion_back::api::dav::routes())
        .with_state(pool.clone())
        .layer(axum::middleware::from_fn(
            devotion_back::middleware::auth::caller_identity_middleware,
        ))
        .layer(axum::Extension(AuthState {
            pool,
            hmac_key: KEY.to_vec(),
        }))
        .layer(axum::Extension(throttle))
        .layer(axum::Extension(SetupState::open_with(
            "the-real-setup-code-0123456789".into(),
        )))
        .layer(axum::Extension(
            PasskeyState::new("localhost", &[ORIGIN.to_string()]).expect("relying party"),
        ))
        // The graph is a required extension on setup and CalDAV; these
        // tests only exercise throttling, so the empty graph suffices.
        .layer(axum::Extension(std::sync::Arc::new(
            devotion_back::services::permission_service::PermissionGraph::empty(),
        )))
        .layer(axum::middleware::from_fn(
            move |mut req: Request, next: Next| async move {
                req.extensions_mut()
                    .insert(ConnectInfo(SocketAddr::new(peer, 40000)));
                next.run(req).await
            },
        ))
}

async fn post_json(
    app: &Router,
    uri: &str,
    body: serde_json::Value,
    forwarded: Option<&str>,
) -> axum::response::Response {
    let mut req = Request::builder()
        .uri(uri)
        .method("POST")
        .header("content-type", "application/json");
    if let Some(f) = forwarded {
        req = req.header("x-forwarded-for", f);
    }
    app.clone()
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap()
}

async fn seed_user(pool: &PgPool) -> String {
    let email = format!("throttle-{}@example.test", Uuid::new_v4());
    create_user(pool, &email, false).await;
    email
}

/// A real recovery link's secret for `email`.
async fn live_link(pool: &PgPool, email: &str) -> String {
    let link = recovery_service::issue(pool, &KEY, email, ORIGIN)
        .await
        .expect("issue link");
    link.url.split("token=").nth(1).unwrap().to_string()
}

async fn try_link(app: &Router, token: &str, forwarded: Option<&str>) -> StatusCode {
    post_json(
        app,
        "/api/auth/recover/options",
        serde_json::json!({ "token": token }),
        forwarded,
    )
    .await
    .status()
}

/// Lockout rows written for this client address.
async fn lockouts_for(pool: &PgPool, ip: IpAddr) -> Vec<serde_json::Value> {
    let rows: Vec<(Option<String>, serde_json::Value)> = sqlx::query_as(
        "SELECT actor_label, details FROM audit_events
         WHERE event = 'sign_in_locked' AND details->>'address' = $1 ORDER BY id",
    )
    .bind(ip.to_string())
    .fetch_all(pool)
    .await
    .unwrap();
    rows.into_iter()
        .map(|(label, details)| serde_json::json!({ "label": label, "details": details }))
        .collect()
}

fn retry_after(res: &axum::response::Response) -> u64 {
    res.headers()
        .get(header::RETRY_AFTER)
        .expect("Retry-After on a 429")
        .to_str()
        .unwrap()
        .parse()
        .unwrap()
}

#[tokio::test]
async fn a_hundred_wrong_recovery_links_are_refused_and_leave_one_lockout_row() {
    let Some(pool) = connect_pool("throttle").await else {
        return;
    };
    let email = seed_user(&pool).await;
    let ip = random_ip();
    let app = app(pool.clone(), SignInThrottle::default(), ip);

    let mut statuses = Vec::new();
    for i in 0..100 {
        statuses.push(try_link(&app, &format!("guess-{i}"), None).await);
    }
    let unauthorized = statuses
        .iter()
        .filter(|s| **s == StatusCode::UNAUTHORIZED)
        .count();
    let refused = statuses
        .iter()
        .filter(|s| **s == StatusCode::TOO_MANY_REQUESTS)
        .count();
    assert_eq!(
        unauthorized, 20,
        "twenty guesses are checked, then the address is locked"
    );
    assert_eq!(refused, 80);

    // A real link does not get in from that address while the lock holds.
    let token = live_link(&pool, &email).await;
    let res = post_json(
        &app,
        "/api/auth/recover/options",
        serde_json::json!({ "token": token }),
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
    let wait = retry_after(&res);
    assert!((1..=30).contains(&wait), "first lock is 30 s, got {wait}");
    let json = read_json(res).await;
    assert_eq!(json["error"]["code"], "TOO_MANY_ATTEMPTS");
    assert_eq!(json["error"]["details"]["retryAfterSeconds"], wait);

    // The journal: one lockout, nothing per refusal.
    let rows = lockouts_for(&pool, ip).await;
    assert_eq!(rows.len(), 1, "one lockout row, got {rows:?}");
    assert_eq!(rows[0]["details"]["surface"], "recovery");
    assert_eq!(rows[0]["details"]["scope"], "address");
}

#[tokio::test]
async fn forwarded_for_from_an_untrusted_peer_does_not_dodge_the_address_lock() {
    let Some(pool) = connect_pool("throttle").await else {
        return;
    };
    let ip = random_ip();
    // No trusted proxy: rotating X-Forwarded-For changes nothing.
    let app = app(pool.clone(), small_address_budget(None), ip);
    let mut refused = false;
    for i in 0..(SMALL + 2) {
        let spoof = format!("198.51.100.{}", i + 1);
        refused |= try_link(&app, &format!("guess-{i}"), Some(&spoof)).await
            == StatusCode::TOO_MANY_REQUESTS;
    }
    assert!(refused);
}

#[tokio::test]
async fn behind_a_trusted_proxy_each_client_has_its_own_budget() {
    let Some(pool) = connect_pool("throttle").await else {
        return;
    };
    let proxy = random_ip();
    let app = app(
        pool.clone(),
        small_address_budget(Some(&proxy.to_string())),
        proxy,
    );
    let (a, b) = (random_ip(), random_ip());
    for i in 0..SMALL {
        assert_eq!(
            try_link(&app, &format!("guess-{i}"), Some(&a.to_string())).await,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        try_link(&app, "one-more", Some(&a.to_string())).await,
        StatusCode::TOO_MANY_REQUESTS,
        "client A is locked"
    );
    assert_eq!(
        try_link(&app, "one-more", Some(&b.to_string())).await,
        StatusCode::UNAUTHORIZED,
        "client B is not"
    );
    assert_eq!(
        lockouts_for(&pool, a).await.len(),
        1,
        "the lockout names the real client"
    );
}

#[tokio::test]
async fn wrong_setup_codes_are_throttled_per_address() {
    let Some(pool) = connect_pool("throttle").await else {
        return;
    };
    let ip = random_ip();
    let app = app(pool.clone(), SignInThrottle::default(), ip);
    let body = serde_json::json!({ "token": "a-wrong-guess", "email": "me@example.test" });
    for _ in 0..20 {
        assert_eq!(
            post_json(&app, "/api/setup/options", body.clone(), None)
                .await
                .status(),
            StatusCode::FORBIDDEN
        );
    }
    let res = post_json(&app, "/api/setup/options", body, None).await;
    assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(retry_after(&res) >= 1);
    let rows = lockouts_for(&pool, ip).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["details"]["surface"], "setup");
}

#[tokio::test]
async fn wrong_pairing_codes_are_throttled_per_address() {
    let Some(pool) = connect_pool("throttle").await else {
        return;
    };
    let ip = random_ip();
    let app = app(pool.clone(), SignInThrottle::default(), ip);
    for i in 0..20 {
        let res = post_json(
            &app,
            "/api/devices/pair",
            serde_json::json!({ "code": format!("guess-{i}") }),
            None,
        )
        .await;
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    }
    let res = post_json(
        &app,
        "/api/devices/pair",
        serde_json::json!({ "code": "one-more" }),
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
    let rows = lockouts_for(&pool, ip).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["details"]["surface"], "pairing");
}

#[tokio::test]
async fn wrong_app_passwords_lock_caldav_but_not_the_other_doors() {
    let Some(pool) = connect_pool("throttle").await else {
        return;
    };
    let email = seed_user(&pool).await;
    let ip = random_ip();
    let app = app(pool.clone(), SignInThrottle::default(), ip);
    let basic = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("{email}:not-an-app-password"))
    );
    let propfind = || {
        Request::builder()
            .method("PROPFIND")
            .uri("/dav/")
            .header(header::AUTHORIZATION, basic.as_str())
            .header("Depth", "0")
            .body(Body::empty())
            .unwrap()
    };
    for _ in 0..5 {
        let res = app.clone().oneshot(propfind()).await.unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    }
    let res = app.clone().oneshot(propfind()).await.unwrap();
    assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(retry_after(&res) >= 1);

    // A request without credentials is how clients discover sign-in: it
    // still gets the 401 challenge, never counted.
    let bare = Request::builder()
        .method("PROPFIND")
        .uri("/dav/")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(bare).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    // The web doors of the same address are their own buckets.
    let token = live_link(&pool, &email).await;
    assert_eq!(try_link(&app, &token, None).await, StatusCode::OK);

    let rows = lockouts_for(&pool, ip).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["details"]["surface"], "app_password");
}
