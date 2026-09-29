//! Story 4.1 — auth integration tests.
//!
//! Covers the session surface end-to-end: migration shape,
//! refresh/logout endpoints, single-use rotation, and the
//! `CallerIdentity` extraction middleware. Sessions are opened with
//! the harness helper (there is no password sign-in; passkey sign-in
//! has its own suite). Each test runs
//! against the shared test pool with per-test fresh emails + UUIDs to
//! stay isolation-safe under parallelism.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::routing::{get, post};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{connect_pool, create_user, read_json, session};

use devotion_back::services::auth::{AuthState, CallerIdentity, REFRESH_REUSE_GRACE_SECONDS};

fn fresh_email() -> String {
    format!("user-{}@example.test", Uuid::new_v4())
}

fn make_auth_state(pool: PgPool) -> AuthState {
    AuthState {
        pool,
        hmac_key: HMAC_KEY.to_vec(),
    }
}

const HMAC_KEY: [u8; 32] = [42u8; 32];

/// A fresh user with a live session: `(user_id, access, refresh)`.
async fn signed_in_user(pool: &PgPool) -> (Uuid, String, String) {
    let id = create_user(pool, &fresh_email(), false).await;
    let s = session(pool, &HMAC_KEY, id).await;
    (id, s.access_token, s.refresh_token)
}

fn auth_router(pool: PgPool) -> Router {
    let state = make_auth_state(pool.clone());
    Router::new()
        .route(
            "/api/auth/refresh",
            post(devotion_back::api::rest::auth::refresh),
        )
        .route(
            "/api/auth/logout",
            post(devotion_back::api::rest::auth::logout),
        )
        .route("/api/whoami", get(whoami_handler))
        .layer(axum::middleware::from_fn(
            devotion_back::middleware::auth::caller_identity_middleware,
        ))
        .layer(axum::Extension(state))
        .with_state(pool)
}

/// Tiny test handler that returns 200 with the caller's user_id when
/// CallerIdentity is present, or 200 with `{ "anonymous": true }` when
/// it's absent. Lets us exercise the middleware's loose-vs-strict
/// posture from a single endpoint.
async fn whoami_handler(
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

// ============================================================
// AC1 — migration + uniqueness
// ============================================================

#[tokio::test]
async fn migration_007_creates_users_and_sessions_tables() {
    let Some(pool) = connect_pool("auth").await else {
        return;
    };
    let users_exists: (bool,) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM information_schema.tables WHERE table_name='users')",
    )
    .fetch_one(&pool)
    .await
    .expect("query info_schema");
    let sessions_exists: (bool,) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM information_schema.tables WHERE table_name='sessions')",
    )
    .fetch_one(&pool)
    .await
    .expect("query info_schema");
    assert!(users_exists.0);
    assert!(sessions_exists.0);
}

#[tokio::test]
async fn users_email_unique_constraint_holds() {
    let Some(pool) = connect_pool("auth").await else {
        return;
    };
    let email = fresh_email();
    // First insert succeeds.
    sqlx::query("INSERT INTO users (email) VALUES ($1)")
        .bind(&email)
        .execute(&pool)
        .await
        .expect("first insert");
    // Second insert with same email fails (unique constraint).
    let res = sqlx::query("INSERT INTO users (email) VALUES ($1)")
        .bind(&email)
        .execute(&pool)
        .await;
    assert!(res.is_err(), "second insert with same email must fail");
}

// ============================================================
// AC4 — refresh single-use rotation
// ============================================================

#[tokio::test]
async fn refresh_with_valid_body_token_rotates_and_revokes_old() {
    let Some(pool) = connect_pool("auth").await else {
        return;
    };
    let (_id, _access, refresh_token) = signed_in_user(&pool).await;
    let app = auth_router(pool.clone());

    // Refresh using body channel.
    let body = serde_json::json!({ "refresh_token": refresh_token }).to_string();
    let req = Request::builder()
        .uri("/api/auth/refresh")
        .method("POST")
        .header("content-type", "application/json")
        .body(Body::from(body))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let json = read_json(res).await;
    let new_refresh = json["refresh_token"].as_str().unwrap().to_string();
    assert_ne!(new_refresh, refresh_token, "refresh token must rotate");

    // Re-using the OLD refresh token after the grace window must fail
    // (single-use). Age the rotation past the window first.
    age_sessions(&pool, _id, REFRESH_REUSE_GRACE_SECONDS + 5).await;
    let (status, _) = refresh_call(&app, &refresh_token).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

/// POST /api/auth/refresh with `token` in the body.
async fn refresh_call(app: &Router, token: &str) -> (StatusCode, serde_json::Value) {
    let body = serde_json::json!({ "refresh_token": token }).to_string();
    let req = Request::builder()
        .uri("/api/auth/refresh")
        .method("POST")
        .header("content-type", "application/json")
        .body(Body::from(body))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    (status, read_json(res).await)
}

/// Move every session timestamp of `user` `secs` seconds into the past,
/// keeping the rotation chain linked (a successor's `created_at` equals
/// its predecessor's `revoked_at`).
async fn age_sessions(pool: &PgPool, user: Uuid, secs: i64) {
    sqlx::query(
        "UPDATE sessions
         SET created_at = created_at - make_interval(secs => $2),
             revoked_at = revoked_at - make_interval(secs => $2)
         WHERE user_id = $1",
    )
    .bind(user)
    .bind(secs as f64)
    .execute(pool)
    .await
    .unwrap();
}

/// Two tabs share the refresh cookie and send it at the same instant:
/// both must stay signed in (the loser falls in the grace window).
#[tokio::test]
async fn concurrent_refreshes_with_one_token_both_succeed() {
    let Some(pool) = connect_pool("auth").await else {
        return;
    };
    let (_id, _access, refresh_token) = signed_in_user(&pool).await;
    let app = auth_router(pool.clone());
    let (a, b) = tokio::join!(
        refresh_call(&app, &refresh_token),
        refresh_call(&app, &refresh_token)
    );
    assert_eq!(a.0, StatusCode::OK);
    assert_eq!(b.0, StatusCode::OK);
    // Whichever answered last holds the live head: its token renews.
    let (s1, _) = refresh_call(&app, b.1["refresh_token"].as_str().unwrap()).await;
    let (s2, _) = refresh_call(&app, a.1["refresh_token"].as_str().unwrap()).await;
    assert!(s1 == StatusCode::OK && s2 == StatusCode::OK, "{s1} {s2}");
}

/// Inside the grace window a just-rotated token renews the sign-in and
/// keeps the chain linked: the newest token keeps working afterwards.
#[tokio::test]
async fn rotated_token_within_grace_window_renews() {
    let Some(pool) = connect_pool("auth").await else {
        return;
    };
    let (_id, _access, t0) = signed_in_user(&pool).await;
    let app = auth_router(pool.clone());
    let (s, r1) = refresh_call(&app, &t0).await;
    assert_eq!(s, StatusCode::OK);
    let (s, r2) = refresh_call(&app, &t0).await;
    assert_eq!(
        s,
        StatusCode::OK,
        "a token rotated a moment ago still renews"
    );
    let t2 = r2["refresh_token"].as_str().unwrap();
    assert_ne!(t2, r1["refresh_token"].as_str().unwrap());
    let (s, _) = refresh_call(&app, t2).await;
    assert_eq!(s, StatusCode::OK);
}

/// Past the grace window a rotated token coming back is a replay: it is
/// refused AND the sign-in it belonged to ends (the current token dies).
#[tokio::test]
async fn rotated_token_replayed_after_grace_window_ends_the_sign_in() {
    let Some(pool) = connect_pool("auth").await else {
        return;
    };
    let (id, _access, t0) = signed_in_user(&pool).await;
    let app = auth_router(pool.clone());
    let (s, r1) = refresh_call(&app, &t0).await;
    assert_eq!(s, StatusCode::OK);
    let t1 = r1["refresh_token"].as_str().unwrap().to_string();
    let a1 = r1["access_token"].as_str().unwrap().to_string();
    age_sessions(&pool, id, REFRESH_REUSE_GRACE_SECONDS + 5).await;

    let (s, _) = refresh_call(&app, &t0).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _) = refresh_call(&app, &t1).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "the replay ended the sign-in");
    let req = Request::builder()
        .uri("/api/whoami")
        .header("authorization", format!("Bearer {a1}"))
        .body(Body::empty())
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

/// A sign-out leaves no live successor: a token rotated a moment before
/// it gets no grace and does not bring the session back.
#[tokio::test]
async fn rotated_token_after_logout_gets_no_grace() {
    let Some(pool) = connect_pool("auth").await else {
        return;
    };
    let (_id, _access, t0) = signed_in_user(&pool).await;
    let app = auth_router(pool.clone());
    let (s, r1) = refresh_call(&app, &t0).await;
    assert_eq!(s, StatusCode::OK);
    let a1 = r1["access_token"].as_str().unwrap();
    let req = Request::builder()
        .uri("/api/auth/logout")
        .method("POST")
        .header("authorization", format!("Bearer {a1}"))
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    let (s, _) = refresh_call(&app, &t0).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

/// **Review patch [P8]** — AC4 spec'd a `refresh_with_valid_cookie_*`
/// case alongside the body-channel one. Gates that the cookie path is
/// equally functional (the implementation reads from cookie OR body).
#[tokio::test]
async fn refresh_with_valid_cookie_rotates_token() {
    let Some(pool) = connect_pool("auth").await else {
        return;
    };
    let (_id, _access, refresh_token) = signed_in_user(&pool).await;
    let app = auth_router(pool.clone());

    let refresh_value = refresh_token.clone();

    // Refresh using the cookie (no body).
    let req = Request::builder()
        .uri("/api/auth/refresh")
        .method("POST")
        .header("cookie", format!("refresh_token={refresh_value}"))
        .body(Body::empty())
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let cookie = res.headers().get(header::SET_COOKIE).cloned();
    let json = read_json(res).await;
    let cookie = cookie.expect("Set-Cookie header present");
    let cookie = cookie.to_str().unwrap();
    assert!(cookie.contains("refresh_token="));
    assert!(cookie.contains("HttpOnly"));
    // Story 4.1 review patch P4 — `SameSite=Strict` closes the
    // CSRF-on-refresh vector.
    assert!(cookie.contains("SameSite=Strict"));
    assert!(json["access_token"].as_str().unwrap().len() > 20);
    assert_ne!(json["refresh_token"].as_str().unwrap(), refresh_value);
}

#[tokio::test]
async fn refresh_with_invalid_token_returns_401() {
    let Some(pool) = connect_pool("auth").await else {
        return;
    };
    let app = auth_router(pool);
    let body = serde_json::json!({ "refresh_token": "deadbeefnotreal" }).to_string();
    let req = Request::builder()
        .uri("/api/auth/refresh")
        .method("POST")
        .header("content-type", "application/json")
        .body(Body::from(body))
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

// ============================================================
// AC5 — logout
// ============================================================

#[tokio::test]
async fn logout_revokes_session_and_returns_204() {
    let Some(pool) = connect_pool("auth").await else {
        return;
    };
    let (_id, access_token, _refresh) = signed_in_user(&pool).await;
    let app = auth_router(pool.clone());

    // Logout.
    let req = Request::builder()
        .uri("/api/auth/logout")
        .method("POST")
        .header("authorization", format!("Bearer {access_token}"))
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);

    // The same access token must now fail middleware extraction (401).
    let req = Request::builder()
        .uri("/api/whoami")
        .method("GET")
        .header("authorization", format!("Bearer {access_token}"))
        .body(Body::empty())
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn logout_without_auth_header_returns_204() {
    let Some(pool) = connect_pool("auth").await else {
        return;
    };
    let app = auth_router(pool);
    let req = Request::builder()
        .uri("/api/auth/logout")
        .method("POST")
        .body(Body::empty())
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
}

// ============================================================
// AC6 — CallerIdentity middleware (strict since
// access/enforce-write-authorization)
// ============================================================

#[tokio::test]
async fn middleware_request_without_auth_header_is_refused() {
    let Some(pool) = connect_pool("auth").await else {
        return;
    };
    let app = auth_router(pool);
    let req = Request::builder()
        .uri("/api/whoami")
        .method("GET")
        .body(Body::empty())
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn middleware_with_valid_bearer_injects_user_caller() {
    let Some(pool) = connect_pool("auth").await else {
        return;
    };
    let (user_id, access_token, _refresh) = signed_in_user(&pool).await;
    let app = auth_router(pool.clone());

    // Use it.
    let req = Request::builder()
        .uri("/api/whoami")
        .method("GET")
        .header("authorization", format!("Bearer {access_token}"))
        .body(Body::empty())
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let json = read_json(res).await;
    assert_eq!(json["subject_id"].as_str().unwrap(), user_id.to_string());
    assert_eq!(json["subject_type"].as_str().unwrap(), "User");
}

#[tokio::test]
async fn middleware_with_malformed_authorization_header_returns_401() {
    let Some(pool) = connect_pool("auth").await else {
        return;
    };
    let app = auth_router(pool);
    let req = Request::builder()
        .uri("/api/whoami")
        .method("GET")
        .header("authorization", "NotBearerScheme abc123")
        .body(Body::empty())
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn middleware_with_garbage_bearer_returns_401() {
    let Some(pool) = connect_pool("auth").await else {
        return;
    };
    let app = auth_router(pool);
    let req = Request::builder()
        .uri("/api/whoami")
        .method("GET")
        .header("authorization", "Bearer not-a-real-token")
        .body(Body::empty())
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

/// **Review patch [P8]** — AC6 spec'd `request_with_revoked_session_returns_401`.
/// Gates that the middleware actually filters revoked sessions even
/// when the partial-index optimisation is removed. Today the partial
/// index `WHERE revoked_at IS NULL` makes the lookup miss revoked
/// rows; this test asserts the resulting 401 reaches the client.
#[tokio::test]
async fn middleware_rejects_revoked_session_with_401() {
    let Some(pool) = connect_pool("auth").await else {
        return;
    };
    let (user_id, access_token, _refresh) = signed_in_user(&pool).await;
    let app = auth_router(pool.clone());

    // Verify the token works first.
    let req = Request::builder()
        .uri("/api/whoami")
        .method("GET")
        .header("authorization", format!("Bearer {access_token}"))
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Mark the session row revoked directly via SQL (simulates a
    // logout from another tab / admin session-revoke). Scoped to this
    // test's user: tests run in parallel on one database, so "the
    // latest session" may belong to another test.
    sqlx::query("UPDATE sessions SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL")
        .bind(user_id)
        .execute(&pool)
        .await
        .expect("revoke session");

    let req = Request::builder()
        .uri("/api/whoami")
        .method("GET")
        .header("authorization", format!("Bearer {access_token}"))
        .body(Body::empty())
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

/// **Review patch [P8]** — AC6 spec'd `request_with_expired_access_token_returns_401`.
/// Gates that the middleware enforces `access_expires_at <= now()` —
/// not just relying on the partial-index `revoked_at IS NULL`.
#[tokio::test]
async fn middleware_rejects_expired_access_token_with_401() {
    let Some(pool) = connect_pool("auth").await else {
        return;
    };
    let (user_id, access_token, _refresh) = signed_in_user(&pool).await;
    let app = auth_router(pool.clone());

    // Force-expire the access_token_at on the session row. Scoped to
    // this test's user: tests run in parallel on one database.
    sqlx::query("UPDATE sessions SET access_expires_at = now() - interval '1 minute' WHERE user_id = $1 AND revoked_at IS NULL")
        .bind(user_id)
        .execute(&pool)
        .await
        .expect("expire session");

    let req = Request::builder()
        .uri("/api/whoami")
        .method("GET")
        .header("authorization", format!("Bearer {access_token}"))
        .body(Body::empty())
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

// ============================================================
// polish-errors-lang — the interface language follows the account
// ============================================================

fn language_router(pool: PgPool) -> Router {
    use devotion_back::services::permission_service::{PermissionGraph, PermissionGraphExt};
    let state = make_auth_state(pool.clone());
    Router::new()
        .route(
            "/api/auth/refresh",
            post(devotion_back::api::rest::auth::refresh),
        )
        .route(
            "/api/me/language",
            axum::routing::put(devotion_back::api::rest::auth::set_language),
        )
        .layer(axum::middleware::from_fn(
            devotion_back::middleware::auth::caller_identity_middleware,
        ))
        .layer(axum::middleware::from_fn(
            |mut req: axum::extract::Request, next: axum::middleware::Next| async move {
                req.extensions_mut()
                    .insert::<PermissionGraphExt>(std::sync::Arc::new(PermissionGraph::empty()));
                next.run(req).await
            },
        ))
        .layer(axum::Extension(state))
        .with_state(pool)
}

async fn put_language(
    app: &Router,
    access: Option<&str>,
    language: &str,
) -> (StatusCode, serde_json::Value) {
    let mut req = Request::builder()
        .uri("/api/me/language")
        .method("PUT")
        .header("content-type", "application/json");
    if let Some(token) = access {
        req = req.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let body = serde_json::json!({ "language": language }).to_string();
    let res = app
        .clone()
        .oneshot(req.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let status = res.status();
    (status, read_json(res).await)
}

#[tokio::test]
async fn the_chosen_language_comes_back_with_every_session() {
    let Some(pool) = connect_pool("auth").await else {
        return;
    };
    let (_id, _access, refresh_token) = signed_in_user(&pool).await;
    let app = language_router(pool.clone());

    // Not chosen yet: the device decides.
    let (status, json) = refresh_call(&app, &refresh_token).await;
    assert_eq!(status, StatusCode::OK);
    assert!(json["user"]["language"].is_null(), "{json}");
    let access_now = json["access_token"].as_str().unwrap().to_string();
    let refresh_now = json["refresh_token"].as_str().unwrap().to_string();

    let (status, _) = put_language(&app, Some(&access_now), "en").await;
    assert_eq!(status, StatusCode::OK);
    let (_, json) = refresh_call(&app, &refresh_now).await;
    assert_eq!(
        json["user"]["language"], "en",
        "a new session carries the choice"
    );

    // An unknown language is refused with a code, and changes nothing.
    let access_now = json["access_token"].as_str().unwrap().to_string();
    let refresh_now = json["refresh_token"].as_str().unwrap().to_string();
    let (status, body) = put_language(&app, Some(&access_now), "de").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], "VALIDATION_ERROR_LANGUAGE");
    let (_, json) = refresh_call(&app, &refresh_now).await;
    assert_eq!(json["user"]["language"], "en");

    // Nobody signed in: nothing to store it on.
    let (status, _) = put_language(&app, None, "fr").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}
