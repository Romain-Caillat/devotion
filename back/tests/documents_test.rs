//! capture/photograph-documents — a photo or PDF read by the person's
//! documents model becomes an entry after confirmation (or alone, when
//! the database allows it and everything is sure). Real identity
//! middleware and sessions; the model is `FakeProvider` (no network).

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use axum::routing::{get, post, put};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{MAX_TEST_BODY, connect_pool, create_user, session};

use devotion_back::api::rest;
use devotion_back::services::auth::AuthState;
use devotion_back::services::collection_service;
use devotion_back::services::llm::fake::{FakeProvider, FakeStep};
use devotion_back::services::llm::types::{ChatMessage, ContentPart};
use devotion_back::services::llm::{LlmEngine, providers};
use devotion_back::services::permission_service::{PermissionGraph, PermissionGraphExt};
use devotion_shared::models::property::SelectOption;

const KEY: &[u8] = &[33u8; 32];

const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

fn app(pool: PgPool, engine: LlmEngine) -> Router {
    let graph_pool = pool.clone();
    Router::new()
        .route("/api/documents", post(rest::documents::receive))
        .route("/api/documents/{id}/read", post(rest::documents::read))
        .route(
            "/api/documents/{id}/confirm",
            post(rest::documents::confirm),
        )
        .route(
            "/api/blocks/{id}/file-urls",
            get(rest::files::block_file_urls),
        )
        .route(
            "/api/blocks/{id}/document-auto-create",
            put(rest::collections::set_document_auto_create),
        )
        .route(
            "/api/blocks/{id}",
            axum::routing::patch(rest::blocks::update_block),
        )
        .with_state(pool.clone())
        .layer(axum::middleware::from_fn(
            devotion_back::middleware::auth::caller_identity_middleware,
        ))
        .layer(axum::Extension(AuthState {
            pool,
            hmac_key: KEY.to_vec(),
        }))
        .layer(axum::Extension(engine))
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

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, Value) {
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), MAX_TEST_BODY)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn call(
    app: &Router,
    method: Method,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    let req = match body {
        Some(b) => req
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(b.to_string())),
        None => req.body(Body::empty()),
    }
    .unwrap();
    send(app, req).await
}

async fn upload(app: &Router, token: &str, filename: &str, bytes: &[u8]) -> (StatusCode, Value) {
    let boundary = "devotion-documents-boundary";
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n\
         Content-Type: application/octet-stream\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/documents")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    send(app, req).await
}

/// A one-page PDF with `text` on it.
fn tiny_pdf(text: &str) -> Vec<u8> {
    let stream = format!("BT /F1 12 Tf 72 720 Td ({text}) Tj ET");
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_string(),
        format!("<< /Length {} >>\nstream\n{stream}\nendstream", stream.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for off in offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

struct Person {
    id: Uuid,
    token: String,
}

async fn person(pool: &PgPool) -> Person {
    let id = create_user(
        pool,
        &format!("docs-{}@example.test", Uuid::new_v4()),
        false,
    )
    .await;
    Person {
        id,
        token: session(pool, KEY, id).await.access_token,
    }
}

/// Give `who` a documents model with these capabilities.
async fn choose(pool: &PgPool, engine: &LlmEngine, who: Uuid, capabilities: Value) {
    let p = providers::create_provider(
        pool,
        engine.secret(),
        serde_json::from_value(json!({
            "name": "Local", "kind": "anthropic", "baseUrl": "http://localhost:9999",
            "models": [{ "id": "m", "capabilities": capabilities }]
        }))
        .unwrap(),
    )
    .await
    .unwrap();
    providers::set_my_models(
        pool,
        who,
        serde_json::from_value(json!({ "documentsModel": { "providerId": p.id, "modelId": "m" } }))
            .unwrap(),
    )
    .await
    .unwrap();
}

/// `owner`'s database `name`: Montant (number), Catégorie (select Énergie/Télécom).
async fn invoices(pool: &PgPool, owner: Uuid, name: &str) -> Uuid {
    let graph = PermissionGraph::build_from_db(pool).await.unwrap();
    let db = collection_service::create_database(pool, owner, &graph, None)
        .await
        .unwrap()
        .id;
    sqlx::query("UPDATE blocks SET properties = properties || jsonb_build_object('title', $2::text) WHERE id = $1")
        .bind(db)
        .bind(name)
        .execute(pool)
        .await
        .unwrap();
    collection_service::add_property(
        pool,
        db,
        "Montant",
        "number",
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
    let options = vec![
        SelectOption::new("Énergie", None),
        SelectOption::new("Télécom", None),
    ];
    collection_service::add_property(
        pool,
        db,
        "Catégorie",
        "select",
        vec![],
        vec![],
        vec![],
        options,
        None,
        None,
        None,
    )
    .await
    .unwrap();
    db
}

fn proposal(db: Uuid, category: &str, category_confidence: &str) -> FakeStep {
    FakeStep::tool_call(
        "c1",
        "propose_entry",
        json!({
            "databaseId": db.to_string(), "databaseConfidence": "sure",
            "title": "Facture EDF mars", "titleConfidence": "sure",
            "summary": "EDF electricity invoice", "reason": "an energy bill",
            "fields": [
                { "column": "Montant", "value": "84,20 €", "confidence": "sure" },
                { "column": "Catégorie", "value": category, "confidence": category_confidence }
            ]
        }),
    )
}

fn system_of(fake: &FakeProvider) -> String {
    fake.requests()
        .last()
        .expect("a model call")
        .request
        .system
        .clone()
        .unwrap_or_default()
}

#[tokio::test]
async fn a_photo_becomes_an_entry_holding_the_original_after_one_confirmation() {
    let Some(pool) = connect_pool("documents").await else {
        return;
    };
    let fake = FakeProvider::new();
    let engine = LlmEngine::with_fake(fake.clone(), Some(KEY));
    let app = app(pool.clone(), engine.clone());
    let me = person(&pool).await;
    choose(&pool, &engine, me.id, json!(["text", "vision"])).await;
    let db = invoices(&pool, me.id, "Factures").await;

    let (status, got) = upload(&app, &me.token, "facture.png", PNG).await;
    assert_eq!(status, StatusCode::CREATED, "{got}");
    let capture = got["data"]["captureId"].as_str().unwrap().to_string();
    let file_id = got["data"]["file"]["id"].as_str().unwrap().to_string();
    assert!(
        got["data"]["file"]["signedUrl"]
            .as_str()
            .unwrap()
            .contains(&file_id)
    );

    // The model proposes a category that is not an option.
    fake.push(vec![proposal(db, "Assurance", "sure")]);
    let (status, read) = call(
        &app,
        Method::POST,
        &format!("/api/documents/{capture}/read"),
        &me.token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{read}");
    let p = &read["data"]["proposal"];
    assert_eq!(p["databaseId"], db.to_string());
    assert_eq!(p["values"]["Montant"], json!(84.2));
    assert!(p["values"].get("Catégorie").is_none(), "{p}");
    assert_eq!(p["confidence"]["Catégorie"], "unsure");
    assert_eq!(p["confidence"]["Montant"], "sure");
    assert!(read["data"]["entry"].is_null());
    // The model saw the photo and the database's real columns and options.
    let sent = &fake.requests()[0].request;
    let ChatMessage::User { content } = &sent.messages[0] else {
        panic!("user turn")
    };
    assert!(
        content.iter().any(
            |c| matches!(c, ContentPart::Image { media_type, .. } if media_type == "image/png")
        )
    );
    let system = sent.system.clone().unwrap();
    assert!(
        system.contains(&db.to_string()) && system.contains("Télécom"),
        "{system}"
    );

    // The person corrects the category and confirms.
    let entry_id = Uuid::new_v4();
    let body = json!({ "databaseId": db, "title": "Facture EDF mars",
                       "values": { "Montant": 84.2, "Catégorie": "Énergie" }, "id": entry_id });
    let (status, entry) = call(
        &app,
        Method::POST,
        &format!("/api/documents/{capture}/confirm"),
        &me.token,
        Some(body.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{entry}");
    assert_eq!(entry["data"]["id"], entry_id.to_string());
    assert_eq!(entry["data"]["parentId"], db.to_string());
    assert_eq!(
        entry["data"]["properties"]["values"]["Catégorie"],
        "Énergie"
    );
    // The original is attached: the entry hands out its address.
    let (status, urls) = call(
        &app,
        Method::GET,
        &format!("/api/blocks/{entry_id}/file-urls"),
        &me.token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(urls["data"]["urls"].get(&file_id).is_some(), "{urls}");
    // Sending the confirm again gives the same entry, not a second one.
    let (status, again) = call(
        &app,
        Method::POST,
        &format!("/api/documents/{capture}/confirm"),
        &me.token,
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again["data"]["id"], entry_id.to_string());
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM blocks WHERE parent_id = $1 AND alive")
            .bind(db)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 1);

    // One journal line for the document, without its name.
    let details: Value = sqlx::query_scalar(
        "SELECT details FROM audit_events WHERE event = 'document_read' AND actor_id = $1 ORDER BY occurred_at DESC LIMIT 1",
    )
    .bind(me.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(details["mimeType"], "image/png");
    assert!(!details.to_string().contains("facture"), "{details}");
}

#[tokio::test]
async fn a_correction_is_shown_to_the_model_for_the_next_document_of_that_database() {
    let Some(pool) = connect_pool("documents").await else {
        return;
    };
    let fake = FakeProvider::new();
    let engine = LlmEngine::with_fake(fake.clone(), Some(KEY));
    let app = app(pool.clone(), engine.clone());
    let me = person(&pool).await;
    choose(&pool, &engine, me.id, json!(["text"])).await;
    let db = invoices(&pool, me.id, "Factures").await;

    let (_, got) = upload(
        &app,
        &me.token,
        "edf.pdf",
        &tiny_pdf("EDF Facture 84,20 EUR"),
    )
    .await;
    let capture = got["data"]["captureId"].as_str().unwrap().to_string();
    fake.push(vec![proposal(db, "Télécom", "unsure")]);
    call(
        &app,
        Method::POST,
        &format!("/api/documents/{capture}/read"),
        &me.token,
        None,
    )
    .await;
    // A PDF goes as its text.
    let ChatMessage::User { content } = &fake.requests()[0].request.messages[0] else {
        panic!()
    };
    assert!(matches!(&content[0], ContentPart::Text { text } if text.contains("EDF Facture")));
    assert!(!system_of(&fake).contains("filed here before"));
    let body =
        json!({ "databaseId": db, "title": "EDF mars", "values": { "Catégorie": "Énergie" } });
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/api/documents/{capture}/confirm"),
        &me.token,
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (_, got) = upload(
        &app,
        &me.token,
        "edf-avril.pdf",
        &tiny_pdf("EDF Facture 91,00 EUR"),
    )
    .await;
    let capture = got["data"]["captureId"].as_str().unwrap().to_string();
    fake.push(vec![proposal(db, "Énergie", "sure")]);
    call(
        &app,
        Method::POST,
        &format!("/api/documents/{capture}/read"),
        &me.token,
        None,
    )
    .await;
    let system = system_of(&fake);
    let example = system
        .split("filed here before")
        .nth(1)
        .expect("examples in the prompt");
    assert!(
        example.contains("EDF electricity invoice") && example.contains("Énergie"),
        "{system}"
    );
    assert!(example.contains("EDF mars"));
}

#[tokio::test]
async fn a_database_the_person_cannot_write_is_never_offered_nor_filed_into() {
    let Some(pool) = connect_pool("documents").await else {
        return;
    };
    let fake = FakeProvider::new();
    let engine = LlmEngine::with_fake(fake.clone(), Some(KEY));
    let app = app(pool.clone(), engine.clone());
    let me = person(&pool).await;
    let other = person(&pool).await;
    choose(&pool, &engine, me.id, json!(["text", "vision"])).await;
    let mine = invoices(&pool, me.id, "Factures").await;
    let private = invoices(&pool, other.id, "Privé").await;
    let read_only = invoices(&pool, other.id, "Lecture").await;
    sqlx::query(
        "INSERT INTO permissions (object_type, object_id, relation, subject_type, subject_id) \
         VALUES ('block', $1, 'viewer', 'user', $2)",
    )
    .bind(read_only)
    .bind(me.id)
    .execute(&pool)
    .await
    .unwrap();

    let (_, got) = upload(&app, &me.token, "scan.png", PNG).await;
    let capture = got["data"]["captureId"].as_str().unwrap().to_string();
    fake.push(vec![proposal(private, "Énergie", "sure")]);
    let (_, read) = call(
        &app,
        Method::POST,
        &format!("/api/documents/{capture}/read"),
        &me.token,
        None,
    )
    .await;
    let system = system_of(&fake);
    assert!(system.contains(&mine.to_string()));
    assert!(
        !system.contains(&private.to_string()) && !system.contains(&read_only.to_string()),
        "{system}"
    );
    let offered: Vec<&str> = read["data"]["databases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["id"].as_str().unwrap())
        .collect();
    assert_eq!(offered, vec![mine.to_string().as_str()]);
    // A proposal naming a database not offered falls back, unsure.
    assert_eq!(read["data"]["proposal"]["databaseId"], mine.to_string());
    assert_eq!(read["data"]["proposal"]["databaseConfidence"], "unsure");

    // Never offered, so not found: unseen and read-only alike.
    for db in [private, read_only] {
        let body = json!({ "databaseId": db, "title": "x", "values": {} });
        let (status, _) = call(
            &app,
            Method::POST,
            &format!("/api/documents/{capture}/confirm"),
            &me.token,
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    // Someone else's document cannot be read nor filed, even into their own database.
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/api/documents/{capture}/read"),
        &other.token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let body = json!({ "databaseId": private, "title": "x", "values": {} });
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/api/documents/{capture}/confirm"),
        &other.token,
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_database_files_documents_alone_only_when_allowed_and_everything_is_sure() {
    let Some(pool) = connect_pool("documents").await else {
        return;
    };
    let fake = FakeProvider::new();
    let engine = LlmEngine::with_fake(fake.clone(), Some(KEY));
    let app = app(pool.clone(), engine.clone());
    let me = person(&pool).await;
    choose(&pool, &engine, me.id, json!(["text", "vision"])).await;
    let db = invoices(&pool, me.id, "Factures").await;
    let read = |fake: &FakeProvider, step: FakeStep| {
        fake.push(vec![step]);
        let (app, token) = (app.clone(), me.token.clone());
        async move {
            let (_, got) = upload(&app, &token, "f.png", PNG).await;
            let capture = got["data"]["captureId"].as_str().unwrap().to_string();
            call(
                &app,
                Method::POST,
                &format!("/api/documents/{capture}/read"),
                &token,
                None,
            )
            .await
            .1
        }
    };

    // Off by default: everything sure still asks.
    let got = read(&fake, proposal(db, "Énergie", "sure")).await;
    assert_eq!(got["data"]["proposal"]["confidence"]["Catégorie"], "sure");
    assert!(got["data"]["entry"].is_null());

    // The generic PATCH takes the setting only as a boolean.
    let (status, _) = call(
        &app,
        Method::PATCH,
        &format!("/api/blocks/{db}"),
        &me.token,
        Some(json!({ "properties": { "documentAutoCreate": "yes" } })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, set) = call(
        &app,
        Method::PUT,
        &format!("/api/blocks/{db}/document-auto-create"),
        &me.token,
        Some(json!({ "documentAutoCreate": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{set}");
    // Strip-then-merge: the schema and title survive.
    assert_eq!(set["data"]["properties"]["title"], "Factures");
    assert!(
        set["data"]["properties"]["schema"]
            .to_string()
            .contains("Télécom")
    );

    // On, one field unsure: asks.
    let got = read(&fake, proposal(db, "Énergie", "unsure")).await;
    assert!(got["data"]["entry"].is_null());
    // On, everything sure: created, with the original attached.
    let got = read(&fake, proposal(db, "Énergie", "sure")).await;
    let entry = &got["data"]["entry"];
    assert_eq!(entry["parentId"], db.to_string(), "{got}");
    assert_eq!(entry["properties"]["values"]["Catégorie"], "Énergie");
    assert!(
        entry["properties"]["content"]
            .to_string()
            .contains("/api/files/")
    );
    let details: Value = sqlx::query_scalar(
        "SELECT details FROM audit_events WHERE event = 'document_read' AND actor_id = $1 ORDER BY occurred_at DESC LIMIT 1",
    )
    .bind(me.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(details["autoCreated"], true);
}

#[tokio::test]
async fn nothing_is_kept_when_the_model_cannot_read_the_document() {
    let Some(pool) = connect_pool("documents").await else {
        return;
    };
    let fake = FakeProvider::new();
    let engine = LlmEngine::with_fake(fake.clone(), Some(KEY));
    let app = app(pool.clone(), engine.clone());
    let me = person(&pool).await;
    invoices(&pool, me.id, "Factures").await;

    let (status, got) = upload(&app, &me.token, "f.png", PNG).await;
    assert_eq!(
        (status, got["error"]["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("LLM_NOT_CONFIGURED")),
        "{got}"
    );
    choose(&pool, &engine, me.id, json!(["text"])).await;
    let (status, got) = upload(&app, &me.token, "f.png", PNG).await;
    assert_eq!(
        (status, got["error"]["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("LLM_VISION_UNSUPPORTED")),
        "{got}"
    );
    let (status, got) = upload(&app, &me.token, "notes.txt", b"just some text").await;
    assert_eq!(
        (status, got["error"]["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("DOCUMENT_TYPE_UNSUPPORTED")),
        "{got}"
    );
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM document_captures WHERE user_id = $1")
        .bind(me.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(kept, 0);
    assert!(fake.requests().is_empty());

    // No database to write: refused too.
    let lonely = person(&pool).await;
    choose(&pool, &engine, lonely.id, json!(["text", "vision"])).await;
    let (status, got) = upload(&app, &lonely.token, "f.png", PNG).await;
    assert_eq!(
        (status, got["error"]["code"].as_str()),
        (
            StatusCode::BAD_REQUEST,
            Some("DOCUMENT_NO_WRITABLE_DATABASE")
        ),
        "{got}"
    );
}
