//! platform/adapt-mobile-layout — list routes page with `?cursor=&limit=`
//! without ever skipping, repeating, or revealing a row the caller may
//! not read.

use std::collections::HashSet;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use base64::Engine;
use devotion_back::services::auth::CallerIdentity;
use devotion_back::services::permission_service::PermissionGraph;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{TEST_USER_ID, connect_pool, read_json};

fn app(pool: PgPool, caller: Option<CallerIdentity>) -> Router {
    let router = Router::new()
        .route(
            "/api/blocks/pages/tree",
            get(devotion_back::api::rest::blocks::list_page_tree),
        )
        .route(
            "/api/blocks/trash",
            get(devotion_back::api::rest::blocks::list_trashed_pages),
        )
        .route(
            "/api/blocks/{id}",
            axum::routing::patch(devotion_back::api::rest::blocks::update_block),
        )
        .route(
            "/api/blocks/{id}/history",
            get(devotion_back::api::rest::history::list),
        )
        .with_state(pool.clone());
    let router = common::as_test_user(router, pool);
    match caller {
        Some(c) => router.layer(axum::Extension(c)),
        None => router,
    }
}

async fn fetch(router: Router, uri: String) -> (StatusCode, Value) {
    let response = router
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let json = if status == StatusCode::OK {
        read_json(response).await
    } else {
        Value::Null
    };
    (status, json)
}

async fn new_page(pool: &PgPool, parent: Option<Uuid>, sort: f64) -> Uuid {
    let id = devotion_back::services::block_service::create_page(
        pool,
        TEST_USER_ID,
        &PermissionGraph::empty(),
    )
    .await
    .unwrap()
    .id;
    sqlx::query("UPDATE blocks SET parent_id = $2, sort_order = $3 WHERE id = $1")
        .bind(id)
        .bind(parent)
        .bind(sort)
        .execute(pool)
        .await
        .unwrap();
    id
}

async fn grant(pool: &PgPool, object: Uuid, user: Uuid) {
    devotion_back::db::permissions::insert_tuple(
        pool, "block", object, "viewer", "user", user, None,
    )
    .await
    .unwrap();
}

/// The id a cursor resumes after (every cursor ends with the row id).
fn cursor_id(cursor: &str) -> Uuid {
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(cursor)
        .unwrap();
    let key: Vec<Value> = serde_json::from_slice(&bytes).unwrap();
    key.last().unwrap().as_str().unwrap().parse().unwrap()
}

/// Walk a list route page by page; checks on the way that every cursor
/// names a row the caller was just given.
async fn walk(pool: &PgPool, caller: &CallerIdentity, route: &str, limit: i64) -> Vec<Uuid> {
    let mut all = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..100_000 {
        let uri = match &cursor {
            Some(c) => format!("{route}?limit={limit}&cursor={c}"),
            None => format!("{route}?limit={limit}"),
        };
        let (status, body) = fetch(app(pool.clone(), Some(caller.clone())), uri).await;
        assert_eq!(status, StatusCode::OK);
        let items: Vec<Uuid> = body["data"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["id"].as_str().unwrap().parse().unwrap())
            .collect();
        assert!(items.len() as i64 <= limit);
        match body["nextCursor"].as_str() {
            Some(c) => {
                assert_eq!(items.len() as i64, limit, "a page before the last is full");
                assert_eq!(
                    Some(&cursor_id(c)),
                    items.last(),
                    "the cursor is the last row returned"
                );
                cursor = Some(c.to_string());
                all.extend(items);
            }
            None => {
                all.extend(items);
                return all;
            }
        }
    }
    panic!("paging never ended");
}

#[tokio::test]
async fn tree_pages_skip_hidden_rows_without_losing_or_repeating_any() {
    let Some(pool) = connect_pool("pagination").await else {
        return;
    };
    let reader = Uuid::new_v4();
    // Visible and hidden pages interleaved, ties on the sort order and a
    // reorder midpoint float among them.
    let mid = 1.4999999999999998_f64;
    let root = new_page(&pool, None, -1e9).await;
    let mut visible = vec![root];
    let mut hidden = Vec::new();
    for (i, sort) in [mid, mid, 2.0, 2.0, 3.0, mid, 0.5, 0.5]
        .into_iter()
        .enumerate()
    {
        let id = new_page(&pool, Some(root), sort).await;
        if i % 3 == 0 {
            hidden.push(id)
        } else {
            visible.push(id)
        }
    }
    grant(&pool, root, reader).await;
    // A grant on the parent reaches its children; hide the others by
    // moving them under a page the reader cannot see.
    let secret = new_page(&pool, None, -1e9).await;
    hidden.push(secret);
    for &h in &hidden {
        if h != secret {
            sqlx::query("UPDATE blocks SET parent_id = $2 WHERE id = $1")
                .bind(h)
                .bind(secret)
                .execute(&pool)
                .await
                .unwrap();
        }
    }
    let caller = common::user_identity(reader);

    let whole = walk(&pool, &caller, "/api/blocks/pages/tree", 1000).await;
    let by_one = walk(&pool, &caller, "/api/blocks/pages/tree", 1).await;
    assert_eq!(by_one, whole, "paging by one gives the same list, in order");
    assert_eq!(
        by_one.iter().collect::<HashSet<_>>().len(),
        by_one.len(),
        "no repeat"
    );
    for v in &visible {
        assert!(by_one.contains(v), "visible page {v} listed");
    }
    for h in &hidden {
        assert!(!by_one.contains(h), "hidden page {h} never listed");
    }
}

#[tokio::test]
async fn trash_pages_through_every_trashed_page_once() {
    let Some(pool) = connect_pool("pagination").await else {
        return;
    };
    let reader = Uuid::new_v4();
    let mut mine = Vec::new();
    for _ in 0..5 {
        let id = new_page(&pool, None, 0.0).await;
        grant(&pool, id, reader).await;
        mine.push(id);
    }
    // Same trash time for all: the id alone breaks the tie.
    sqlx::query(
        "UPDATE blocks SET alive = false, updated_at = '2020-01-01T00:00:00Z' WHERE id = ANY($1)",
    )
    .bind(&mine)
    .execute(&pool)
    .await
    .unwrap();
    let caller = common::user_identity(reader);
    let listed = walk(&pool, &caller, "/api/blocks/trash", 2).await;
    let listed: Vec<Uuid> = listed.into_iter().filter(|id| mine.contains(id)).collect();
    assert_eq!(listed.len(), 5);
    assert_eq!(listed.iter().collect::<HashSet<_>>().len(), 5);
}

#[tokio::test]
async fn history_refuses_before_it_validates_the_cursor() {
    let Some(pool) = connect_pool("pagination").await else {
        return;
    };
    let id = new_page(&pool, None, 0.0).await;
    let uri = format!("/api/blocks/{id}/history?cursor=garbage");
    let stranger = common::user_identity(Uuid::new_v4());
    assert_eq!(
        fetch(app(pool.clone(), Some(stranger)), uri.clone())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        fetch(app(pool.clone(), None), uri).await.0,
        StatusCode::BAD_REQUEST
    );
    let (status, _) = fetch(
        app(pool.clone(), None),
        format!("/api/blocks/{id}/history?limit=0"),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn history_pages_newest_first() {
    let Some(pool) = connect_pool("pagination").await else {
        return;
    };
    let id = new_page(&pool, None, 0.0).await;
    // Three separate sittings: age the versions between saves.
    for title in ["One", "Two", "Three"] {
        let status = app(pool.clone(), None)
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/blocks/{id}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "properties": { "title": title } }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap()
            .status();
        assert_eq!(status, StatusCode::OK);
        sqlx::query(
            "UPDATE block_revisions SET created_at = created_at - interval '1 day', \
             updated_at = updated_at - interval '1 day' WHERE block_id = $1",
        )
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    }
    let owner = common::test_user();
    let route = format!("/api/blocks/{id}/history");
    let whole = walk(&pool, &owner, &route, 1000).await;
    assert!(whole.len() >= 3, "several versions: {}", whole.len());
    assert_eq!(walk(&pool, &owner, &route, 1).await, whole);
}
