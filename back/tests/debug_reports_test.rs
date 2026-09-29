//! platform/report-ui-feedback — a member sends a report from the debug
//! picker; it is stored apart from pages, written to the reports folder
//! when one is set, read back by an administrator only, and survives
//! the sender's removal from the household.
//!
//! Runs behind the real identity middleware with real sessions.

use std::path::PathBuf;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use axum::routing::post;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{connect_pool, create_user, read_json, session};

use devotion_back::api::rest;
use devotion_back::middleware::auth::{DeviceRoute, device_route};
use devotion_back::services::auth::AuthState;
use devotion_back::services::debug_report_service::DebugReportsConfig;
use devotion_back::services::permission_service::{PermissionGraph, PermissionGraphExt};

const KEY: &[u8] = &[13u8; 32];

fn app(pool: PgPool, cfg: DebugReportsConfig) -> Router {
    let graph_pool = pool.clone();
    Router::new()
        .route(
            "/api/debug-reports",
            post(rest::debug_reports::create).get(rest::debug_reports::list),
        )
        .with_state(pool.clone())
        .layer(axum::middleware::from_fn(
            devotion_back::middleware::auth::caller_identity_middleware,
        ))
        .layer(axum::Extension(AuthState {
            pool,
            hmac_key: KEY.to_vec(),
        }))
        .layer(axum::Extension(cfg))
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
    let body = if status.is_success() {
        read_json(res).await
    } else {
        Value::Null
    };
    (status, body)
}

fn report(prompt: &str) -> Value {
    json!({
        "prompt": prompt,
        "elements": [{
            "tag": "button",
            "id": "save",
            "classes": ["btn", "primary"],
            "text": "Save",
            "path": "main > div:nth-of-type(2) > button#save",
            "components": ["SaveButton", "SettingsView"],
            "rect": { "x": 10.0, "y": 20.0, "width": 80.0, "height": 32.0 },
            "html": "<button id=\"save\"><img src=\"/api/files/f1?exp=1&sig=SECRETSIG\">Save</button>"
        }],
        "context": {
            "url": "http://localhost:3334/page/1?st=SECRETTOKEN",
            "route": "/page/1",
            "viewport": { "width": 1280.0, "height": 800.0, "devicePixelRatio": 2.0 },
            "userAgent": "test-agent",
            "theme": "dark",
            "language": "fr",
            "console": [{ "level": "error", "message": "boom", "at": "2026-09-27T10:00:00Z" }]
        }
    })
}

fn temp_dir() -> PathBuf {
    std::env::temp_dir().join(format!("devotion-debug-reports-{}", Uuid::new_v4()))
}

#[tokio::test]
async fn a_member_sends_a_report_the_admin_reads_it_and_the_folder_gets_the_file() {
    let Some(pool) = connect_pool("debug_reports").await else {
        return;
    };
    let dir = temp_dir();
    let app = app(
        pool.clone(),
        DebugReportsConfig::with_dir(Some(dir.clone())),
    );
    let started = chrono::Utc::now() - chrono::Duration::seconds(1);
    let admin = create_user(
        &pool,
        &format!("dbg-admin-{}@example.test", Uuid::new_v4()),
        true,
    )
    .await;
    let member_email = format!("dbg-member-{}@example.test", Uuid::new_v4());
    let member = create_user(&pool, &member_email, false).await;
    let admin_token = session(&pool, KEY, admin).await.access_token;
    let member_token = session(&pool, KEY, member).await.access_token;

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/debug-reports",
        Some(&member_token),
        Some(report("  The button is cut off  ")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let id = body["data"]["id"].as_str().expect("report id").to_string();
    // The server says who sent it; secrets never make it to storage.
    assert_eq!(body["data"]["userEmail"], member_email.as_str());
    assert_eq!(body["data"]["prompt"], "The button is cut off");
    let stored = body.to_string();
    assert!(
        !stored.contains("SECRETSIG") && !stored.contains("SECRETTOKEN"),
        "{stored}"
    );

    // The folder holds exactly this report, readable as JSON.
    let files: Vec<_> = std::fs::read_dir(&dir)
        .expect("reports folder")
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    assert!(files[0].to_string_lossy().ends_with(&format!("{id}.json")));
    let on_disk: Value = serde_json::from_slice(&std::fs::read(&files[0]).unwrap()).unwrap();
    assert_eq!(on_disk["id"], id.as_str());
    assert_eq!(
        on_disk["elements"][0]["path"],
        "main > div:nth-of-type(2) > button#save"
    );
    assert_eq!(on_disk["prompt"], "The button is cut off");

    // An administrator lists it; the member does not see the list at all.
    let since = urlencode(&started.to_rfc3339());
    let (status, body) = call(
        &app,
        Method::GET,
        &format!("/api/debug-reports?since={since}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let listed = body["data"].as_array().unwrap();
    assert!(listed.iter().any(|r| r["id"] == id.as_str()), "{body}");
    let (status, _) = call(
        &app,
        Method::GET,
        "/api/debug-reports",
        Some(&member_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &app,
        Method::GET,
        "/api/debug-reports?bogus=1",
        Some(&member_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "deny before validating");

    // Nobody signed in: refused at the door, nothing stored.
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/debug-reports",
        None,
        Some(report("anon")),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(&app, Method::GET, "/api/debug-reports", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Removing the member (their account row goes) keeps the report.
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(member)
        .execute(&pool)
        .await
        .expect("remove member");
    let (status, body) = call(
        &app,
        Method::GET,
        &format!("/api/debug-reports?since={since}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let kept = body["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id.as_str())
        .cloned()
        .expect("kept");
    assert_eq!(kept["userId"], Value::Null);
    assert_eq!(kept["userEmail"], member_email.as_str());

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn malformed_reports_are_refused_and_nothing_is_written() {
    let Some(pool) = connect_pool("debug_reports").await else {
        return;
    };
    let dir = temp_dir();
    let app = app(
        pool.clone(),
        DebugReportsConfig::with_dir(Some(dir.clone())),
    );
    let member = create_user(
        &pool,
        &format!("dbg-bad-{}@example.test", Uuid::new_v4()),
        false,
    )
    .await;
    let token = session(&pool, KEY, member).await.access_token;

    let mut stray = report("x");
    stray["isAdmin"] = json!(true);
    let mut none = report("x");
    none["elements"] = json!([]);
    let mut too_many = report("x");
    too_many["elements"] = json!(vec![report("x")["elements"][0].clone(); 11]);
    for (label, body) in [
        ("stray field", stray),
        ("no element", none),
        ("eleven elements", too_many),
    ] {
        let (status, _) = call(
            &app,
            Method::POST,
            "/api/debug-reports",
            Some(&token),
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{label}");
    }
    assert!(!dir.exists(), "no file for a refused report");
}

#[test]
fn restricted_devices_never_reach_debug_reports() {
    assert_eq!(
        device_route(&Method::POST, "/api/debug-reports"),
        DeviceRoute::Hidden
    );
    assert_eq!(
        device_route(&Method::GET, "/api/debug-reports"),
        DeviceRoute::Hidden
    );
}

fn urlencode(s: &str) -> String {
    s.replace('+', "%2B").replace(':', "%3A")
}
