//! platform/export-data — the export holds exactly what the caller owns,
//! in formats other tools read: Markdown pages, CSV databases, the
//! original uploads.
//!
//! Every test works with fresh users and fresh blocks, so the suite is
//! parallel-safe against the shared test database.

use std::collections::HashMap;
use std::io::Read;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::routing::get;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::connect_pool;

use devotion_back::services::auth::{CallerIdentity, SubjectType};
use devotion_back::services::export_service;
use devotion_back::services::permission_service::{
    PermissionGraph, PermissionSubjectType, PermissionTuple, Relation,
};

async fn fresh_user(pool: &PgPool) -> Uuid {
    let (id,): (Uuid,) =
        sqlx::query_as("INSERT INTO users (email, password_hash) VALUES ($1, 'x') RETURNING id")
            .bind(format!("export-{}@example.test", Uuid::new_v4()))
            .fetch_one(pool)
            .await
            .expect("insert user");
    id
}

async fn insert_block(pool: &PgPool, kind: &str, parent: Option<Uuid>, props: Value, alive: bool) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO blocks (id, type, parent_id, properties, alive, sort_order) \
         VALUES ($1, $2, $3, $4, $5, (SELECT count(*) FROM blocks))",
    )
    .bind(id)
    .bind(kind)
    .bind(parent)
    .bind(props)
    .bind(alive)
    .execute(pool)
    .await
    .expect("insert block");
    id
}

async fn insert_file(pool: &PgPool, dir: &std::path::Path, name: &str, bytes: &[u8]) -> Uuid {
    let id = Uuid::new_v4();
    let stored = format!("{id}.bin");
    std::fs::write(dir.join(&stored), bytes).unwrap();
    sqlx::query(
        "INSERT INTO files (id, filename, mime_type, size_bytes, storage_path) VALUES ($1, $2, 'image/png', $3, $4)",
    )
    .bind(id)
    .bind(name)
    .bind(bytes.len() as i64)
    .bind(stored)
    .execute(pool)
    .await
    .expect("insert file");
    id
}

fn owner(user: Uuid, relation: Relation) -> PermissionTuple {
    PermissionTuple {
        id: Uuid::new_v4(),
        relation,
        subject_type: PermissionSubjectType::User,
        subject_id: user,
        granted_by: Some(user),
    }
}

/// Unzip into `path inside the root folder → text or bytes`.
fn unzip(file: std::fs::File) -> HashMap<String, Vec<u8>> {
    let mut archive = zip::ZipArchive::new(file).expect("valid zip");
    let mut out = HashMap::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).unwrap();
        let name = entry.name().to_string();
        let (root, rest) = name.split_once('/').expect("everything under one root folder");
        assert!(root.starts_with("devotion-export-"), "root folder: {root}");
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        out.insert(rest.to_string(), bytes);
    }
    out
}

fn text(files: &HashMap<String, Vec<u8>>, path: &str) -> String {
    let bytes = files.get(path).unwrap_or_else(|| panic!("{path} missing; got {:?}", files.keys()));
    String::from_utf8(bytes.clone()).unwrap()
}

fn paragraph(t: &str) -> Value {
    json!({"type": "p", "children": [{"text": t}]})
}

#[tokio::test]
async fn export_holds_owned_pages_databases_and_referenced_files_only() {
    let Some(pool) = connect_pool("export").await else { return };
    let me = fresh_user(&pool).await;
    let other = fresh_user(&pool).await;
    let storage = std::env::temp_dir().join(format!("devotion-export-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&storage).unwrap();

    let photo = insert_file(&pool, &storage, "photo.png", b"PNG-BYTES").await;
    let receipt = insert_file(&pool, &storage, "receipt.png", b"RECEIPT").await;
    let unreferenced = insert_file(&pool, &storage, "someone-else.png", b"NOT MINE").await;

    // My tree: Home (page) > Budget (database) + Notes (sub-page).
    let home = insert_block(&pool, "page", None, json!({"title": "Home"}), true).await;
    let budget = insert_block(
        &pool,
        "collection",
        Some(home),
        json!({"title": "Budget", "schema": [
            {"name": "Title", "type": "text"},
            {"name": "Amount", "type": "number"},
            {"name": "Tags", "type": "multi-select"},
            {"name": "Receipt", "type": "file"},
            {"name": "Paid with", "type": "relation"}
        ]}),
        true,
    )
    .await;
    let card = insert_block(&pool, "page", Some(budget), json!({"title": "Card"}), true).await;
    let rent = insert_block(
        &pool,
        "page",
        Some(budget),
        json!({
            "title": "Rent, June",
            "values": {"Amount": 900.5, "Tags": ["home", "monthly"], "Receipt": receipt.to_string(), "Paid with": card.to_string()},
            "content": [paragraph("Paid by transfer.")]
        }),
        true,
    )
    .await;
    let notes = insert_block(&pool, "page", Some(home), json!({"title": "Notes"}), true).await;
    let home_content = json!([
        {"type": "h1", "children": [{"text": "Welcome"}]},
        {"type": "img", "url": format!("/api/files/{photo}"), "children": [{"text": ""}]},
        {"type": "database_view", "collectionId": budget.to_string(), "children": [{"text": ""}]}
    ]);
    sqlx::query("UPDATE blocks SET properties = properties || jsonb_build_object('content', $2::jsonb) WHERE id = $1")
        .bind(home)
        .bind(&home_content)
        .execute(&pool)
        .await
        .unwrap();
    let trashed = insert_block(&pool, "page", None, json!({"title": "Trashed page"}), false).await;

    // Not mine: owned by someone else, and one merely shared with me.
    let theirs = insert_block(
        &pool,
        "page",
        None,
        json!({"title": "Their diary", "content": [
            {"type": "img", "url": format!("/api/files/{unreferenced}"), "children": [{"text": ""}]}
        ]}),
        true,
    )
    .await;
    let shared = insert_block(&pool, "page", None, json!({"title": "Shared with me"}), true).await;

    let graph = PermissionGraph::empty();
    for (id, parent) in [
        (home, None),
        (budget, Some(home)),
        (card, Some(budget)),
        (rent, Some(budget)),
        (notes, Some(home)),
        (trashed, None),
        (theirs, None),
        (shared, None),
    ] {
        graph.add_block(id, parent).await;
    }
    graph.add_tuple(home, owner(me, Relation::Owner)).await;
    graph.add_tuple(trashed, owner(me, Relation::Owner)).await;
    graph.add_tuple(theirs, owner(other, Relation::Owner)).await;
    graph.add_tuple(shared, owner(other, Relation::Owner)).await;
    graph.add_tuple(shared, owner(me, Relation::Editor)).await;

    let archive = export_service::export_owned(&pool, &graph, me, &storage, &std::env::temp_dir())
        .await
        .expect("export");
    assert_eq!(archive.summary.pages, 2, "Home and Notes");
    assert_eq!(archive.summary.databases, 1);
    assert_eq!(archive.summary.entries, 2);
    assert_eq!(archive.summary.files, 2);
    let files = unzip(archive.file);

    // Pages: Markdown, sub-pages in a folder named after the parent.
    let home_md = text(&files, "Home.md");
    assert!(home_md.starts_with("# Home\n"), "{home_md}");
    assert!(home_md.contains("# Welcome"), "{home_md}");
    assert!(home_md.contains("![](files/photo.png)"), "image points into the archive: {home_md}");
    assert!(home_md.contains("[Budget](Home/Budget.csv)"), "{home_md}");
    assert!(home_md.contains("[Notes](Home/Notes.md)"), "{home_md}");
    assert!(files.contains_key("Home/Notes.md"));

    // Database: CSV with the title in the first column, values after.
    let csv = text(&files, "Home/Budget.csv");
    let csv = csv.trim_start_matches('\u{feff}');
    let lines: Vec<&str> = csv.split("\r\n").collect();
    assert_eq!(lines[0], "Title,Amount,Tags,Receipt,Paid with");
    assert!(lines.contains(&"Card,,,,"), "{csv}");
    assert!(
        lines.contains(&"\"Rent, June\",900.5,\"home, monthly\",../files/receipt.png,Card"),
        "{csv}"
    );
    // An entry with a written body also gets its own page.
    assert!(text(&files, "Home/Budget/Rent, June.md").contains("Paid by transfer."));
    assert!(!files.keys().any(|k| k.starts_with("Home/Budget/Card")), "empty entry stays a row only");

    // Uploads: the referenced originals, byte for byte, and nothing else.
    assert_eq!(files.get("files/photo.png").map(Vec::as_slice), Some(&b"PNG-BYTES"[..]));
    assert_eq!(files.get("files/receipt.png").map(Vec::as_slice), Some(&b"RECEIPT"[..]));
    let all = files.keys().cloned().collect::<Vec<_>>().join("\n");
    assert!(!all.contains("someone-else"), "{all}");
    assert!(!all.contains("Their diary") && !all.contains("Shared with me") && !all.contains("Trashed"), "{all}");
    let raw = text(&files, "devotion-blocks.json");
    assert!(!raw.contains(&theirs.to_string()) && !raw.contains(&shared.to_string()));
    assert!(text(&files, "README.txt").contains("NOT A BACKUP"));

    std::fs::remove_dir_all(&storage).ok();
}

#[tokio::test]
async fn colliding_titles_get_distinct_files() {
    let Some(pool) = connect_pool("export").await else { return };
    let me = fresh_user(&pool).await;
    let graph = PermissionGraph::empty();
    for body in ["first", "second"] {
        let id = insert_block(&pool, "page", None, json!({"title": "Plan", "content": [paragraph(body)]}), true).await;
        graph.add_block(id, None).await;
        graph.add_tuple(id, owner(me, Relation::Owner)).await;
    }
    let archive = export_service::export_owned(&pool, &graph, me, &std::env::temp_dir(), &std::env::temp_dir())
        .await
        .expect("export");
    let files = unzip(archive.file);
    let both = format!("{}{}", text(&files, "Plan.md"), text(&files, "Plan (2).md"));
    assert!(both.contains("first") && both.contains("second"), "no page overwrites another");
}

fn router(pool: PgPool, identity: CallerIdentity) -> Router {
    let app = Router::new()
        .route("/api/export", get(devotion_back::api::rest::export::export_all))
        .with_state(pool.clone());
    common::as_test_user(app, pool).layer(axum::middleware::from_fn(
        move |mut req: axum::extract::Request, next: axum::middleware::Next| {
            let identity = identity.clone();
            async move {
                req.extensions_mut().insert(identity);
                next.run(req).await
            }
        },
    ))
}

#[tokio::test]
async fn route_serves_a_zip_to_a_user_and_refuses_a_share_link() {
    let Some(pool) = connect_pool("export").await else { return };
    let me = fresh_user(&pool).await;

    let res = router(pool.clone(), common::user_identity(me))
        .oneshot(Request::get("/api/export").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()[header::CONTENT_TYPE], "application/zip");
    assert!(res.headers()[header::CONTENT_DISPOSITION].to_str().unwrap().starts_with("attachment;"));
    let body = axum::body::to_bytes(res.into_body(), 16 * 1024 * 1024).await.unwrap();
    assert!(zip::ZipArchive::new(std::io::Cursor::new(body)).is_ok());

    let mut guest = common::user_identity(Uuid::new_v4());
    guest.subject_type = SubjectType::Guest;
    let res = router(pool, guest)
        .oneshot(Request::get("/api/export").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}
