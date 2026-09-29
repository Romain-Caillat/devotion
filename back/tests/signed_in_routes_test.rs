//! Saved views and external calendars behind the real door.
//!
//! Their own suites name the caller with a test header. This one runs
//! the real `caller_identity_middleware` with a session opened the way a
//! passkey sign-in opens it (access/sign-in-without-password), so the
//! routes are known to work for a signed-in user and to refuse anyone
//! without a session.

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use axum::routing::{get, post};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{connect_pool, create_user, read_json, session};

use devotion_back::api::rest;
use devotion_back::services::auth::AuthState;
use devotion_back::services::external_calendar_service::ExternalCalendarConfig;
use devotion_back::services::permission_service::{PermissionGraph, PermissionGraphExt};

const KEY: &[u8] = &[11u8; 32];

fn app(pool: PgPool) -> Router {
    let graph_pool = pool.clone();
    Router::new()
        .route("/api/global-views", post(rest::global_views::create))
        .route(
            "/api/global-views/{id}/results",
            get(rest::global_views::results),
        )
        .route(
            "/api/external-calendars",
            get(rest::external_calendars::list).post(rest::external_calendars::create),
        )
        .with_state(pool.clone())
        .layer(axum::middleware::from_fn(
            devotion_back::middleware::auth::caller_identity_middleware,
        ))
        .layer(axum::Extension(AuthState {
            pool,
            hmac_key: KEY.to_vec(),
        }))
        .layer(axum::Extension(ExternalCalendarConfig::default()))
        .layer(axum::middleware::from_fn(
            move |mut req: axum::extract::Request, next: axum::middleware::Next| {
                let pool = graph_pool.clone();
                async move {
                    let graph = PermissionGraph::build_from_db(&pool).await.expect("graph");
                    req.extensions_mut()
                        .insert::<PermissionGraphExt>(std::sync::Arc::new(graph));
                    next.run(req).await
                }
            },
        ))
}

async fn call(
    app: &Router,
    method: Method,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    let req = match body {
        Some(b) => req
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(b.to_string())),
        None => req.body(Body::empty()),
    }
    .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let body = if status.is_success() && status != StatusCode::NO_CONTENT {
        read_json(res).await
    } else {
        Value::Null
    };
    (status, body)
}

#[tokio::test]
async fn a_signed_in_user_reaches_saved_views_and_external_calendars_and_nobody_else_does() {
    let Some(pool) = connect_pool("signed_in_routes").await else {
        return;
    };
    let app = app(pool.clone());
    let user = create_user(
        &pool,
        &format!("routes-{}@example.test", Uuid::new_v4()),
        false,
    )
    .await;
    let token = session(&pool, KEY, user).await.access_token;

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/global-views",
        Some(&token),
        Some(json!({ "title": "Due soon" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let view = body["data"]["id"].as_str().expect("view id").to_string();

    let (status, _) = call(
        &app,
        Method::GET,
        &format!("/api/global-views/{view}/results"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = call(
        &app,
        Method::GET,
        "/api/external-calendars",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["data"].is_array(), "{body}");

    // No session: refused at the door, nothing created, nothing read.
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/global-views",
        None,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(
        &app,
        Method::GET,
        &format!("/api/global-views/{view}/results"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(&app, Method::GET, "/api/external-calendars", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/external-calendars",
        None,
        Some(json!({ "name": "Work", "url": "https://example.org/cal.ics" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // A forged bearer is no better than none.
    let (status, _) = call(
        &app,
        Method::GET,
        "/api/external-calendars",
        Some("not-a-token"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}
