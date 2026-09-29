//! calendar-server/ingest-external-calendars — the HTTP routes against a
//! feed served on 127.0.0.1 (private addresses allowed by the test
//! config, except where the guard itself is under test).

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::routing::{delete, get, post};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{connect_pool, user_identity};

use devotion_back::api::rest;
use devotion_back::middleware::auth::{DeviceRoute, device_route};
use devotion_back::services::auth::{CallerIdentity, SubjectType};
use devotion_back::services::external_calendar_service::ExternalCalendarConfig;
use devotion_back::services::permission_service::{PermissionGraph, PermissionGraphExt};

/// `x-test-user` names the caller; `x-test-guest` makes it a share-link
/// guest; neither = no identity.
fn app(pool: PgPool, allow_private: bool) -> Router {
    use axum::extract::Request as AxumRequest;
    use axum::middleware::Next;
    let cfg = ExternalCalendarConfig {
        allow_private,
        ..ExternalCalendarConfig::default()
    };
    let graph_pool = pool.clone();
    Router::new()
        .route(
            "/api/external-calendars",
            get(rest::external_calendars::list).post(rest::external_calendars::create),
        )
        .route(
            "/api/external-calendars/events",
            get(rest::external_calendars::events),
        )
        .route(
            "/api/external-calendars/{id}",
            delete(rest::external_calendars::delete),
        )
        .route(
            "/api/external-calendars/{id}/refresh",
            post(rest::external_calendars::refresh),
        )
        .with_state(pool)
        .layer(axum::Extension(cfg))
        .layer(axum::middleware::from_fn(
            move |mut req: AxumRequest, next: Next| {
                let pool = graph_pool.clone();
                async move {
                    let header = |req: &AxumRequest, name: &str| {
                        req.headers()
                            .get(name)
                            .and_then(|v| v.to_str().ok())
                            .and_then(|v| v.parse::<Uuid>().ok())
                    };
                    let (user, guest) = (header(&req, "x-test-user"), header(&req, "x-test-guest"));
                    if let Some(user) = user {
                        req.extensions_mut().insert(user_identity(user));
                    } else if let Some(guest) = guest {
                        let identity = CallerIdentity {
                            subject_type: SubjectType::Guest,
                            ..user_identity(guest)
                        };
                        req.extensions_mut().insert(identity);
                    }
                    let graph = PermissionGraph::build_from_db(&pool).await.expect("graph");
                    req.extensions_mut()
                        .insert::<PermissionGraphExt>(Arc::new(graph));
                    next.run(req).await
                }
            },
        ))
}

#[derive(Clone, Copy)]
enum Caller {
    User(Uuid),
    Guest(Uuid),
    Nobody,
}

async fn call_with(
    pool: &PgPool,
    allow_private: bool,
    caller: Caller,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    match caller {
        Caller::User(u) => req = req.header("x-test-user", u.to_string()),
        Caller::Guest(g) => req = req.header("x-test-guest", g.to_string()),
        Caller::Nobody => {}
    }
    let req = match body {
        Some(b) => req
            .header("content-type", "application/json")
            .body(Body::from(b.to_string()))
            .unwrap(),
        None => req.body(Body::empty()).unwrap(),
    };
    let res = app(pool.clone(), allow_private).oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .unwrap();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, body)
}

async fn call(
    pool: &PgPool,
    user: Uuid,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    call_with(pool, true, Caller::User(user), method, uri, body).await
}

async fn seed_user(pool: &PgPool) -> Uuid {
    sqlx::query_scalar("INSERT INTO users (email) VALUES ($1) RETURNING id")
        .bind(format!("ext-{}@example.test", Uuid::new_v4()))
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A feed server whose answer the test can change: (status, body).
type Feed = Arc<Mutex<(u16, String)>>;

async fn serve_feed(initial: String) -> (String, Feed) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let feed: Feed = Arc::new(Mutex::new((200, initial)));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let served = feed.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let (status, body) = served.lock().unwrap().clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let _ = sock.read(&mut buf).await;
                let reply = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: text/calendar\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(reply.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    // A secret-looking path, like a Google or iCloud private address.
    (
        format!("http://{addr}/calendar/ical/private-s3cr3t-token/basic.ics"),
        feed,
    )
}

fn ics(events: &str) -> String {
    format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\n{events}END:VCALENDAR\r\n")
}

/// A weekly event starting next Monday-ish, and a one-off tomorrow.
fn feed_body() -> (String, chrono::DateTime<chrono::Utc>) {
    let base = (chrono::Utc::now() + chrono::Duration::days(1))
        .date_naive()
        .and_hms_opt(9, 0, 0)
        .unwrap()
        .and_utc();
    let stamp = base.format("%Y%m%dT%H%M%SZ").to_string();
    let body = ics(&format!(
        "BEGIN:VEVENT\r\nUID:weekly@test\r\nSUMMARY:Team sync\r\nDTSTART:{stamp}\r\nDURATION:PT30M\r\n\
         RRULE:FREQ=WEEKLY;COUNT=4\r\nEND:VEVENT\r\n\
         BEGIN:VEVENT\r\nUID:once@test\r\nSUMMARY:Dentist\r\nLOCATION:Main street\r\nDTSTART:{stamp}\r\n\
         DTEND:{}\r\nEND:VEVENT\r\n",
        (base + chrono::Duration::hours(1)).format("%Y%m%dT%H%M%SZ")
    ));
    (body, base)
}

fn range(from: chrono::DateTime<chrono::Utc>, days: i64) -> String {
    let fmt = |d: chrono::DateTime<chrono::Utc>| d.format("%Y-%m-%dT%H:%M:%SZ").to_string();
    format!(
        "/api/external-calendars/events?from={}&to={}",
        fmt(from - chrono::Duration::days(1)),
        fmt(from + chrono::Duration::days(days))
    )
}

#[tokio::test]
async fn subscribing_shows_expanded_events_to_the_owner_only() {
    let Some(pool) = connect_pool("external_calendars_test").await else {
        return;
    };
    let owner = seed_user(&pool).await;
    let other = seed_user(&pool).await;
    let (url, _feed) = serve_feed(feed_body().0).await;
    let start = feed_body().1;

    let (status, body) = call(
        &pool,
        owner,
        Method::POST,
        "/api/external-calendars",
        Some(json!({ "name": "Work", "url": url })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let id = body["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(body["data"]["eventCount"], 5);
    assert_eq!(body["data"]["host"], "127.0.0.1");
    assert!(
        !body.to_string().contains("s3cr3t"),
        "the address must never come back"
    );

    let (status, list) = call(&pool, owner, Method::GET, "/api/external-calendars", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["data"].as_array().unwrap().len(), 1);
    assert!(!list.to_string().contains("s3cr3t"));

    let (status, events) = call(&pool, owner, Method::GET, &range(start, 40), None).await;
    assert_eq!(status, StatusCode::OK, "{events}");
    let events = events["data"]["events"].as_array().unwrap().clone();
    assert_eq!(
        events.iter().filter(|e| e["uid"] == "weekly@test").count(),
        4
    );
    let dentist = events.iter().find(|e| e["uid"] == "once@test").unwrap();
    assert_eq!(dentist["title"], "Dentist");
    assert_eq!(dentist["location"], "Main street");
    assert_eq!(dentist["calendarId"], id.as_str());

    // Another user: nothing listed, nothing readable, nothing to touch.
    let (_, list) = call(&pool, other, Method::GET, "/api/external-calendars", None).await;
    assert_eq!(list["data"], json!([]));
    let (_, events) = call(&pool, other, Method::GET, &range(start, 40), None).await;
    assert_eq!(events["data"]["events"], json!([]));
    let (status, _) = call(
        &pool,
        other,
        Method::POST,
        &format!("/api/external-calendars/{id}/refresh"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &pool,
        other,
        Method::DELETE,
        &format!("/api/external-calendars/{id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Share-link guests and anonymous callers get nothing either.
    for caller in [Caller::Guest(owner), Caller::Nobody] {
        let (status, _) =
            call_with(&pool, true, caller, Method::GET, &range(start, 40), None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let (status, _) = call_with(
            &pool,
            true,
            caller,
            Method::GET,
            "/api/external-calendars",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    // The owner removes it: the events go with it.
    let (status, _) = call(
        &pool,
        owner,
        Method::DELETE,
        &format!("/api/external-calendars/{id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, events) = call(&pool, owner, Method::GET, &range(start, 40), None).await;
    assert_eq!(events["data"]["events"], json!([]));
}

#[tokio::test]
async fn refresh_replaces_events_and_a_failure_keeps_the_last_ones() {
    let Some(pool) = connect_pool("external_calendars_test").await else {
        return;
    };
    let owner = seed_user(&pool).await;
    let (body, start) = feed_body();
    let (url, feed) = serve_feed(body).await;
    let (_, created) = call(
        &pool,
        owner,
        Method::POST,
        "/api/external-calendars",
        Some(json!({ "name": "Home", "url": url })),
    )
    .await;
    let id = created["data"]["id"].as_str().unwrap().to_string();

    // The one-off is cancelled upstream.
    *feed.lock().unwrap() = (
        200,
        ics(&format!(
            "BEGIN:VEVENT\r\nUID:once@test\r\nSUMMARY:Dentist\r\nDTSTART:{}\r\nEND:VEVENT\r\n",
            start.format("%Y%m%dT%H%M%SZ")
        )),
    );
    let (status, refreshed) = call(
        &pool,
        owner,
        Method::POST,
        &format!("/api/external-calendars/{id}/refresh"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{refreshed}");
    assert_eq!(refreshed["data"]["eventCount"], 1);
    assert_eq!(refreshed["data"]["lastError"], Value::Null);

    // Upstream breaks: the last good events stay, the error is told
    // without the address.
    *feed.lock().unwrap() = (500, String::new());
    let (status, refreshed) = call(
        &pool,
        owner,
        Method::POST,
        &format!("/api/external-calendars/{id}/refresh"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let error = refreshed["data"]["lastError"].as_str().unwrap();
    assert!(error.contains("500"), "{error}");
    // The screen says it in its own language, from the code and status.
    assert_eq!(
        refreshed["data"]["lastErrorCode"],
        "CALENDAR_FETCH_HTTP_STATUS"
    );
    assert_eq!(refreshed["data"]["lastErrorParams"]["status"], 500);
    assert!(!refreshed.to_string().contains("s3cr3t"));
    let (_, events) = call(&pool, owner, Method::GET, &range(start, 10), None).await;
    assert_eq!(events["data"]["events"].as_array().unwrap().len(), 1);
    let stored: Option<String> =
        sqlx::query_scalar("SELECT last_error FROM external_calendars WHERE id = $1::uuid")
            .bind(&id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!stored.unwrap().contains("s3cr3t"));
}

#[tokio::test]
async fn addresses_that_are_private_or_not_calendars_are_refused() {
    let Some(pool) = connect_pool("external_calendars_test").await else {
        return;
    };
    let owner = seed_user(&pool).await;
    let (url, feed) = serve_feed(feed_body().0).await;

    // The SSRF guard: loopback is refused unless the operator allows it.
    let (status, body) = call_with(
        &pool,
        false,
        Caller::User(owner),
        Method::POST,
        "/api/external-calendars",
        Some(json!({ "name": "Sneaky", "url": url })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        body["error"]["code"], "CALENDAR_FETCH_PRIVATE_NETWORK",
        "{body}"
    );
    assert!(!body.to_string().contains("s3cr3t"));

    // A login page is not a calendar.
    *feed.lock().unwrap() = (200, "<html>Sign in</html>".into());
    let (status, body) = call(
        &pool,
        owner,
        Method::POST,
        "/api/external-calendars",
        Some(json!({ "name": "Login", "url": url })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        body["error"]["code"], "CALENDAR_FETCH_NOT_A_CALENDAR",
        "{body}"
    );

    for bad in [
        "not an address",
        "ftp://example.com/a.ics",
        "https://user:pw@example.com/a.ics",
    ] {
        let (status, _) = call(
            &pool,
            owner,
            Method::POST,
            "/api/external-calendars",
            Some(json!({ "name": "Bad", "url": bad })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }

    // Nothing was stored by any refusal.
    let (_, list) = call(&pool, owner, Method::GET, "/api/external-calendars", None).await;
    assert_eq!(list["data"], json!([]));
}

#[tokio::test]
async fn events_range_is_bounded() {
    let Some(pool) = connect_pool("external_calendars_test").await else {
        return;
    };
    let owner = seed_user(&pool).await;
    let (status, _) = call(
        &pool,
        owner,
        Method::GET,
        "/api/external-calendars/events?from=2026-01-01T00:00:00Z&to=2028-01-01T00:00:00Z",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &pool,
        owner,
        Method::GET,
        "/api/external-calendars/events?from=2026-02-01T00:00:00Z&to=2026-01-01T00:00:00Z",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[test]
fn restricted_devices_never_reach_external_calendars() {
    for (method, path) in [
        (Method::GET, "/api/external-calendars"),
        (Method::GET, "/api/external-calendars/events"),
        (Method::POST, "/api/external-calendars"),
        (
            Method::POST,
            "/api/external-calendars/00000000-0000-0000-0000-000000000000/refresh",
        ),
    ] {
        assert_eq!(
            device_route(&method, path),
            DeviceRoute::Hidden,
            "{method} {path}"
        );
    }
}
