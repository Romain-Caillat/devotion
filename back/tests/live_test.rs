//! dashboards/live-widgets — who may read the collector's answer, and
//! what happens when it is missing.

use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

mod common;
use common::{as_test_user, connect_pool, create_user, read_json, user_identity};

use devotion_back::api::rest;
use devotion_back::services::auth::{CallerIdentity, DeviceLevel};
use devotion_back::services::live_service::LiveConfig;

const TOKEN: &str = "live-test-token";

/// A stand-in collector that answers only to its token.
async fn collector() -> String {
    let app = Router::new().route(
        "/live",
        get(|headers: HeaderMap| async move {
            if headers.get("x-statut-secret").is_some_and(|v| v == TOKEN) {
                Ok(Json(json!({ "at": 1, "panels": {} })))
            } else {
                Err(StatusCode::FORBIDDEN)
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}/live")
}

async fn read(pool: &PgPool, cfg: LiveConfig, caller: CallerIdentity) -> (StatusCode, Value) {
    let app = as_test_user(
        Router::new()
            .route("/api/live", get(rest::live::read))
            .with_state(pool.clone())
            .layer(Extension(cfg)),
        pool.clone(),
    );
    let mut req = Request::get("/api/live").body(Body::empty()).unwrap();
    req.extensions_mut().insert(caller);
    let res = app.oneshot(req).await.unwrap();
    (res.status(), read_json(res).await)
}

fn config(url: &str, token: &str) -> LiveConfig {
    LiveConfig::new(Some(url.into()), Some(token.into()))
}

#[tokio::test]
async fn only_an_administrator_on_a_trusted_device_reads_it() {
    let Some(pool) = connect_pool("live_access").await else {
        return;
    };
    let url = collector().await;
    let tag = uuid::Uuid::new_v4();
    let admin = create_user(&pool, &format!("admin-{tag}@home.test"), true).await;
    let member = create_user(&pool, &format!("member-{tag}@home.test"), false).await;

    let (status, body) = read(&pool, config(&url, TOKEN), user_identity(admin)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["at"], 1);

    let (status, body) = read(&pool, config(&url, TOKEN), user_identity(member)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"]["code"], "INSUFFICIENT_ROLE_FOR_LIVE");

    let mut wall = user_identity(admin);
    wall.device_level = DeviceLevel::Restricted;
    let (status, _) = read(&pool, config(&url, TOKEN), wall).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_missing_collector_is_said_with_a_code() {
    let Some(pool) = connect_pool("live_missing").await else {
        return;
    };
    let tag = uuid::Uuid::new_v4();
    let admin = create_user(&pool, &format!("admin-{tag}@home.test"), true).await;
    let url = collector().await;
    for (cfg, code) in [
        (LiveConfig::default(), "LIVE_NOT_CONFIGURED"),
        // A URL without its token is not a configuration.
        (
            LiveConfig::new(Some(url.clone()), None),
            "LIVE_NOT_CONFIGURED",
        ),
        (config(&url, "wrong"), "LIVE_UNREACHABLE"),
        (config("http://127.0.0.1:1/live", TOKEN), "LIVE_UNREACHABLE"),
    ] {
        let (status, body) = read(&pool, cfg, user_identity(admin)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{code}");
        assert_eq!(body["error"]["code"], code);
    }
}

#[tokio::test]
async fn a_live_widget_names_a_known_panel_and_no_database() {
    let Some(pool) = connect_pool("live_widget").await else {
        return;
    };
    let app = as_test_user(
        Router::new()
            .route(
                "/api/blocks/dashboards",
                post(rest::blocks::create_dashboard),
            )
            .route("/api/blocks/{id}/widgets", post(rest::blocks::add_widget))
            .with_state(pool.clone()),
        pool.clone(),
    );
    let send = |uri: String, body: Value| {
        let app = app.clone();
        async move {
            let req = Request::post(uri)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap();
            let res = app.oneshot(req).await.unwrap();
            (res.status(), read_json(res).await)
        }
    };
    let (status, body) = send("/api/blocks/dashboards".into(), json!({})).await;
    assert!(status.is_success(), "{body}");
    let dashboard = body["data"]["id"].clone();
    let uri = format!("/api/blocks/{}/widgets", dashboard.as_str().unwrap());

    let live = |config: Value, source: Value| json!({ "type": "live", "dataSourceId": source, "config": config });
    let (status, body) = send(
        uri.clone(),
        live(json!({ "panel": "minecraft" }), Value::Null),
    )
    .await;
    assert!(status.is_success(), "{body}");
    assert_eq!(
        body["data"]["properties"]["layout"][0]["config"]["panel"],
        "minecraft"
    );

    for config in [
        json!({}),
        json!({ "panel": "unknown" }),
        json!({ "panel": "services", "url": "x" }),
    ] {
        let (status, body) = send(uri.clone(), live(config, Value::Null)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["error"]["code"], "VALIDATION_ERROR_WIDGET_CONFIG_LIVE");
    }
    // A block the person can read: an unknown one is a 404 before this rule.
    let source = dashboard;
    let (status, body) = send(uri, live(json!({ "panel": "services" }), source)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        body["error"]["code"],
        "VALIDATION_ERROR_WIDGET_DATA_SOURCE_FORBIDDEN"
    );
}
