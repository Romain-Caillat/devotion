//! calendar-server/serve-caldav — raw PROPFIND / REPORT / GET requests
//! against the real middleware (no injected identity): app passwords
//! over HTTP Basic, per-reader filtering, iCalendar output.

mod common;

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::routing::{delete, post};
use base64::Engine;
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use common::{MAX_TEST_BODY, connect_pool, create_user, read_json, session};
use devotion_back::services::auth::AuthState;
use devotion_back::services::collection_service;
use devotion_back::services::permission_service::{
    self, PermissionGraph, PermissionGraphExt, PermissionSubjectType, Relation,
};

const HMAC_KEY: [u8; 32] = [7u8; 32];
/// A guess: accounts have no password, only app passwords get in.
const GUESS: &str = "correctbatteryhorsestaple";

/// Mirrors `main.rs`: the API behind the CORS layer, the DAV routes
/// merged after it (CORS would swallow their OPTIONS).
fn router(pool: PgPool) -> Router {
    let with_identity = |r: Router<PgPool>, pool: PgPool| -> Router {
        let graph_pool = pool.clone();
        r.with_state(pool.clone())
            .layer(axum::middleware::from_fn(
                devotion_back::middleware::auth::caller_identity_middleware,
            ))
            .layer(axum::Extension(AuthState {
                pool,
                hmac_key: HMAC_KEY.to_vec(),
            }))
            .layer(axum::Extension(
                devotion_back::services::throttle_service::SignInThrottle::default(),
            ))
            // A graph rebuilt per request, so grants made by the test are seen.
            .layer(axum::middleware::from_fn(
                move |mut req: Request, next: Next| {
                    let pool = graph_pool.clone();
                    async move {
                        let graph = PermissionGraph::build_from_db(&pool).await.expect("graph");
                        req.extensions_mut()
                            .insert::<PermissionGraphExt>(Arc::new(graph));
                        next.run(req).await
                    }
                },
            ))
    };
    let api = Router::new()
        .route(
            "/api/app-passwords",
            post(devotion_back::api::rest::app_passwords::create)
                .get(devotion_back::api::rest::app_passwords::list),
        )
        .route(
            "/api/app-passwords/{id}",
            delete(devotion_back::api::rest::app_passwords::revoke),
        );
    with_identity(api, pool.clone())
        .layer(tower_http::cors::CorsLayer::new().allow_methods([axum::http::Method::GET]))
        .merge(with_identity(devotion_back::api::dav::routes(), pool))
}

async fn seed_user(pool: &PgPool) -> (Uuid, String) {
    let email = format!("cal-{}@example.test", Uuid::new_v4());
    (create_user(pool, &email, false).await, email)
}

async fn bearer_for(pool: &PgPool, email: &str) -> String {
    let id: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind(email)
        .fetch_one(pool)
        .await
        .unwrap();
    session(pool, &HMAC_KEY, id).await.access_token
}

async fn mint_app_password(app: &Router, bearer: &str) -> String {
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/app-passwords")
                .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"name":"iPhone"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    read_json(res).await["data"]["password"]
        .as_str()
        .unwrap()
        .to_string()
}

fn basic(email: &str, password: &str) -> String {
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("{email}:{password}"))
    )
}

async fn dav(
    app: &Router,
    method: &str,
    uri: &str,
    auth: Option<&str>,
    depth: Option<&str>,
    body: &str,
) -> (StatusCode, axum::http::HeaderMap, String) {
    let mut req = Request::builder().method(method).uri(uri);
    if let Some(a) = auth {
        req = req.header(header::AUTHORIZATION, a);
    }
    if let Some(d) = depth {
        req = req.header("Depth", d);
    }
    let res = app
        .clone()
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = axum::body::to_bytes(res.into_body(), MAX_TEST_BODY)
        .await
        .unwrap();
    (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
}

/// A database owned by `owner` with a "Due" Date column and two dated
/// entries (one all-day, one timed) plus an undated one.
async fn seed_calendar(pool: &PgPool, owner: Uuid, title: &str) -> (Uuid, Vec<Uuid>) {
    seed_calendar_in(pool, owner, title, None).await
}

async fn seed_calendar_in(
    pool: &PgPool,
    owner: Uuid,
    title: &str,
    parent: Option<Uuid>,
) -> (Uuid, Vec<Uuid>) {
    let graph = PermissionGraph::build_from_db(pool).await.unwrap();
    let collection = collection_service::create_database(pool, owner, &graph, parent)
        .await
        .unwrap();
    devotion_back::db::blocks::merge_block_properties(
        pool,
        collection.id,
        serde_json::json!({ "title": title }),
    )
    .await
    .unwrap();
    collection_service::add_property(
        pool,
        collection.id,
        "Due",
        "date",
        vec![],
        vec![],
        vec![],
        vec![],
        None,
        None,
        None,
    )
    .await
    .unwrap();
    let mut ids = Vec::new();
    for (name, due) in [
        (
            "Pay rent, then call A&B <now>; ok",
            Some("2026-05-01T00:00:00Z"),
        ),
        ("Dentist", Some("2026-05-03T14:30:00+02:00")),
        ("Someday", None),
    ] {
        let mut values = serde_json::Map::new();
        if let Some(d) = due {
            values.insert("Due".into(), serde_json::json!(d));
        }
        let e = collection_service::create_entry(
            pool,
            collection.id,
            Some(name.into()),
            values,
            &devotion_back::services::permission_service::PermissionGraph::empty(),
        )
        .await
        .unwrap();
        ids.push(e.id);
    }
    (collection.id, ids)
}

const PROPFIND_HOME: &str = r#"<?xml version="1.0"?>
<A:propfind xmlns:A="DAV:" xmlns:B="urn:ietf:params:xml:ns:caldav" xmlns:C="http://calendarserver.org/ns/">
  <A:prop><A:resourcetype/><A:displayname/><C:getctag/><A:current-user-privilege-set/><X:unknown xmlns:X="urn:x"/></A:prop>
</A:propfind>"#;

/// Pull every `<d:href>` of the multistatus.
fn hrefs(xml: &str) -> Vec<String> {
    xml.split("<d:href>")
        .skip(1)
        .filter_map(|s| s.split_once("</d:href>").map(|(h, _)| h.to_string()))
        .collect()
}

#[tokio::test]
async fn calendar_app_discovers_and_reads_events() {
    let Some(pool) = connect_pool("caldav").await else {
        return;
    };
    let app = router(pool.clone());
    let (user, email) = seed_user(&pool).await;
    let (collection, entries) = seed_calendar(&pool, user, "Bills").await;
    let password = mint_app_password(&app, &bearer_for(&pool, &email).await).await;
    let auth = basic(&email.to_uppercase(), &password);

    // Well-known redirect.
    let (s, h, _) = dav(&app, "PROPFIND", "/.well-known/caldav", None, None, "").await;
    assert_eq!(s, StatusCode::MOVED_PERMANENTLY);
    assert_eq!(h[header::LOCATION], "/dav/");

    // Root → principal → home.
    let (s, _, body) = dav(
        &app,
        "PROPFIND",
        "/dav/",
        Some(&auth),
        Some("0"),
        r#"<d:propfind xmlns:d="DAV:"><d:prop><d:current-user-principal/></d:prop></d:propfind>"#,
    )
    .await;
    assert_eq!(s, StatusCode::MULTI_STATUS, "{body}");
    assert!(body.contains(&format!("/dav/principals/{user}/")), "{body}");

    let (s, _, body) = dav(
        &app,
        "PROPFIND",
        &format!("/dav/principals/{user}/"),
        Some(&auth),
        Some("0"),
        r#"<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><c:calendar-home-set/><c:calendar-user-address-set/></d:prop></d:propfind>"#,
    )
    .await;
    assert_eq!(s, StatusCode::MULTI_STATUS);
    assert!(
        body.contains(&format!("<d:href>/dav/calendars/{user}/</d:href>")),
        "{body}"
    );
    assert!(body.contains(&format!("mailto:{email}")), "{body}");

    // Home, depth 1: the database is a read-only calendar.
    let (s, _, body) = dav(
        &app,
        "PROPFIND",
        &format!("/dav/calendars/{user}/"),
        Some(&auth),
        Some("1"),
        PROPFIND_HOME,
    )
    .await;
    assert_eq!(s, StatusCode::MULTI_STATUS);
    let cal_href = hrefs(&body)
        .into_iter()
        .find(|h| h.contains(&collection.to_string()))
        .expect("database listed as a calendar");
    assert!(body.contains("<c:calendar/>"), "{body}");
    assert!(
        body.contains("<d:displayname>Bills</d:displayname>"),
        "{body}"
    );
    assert!(body.contains("<cs:getctag>"), "{body}");
    assert!(
        body.contains("<d:read/>") && !body.contains("<d:write"),
        "{body}"
    );
    assert!(
        body.contains("HTTP/1.1 404 Not Found") && body.contains("xmlns:x"),
        "{body}"
    );

    // Calendar, depth 1: the two dated entries, not the undated one.
    let (_, _, body) = dav(
        &app,
        "PROPFIND",
        &cal_href,
        Some(&auth),
        Some("1"),
        r#"<d:propfind xmlns:d="DAV:"><d:prop><d:getetag/></d:prop></d:propfind>"#,
    )
    .await;
    let event_hrefs: Vec<String> = hrefs(&body)
        .into_iter()
        .filter(|h| h.ends_with(".ics"))
        .collect();
    assert_eq!(event_hrefs.len(), 2, "{body}");
    assert!(!body.contains(&entries[2].to_string()));

    // calendar-query with a time range covering May 2026.
    let (s, _, body) = dav(
        &app,
        "REPORT",
        &cal_href,
        Some(&auth),
        Some("1"),
        r#"<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
             <d:prop><d:getetag/><c:calendar-data/></d:prop>
             <c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT">
               <c:time-range start="20260501T000000Z" end="20260601T000000Z"/>
             </c:comp-filter></c:comp-filter></c:filter>
           </c:calendar-query>"#,
    )
    .await;
    assert_eq!(s, StatusCode::MULTI_STATUS);
    // All-day on the picked day, timed in UTC, title escaped twice
    // (iCalendar inside XML).
    assert!(body.contains("DTSTART;VALUE=DATE:20260501"), "{body}");
    assert!(body.contains("DTEND;VALUE=DATE:20260502"), "{body}");
    assert!(body.contains("DTSTART:20260503T123000Z"), "{body}");
    assert!(
        body.contains("SUMMARY:Pay rent\\, then call A&amp;B &lt;now&gt;\\; ok"),
        "{body}"
    );

    // A range that misses both events.
    let (_, _, body) = dav(
        &app,
        "REPORT",
        &cal_href,
        Some(&auth),
        None,
        r#"<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
             <d:prop><d:getetag/></d:prop>
             <c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT">
               <c:time-range start="20270101T000000Z" end="20270201T000000Z"/>
             </c:comp-filter></c:comp-filter></c:filter>
           </c:calendar-query>"#,
    )
    .await;
    assert!(!body.contains(".ics"), "{body}");

    // calendar-multiget: a known href, an unknown one.
    let missing = format!("{cal_href}{}.ics", Uuid::new_v4());
    let (_, _, body) = dav(
        &app,
        "REPORT",
        &cal_href,
        Some(&auth),
        None,
        &format!(
            r#"<c:calendar-multiget xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
                 <d:prop><d:getetag/><c:calendar-data/></d:prop>
                 <d:href>{}</d:href><d:href>{missing}</d:href>
               </c:calendar-multiget>"#,
            event_hrefs[0]
        ),
    )
    .await;
    assert!(body.contains("BEGIN:VCALENDAR"), "{body}");
    assert!(body.contains(&format!(
        "<d:href>{missing}</d:href><d:status>HTTP/1.1 404 Not Found"
    )));

    // GET one event and the whole feed.
    let (s, h, ics) = dav(&app, "GET", &event_hrefs[0], Some(&auth), None, "").await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        h[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/calendar")
    );
    assert!(h.contains_key(header::ETAG));
    assert!(ics.starts_with("BEGIN:VCALENDAR\r\n") && ics.ends_with("END:VCALENDAR\r\n"));
    let (_, _, feed) = dav(&app, "GET", &cal_href, Some(&auth), None, "").await;
    assert_eq!(feed.matches("BEGIN:VEVENT").count(), 2);

    // Read-only: writes are refused.
    let (s, _, _) = dav(
        &app,
        "PUT",
        &event_hrefs[0],
        Some(&auth),
        None,
        "BEGIN:VCALENDAR",
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, _) = dav(&app, "DELETE", &event_hrefs[0], Some(&auth), None, "").await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // The ctag moves when an entry changes.
    let ctag = |b: &str| {
        b.split("<cs:getctag>")
            .nth(1)
            .and_then(|s| s.split('<').next())
            .map(String::from)
    };
    let (_, _, before) = dav(
        &app,
        "PROPFIND",
        &cal_href,
        Some(&auth),
        Some("0"),
        PROPFIND_HOME,
    )
    .await;
    let mut patch = serde_json::Map::new();
    patch.insert("Due".into(), serde_json::json!("2026-06-01T00:00:00Z"));
    collection_service::update_entry_values(&pool, entries[1], patch, user)
        .await
        .unwrap();
    let (_, _, after) = dav(
        &app,
        "PROPFIND",
        &cal_href,
        Some(&auth),
        Some("0"),
        PROPFIND_HOME,
    )
    .await;
    assert_ne!(ctag(&before), ctag(&after));
}

#[tokio::test]
async fn credentials_are_app_passwords_only() {
    let Some(pool) = connect_pool("caldav").await else {
        return;
    };
    let app = router(pool.clone());
    let (_, email) = seed_user(&pool).await;
    let bearer = bearer_for(&pool, &email).await;
    let password = mint_app_password(&app, &bearer).await;

    // No credentials → a Basic challenge, which is what makes the app ask.
    let (s, h, _) = dav(&app, "PROPFIND", "/dav/", None, None, "").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert!(
        h[header::WWW_AUTHENTICATE]
            .to_str()
            .unwrap()
            .starts_with("Basic")
    );

    // OPTIONS needs none and reveals nothing but capabilities.
    let (s, h, _) = dav(&app, "OPTIONS", "/dav/", None, None, "").await;
    assert_eq!(s, StatusCode::OK);
    assert!(h["dav"].to_str().unwrap().contains("calendar-access"));

    // A guessed password, session token, wrong email, Bearer header: all refused.
    for bad in [
        basic(&email, GUESS),
        basic(&email, &bearer),
        basic("someone-else@example.test", &password),
        format!("Bearer {bearer}"),
    ] {
        let (s, _, _) = dav(&app, "PROPFIND", "/dav/", Some(&bad), None, "").await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{bad}");
    }

    // An app password is not an API token.
    let (s, _, _) = dav(
        &app,
        "GET",
        "/api/app-passwords",
        Some(&format!("Bearer {password}")),
        None,
        "",
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    // And Basic on /api is refused by the middleware.
    let (s, _, _) = dav(
        &app,
        "GET",
        "/api/app-passwords",
        Some(&basic(&email, &password)),
        None,
        "",
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    // Listed without the secret; revoked → 401 on the next request.
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/app-passwords")
                .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let list = read_json(res).await;
    let items = list["data"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert!(items[0].get("password").is_none());
    let id = items[0]["id"].as_str().unwrap().to_string();

    let (s, _, _) = dav(
        &app,
        "PROPFIND",
        "/dav/",
        Some(&basic(&email, &password)),
        None,
        "",
    )
    .await;
    assert_eq!(s, StatusCode::MULTI_STATUS);

    // Another user cannot revoke it (404), its owner can.
    let (_, other_email) = seed_user(&pool).await;
    let other_bearer = bearer_for(&pool, &other_email).await;
    let revoke = |who: String| {
        let app = app.clone();
        let id = id.clone();
        async move {
            app.oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/app-passwords/{id}"))
                    .header(header::AUTHORIZATION, format!("Bearer {who}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
            .status()
        }
    };
    assert_eq!(revoke(other_bearer).await, StatusCode::NOT_FOUND);
    assert_eq!(revoke(bearer.clone()).await, StatusCode::NO_CONTENT);
    let (s, _, _) = dav(
        &app,
        "PROPFIND",
        "/dav/",
        Some(&basic(&email, &password)),
        None,
        "",
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    // Creation and revocation are journaled; the secret never is.
    let id: Uuid = id.parse().unwrap();
    let events: Vec<(String,)> =
        sqlx::query_as("SELECT event FROM audit_events WHERE object_id = $1 ORDER BY id")
            .bind(id)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        events,
        vec![
            ("app_password_created".to_string(),),
            ("app_password_revoked".to_string(),)
        ]
    );
    let (n,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM audit_events WHERE details::text LIKE '%' || $1 || '%'",
    )
    .bind(&password)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn each_reader_sees_only_what_they_may_read() {
    let Some(pool) = connect_pool("caldav").await else {
        return;
    };
    let app = router(pool.clone());
    let (alice, alice_email) = seed_user(&pool).await;
    let (bob, bob_email) = seed_user(&pool).await;
    let (collection, entries) = seed_calendar(&pool, alice, "Alice private").await;
    let alice_auth = basic(
        &alice_email,
        &mint_app_password(&app, &bearer_for(&pool, &alice_email).await).await,
    );
    let bob_auth = basic(
        &bob_email,
        &mint_app_password(&app, &bearer_for(&pool, &bob_email).await).await,
    );

    // Alice's calendar href.
    let (_, _, body) = dav(
        &app,
        "PROPFIND",
        &format!("/dav/calendars/{alice}/"),
        Some(&alice_auth),
        Some("1"),
        PROPFIND_HOME,
    )
    .await;
    let alice_cal = hrefs(&body)
        .into_iter()
        .find(|h| h.contains(&collection.to_string()))
        .unwrap();
    let segment = alice_cal
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap()
        .to_string();

    // Bob's home does not list it.
    let (_, _, body) = dav(
        &app,
        "PROPFIND",
        &format!("/dav/calendars/{bob}/"),
        Some(&bob_auth),
        Some("1"),
        PROPFIND_HOME,
    )
    .await;
    assert!(!body.contains(&collection.to_string()), "{body}");

    // Alice's tree is not Bob's to browse.
    let (s, _, _) = dav(&app, "PROPFIND", &alice_cal, Some(&bob_auth), Some("0"), "").await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // The same calendar under Bob's own tree: 404, like a missing one;
    // writes too (no 403 that would confirm it exists).
    let bob_cal = format!("/dav/calendars/{bob}/{segment}/");
    let unknown = format!("/dav/calendars/{bob}/{}.{}/", Uuid::new_v4(), "RHVl");
    for path in [&bob_cal, &unknown] {
        let (s, _, _) = dav(&app, "PROPFIND", path, Some(&bob_auth), Some("0"), "").await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{path}");
        let (s, _, _) = dav(&app, "GET", path, Some(&bob_auth), None, "").await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{path}");
        let (s, _, _) = dav(
            &app,
            "PUT",
            &format!("{path}x.ics"),
            Some(&bob_auth),
            None,
            "",
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{path}");
    }
    let (s, _, _) = dav(
        &app,
        "GET",
        &format!("{bob_cal}{}.ics", entries[0]),
        Some(&bob_auth),
        None,
        "",
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // A multiget from Bob for Alice's event: a 404 entry, no data.
    let (_, _, body) = dav(
        &app,
        "REPORT",
        &format!("/dav/calendars/{bob}/"),
        Some(&bob_auth),
        None,
        &format!(
            r#"<c:calendar-multiget xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
                 <d:prop><c:calendar-data/></d:prop>
                 <d:href>{bob_cal}{}.ics</d:href><d:href>{alice_cal}{}.ics</d:href>
               </c:calendar-multiget>"#,
            entries[0], entries[0]
        ),
    )
    .await;
    assert!(!body.contains("BEGIN:VCALENDAR"), "{body}");
    assert_eq!(body.matches("404 Not Found").count(), 2, "{body}");

    // Shared with Bob as viewer: now listed in Bob's home, readable.
    let graph = PermissionGraph::build_from_db(&pool).await.unwrap();
    permission_service::grant(
        &pool,
        &graph,
        alice,
        collection,
        Relation::Viewer,
        PermissionSubjectType::User,
        bob,
    )
    .await
    .unwrap();
    let (_, _, body) = dav(
        &app,
        "PROPFIND",
        &format!("/dav/calendars/{bob}/"),
        Some(&bob_auth),
        Some("1"),
        PROPFIND_HOME,
    )
    .await;
    assert!(body.contains(&bob_cal), "{body}");
    let (s, _, ics) = dav(
        &app,
        "GET",
        &format!("{bob_cal}{}.ics", entries[0]),
        Some(&bob_auth),
        None,
        "",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(ics.contains("DTSTART;VALUE=DATE:20260501"));

    // Trashed database: gone for everyone.
    devotion_back::db::blocks::soft_delete_block(&pool, collection)
        .await
        .unwrap();
    let (s, _, _) = dav(
        &app,
        "PROPFIND",
        &alice_cal,
        Some(&alice_auth),
        Some("0"),
        "",
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn trashing_the_page_around_a_database_removes_its_calendar() {
    let Some(pool) = connect_pool("caldav").await else {
        return;
    };
    let app = router(pool.clone());
    let (user, email) = seed_user(&pool).await;
    let graph = PermissionGraph::build_from_db(&pool).await.unwrap();
    let page = devotion_back::services::block_service::create_page(&pool, user, &graph)
        .await
        .unwrap();
    let (collection, _) = seed_calendar_in(&pool, user, "Nested", Some(page.id)).await;
    let auth = basic(
        &email,
        &mint_app_password(&app, &bearer_for(&pool, &email).await).await,
    );
    let home = format!("/dav/calendars/{user}/");

    let (_, _, body) = dav(
        &app,
        "PROPFIND",
        &home,
        Some(&auth),
        Some("1"),
        PROPFIND_HOME,
    )
    .await;
    let cal = hrefs(&body)
        .into_iter()
        .find(|h| h.contains(&collection.to_string()))
        .expect("listed");

    devotion_back::services::block_service::delete_block(&pool, page.id)
        .await
        .unwrap();
    let (_, _, body) = dav(
        &app,
        "PROPFIND",
        &home,
        Some(&auth),
        Some("1"),
        PROPFIND_HOME,
    )
    .await;
    assert!(!body.contains(&collection.to_string()), "{body}");
    let (s, _, _) = dav(&app, "GET", &cal, Some(&auth), None, "").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn what_nobody_titled_is_named_in_the_account_language() {
    let Some(pool) = connect_pool("caldav").await else {
        return;
    };
    let app = router(pool.clone());
    for (language, database, entry) in [
        (None, "Base sans titre", "Sans titre"),
        (Some("en"), "Untitled database", "Untitled"),
    ] {
        let (user, email) = seed_user(&pool).await;
        sqlx::query("UPDATE users SET language = $2 WHERE id = $1")
            .bind(user)
            .bind(language)
            .execute(&pool)
            .await
            .unwrap();
        let (collection, _) = seed_calendar(&pool, user, "").await;
        let graph = PermissionGraph::build_from_db(&pool).await.unwrap();
        let mut values = serde_json::Map::new();
        values.insert("Due".into(), serde_json::json!("2026-05-02T00:00:00Z"));
        collection_service::create_entry(&pool, collection, None, values, &graph)
            .await
            .unwrap();
        let password = mint_app_password(&app, &bearer_for(&pool, &email).await).await;
        let auth = basic(&email, &password);

        let (_, _, body) = dav(
            &app,
            "PROPFIND",
            &format!("/dav/calendars/{user}/"),
            Some(&auth),
            Some("1"),
            PROPFIND_HOME,
        )
        .await;
        assert!(
            body.contains(&format!("<d:displayname>{database}</d:displayname>")),
            "{body}"
        );
        let cal_href = hrefs(&body)
            .into_iter()
            .find(|h| h.contains(&collection.to_string()))
            .expect("database listed as a calendar");
        let (_, _, body) = dav(
            &app,
            "REPORT",
            &cal_href,
            Some(&auth),
            Some("1"),
            r#"<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
                 <d:prop><c:calendar-data/></d:prop>
                 <c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT"/></c:comp-filter></c:filter>
               </c:calendar-query>"#,
        )
        .await;
        assert!(body.contains(&format!("SUMMARY:{entry}&#13;")), "{body}");
    }
}
