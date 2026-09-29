//! calendar-server/serve-carddav — raw PROPFIND / REPORT / GET / PUT /
//! DELETE requests against the real middleware (no injected identity):
//! app passwords over HTTP Basic, per-reader filtering, vCard in and out.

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

const HMAC_KEY: [u8; 32] = [9u8; 32];

/// Mirrors `main.rs`: the API behind the CORS layer, the DAV routes
/// merged after it.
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
    let email = format!("card-{}@example.test", Uuid::new_v4());
    (create_user(pool, &email, false).await, email)
}

/// Basic credentials for a new user's fresh app password.
async fn app_auth(app: &Router, pool: &PgPool, user: Uuid, email: &str) -> String {
    let bearer = session(pool, &HMAC_KEY, user).await.access_token;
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
    let password = read_json(res).await["data"]["password"]
        .as_str()
        .unwrap()
        .to_string();
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("{email}:{password}"))
    )
}

async fn dav(
    app: &Router,
    method: &str,
    uri: &str,
    auth: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> (StatusCode, axum::http::HeaderMap, String) {
    let mut req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, auth);
    for (k, v) in headers {
        req = req.header(*k, *v);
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

async fn add_column(pool: &PgPool, collection: Uuid, name: &str, kind: &str) {
    collection_service::add_property(
        pool,
        collection,
        name,
        kind,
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
}

/// A people database owned by `owner`: Email, Phone, Birthday, and an
/// unmapped Company column, with one contact.
async fn seed_people(pool: &PgPool, owner: Uuid, title: &str) -> (Uuid, Uuid) {
    let graph = PermissionGraph::build_from_db(pool).await.unwrap();
    let collection = collection_service::create_database(pool, owner, &graph, None)
        .await
        .unwrap();
    devotion_back::db::blocks::merge_block_properties(
        pool,
        collection.id,
        serde_json::json!({ "title": title }),
    )
    .await
    .unwrap();
    add_column(pool, collection.id, "Email", "text").await;
    add_column(pool, collection.id, "Phone", "text").await;
    add_column(pool, collection.id, "Birthday", "date").await;
    add_column(pool, collection.id, "Company", "text").await;
    let values = serde_json::json!({
        "Email": "jean@example.test",
        "Phone": "+33 6 00 00 00 00",
        "Birthday": "1990-05-01T00:00:00Z",
        "Company": "Secret Corp"
    });
    let entry = collection_service::create_entry(
        pool,
        collection.id,
        Some("Jean Dupont".into()),
        values.as_object().unwrap().clone(),
        &PermissionGraph::empty(),
    )
    .await
    .unwrap();
    (collection.id, entry.id)
}

fn hrefs(xml: &str) -> Vec<String> {
    xml.split("<d:href>")
        .skip(1)
        .filter_map(|s| s.split_once("</d:href>").map(|(h, _)| h.to_string()))
        .collect()
}

fn ctag(xml: &str) -> Option<String> {
    xml.split("<cs:getctag>")
        .nth(1)
        .and_then(|s| s.split('<').next())
        .map(String::from)
}

async fn values_of(pool: &PgPool, id: Uuid) -> (serde_json::Value, bool) {
    sqlx::query_as("SELECT properties, alive FROM blocks WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

const PROPFIND_BOOK: &str = r#"<d:propfind xmlns:d="DAV:" xmlns:cs="http://calendarserver.org/ns/">
  <d:prop><d:resourcetype/><d:displayname/><cs:getctag/><d:getetag/><d:current-user-privilege-set/></d:prop>
</d:propfind>"#;

const NEW_CARD: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nN:Martin;Claire;;;\r\nFN:Claire Martin\r\n\
    item1.EMAIL;type=INTERNET;type=pref:claire@example.test\r\nUID:ABCD-EF01\r\n\
    PHOTO;ENCODING=b;TYPE=JPEG:AAAA\r\nEND:VCARD\r\n";

#[tokio::test]
async fn contacts_app_discovers_reads_and_writes() {
    let Some(pool) = connect_pool("carddav").await else {
        return;
    };
    let app = router(pool.clone());
    let (user, email) = seed_user(&pool).await;
    let (book, jean) = seed_people(&pool, user, "Friends").await;
    // A database with only an unrelated Text column is not an address book.
    let graph = PermissionGraph::build_from_db(&pool).await.unwrap();
    let other = collection_service::create_database(&pool, user, &graph, None)
        .await
        .unwrap();
    add_column(&pool, other.id, "Status", "text").await;
    let auth = app_auth(&app, &pool, user, &email).await;

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PROPFIND")
                .uri("/.well-known/carddav")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::MOVED_PERMANENTLY);
    assert_eq!(res.headers()[header::LOCATION], "/dav/");

    let (s, _, body) = dav(
        &app,
        "PROPFIND",
        &format!("/dav/principals/{user}/"),
        &auth,
        &[("Depth", "0")],
        r#"<d:propfind xmlns:d="DAV:" xmlns:card="urn:ietf:params:xml:ns:carddav"><d:prop><card:addressbook-home-set/></d:prop></d:propfind>"#,
    )
    .await;
    assert_eq!(s, StatusCode::MULTI_STATUS);
    let home = format!("/dav/addressbooks/{user}/");
    assert!(body.contains(&format!("<d:href>{home}</d:href>")), "{body}");

    // Home, depth 1: the people database only, writable by its owner.
    let (_, _, body) = dav(
        &app,
        "PROPFIND",
        &home,
        &auth,
        &[("Depth", "1")],
        PROPFIND_BOOK,
    )
    .await;
    let book_href = format!("{home}{book}/");
    assert!(hrefs(&body).contains(&book_href), "{body}");
    assert!(!body.contains(&other.id.to_string()), "{body}");
    assert!(
        body.contains("<card:addressbook/>")
            && body.contains("<d:displayname>Friends</d:displayname>")
    );
    assert!(body.contains("<d:bind/>"), "{body}");

    // Book, depth 1: one card named after the entry.
    let (_, _, body) = dav(
        &app,
        "PROPFIND",
        &book_href,
        &auth,
        &[("Depth", "1")],
        PROPFIND_BOOK,
    )
    .await;
    let jean_href = format!("{book_href}{jean}.vcf");
    assert!(hrefs(&body).contains(&jean_href), "{body}");
    let ctag_before = ctag(&body);

    // Multiget: vCard 3.0 by default, only mapped cells, 404 for unknown.
    let missing = format!("{book_href}nobody.vcf");
    let multiget = |version: &str| {
        format!(
            r#"<card:addressbook-multiget xmlns:d="DAV:" xmlns:card="urn:ietf:params:xml:ns:carddav">
                 <d:prop><d:getetag/><card:address-data{version}/></d:prop>
                 <d:href>{jean_href}</d:href><d:href>{missing}</d:href>
               </card:addressbook-multiget>"#
        )
    };
    let (s, _, body) = dav(&app, "REPORT", &book_href, &auth, &[], &multiget("")).await;
    assert_eq!(s, StatusCode::MULTI_STATUS);
    assert!(
        body.contains("VERSION:3.0") && body.contains("FN:Jean Dupont"),
        "{body}"
    );
    assert!(body.contains("N:Dupont;Jean;;;"), "{body}");
    assert!(
        body.contains("EMAIL;TYPE=INTERNET:jean@example.test"),
        "{body}"
    );
    assert!(
        body.contains("TEL:+33 6 00 00 00 00") && body.contains("BDAY:1990-05-01"),
        "{body}"
    );
    assert!(!body.contains("Secret Corp"), "{body}");
    assert!(body.contains(&format!(
        "<d:href>{missing}</d:href><d:status>HTTP/1.1 404 Not Found"
    )));
    let (_, _, body) = dav(
        &app,
        "REPORT",
        &book_href,
        &auth,
        &[],
        &multiget(r#" version="4.0""#),
    )
    .await;
    assert!(
        body.contains("VERSION:4.0") && body.contains("BDAY:19900501"),
        "{body}"
    );

    // GET one card.
    let (s, h, vcf) = dav(&app, "GET", &jean_href, &auth, &[], "").await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        h[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/vcard")
    );
    let jean_etag = h[header::ETAG].to_str().unwrap().to_string();
    assert!(vcf.starts_with("BEGIN:VCARD\r\n") && vcf.ends_with("END:VCARD\r\n"));

    // Create under the app's own name (upper case kept as sent).
    let new_href = format!("{book_href}ABCD-EF01.vcf");
    let (s, h, _) = dav(
        &app,
        "PUT",
        &new_href,
        &auth,
        &[("If-None-Match", "*")],
        NEW_CARD,
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    assert!(!h.contains_key(header::ETAG), "lossy store: no ETag on PUT");
    let (s, _, _) = dav(
        &app,
        "PUT",
        &new_href,
        &auth,
        &[("If-None-Match", "*")],
        NEW_CARD,
    )
    .await;
    assert_eq!(s, StatusCode::PRECONDITION_FAILED);
    let (_, _, body) = dav(
        &app,
        "PROPFIND",
        &book_href,
        &auth,
        &[("Depth", "1")],
        PROPFIND_BOOK,
    )
    .await;
    assert!(hrefs(&body).contains(&new_href), "{body}");
    assert_ne!(ctag(&body), ctag_before, "ctag moves on create");
    // Found again however the app encodes the name.
    let (s, _, vcf) = dav(
        &app,
        "GET",
        &format!("{book_href}ABCD%2DEF01.vcf"),
        &auth,
        &[],
        "",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        vcf.contains("FN:Claire Martin") && vcf.contains("UID:ABCD-EF01"),
        "{vcf}"
    );
    assert!(
        vcf.contains("EMAIL;TYPE=INTERNET:claire@example.test") && !vcf.contains("PHOTO"),
        "{vcf}"
    );

    // Update Jean from the phone: new email, phone removed, name edited.
    // Company (unmapped) survives, the phone column is cleared.
    let edited = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Jean-Marc Dupont\r\nN:Dupont;Jean-Marc;;;\r\n\
        EMAIL:jm@example.test\r\nBDAY:1990-05-01\r\nEND:VCARD\r\n";
    let (s, _, _) = dav(
        &app,
        "PUT",
        &jean_href,
        &auth,
        &[("If-Match", "\"0\"")],
        edited,
    )
    .await;
    assert_eq!(s, StatusCode::PRECONDITION_FAILED, "stale ETag");
    let (s, _, _) = dav(
        &app,
        "PUT",
        &jean_href,
        &auth,
        &[("If-Match", &jean_etag)],
        edited,
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (props, _) = values_of(&pool, jean).await;
    assert_eq!(props["title"], "Jean-Marc Dupont");
    assert_eq!(props["values"]["Email"], "jm@example.test");
    assert_eq!(props["values"]["Company"], "Secret Corp");
    assert!(props["values"].get("Phone").is_none(), "{props}");
    assert_eq!(props["values"]["Birthday"], "1990-05-01T00:00:00Z");

    // Not a vCard: refused, nothing written.
    let (s, _, body) = dav(
        &app,
        "PUT",
        &format!("{book_href}junk.vcf"),
        &auth,
        &[],
        "hello",
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert!(body.contains("valid-address-data"), "{body}");

    // Delete: stale ETag refused, then to the trash.
    let (s, _, _) = dav(
        &app,
        "DELETE",
        &jean_href,
        &auth,
        &[("If-Match", "\"0\"")],
        "",
    )
    .await;
    assert_eq!(s, StatusCode::PRECONDITION_FAILED);
    let (s, _, _) = dav(&app, "DELETE", &jean_href, &auth, &[], "").await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _, _) = dav(&app, "GET", &jean_href, &auth, &[], "").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert!(!values_of(&pool, jean).await.1, "soft-deleted");

    // Calendars stay read-only, collection-level writes are refused.
    let (s, _, _) = dav(&app, "DELETE", &book_href, &auth, &[], "").await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_duplicated_contact_gets_its_own_name() {
    let Some(pool) = connect_pool("carddav").await else {
        return;
    };
    let app = router(pool.clone());
    let (user, email) = seed_user(&pool).await;
    let (book, _) = seed_people(&pool, user, "Dup").await;
    let auth = app_auth(&app, &pool, user, &email).await;
    let book_href = format!("/dav/addressbooks/{user}/{book}/");
    let (s, _, _) = dav(
        &app,
        "PUT",
        &format!("{book_href}ABCD-EF01.vcf"),
        &auth,
        &[],
        NEW_CARD,
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let created: Uuid = sqlx::query_scalar("SELECT id FROM blocks WHERE parent_id = $1 AND properties->'dav'->>'name' = 'ABCD-EF01.vcf'")
        .bind(book)
        .fetch_one(&pool)
        .await
        .unwrap();
    let graph = PermissionGraph::build_from_db(&pool).await.unwrap();
    let copy = devotion_back::services::block_service::duplicate_page(&pool, created, user, &graph)
        .await
        .unwrap();

    let (_, _, body) = dav(
        &app,
        "PROPFIND",
        &book_href,
        &auth,
        &[("Depth", "1")],
        PROPFIND_BOOK,
    )
    .await;
    let cards: Vec<String> = hrefs(&body)
        .into_iter()
        .filter(|h| h != &book_href)
        .collect();
    assert_eq!(cards.len(), 3, "{body}");
    assert!(cards.contains(&format!("{book_href}ABCD-EF01.vcf")));
    assert!(
        cards.contains(&format!("{book_href}{copy}.vcf", copy = copy.id)),
        "{body}"
    );
}

#[tokio::test]
async fn each_reader_sees_and_writes_only_what_they_may() {
    let Some(pool) = connect_pool("carddav").await else {
        return;
    };
    let app = router(pool.clone());
    let (alice, alice_email) = seed_user(&pool).await;
    let (bob, bob_email) = seed_user(&pool).await;
    let (book, jean) = seed_people(&pool, alice, "Alice people").await;
    let bob_auth = app_auth(&app, &pool, bob, &bob_email).await;
    let _ = alice_email;
    let bob_home = format!("/dav/addressbooks/{bob}/");
    let bob_book = format!("{bob_home}{book}/");
    let jean_card = format!("{bob_book}{jean}.vcf");

    // Not shared: absent from Bob's home, 404 everywhere, writes included.
    let (_, _, body) = dav(
        &app,
        "PROPFIND",
        &bob_home,
        &bob_auth,
        &[("Depth", "1")],
        PROPFIND_BOOK,
    )
    .await;
    assert!(!body.contains(&book.to_string()), "{body}");
    for (method, path, body) in [
        ("PROPFIND", bob_book.as_str(), ""),
        ("GET", jean_card.as_str(), ""),
        ("PUT", jean_card.as_str(), NEW_CARD),
        ("PUT", &format!("{bob_book}new.vcf") as &str, NEW_CARD),
        ("DELETE", jean_card.as_str(), ""),
    ] {
        let (s, _, _) = dav(&app, method, path, &bob_auth, &[], body).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{method} {path}");
    }
    // Alice's own tree is not Bob's to browse.
    let (s, _, _) = dav(
        &app,
        "PROPFIND",
        &format!("/dav/addressbooks/{alice}/{book}/"),
        &bob_auth,
        &[],
        "",
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Viewer: reads, read-only privileges, every write 403.
    let graph = PermissionGraph::build_from_db(&pool).await.unwrap();
    permission_service::grant(
        &pool,
        &graph,
        alice,
        book,
        Relation::Viewer,
        PermissionSubjectType::User,
        bob,
    )
    .await
    .unwrap();
    let (_, _, body) = dav(
        &app,
        "PROPFIND",
        &bob_home,
        &bob_auth,
        &[("Depth", "1")],
        PROPFIND_BOOK,
    )
    .await;
    assert!(hrefs(&body).contains(&bob_book), "{body}");
    assert!(
        body.contains("<d:read/>") && !body.contains("<d:write/>"),
        "{body}"
    );
    let (s, _, vcf) = dav(&app, "GET", &jean_card, &bob_auth, &[], "").await;
    assert_eq!(s, StatusCode::OK);
    assert!(vcf.contains("FN:Jean Dupont"));
    for (method, path, body) in [
        ("PUT", jean_card.as_str(), NEW_CARD),
        ("PUT", &format!("{bob_book}new.vcf") as &str, NEW_CARD),
        ("DELETE", jean_card.as_str(), ""),
    ] {
        let (s, _, _) = dav(&app, method, path, &bob_auth, &[], body).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{method} {path}");
    }
    assert_eq!(values_of(&pool, jean).await.0["title"], "Jean Dupont");

    // Editor: can add a contact.
    let graph = PermissionGraph::build_from_db(&pool).await.unwrap();
    permission_service::grant(
        &pool,
        &graph,
        alice,
        book,
        Relation::Editor,
        PermissionSubjectType::User,
        bob,
    )
    .await
    .unwrap();
    let (s, _, _) = dav(
        &app,
        "PUT",
        &format!("{bob_book}new.vcf"),
        &bob_auth,
        &[],
        NEW_CARD,
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
}
