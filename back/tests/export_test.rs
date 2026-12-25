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
use devotion_back::services::compute_service::Viewer;
use devotion_back::services::export_service;
use devotion_back::services::permission_service::{
    PermissionGraph, PermissionSubjectType, PermissionTuple, Relation,
};

async fn fresh_user(pool: &PgPool) -> Uuid {
    let (id,): (Uuid,) = sqlx::query_as("INSERT INTO users (email) VALUES ($1) RETURNING id")
        .bind(format!("export-{}@example.test", Uuid::new_v4()))
        .fetch_one(pool)
        .await
        .expect("insert user");
    id
}

async fn insert_block(
    pool: &PgPool,
    kind: &str,
    parent: Option<Uuid>,
    props: Value,
    alive: bool,
) -> Uuid {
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

fn viewer(graph: PermissionGraph, user: Uuid) -> Viewer {
    Viewer::new(std::sync::Arc::new(graph), common::user_identity(user))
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
        let name = entry.name().unwrap().to_string();
        let (root, rest) = name
            .split_once('/')
            .expect("everything under one root folder");
        assert!(root.starts_with("devotion-export-"), "root folder: {root}");
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        out.insert(rest.to_string(), bytes);
    }
    out
}

fn text(files: &HashMap<String, Vec<u8>>, path: &str) -> String {
    let bytes = files
        .get(path)
        .unwrap_or_else(|| panic!("{path} missing; got {:?}", files.keys()));
    String::from_utf8(bytes.clone()).unwrap()
}

fn paragraph(t: &str) -> Value {
    json!({"type": "p", "children": [{"text": t}]})
}

#[tokio::test]
async fn export_holds_owned_pages_databases_and_referenced_files_only() {
    let Some(pool) = connect_pool("export").await else {
        return;
    };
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
    let shared = insert_block(
        &pool,
        "page",
        None,
        json!({"title": "Shared with me"}),
        true,
    )
    .await;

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

    let archive = export_service::export_owned(
        &pool,
        &viewer(graph, me),
        me,
        &storage,
        &std::env::temp_dir(),
    )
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
    assert!(
        home_md.contains("![](files/photo.png)"),
        "image points into the archive: {home_md}"
    );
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
    assert!(
        !files.keys().any(|k| k.starts_with("Home/Budget/Card")),
        "empty entry stays a row only"
    );

    // Uploads: the referenced originals, byte for byte, and nothing else.
    assert_eq!(
        files.get("files/photo.png").map(Vec::as_slice),
        Some(&b"PNG-BYTES"[..])
    );
    assert_eq!(
        files.get("files/receipt.png").map(Vec::as_slice),
        Some(&b"RECEIPT"[..])
    );
    let all = files.keys().cloned().collect::<Vec<_>>().join("\n");
    assert!(!all.contains("someone-else"), "{all}");
    assert!(
        !all.contains("Their diary") && !all.contains("Shared with me") && !all.contains("Trashed"),
        "{all}"
    );
    let raw = text(&files, "devotion-blocks.json");
    assert!(!raw.contains(&theirs.to_string()) && !raw.contains(&shared.to_string()));
    assert!(text(&files, "README.txt").contains("NOT A BACKUP"));

    std::fs::remove_dir_all(&storage).ok();
}

#[tokio::test]
async fn colliding_titles_get_distinct_files() {
    let Some(pool) = connect_pool("export").await else {
        return;
    };
    let me = fresh_user(&pool).await;
    let graph = PermissionGraph::empty();
    for body in ["first", "second"] {
        let id = insert_block(
            &pool,
            "page",
            None,
            json!({"title": "Plan", "content": [paragraph(body)]}),
            true,
        )
        .await;
        graph.add_block(id, None).await;
        graph.add_tuple(id, owner(me, Relation::Owner)).await;
    }
    let archive = export_service::export_owned(
        &pool,
        &viewer(graph, me),
        me,
        &std::env::temp_dir(),
        &std::env::temp_dir(),
    )
    .await
    .expect("export");
    let files = unzip(archive.file);
    let both = format!("{}{}", text(&files, "Plan.md"), text(&files, "Plan (2).md"));
    assert!(
        both.contains("first") && both.contains("second"),
        "no page overwrites another"
    );
}

/// Formula and rollup columns hold what the exporting user sees in the
/// app: computed for them, after links they cannot read are stripped,
/// and never written into the raw records.
#[tokio::test]
async fn computed_columns_are_exported_as_the_owner_reads_them() {
    let Some(pool) = connect_pool("export").await else {
        return;
    };
    let me = fresh_user(&pool).await;
    let other = fresh_user(&pool).await;

    // Their database, which I cannot read, and one of its entries.
    let secrets = insert_block(
        &pool,
        "collection",
        None,
        json!({"title": "Secrets", "schema": [
            {"name": "Title", "type": "text"}
        ]}),
        true,
    )
    .await;
    let secret = insert_block(
        &pool,
        "page",
        Some(secrets),
        json!({"title": "hidden"}),
        true,
    )
    .await;

    // My databases: Projects, and Tasks linking to a project.
    let projects = insert_block(
        &pool,
        "collection",
        None,
        json!({"title": "Projects", "schema": [
            {"name": "Title", "type": "text"}
        ]}),
        true,
    )
    .await;
    let tasks = insert_block(
        &pool,
        "collection",
        None,
        json!({"title": "Tasks", "schema": [
            {"name": "Title", "type": "text"},
            {"name": "Hours", "type": "number"},
            {"name": "Project", "type": "relation", "targetCollectionId": projects.to_string()},
            {"name": "Secret", "type": "relation"}
        ]}),
        true,
    )
    .await;
    // Projects rolls up the hours of its tasks; Tasks doubles its hours
    // and echoes its Secret link.
    let projects_schema = json!([
        {"name": "Title", "type": "text"},
        {"name": "Total", "type": "rollup", "rollup": {
            "sourceCollectionId": tasks.to_string(), "relationProperty": "Project",
            "targetProperty": "Hours", "function": "sum"
        }}
    ]);
    let tasks_schema = json!([
        {"name": "Title", "type": "text"},
        {"name": "Hours", "type": "number"},
        {"name": "Project", "type": "relation", "targetCollectionId": projects.to_string()},
        {"name": "Secret", "type": "relation"},
        {"name": "Double", "type": "formula", "formula": "prop(\"Hours\") * 2"},
        {"name": "Echo", "type": "formula", "formula": "prop(\"Secret\")"}
    ]);
    for (id, schema) in [(projects, &projects_schema), (tasks, &tasks_schema)] {
        sqlx::query(
            "UPDATE blocks SET properties = jsonb_set(properties, '{schema}', $2) WHERE id = $1",
        )
        .bind(id)
        .bind(schema)
        .execute(&pool)
        .await
        .unwrap();
    }
    let launch = insert_block(
        &pool,
        "page",
        Some(projects),
        json!({"title": "Launch"}),
        true,
    )
    .await;
    let t1 = insert_block(
        &pool,
        "page",
        Some(tasks),
        json!({"title": "Write", "values": {
            "Hours": 3, "Project": launch.to_string(), "Secret": secret.to_string()
        }}),
        true,
    )
    .await;
    let t2 = insert_block(
        &pool,
        "page",
        Some(tasks),
        json!({"title": "Ship", "values": {
            "Hours": 1.5, "Project": launch.to_string()
        }}),
        true,
    )
    .await;

    let graph = PermissionGraph::empty();
    for (id, parent) in [
        (secrets, None),
        (secret, Some(secrets)),
        (projects, None),
        (tasks, None),
        (launch, Some(projects)),
        (t1, Some(tasks)),
        (t2, Some(tasks)),
    ] {
        graph.add_block(id, parent).await;
    }
    graph
        .add_tuple(secrets, owner(other, Relation::Owner))
        .await;
    graph.add_tuple(projects, owner(me, Relation::Owner)).await;
    graph.add_tuple(tasks, owner(me, Relation::Owner)).await;

    let archive = export_service::export_owned(
        &pool,
        &viewer(graph, me),
        me,
        &std::env::temp_dir(),
        &std::env::temp_dir(),
    )
    .await
    .expect("export");
    let files = unzip(archive.file);

    let tasks_csv = text(&files, "Tasks.csv");
    let lines: Vec<&str> = tasks_csv
        .trim_start_matches('\u{feff}')
        .split("\r\n")
        .collect();
    assert_eq!(lines[0], "Title,Hours,Project,Secret,Double,Echo");
    assert!(
        lines.contains(&"Write,3,Launch,,6,"),
        "formula computed, hidden link not echoed: {tasks_csv}"
    );
    assert!(lines.contains(&"Ship,1.5,Launch,,3,"), "{tasks_csv}");
    assert!(!tasks_csv.contains(&secret.to_string()), "{tasks_csv}");

    let projects_csv = text(&files, "Projects.csv");
    let lines: Vec<&str> = projects_csv
        .trim_start_matches('\u{feff}')
        .split("\r\n")
        .collect();
    assert_eq!(lines[0], "Title,Total");
    assert!(
        lines.contains(&"Launch,4.5"),
        "rollup computed: {projects_csv}"
    );

    // The raw records keep stored values only.
    let raw: Value = serde_json::from_str(&text(&files, "devotion-blocks.json")).unwrap();
    let raw_t1 = raw
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == json!(t1.to_string()))
        .unwrap();
    let values = raw_t1["properties"]["values"].as_object().unwrap();
    assert!(
        !values.contains_key("Double") && !values.contains_key("Echo"),
        "{raw_t1}"
    );
    let raw_launch = raw
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == json!(launch.to_string()))
        .unwrap();
    assert!(
        raw_launch["properties"]
            .get("values")
            .is_none_or(|v| v.get("Total").is_none()),
        "{raw_launch}"
    );
}

fn router(pool: PgPool, identity: CallerIdentity) -> Router {
    let app = Router::new()
        .route(
            "/api/export",
            get(devotion_back::api::rest::export::export_all),
        )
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
    let Some(pool) = connect_pool("export").await else {
        return;
    };
    let me = fresh_user(&pool).await;

    let res = router(pool.clone(), common::user_identity(me))
        .oneshot(Request::get("/api/export").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()[header::CONTENT_TYPE], "application/zip");
    assert!(
        res.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment;")
    );
    let body = axum::body::to_bytes(res.into_body(), 16 * 1024 * 1024)
        .await
        .unwrap();
    assert!(zip::ZipArchive::new(std::io::Cursor::new(body)).is_ok());

    let mut guest = common::user_identity(Uuid::new_v4());
    guest.subject_type = SubjectType::Guest;
    let res = router(pool, guest)
        .oneshot(Request::get("/api/export").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

/// databases/embed-linked-views — a linked view exports as a link to
/// its source when the source is exported too; a linked view of a
/// database the exporter does not own leaves no title and no id.
#[tokio::test]
async fn linked_views_link_to_an_exported_source_and_say_nothing_otherwise() {
    let Some(pool) = connect_pool("export").await else {
        return;
    };
    let me = fresh_user(&pool).await;
    let other = fresh_user(&pool).await;
    let mine = insert_block(
        &pool,
        "collection",
        None,
        json!({"title": "Chores", "schema": [{"name": "Title", "type": "text"}]}),
        true,
    )
    .await;
    let theirs = insert_block(
        &pool,
        "collection",
        None,
        json!({"title": "Their secrets", "schema": [{"name": "Title", "type": "text"}]}),
        true,
    )
    .await;
    let page = insert_block(&pool, "page", None, json!({"title": "Week"}), true).await;
    let to_mine = insert_block(
        &pool,
        "linked-view",
        Some(page),
        json!({"sourceCollectionId": mine.to_string(), "viewType": "table"}),
        true,
    )
    .await;
    let to_theirs = insert_block(
        &pool,
        "linked-view",
        Some(page),
        json!({"sourceCollectionId": theirs.to_string(), "viewType": "table"}),
        true,
    )
    .await;
    let content = json!([
        {"type": "linked_view", "linkedViewId": to_mine.to_string(), "children": [{"text": ""}]},
        {"type": "linked_view", "linkedViewId": to_theirs.to_string(), "children": [{"text": ""}]}
    ]);
    sqlx::query("UPDATE blocks SET properties = properties || jsonb_build_object('content', $2::jsonb) WHERE id = $1")
        .bind(page)
        .bind(&content)
        .execute(&pool)
        .await
        .unwrap();
    let graph = PermissionGraph::empty();
    for (id, parent) in [
        (mine, None),
        (theirs, None),
        (page, None),
        (to_mine, Some(page)),
        (to_theirs, Some(page)),
    ] {
        graph.add_block(id, parent).await;
    }
    graph.add_tuple(mine, owner(me, Relation::Owner)).await;
    graph.add_tuple(page, owner(me, Relation::Owner)).await;
    graph.add_tuple(theirs, owner(other, Relation::Owner)).await;

    let archive = export_service::export_owned(
        &pool,
        &viewer(graph, me),
        me,
        &std::env::temp_dir(),
        &std::env::temp_dir(),
    )
    .await
    .expect("export");
    let files = unzip(archive.file);
    let md = text(&files, "Week.md");
    assert!(md.contains("[Chores](Chores.csv)"), "{md}");
    assert!(
        !md.contains("Their secrets") && !md.contains(&theirs.to_string()),
        "{md}"
    );
    let raw = text(&files, "devotion-blocks.json");
    assert!(
        !raw.contains(&theirs.to_string()),
        "the raw dump names no foreign source"
    );
}
