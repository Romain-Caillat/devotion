//! platform/import-existing-data — a Notion export, a plain CSV and a
//! zip of notes come in as pages and databases the importer owns, with
//! their hierarchy, columns, bodies and attachments; a replay creates
//! nothing twice.
//!
//! Every test works with fresh users and fresh keys (Notion ids are
//! minted per test), so the suite is parallel-safe against the shared
//! test database.

use std::io::Write;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::routing::post;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::connect_pool;

use devotion_back::services::auth::{CallerIdentity, SubjectType};
use devotion_back::services::import_service::{self, ImportOptions, ImportReport};
use devotion_back::services::import_source::TempFile;
use devotion_back::services::permission_service::{PermissionGraph, Relation};

const PNG: &[u8] =
    b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89";

async fn fresh_user(pool: &PgPool) -> Uuid {
    let (id,): (Uuid,) = sqlx::query_as("INSERT INTO users (email) VALUES ($1) RETURNING id")
        .bind(format!("import-{}@example.test", Uuid::new_v4()))
        .fetch_one(pool)
        .await
        .expect("insert user");
    id
}

fn hex_id() -> String {
    Uuid::new_v4().simple().to_string()
}

fn zip_of(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut buf);
        for (name, bytes) in entries {
            w.start_file(name.as_str(), zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(bytes).unwrap();
        }
        w.finish().unwrap();
    }
    buf.into_inner()
}

fn staged(bytes: &[u8]) -> TempFile {
    let t = TempFile::new(&std::env::temp_dir(), ".upload");
    std::fs::write(&t.path, bytes).unwrap();
    t
}

async fn import(
    pool: &PgPool,
    graph: &PermissionGraph,
    user: Uuid,
    name: &str,
    bytes: &[u8],
    options: ImportOptions,
) -> ImportReport {
    let file = staged(bytes);
    let (source, plan) =
        import_service::open(&file, name.to_string(), &std::env::temp_dir(), options)
            .await
            .expect("open");
    import_service::run(pool, graph, user, source, &plan)
        .await
        .expect("run")
}

async fn block(pool: &PgPool, id: Uuid) -> (String, Option<Uuid>, Value) {
    sqlx::query_as("SELECT type, parent_id, properties FROM blocks WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .expect("block")
}

async fn children(pool: &PgPool, parent: Uuid) -> Vec<(Uuid, String, Value)> {
    sqlx::query_as("SELECT id, type, properties FROM blocks WHERE parent_id = $1 AND alive ORDER BY sort_order, created_at")
        .bind(parent)
        .fetch_all(pool)
        .await
        .expect("children")
}

fn titled<'a>(rows: &'a [(Uuid, String, Value)], title: &str) -> &'a (Uuid, String, Value) {
    rows.iter()
        .find(|(_, _, p)| p["title"] == title)
        .unwrap_or_else(|| panic!("no child titled {title}: {rows:?}"))
}

/// A small Notion workspace: Home > (Notes, Tasks database with one
/// entry body, a photo).
fn notion_export() -> Vec<u8> {
    let (home, notes, tasks, milk) = (hex_id(), hex_id(), hex_id(), hex_id());
    let csv = "\u{feff}Name,Status,Due,Done,Estimate,Tags\n\
               Buy milk,Todo,\"September 25, 2026\",No,2,\"home, urgent\"\n\
               Pay rent,Done,\"October 1, 2026\",Yes,soon,home\n\
               Call mum,Done,\"October 2, 2026\",Yes,1,\"home, family\"\n\
               Water plants,Done,\"October 3, 2026\",No,1,home\n";
    let part = zip_of(&[
        (
            format!("Home {home}.md"),
            format!(
                "# Home\n\nWelcome **home**.\n\n[Tasks](Home%20{home}/Tasks%20{tasks}.csv)\n\n[Notes](Home%20{home}/Notes%20{notes}.md)\n\n![](Home%20{home}/photo.png)\n"
            )
            .into_bytes(),
        ),
        (
            format!("Home {home}/Notes {notes}.md"),
            format!("# Notes\n\nBack to [home](../Home%20{home}.md), or [the web](https://example.com).\n").into_bytes(),
        ),
        (format!("Home {home}/photo.png"), PNG.to_vec()),
        (format!("Home {home}/Tasks {tasks}.csv"), csv.as_bytes().to_vec()),
        (format!("Home {home}/Tasks {tasks}_all.csv"), csv.as_bytes().to_vec()),
        (
            format!("Home {home}/Tasks {tasks}/Buy milk {milk}.md"),
            b"# Buy milk\n\nStatus: Todo\nDue: September 25, 2026\n\nFrom the corner shop.\n".to_vec(),
        ),
    ]);
    // Notion ships big exports as a zip of parts.
    zip_of(&[("Export-Part-1.zip".to_string(), part)])
}

fn estimate_as_number(key: &str) -> ImportOptions {
    serde_json::from_value(json!({
        "databases": { key: { "columns": [{ "index": 4, "type": "number" }] } }
    }))
    .unwrap()
}

#[tokio::test]
async fn a_notion_export_arrives_navigable_owned_and_with_usable_databases() {
    let Some(pool) = connect_pool("import").await else {
        return;
    };
    let me = fresh_user(&pool).await;
    let stranger = fresh_user(&pool).await;
    let graph = PermissionGraph::empty();
    let export = notion_export();

    // The preview names the database and guesses its columns.
    let file = staged(&export);
    let (_s, plan) = import_service::open(
        &file,
        "export.zip".into(),
        &std::env::temp_dir(),
        ImportOptions::default(),
    )
    .await
    .unwrap();
    let preview = import_service::preview(&pool, &graph, me, &plan)
        .await
        .unwrap();
    assert_eq!(preview.format, "notion");
    assert_eq!(preview.pages, 2);
    assert_eq!(
        preview.databases.len(),
        1,
        "X.csv and X_all.csv are one database"
    );
    let db = &preview.databases[0];
    assert_eq!(db.rows, 4);
    let types: Vec<&str> = db.columns.iter().map(|c| c.column_type.as_str()).collect();
    assert_eq!(
        types,
        vec!["text", "select", "date", "boolean", "text", "multi-select"]
    );
    let key = db.key.clone();

    // The user turns Estimate into a number, although one cell is not.
    let report = import(
        &pool,
        &graph,
        me,
        "export.zip",
        &export,
        estimate_as_number(&key),
    )
    .await;
    assert_eq!(report.created.pages, 2);
    assert_eq!(report.created.databases, 1);
    assert_eq!(report.created.entries, 4);
    assert_eq!(report.created.files, 1);
    assert!(
        // Reported by code, with what the screen needs to say it.
        report
            .problems
            .iter()
            .any(|p| p.code == "IMPORT_CELL_NOT_A_NUMBER"
                && p.params["column"] == "Estimate"
                && p.params["value"] == "soon"),
        "the bad cell is reported: {:?}",
        report.problems
    );
    let [home] = report.roots.as_slice() else {
        panic!("one root: {:?}", report.roots)
    };
    let home = *home;

    // Owned by the importer, invisible to anyone else.
    assert!(graph.can_access(me, home, Relation::Owner).await);
    assert!(!graph.can_access(stranger, home, Relation::Viewer).await);

    let kids = children(&pool, home).await;
    let (notes, _, _) = titled(&kids, "Notes");
    let (tasks, kind, _) = titled(&kids, "Tasks");
    assert_eq!(kind, "collection");
    assert!(graph.can_access(me, *notes, Relation::Owner).await);

    // Home's body: text, the embedded database, the sub-page, the photo.
    let (_, _, props) = block(&pool, home).await;
    let content = props["content"].as_array().unwrap();
    assert_eq!(content[0]["children"][1]["text"], "home");
    assert_eq!(content[0]["children"][1]["bold"], true);
    assert_eq!(content[1]["type"], "database_view");
    assert_eq!(content[1]["collectionId"], tasks.to_string());
    assert_eq!(content[2]["type"], "page_link");
    assert_eq!(content[2]["pageId"], notes.to_string());
    assert_eq!(content[3]["type"], "img");
    let url = content[3]["url"].as_str().unwrap();
    let file_id: Uuid = url.trim_start_matches("/api/files/").parse().unwrap();
    let (mime,): (String,) = sqlx::query_as("SELECT mime_type FROM files WHERE id = $1")
        .bind(file_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(mime, "image/png");

    // Links between pages point at the imported page; web links stay.
    let (_, _, notes_props) = block(&pool, *notes).await;
    let line = &notes_props["content"][0]["children"];
    assert!(
        line.as_array()
            .unwrap()
            .iter()
            .any(|n| n["url"] == format!("/page/{home}")),
        "{line}"
    );
    assert!(
        line.as_array()
            .unwrap()
            .iter()
            .any(|n| n["url"] == "https://example.com")
    );

    // The database: typed columns, typed cells, entry bodies.
    let (_, _, db_props) = block(&pool, *tasks).await;
    let schema: Vec<(String, String)> = db_props["schema"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["name"].as_str().unwrap().to_string(),
                p["type"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        schema,
        vec![
            ("Title".into(), "text".into()),
            ("Status".into(), "select".into()),
            ("Due".into(), "date".into()),
            ("Done".into(), "boolean".into()),
            ("Estimate".into(), "number".into()),
            ("Tags".into(), "multi-select".into()),
        ]
    );
    let entries = children(&pool, *tasks).await;
    let (milk, _, milk_props) = titled(&entries, "Buy milk");
    assert_eq!(milk_props["values"]["Status"], "Todo");
    assert_eq!(milk_props["values"]["Due"], "2026-09-25T00:00:00Z");
    assert_eq!(milk_props["values"]["Done"], false);
    assert_eq!(milk_props["values"]["Estimate"], 2);
    assert_eq!(milk_props["values"]["Tags"], json!(["home", "urgent"]));
    let body = serde_json::to_string(&milk_props["content"]).unwrap();
    assert!(body.contains("From the corner shop."), "{body}");
    assert!(
        !body.contains("Status: Todo"),
        "property lines are cells, not body text: {body}"
    );
    let (_, _, rent) = titled(&entries, "Pay rent");
    assert_eq!(rent["values"]["Done"], true);
    assert!(
        rent["values"].get("Estimate").is_none(),
        "the bad cell is empty, the row kept"
    );
    // Entries inherit ownership from their database.
    assert!(graph.can_access(me, *milk, Relation::Owner).await);

    // Replay: nothing new, nothing uploaded again.
    let again = import(
        &pool,
        &graph,
        me,
        "export.zip",
        &export,
        estimate_as_number(&key),
    )
    .await;
    assert_eq!(again.created, Default::default(), "{:?}", again.problems);
    assert_eq!(again.already_imported, 2 + 1 + 4);
    assert_eq!(again.roots, vec![home]);
    assert_eq!(children(&pool, *tasks).await.len(), 4);

    // Someone else importing the same export gets their own copy and
    // learns nothing about the first import.
    let theirs = import(
        &pool,
        &graph,
        stranger,
        "export.zip",
        &export,
        ImportOptions::default(),
    )
    .await;
    assert_eq!(theirs.already_imported, 0);
    assert_eq!(theirs.created.pages, 2);
    assert_ne!(theirs.roots, vec![home]);
}

#[tokio::test]
async fn a_trashed_import_is_left_in_the_trash_and_a_deleted_one_comes_back() {
    let Some(pool) = connect_pool("import").await else {
        return;
    };
    let me = fresh_user(&pool).await;
    let graph = PermissionGraph::empty();
    let id = hex_id();
    let export = zip_of(&[(
        format!("Journal {id}.md"),
        b"# Journal\n\nDay one.\n".to_vec(),
    )]);

    let first = import(
        &pool,
        &graph,
        me,
        "journal.zip",
        &export,
        ImportOptions::default(),
    )
    .await;
    let journal = first.roots[0];
    sqlx::query("UPDATE blocks SET alive = false WHERE id = $1")
        .bind(journal)
        .execute(&pool)
        .await
        .unwrap();
    let again = import(
        &pool,
        &graph,
        me,
        "journal.zip",
        &export,
        ImportOptions::default(),
    )
    .await;
    assert_eq!(again.created.pages, 0, "no duplicate of a trashed page");
    assert!(
        again.problems.iter().any(|p| p.code == "IMPORT_IN_TRASH"),
        "{:?}",
        again.problems
    );

    sqlx::query("DELETE FROM blocks WHERE id = $1")
        .bind(journal)
        .execute(&pool)
        .await
        .unwrap();
    let back = import(
        &pool,
        &graph,
        me,
        "journal.zip",
        &export,
        ImportOptions::default(),
    )
    .await;
    assert_eq!(back.created.pages, 1, "deleted for good: imported again");
}

#[tokio::test]
async fn a_plain_csv_becomes_a_database_and_a_replay_adds_only_new_rows() {
    let Some(pool) = connect_pool("import").await else {
        return;
    };
    let me = fresh_user(&pool).await;
    let graph = PermissionGraph::empty();
    let name = format!("budget-{}.csv", Uuid::new_v4());
    let csv = "Libellé;Montant;Payé\nCourses;12,50;oui\nLoyer;900;non\n";

    let report = import(
        &pool,
        &graph,
        me,
        &name,
        csv.as_bytes(),
        ImportOptions::default(),
    )
    .await;
    assert_eq!(report.created.databases, 1);
    assert_eq!(report.created.entries, 2);
    let db = report.roots[0];
    let (kind, parent, props) = block(&pool, db).await;
    assert_eq!((kind.as_str(), parent), ("collection", None));
    assert_eq!(props["title"], name.trim_end_matches(".csv"));
    let rows = children(&pool, db).await;
    let (_, _, courses) = titled(&rows, "Courses");
    assert_eq!(courses["values"]["Montant"], 12.5);
    assert_eq!(courses["values"]["Payé"], true);

    let more = format!("{csv}Assurance;30;non\n");
    let again = import(
        &pool,
        &graph,
        me,
        &name,
        more.as_bytes(),
        ImportOptions::default(),
    )
    .await;
    assert_eq!(again.created.entries, 1, "{:?}", again.problems);
    assert_eq!(again.created.databases, 0);
    assert_eq!(children(&pool, db).await.len(), 3);
}

#[tokio::test]
async fn a_zip_of_notes_keeps_its_folders_and_attaches_unlinked_files() {
    let Some(pool) = connect_pool("import").await else {
        return;
    };
    let me = fresh_user(&pool).await;
    let graph = PermissionGraph::empty();
    let folder = format!("vault-{}", Uuid::new_v4());
    let export = zip_of(&[
        (
            format!("{folder}/Recipes/Pancakes.md"),
            b"Flour, eggs, milk.\n".to_vec(),
        ),
        (format!("{folder}/Recipes/pancakes.png"), PNG.to_vec()),
        (
            format!("{folder}/Ideas.md"),
            b"# Ideas\n\n- one\n- two\n".to_vec(),
        ),
        (
            format!("{folder}/tool.svg"),
            b"<svg onload=alert(1)></svg>".to_vec(),
        ),
    ]);
    let report = import(
        &pool,
        &graph,
        me,
        "vault.zip",
        &export,
        ImportOptions::default(),
    )
    .await;
    // The zipped folder itself is not a page: its content is.
    assert_eq!(report.roots.len(), 2, "{:?}", report.problems);
    let mut by_title = std::collections::HashMap::new();
    for r in &report.roots {
        by_title.insert(
            block(&pool, *r).await.2["title"]
                .as_str()
                .unwrap()
                .to_string(),
            *r,
        );
    }
    let recipes = by_title["Recipes"];
    assert!(by_title.contains_key("Ideas"));
    let kids = children(&pool, recipes).await;
    let (_, _, pancakes) = titled(&kids, "Pancakes");
    // A page without a title line keeps its text.
    assert_eq!(
        pancakes["content"][0]["children"][0]["text"],
        "Flour, eggs, milk."
    );
    // The folder's image nothing links to is attached to the folder's
    // page rather than lost.
    let (_, _, recipes_props) = block(&pool, recipes).await;
    assert_eq!(recipes_props["content"][0]["type"], "img");
    // Outside any page, the SVG is reported, never stored.
    assert!(
        report.problems.iter().any(|p| p.path.ends_with("tool.svg")),
        "{:?}",
        report.problems
    );
}

// ---------------------------------------------------------------------
// HTTP
// ---------------------------------------------------------------------

fn router(pool: PgPool, identity: CallerIdentity) -> Router {
    let app = Router::new()
        .route(
            "/api/import/preview",
            post(devotion_back::api::rest::import::preview),
        )
        .route("/api/import", post(devotion_back::api::rest::import::run))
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

fn multipart(file_name: &str, bytes: &[u8], options: Option<Value>) -> Request<Body> {
    let boundary = "----devotion-import-test";
    let mut body = Vec::new();
    if let Some(o) = options {
        body.extend(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"options\"\r\n\r\n{o}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\nContent-Type: application/octet-stream\r\n\r\n")
            .as_bytes(),
    );
    body.extend(bytes);
    body.extend(format!("\r\n--{boundary}--\r\n").as_bytes());
    Request::post("/api/import")
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap()
}

#[tokio::test]
async fn routes_import_for_a_user_and_refuse_a_share_link() {
    let Some(pool) = connect_pool("import").await else {
        return;
    };
    let me = fresh_user(&pool).await;
    let name = format!("list-{}.csv", Uuid::new_v4());
    let csv = b"Name,Count\nA,1\nB,x\n";

    let mut req = multipart(&name, csv, None);
    *req.uri_mut() = "/api/import/preview".parse().unwrap();
    let res = router(pool.clone(), common::user_identity(me))
        .oneshot(req)
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let preview = common::read_json(res).await;
    let db = &preview["data"]["databases"][0];
    assert_eq!(
        db["columns"][1]["type"], "text",
        "one non-number: guessed text"
    );
    let key = db["key"].as_str().unwrap().to_string();

    // The choice made in the preview reaches the import.
    let options =
        json!({ "databases": { key: { "columns": [{ "index": 1, "type": "number" }] } } });
    let res = router(pool.clone(), common::user_identity(me))
        .oneshot(multipart(&name, csv, Some(options)))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let report = common::read_json(res).await;
    let db_id: Uuid = report["data"]["roots"][0]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let (_, _, props) = block(&pool, db_id).await;
    assert_eq!(props["schema"][1]["type"], "number");
    assert_eq!(report["data"]["created"]["entries"], 2);

    // An unknown option is refused, not ignored.
    let bad = json!({ "databases": {}, "surprise": true });
    let res = router(pool.clone(), common::user_identity(me))
        .oneshot(multipart(&name, csv, Some(bad)))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    // Not a supported file.
    let res = router(pool.clone(), common::user_identity(me))
        .oneshot(multipart("tool.exe", b"MZ", None))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    let mut guest = common::user_identity(Uuid::new_v4());
    guest.subject_type = SubjectType::Guest;
    let res = router(pool, guest)
        .oneshot(multipart(&name, csv, None))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}
