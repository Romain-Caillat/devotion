//! access/sign-file-urls — files are served only at short-lived signed
//! addresses, handed out to readers of a block that references them.
//!
//! Runs the real `caller_identity_middleware` with real session tokens,
//! so the door (no identity, signed or not) is exercised as in prod.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::routing::get;
use serde_json::json;
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{connect_pool, read_json};

use devotion_back::services::auth::{self, AuthState};
use devotion_back::services::permission_service::{PermissionGraph, PermissionGraphExt};
use devotion_back::services::{file_service, file_url_service};

const KEY: &[u8] = &[7u8; 32];
const PASSWORD: &str = "correct horse battery staple";
/// A 1×1 PNG: magic bytes the upload validator recognises.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

fn app(pool: PgPool) -> Router {
    let graph_pool = pool.clone();
    Router::new()
        .route("/api/files/{id}", get(devotion_back::api::rest::files::get_file))
        .route(
            "/api/files/upload",
            axum::routing::post(devotion_back::api::rest::files::upload_file),
        )
        .route(
            "/api/blocks/{id}/file-urls",
            get(devotion_back::api::rest::files::block_file_urls),
        )
        .with_state(pool.clone())
        .layer(axum::middleware::from_fn(
            devotion_back::middleware::auth::caller_identity_middleware,
        ))
        .layer(axum::Extension(AuthState { pool, hmac_key: KEY.to_vec() }))
        .layer(axum::middleware::from_fn(
            move |mut req: axum::extract::Request, next: axum::middleware::Next| {
                let pool = graph_pool.clone();
                async move {
                    let graph = PermissionGraph::build_from_db(&pool).await.expect("graph");
                    req.extensions_mut().insert::<PermissionGraphExt>(std::sync::Arc::new(graph));
                    next.run(req).await
                }
            },
        ))
}

/// A fresh user and a valid access token for them.
async fn signed_in_user(pool: &PgPool) -> (Uuid, String) {
    use argon2::Argon2;
    use argon2::password_hash::rand_core::OsRng;
    use argon2::password_hash::{PasswordHasher, SaltString};
    let hash = Argon2::default()
        .hash_password(PASSWORD.as_bytes(), &SaltString::generate(&mut OsRng))
        .unwrap()
        .to_string();
    let email = format!("files-{}@example.test", Uuid::new_v4());
    let (id,): (Uuid,) =
        sqlx::query_as("INSERT INTO users (email, password_hash) VALUES ($1, $2) RETURNING id")
            .bind(&email)
            .bind(&hash)
            .fetch_one(pool)
            .await
            .unwrap();
    let out = auth::login(pool, KEY, &email, PASSWORD).await.expect("login");
    (id, out.access_token)
}

async fn owned_page(pool: &PgPool, owner: Uuid, props: serde_json::Value) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO blocks (id, type, properties) VALUES ($1, 'page', $2)")
        .bind(id)
        .bind(props)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO permissions (object_type, object_id, relation, subject_type, subject_id) \
         VALUES ('block', $1, 'owner', 'user', $2)",
    )
    .bind(id)
    .bind(owner)
    .execute(pool)
    .await
    .unwrap();
    id
}

async fn upload(pool: &PgPool) -> Uuid {
    file_service::store_file(pool, "photo.png", "image/png", PNG).await.expect("store").id
}

async fn fetch(app: &Router, uri: &str, token: Option<&str>) -> axum::response::Response {
    let mut req = Request::builder().uri(uri);
    if let Some(t) = token {
        req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    app.clone().oneshot(req.body(Body::empty()).unwrap()).await.unwrap()
}

/// Signed addresses for `block`, as `token`'s holder.
async fn file_urls(app: &Router, block: Uuid, token: &str) -> (StatusCode, serde_json::Value) {
    let res = fetch(app, &format!("/api/blocks/{block}/file-urls"), Some(token)).await;
    let status = res.status();
    let body = if status == StatusCode::OK { read_json(res).await["data"].clone() } else { json!(null) };
    (status, body)
}

#[tokio::test]
async fn a_reader_gets_signed_addresses_that_serve_the_bytes_without_a_session() {
    let Some(pool) = connect_pool("file_urls").await else { return };
    let (me, token) = signed_in_user(&pool).await;
    let (photo, cover) = (upload(&pool).await, upload(&pool).await);
    let page = owned_page(
        &pool,
        me,
        json!({"title": "Trip", "cover": format!("/api/files/{cover}"), "content": [
            {"type": "img", "url": format!("/api/files/{photo}"), "children": [{"text": ""}]}
        ]}),
    )
    .await;
    let app = app(pool);

    let (status, data) = file_urls(&app, page, &token).await;
    assert_eq!(status, StatusCode::OK);
    for id in [photo, cover] {
        let url = data["urls"][id.to_string()].as_str().expect("signed address for each file");
        // An <img> tag: no Authorization header.
        let res = fetch(&app, url, None).await;
        assert_eq!(res.status(), StatusCode::OK, "{url}");
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
        assert_eq!(&bytes[..], PNG);
    }
}

#[tokio::test]
async fn a_stranger_gets_no_address_and_a_reader_gets_none_for_another_blocks_file() {
    let Some(pool) = connect_pool("file_urls").await else { return };
    let (owner, _) = signed_in_user(&pool).await;
    let (stranger, stranger_token) = signed_in_user(&pool).await;
    let secret = upload(&pool).await;
    let diary = owned_page(
        &pool,
        owner,
        json!({"content": [{"type": "img", "url": format!("/api/files/{secret}"), "children": []}]}),
    )
    .await;
    let own_page = owned_page(&pool, stranger, json!({"title": "Mine"})).await;
    let app = app(pool);

    let (status, _) = file_urls(&app, diary, &stranger_token).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "an unreadable block looks like a missing one");

    let (status, data) = file_urls(&app, own_page, &stranger_token).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        data["urls"].get(secret.to_string()).is_none(),
        "a block the caller can read does not sign files it does not reference"
    );
}

#[tokio::test]
async fn unsigned_expired_or_forged_addresses_serve_nothing() {
    let Some(pool) = connect_pool("file_urls").await else { return };
    let (_, token) = signed_in_user(&pool).await;
    let (file, other) = (upload(&pool).await, upload(&pool).await);
    let app = app(pool);
    let now = chrono::Utc::now().timestamp();

    let expired = file_url_service::signed_url(KEY, file, now - 1);
    let other_files = file_url_service::sign(KEY, other, now + 600);
    let forged_key = file_url_service::signed_url(&[9u8; 32], file, now + 600);
    let pushed = {
        let sig = file_url_service::sign(KEY, file, now + 60);
        format!("/api/files/{file}?exp={}&sig={sig}", now + 6000)
    };
    let cases = [
        ("unsigned", format!("/api/files/{file}")),
        ("expired", expired),
        ("signature of another file", format!("/api/files/{file}?exp={}&sig={other_files}", now + 600)),
        ("signed with another key", forged_key),
        ("expiry pushed back", pushed),
    ];
    for (what, url) in &cases {
        assert_eq!(fetch(&app, url, None).await.status(), StatusCode::UNAUTHORIZED, "{what}, no session");
        assert_eq!(
            fetch(&app, url, Some(&token)).await.status(),
            StatusCode::UNAUTHORIZED,
            "{what}, signed in: a session alone does not open a file"
        );
    }
}

#[tokio::test]
async fn an_upload_comes_back_with_an_address_that_shows_it_before_any_page_references_it() {
    let Some(pool) = connect_pool("file_urls").await else { return };
    let (_, token) = signed_in_user(&pool).await;
    let app = app(pool);
    let boundary = "devotion-test-boundary";
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"photo.png\"\r\n\
         Content-Type: image/png\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(PNG);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/files/upload")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let data = read_json(res).await["data"].clone();
    let url = data["signedUrl"].as_str().expect("signed address");
    let res = fetch(&app, url, None).await;
    assert_eq!(res.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
    assert_eq!(&bytes[..], PNG);
}
