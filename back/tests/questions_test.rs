//! intelligence/answer-questions — a question to Devotion runs a tool
//! loop on the person's model, strictly with that person's rights, and
//! the obvious columns tag themselves so the search finds them.
//!
//! The model is `FakeProvider` (no network): each test scripts what the
//! "model" asks for, then checks what actually reached it
//! (`fake.requests()`) and what the screen received (the SSE frames).

use devotion_back::services::collection_service;
use devotion_back::services::permission_service::PermissionGraph;
use devotion_back::services::semantic_index_service::auto_tags;
use devotion_shared::models::property::Property;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

mod common;
use common::{TEST_USER_ID, connect_pool};

const SUITE: &str = "questions";

async fn new_collection(pool: &PgPool, owner: Uuid) -> Uuid {
    collection_service::create_database(pool, owner, &PermissionGraph::empty(), None)
        .await
        .unwrap()
        .id
}

async fn schema(pool: &PgPool, id: Uuid) -> Vec<Value> {
    let props: Value = sqlx::query_scalar("SELECT properties FROM blocks WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap();
    props["schema"].as_array().cloned().unwrap_or_default()
}

fn tags_of(schema: &[Value], name: &str) -> Value {
    schema
        .iter()
        .find(|p| p["name"] == name)
        .map(|p| p.get("semanticTags").cloned().unwrap_or(json!([])))
        .unwrap_or(Value::Null)
}

/// Column names the two copies of the rule (Rust at creation, SQL in
/// migration 042) must agree on.
const COLUMNS: &[(&str, &str)] = &[
    ("Échéance", "date"),
    ("DATE LIMITE", "date"),
    ("Due", "date"),
    ("Date de naissance", "date"),
    ("Montant TTC", "number"),
    ("Prix €", "number"),
    ("Coût", "number"),
    ("Quantité", "number"),
    ("Adresse", "text"),
    ("Lieu", "text"),
    ("Placement", "text"),
    ("Notes", "text"),
];

#[tokio::test]
async fn obvious_columns_tag_themselves_at_creation_and_in_the_backfill_alike() {
    let Some(pool) = connect_pool(SUITE).await else {
        return;
    };

    // At creation: no tag given → the rule's tag.
    let created = new_collection(&pool, TEST_USER_ID).await;
    for (name, ty) in COLUMNS {
        collection_service::add_property(
            &pool,
            created,
            name,
            ty,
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
    let created_schema = schema(&pool, created).await;

    // Backfill: the same columns stored untagged (as before the
    // migration), then migration 042 run again.
    let legacy = new_collection(&pool, TEST_USER_ID).await;
    let mut raw: Vec<Value> = schema(&pool, legacy).await;
    raw.extend(
        COLUMNS
            .iter()
            .map(|(name, ty)| json!({ "name": name, "type": ty })),
    );
    // A column someone tagged differently is kept as is.
    raw.push(json!({ "name": "Montant payé", "type": "number", "semanticTags": ["is-status"] }));
    sqlx::query(
        "UPDATE blocks SET properties = jsonb_set(properties, '{schema}', $2) WHERE id = $1",
    )
    .bind(legacy)
    .bind(Value::Array(raw))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!("../migrations/042_auto_semantic_tags.sql"))
        .execute(&pool)
        .await
        .unwrap();
    let legacy_schema = schema(&pool, legacy).await;

    for (name, ty) in COLUMNS {
        let p: Property = serde_json::from_value(json!({ "name": name, "type": ty })).unwrap();
        let expected = serde_json::to_value(auto_tags(&p)).unwrap();
        assert_eq!(tags_of(&created_schema, name), expected, "created: {name}");
        assert_eq!(tags_of(&legacy_schema, name), expected, "backfill: {name}");
    }
    assert_eq!(
        tags_of(&legacy_schema, "Montant payé"),
        json!(["is-status"])
    );
    assert_eq!(tags_of(&created_schema, "Échéance"), json!(["is-deadline"]));
    assert_eq!(tags_of(&created_schema, "Notes"), json!([]));
}

// =====================================================================
// The question endpoint
// =====================================================================

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use axum::routing::post;
use devotion_back::api::rest;
use devotion_back::services::auth::AuthState;
use devotion_back::services::llm::fake::{FakeCall, FakeProvider, FakeStep};
use devotion_back::services::llm::types::ChatMessage;
use devotion_back::services::llm::{LlmEngine, providers};
use devotion_back::services::permission_service::PermissionGraphExt;
use devotion_back::services::questions::MAX_ROUNDS;
use devotion_shared::models::property::ProtectionLevel;
use tower::ServiceExt;

use common::{MAX_TEST_BODY, create_user, session};

const KEY: &[u8] = &[23u8; 32];
const CT: &str = "c2VjcmV0LWNpcGhlcnRleHQtYW5kLXRhZw";

fn app(pool: PgPool, engine: LlmEngine) -> Router {
    let graph_pool = pool.clone();
    Router::new()
        .route("/api/questions", post(rest::questions::ask))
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

struct Frame {
    event: String,
    data: Value,
}

async fn ask(app: &Router, token: &str, body: Value) -> (StatusCode, Vec<Frame>, String) {
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/questions")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), MAX_TEST_BODY)
        .await
        .unwrap();
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let frames = text
        .split("\n\n")
        .filter_map(|block| {
            let event = block.lines().find_map(|l| l.strip_prefix("event: "))?;
            let data = block.lines().find_map(|l| l.strip_prefix("data: "))?;
            Some(Frame {
                event: event.to_string(),
                data: serde_json::from_str(data).unwrap(),
            })
        })
        .collect();
    (status, frames, text)
}

struct Person {
    id: Uuid,
    token: String,
}

async fn person(pool: &PgPool, admin: bool) -> Person {
    let id = create_user(pool, &format!("q-{}@example.test", Uuid::new_v4()), admin).await;
    Person {
        id,
        token: session(pool, KEY, id).await.access_token,
    }
}

/// `who` gets a questions model on a fresh provider.
async fn give_model(pool: &PgPool, engine: &LlmEngine, who: Uuid) {
    let p = providers::create_provider(
        pool,
        engine.secret(),
        serde_json::from_value(json!({
            "name": "Ollama", "kind": "openai_compatible", "baseUrl": "http://192.168.1.20:11434/v1",
            "models": [{ "id": "m", "capabilities": ["text"] }]
        }))
        .unwrap(),
    )
    .await
    .unwrap();
    providers::set_my_models(
        pool,
        who,
        serde_json::from_value(json!({ "questionsModel": { "providerId": p.id, "modelId": "m" } }))
            .unwrap(),
    )
    .await
    .unwrap();
}

async fn database(pool: &PgPool, owner: Uuid, title: &str, columns: &[(&str, &str)]) -> Uuid {
    let id = new_collection(pool, owner).await;
    sqlx::query("UPDATE blocks SET properties = jsonb_set(properties, '{title}', to_jsonb($2::text)) WHERE id = $1")
        .bind(id)
        .bind(title)
        .execute(pool)
        .await
        .unwrap();
    for (name, ty) in columns {
        collection_service::add_property(
            pool,
            id,
            name,
            ty,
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
    id
}

async fn entry(pool: &PgPool, db: Uuid, title: &str, values: Value) -> Uuid {
    collection_service::create_entry(
        pool,
        db,
        Some(title.to_string()),
        values.as_object().unwrap().clone(),
        &PermissionGraph::empty(),
    )
    .await
    .unwrap()
    .id
}

/// Everything the model was sent, as one searchable text.
fn sent_text(calls: &[FakeCall]) -> String {
    calls
        .iter()
        .map(|c| format!("{:?}", c.request))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The tool result the model got for `call_id`.
fn tool_result(calls: &[FakeCall], call_id: &str) -> String {
    calls
        .iter()
        .flat_map(|c| c.request.messages.iter())
        .find_map(|m| match m {
            ChatMessage::ToolResult {
                call_id: id,
                content,
            } if id == call_id => Some(content.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no result for {call_id}"))
}

fn names(frames: &[Frame]) -> Vec<&str> {
    frames.iter().map(|f| f.event.as_str()).collect()
}

#[tokio::test]
async fn a_question_across_three_databases_streams_an_answer_citing_all_three() {
    let Some(pool) = connect_pool(SUITE).await else {
        return;
    };
    let fake = FakeProvider::new();
    let engine = LlmEngine::with_fake(fake.clone(), Some(KEY));
    let app = app(pool.clone(), engine.clone());
    let me = person(&pool, false).await;
    give_model(&pool, &engine, me.id).await;

    let marker = Uuid::new_v4().simple().to_string();
    let mut dbs = Vec::new();
    let mut entries = Vec::new();
    for name in ["Factures", "Abonnements", "Impôts"] {
        let db = database(
            &pool,
            me.id,
            &format!("{name} {marker}"),
            &[("Échéance", "date"), ("Montant", "number")],
        )
        .await;
        let e = entry(
            &pool,
            db,
            &format!("{name} en retard {marker}"),
            json!({ "Échéance": "2020-01-15T00:00:00Z", "Montant": 42 }),
        )
        .await;
        dbs.push(db);
        entries.push(e);
    }

    fake.push(vec![FakeStep::tool_call(
        "c1",
        "search",
        json!({ "kind": "date", "to": "2020-01-31", "from": "2020-01-01" }),
    )]);
    let answer = format!(
        "Trois échéances dépassées : [[{}]], [[{}]] et [[{}]]. Inventé : [[{}]].",
        entries[0],
        entries[1],
        entries[2],
        Uuid::new_v4()
    );
    let (head, tail) = answer.split_at(answer.char_indices().nth(20).unwrap().0);
    fake.push(vec![FakeStep::text(head), FakeStep::text(tail)]);

    let (status, frames, raw) = ask(
        &app,
        &me.token,
        json!({ "question": "Quelles factures sont en retard ?" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{raw}");
    assert_eq!(frames[0].event, "model");
    assert_eq!(frames[0].data["egress"], "local");
    assert_eq!(frames.last().unwrap().event, "done", "{raw}");
    assert_eq!(frames.last().unwrap().data["stop"], "end_turn");
    assert_eq!(
        names(&frames).iter().filter(|n| **n == "done").count(),
        1,
        "one done only: {raw}"
    );
    let text: String = frames
        .iter()
        .filter(|f| f.event == "token")
        .map(|f| f.data["text"].as_str().unwrap())
        .collect();
    assert_eq!(text, answer);
    assert!(names(&frames).contains(&"step"));

    // The search found the three entries, so all three are cited, with
    // their database; the made-up id is not.
    let cited: Vec<&Frame> = frames.iter().filter(|f| f.event == "citation").collect();
    assert_eq!(cited.len(), 3, "{raw}");
    for (i, c) in cited.iter().enumerate() {
        assert_eq!(c.data["id"], entries[i].to_string());
        assert_eq!(c.data["kind"], "entry");
        assert_eq!(c.data["databaseId"], dbs[i].to_string());
        assert!(c.data["title"].as_str().unwrap().contains(&marker));
    }

    // intelligence/cache-model-calls — every block read, cited or not,
    // with its database, once, right before `done`.
    let sources: Vec<&Frame> = frames.iter().filter(|f| f.event == "sources").collect();
    assert_eq!(sources.len(), 1, "{raw}");
    assert_eq!(frames[frames.len() - 2].event, "sources", "{raw}");
    let read: Vec<&str> = sources[0].data["blockIds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    for id in entries.iter().chain(dbs.iter()) {
        assert!(read.contains(&id.to_string().as_str()), "{raw}");
    }

    // The model got the search result, then answered: two rounds.
    let calls = fake.requests();
    assert_eq!(calls.len(), 2);
    let result = tool_result(&calls, "c1");
    for e in &entries {
        assert!(result.contains(&e.to_string()), "{result}");
    }

    // One journal line for the question, without its content.
    let details: Value = sqlx::query_scalar(
        "SELECT details FROM audit_events WHERE event = 'question_asked' AND actor_id = $1 ORDER BY id DESC LIMIT 1",
    )
    .bind(me.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(details["rounds"], 2);
    assert_eq!(details["citations"], 3);
    assert_eq!(details["outcome"], "end_turn");
    assert!(
        !details.to_string().contains("factures") && !details.to_string().contains(&marker),
        "{details}"
    );
}

#[tokio::test]
async fn a_database_the_asker_cannot_read_never_reaches_the_model() {
    let Some(pool) = connect_pool(SUITE).await else {
        return;
    };
    let fake = FakeProvider::new();
    let engine = LlmEngine::with_fake(fake.clone(), Some(KEY));
    let app = app(pool.clone(), engine.clone());
    let owner = person(&pool, true).await;
    let me = person(&pool, false).await;
    give_model(&pool, &engine, me.id).await;

    let secret = Uuid::new_v4().simple().to_string();
    let vault = database(
        &pool,
        owner.id,
        &format!("Coffre {secret}"),
        &[("Échéance", "date"), ("Montant", "number")],
    )
    .await;
    let bars = entry(
        &pool,
        vault,
        &format!("Lingots {secret}"),
        json!({ "Échéance": "2020-01-15T00:00:00Z", "Montant": 9000 }),
    )
    .await;

    fake.push(vec![
        FakeStep::tool_call("list", "list_databases", json!({})),
        FakeStep::tool_call("dates", "search", json!({ "kind": "date" })),
        FakeStep::tool_call("sums", "search", json!({ "kind": "amount", "min": 1000 })),
        FakeStep::tool_call(
            "titles",
            "search_titles",
            json!({ "text": format!("Lingots {secret}") }),
        ),
        FakeStep::tool_call("entries", "read_entries", json!({ "databaseId": vault })),
        FakeStep::tool_call("entry", "read_block", json!({ "id": bars })),
        FakeStep::tool_call("db", "read_block", json!({ "id": vault })),
        FakeStep::tool_call("nothing", "read_block", json!({ "id": Uuid::new_v4() })),
    ]);
    fake.push(vec![FakeStep::text(format!(
        "Voici : [[{bars}]] [[{vault}]]"
    ))]);

    let (status, frames, raw) = ask(
        &app,
        &me.token,
        json!({ "question": "Où sont les lingots ?" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{raw}");
    assert!(!names(&frames).contains(&"citation"), "{raw}");
    assert!(
        !names(&frames).contains(&"sources"),
        "an unreadable block is never named, not even by id: {raw}"
    );

    let calls = fake.requests();
    let results: String = [
        "list", "dates", "sums", "titles", "entries", "entry", "db", "nothing",
    ]
    .iter()
    .map(|id| tool_result(&calls, id))
    .collect::<Vec<_>>()
    .join("\n");
    assert!(!results.contains(&secret), "{results}");
    // Unreadable reads exactly like non-existent.
    assert_eq!(
        tool_result(&calls, "entries"),
        tool_result(&calls, "nothing")
    );
    assert_eq!(tool_result(&calls, "entry"), tool_result(&calls, "nothing"));
    assert_eq!(tool_result(&calls, "db"), tool_result(&calls, "nothing"));

    // The owner, asking the same, gets them.
    give_model(&pool, &engine, owner.id).await;
    fake.push(vec![FakeStep::tool_call(
        "t",
        "search_titles",
        json!({ "text": format!("Lingots {secret}") }),
    )]);
    fake.push(vec![FakeStep::text(format!("[[{bars}]]"))]);
    let (_, frames, raw) = ask(
        &app,
        &owner.token,
        json!({ "question": "Où sont les lingots ?" }),
    )
    .await;
    let cited: Vec<&Frame> = frames.iter().filter(|f| f.event == "citation").collect();
    assert_eq!(cited.len(), 1, "{raw}");
    assert_eq!(cited[0].data["databaseId"], vault.to_string());
}

#[tokio::test]
async fn a_protected_value_reaches_the_model_as_its_preview_only() {
    let Some(pool) = connect_pool(SUITE).await else {
        return;
    };
    let fake = FakeProvider::new();
    let engine = LlmEngine::with_fake(fake.clone(), Some(KEY));
    let app = app(pool.clone(), engine.clone());
    let me = person(&pool, false).await;
    give_model(&pool, &engine, me.id).await;

    let bank = database(
        &pool,
        me.id,
        "Banque",
        &[("IBAN", "text"), ("Code", "text")],
    )
    .await;
    for column in ["IBAN", "Code"] {
        collection_service::set_property_protection(
            &pool,
            bank,
            column,
            Some(ProtectionLevel::Secret),
            None,
        )
        .await
        .unwrap();
    }
    let envelope = |preview: Option<&str>| {
        let mut v = json!({ "v": 1, "level": "secret", "alg": "A256GCM", "kv": 1, "iv": "AAECAwQFBgcICQoL", "ct": CT });
        if let Some(p) = preview {
            v["preview"] = json!(p);
        }
        v
    };
    let account = entry(
        &pool,
        bank,
        "Compte courant",
        json!({ "IBAN": envelope(Some("…4521")), "Code": envelope(None) }),
    )
    .await;

    fake.push(vec![
        FakeStep::tool_call("a", "read_entries", json!({ "databaseId": bank })),
        FakeStep::tool_call("b", "read_block", json!({ "id": account })),
    ]);
    fake.push(vec![FakeStep::text("ok")]);
    let (status, _, raw) = ask(&app, &me.token, json!({ "question": "Mon IBAN ?" })).await;
    assert_eq!(status, StatusCode::OK, "{raw}");

    let calls = fake.requests();
    let sent = sent_text(&calls);
    assert!(
        !sent.contains(CT) && !sent.contains("AAECAwQFBgcICQoL"),
        "{sent}"
    );
    assert!(tool_result(&calls, "a").contains("…4521"));
    assert!(tool_result(&calls, "b").contains("…4521"));
}

#[tokio::test]
async fn without_a_chosen_model_the_question_is_refused_before_any_stream() {
    let Some(pool) = connect_pool(SUITE).await else {
        return;
    };
    let fake = FakeProvider::new();
    let app = app(pool.clone(), LlmEngine::with_fake(fake.clone(), Some(KEY)));
    let me = person(&pool, false).await;

    let (status, _, raw) = ask(&app, &me.token, json!({ "question": "Bonjour ?" })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let body: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(body["error"]["code"], "LLM_NOT_CONFIGURED");
    assert!(fake.requests().is_empty());

    let (status, _, _) = ask(&app, &me.token, json!({ "question": "x".repeat(2001) })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_model_that_keeps_calling_tools_is_stopped_at_the_round_cap() {
    let Some(pool) = connect_pool(SUITE).await else {
        return;
    };
    let fake = FakeProvider::new();
    let engine = LlmEngine::with_fake(fake.clone(), Some(KEY));
    let app = app(pool.clone(), engine.clone());
    let me = person(&pool, false).await;
    give_model(&pool, &engine, me.id).await;

    for i in 0..MAX_ROUNDS + 3 {
        fake.push(vec![FakeStep::tool_call(
            &format!("c{i}"),
            "list_databases",
            json!({}),
        )]);
    }
    let (_, frames, raw) = ask(&app, &me.token, json!({ "question": "Encore ?" })).await;
    assert_eq!(frames.last().unwrap().event, "done", "{raw}");
    assert_eq!(frames.last().unwrap().data["stop"], "round_cap");
    let calls = fake.requests();
    assert_eq!(calls.len(), MAX_ROUNDS);
    assert!(
        calls.last().unwrap().request.tools.is_empty(),
        "the last round offers no tool"
    );
    assert!(!calls[0].request.tools.is_empty());
}

#[tokio::test]
async fn a_follow_up_question_carries_the_conversation() {
    let Some(pool) = connect_pool(SUITE).await else {
        return;
    };
    let fake = FakeProvider::new();
    let engine = LlmEngine::with_fake(fake.clone(), Some(KEY));
    let app = app(pool.clone(), engine.clone());
    let me = person(&pool, false).await;
    give_model(&pool, &engine, me.id).await;

    let history = json!([
        { "role": "user", "text": "Combien de factures ?" },
        { "role": "assistant", "text": "Trois." }
    ]);
    let (status, _, raw) = ask(
        &app,
        &me.token,
        json!({ "question": "Et en retard ?", "history": history }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{raw}");
    let messages = &fake.requests()[0].request.messages;
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[0], ChatMessage::user_text("Combien de factures ?"));
    assert_eq!(messages[2], ChatMessage::user_text("Et en retard ?"));
}
