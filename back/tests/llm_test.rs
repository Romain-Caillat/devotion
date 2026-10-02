//! intelligence/configure-models — the owner configures providers, each
//! person chooses a model, and a model call streams through the shared
//! engine. Runs behind the real identity middleware with real sessions;
//! the model is `FakeProvider` (no network).

use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use axum::routing::{get, post};
use futures_util::StreamExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{MAX_TEST_BODY, connect_pool, create_user, session};

use devotion_back::api::rest;
use devotion_back::services::auth::AuthState;
use devotion_back::services::llm::fake::{FakeProvider, FakeStep};
use devotion_back::services::llm::types::{
    ChatEvent, ChatMessage, ChatRequest, ContentPart, LlmErrorCode, StopReason, ToolSpec,
};
use devotion_back::services::llm::{Limits, LlmEngine, Purpose};
use devotion_back::services::permission_service::{PermissionGraph, PermissionGraphExt};

const KEY: &[u8] = &[21u8; 32];
const API_KEY: &str = "sk-or-v1-0123456789abcdef4f2a";

fn app(pool: PgPool, engine: LlmEngine) -> Router {
    let graph_pool = pool.clone();
    Router::new()
        .route(
            "/api/llm/providers",
            get(rest::llm::list_providers).post(rest::llm::create_provider),
        )
        .route(
            "/api/llm/providers/{id}",
            axum::routing::patch(rest::llm::update_provider).delete(rest::llm::delete_provider),
        )
        .route(
            "/api/llm/providers/{id}/test",
            post(rest::llm::test_provider),
        )
        .route("/api/llm/models", get(rest::llm::available_models))
        .route("/api/llm/try", post(rest::llm::try_model))
        .route(
            "/api/me/models",
            get(rest::llm::my_models).put(rest::llm::set_my_models),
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

async fn raw(
    app: &Router,
    method: Method,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, String) {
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
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), MAX_TEST_BODY)
        .await
        .unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

async fn call(
    app: &Router,
    method: Method,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let (status, text) = raw(app, method, uri, token, body).await;
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

struct Household {
    owner: String,
    member: String,
    member_id: Uuid,
}

async fn household(pool: &PgPool) -> Household {
    let owner = create_user(
        pool,
        &format!("llm-owner-{}@example.test", Uuid::new_v4()),
        true,
    )
    .await;
    let member_id = create_user(
        pool,
        &format!("llm-member-{}@example.test", Uuid::new_v4()),
        false,
    )
    .await;
    Household {
        owner: session(pool, KEY, owner).await.access_token,
        member: session(pool, KEY, member_id).await.access_token,
        member_id,
    }
}

fn openrouter() -> Value {
    json!({
        "name": "OpenRouter",
        "kind": "openai_compatible",
        "baseUrl": "https://openrouter.ai/api/v1/",
        "apiKey": API_KEY,
        "models": [
            { "id": "mistral/small", "label": "Mistral Small", "capabilities": ["text"],
              "price": { "input": 0.2, "output": 0.6 } },
            { "id": "qwen/vl", "capabilities": ["text", "vision"], "egress": "Qwen Cloud",
              "price": { "input": 0.5, "output": 1.5 } }
        ]
    })
}

async fn add_provider(app: &Router, token: &str, body: Value) -> Value {
    let (status, body) = call(app, Method::POST, "/api/llm/providers", token, Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body["data"].clone()
}

#[tokio::test]
async fn the_owner_adds_a_provider_whose_key_is_never_read_back() {
    let Some(pool) = connect_pool("llm").await else {
        return;
    };
    let app = app(
        pool.clone(),
        LlmEngine::with_fake(FakeProvider::new(), Some(KEY)),
    );
    let h = household(&pool).await;

    let created = add_provider(&app, &h.owner, openrouter()).await;
    let id = created["id"].as_str().unwrap().to_string();
    assert_eq!(created["apiKeyLast4"], "4f2a");
    assert_eq!(created["hasApiKey"], true);
    assert_eq!(created["baseUrl"], "https://openrouter.ai/api/v1");
    assert_eq!(created["models"][0]["label"], "Mistral Small");
    // A label defaults to the id; the capability list keeps its order.
    assert_eq!(created["models"][1]["label"], "qwen/vl");

    let (status, listed) = raw(&app, Method::GET, "/api/llm/providers", &h.owner, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(listed.contains(&id));
    let (_, models) = raw(&app, Method::GET, "/api/llm/models", &h.member, None).await;
    let stored: String =
        sqlx::query_scalar("SELECT api_key_sealed FROM llm_providers WHERE id = $1")
            .bind(Uuid::parse_str(&id).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    for text in [&created.to_string(), &listed, &models, &stored] {
        assert!(
            !text.contains(API_KEY) && !text.contains("0123456789abcdef"),
            "{text}"
        );
    }
    // Members see what they may choose, never the address.
    assert!(
        models.contains("Mistral Small") && !models.contains("openrouter.ai"),
        "{models}"
    );

    // Renaming keeps the key; `apiKey: null` removes it.
    let uri = format!("/api/llm/providers/{id}");
    let (status, renamed) = call(
        &app,
        Method::PATCH,
        &uri,
        &h.owner,
        Some(json!({ "name": "OR" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{renamed}");
    assert_eq!(renamed["data"]["apiKeyLast4"], "4f2a");
    let (_, cleared) = call(
        &app,
        Method::PATCH,
        &uri,
        &h.owner,
        Some(json!({ "apiKey": null })),
    )
    .await;
    assert_eq!(cleared["data"]["hasApiKey"], false);
    assert_eq!(cleared["data"]["apiKeyLast4"], Value::Null);
}

#[tokio::test]
async fn only_the_owner_sees_or_changes_providers() {
    let Some(pool) = connect_pool("llm").await else {
        return;
    };
    let app = app(
        pool.clone(),
        LlmEngine::with_fake(FakeProvider::new(), Some(KEY)),
    );
    let h = household(&pool).await;
    let id = add_provider(&app, &h.owner, openrouter()).await["id"]
        .as_str()
        .unwrap()
        .to_string();
    let uri = format!("/api/llm/providers/{id}");

    for (method, uri, body) in [
        (Method::GET, "/api/llm/providers".to_string(), None),
        (
            Method::POST,
            "/api/llm/providers".to_string(),
            Some(openrouter()),
        ),
        // Denied before the body is read: a bad body is still 404.
        (
            Method::POST,
            "/api/llm/providers".to_string(),
            Some(json!({ "nope": 1 })),
        ),
        (Method::PATCH, uri.clone(), Some(json!({ "name": "mine" }))),
        (Method::DELETE, uri.clone(), None),
        (Method::POST, format!("{uri}/test"), None),
    ] {
        let (status, _) = raw(&app, method.clone(), &uri, &h.member, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {uri}");
    }
    let (_, listed) = raw(&app, Method::GET, "/api/llm/providers", &h.owner, None).await;
    assert!(
        listed.contains("\"OpenRouter\""),
        "the member's attempts changed nothing"
    );
}

#[tokio::test]
async fn home_addresses_are_labelled_local_and_an_override_survives_a_new_address() {
    let Some(pool) = connect_pool("llm").await else {
        return;
    };
    let app = app(
        pool.clone(),
        LlmEngine::with_fake(FakeProvider::new(), Some(KEY)),
    );
    let h = household(&pool).await;
    let p = add_provider(
        &app,
        &h.owner,
        json!({
            "name": "Ollama", "kind": "openai_compatible", "baseUrl": "http://192.168.1.20:11434/v1",
            "models": [ { "id": "llama3" }, { "id": "llava", "capabilities": ["vision"], "egress": "Atelier" } ]
        }),
    )
    .await;
    assert_eq!(p["derivedEgress"], "local");
    assert_eq!(p["models"][0]["egress"], "local");
    assert_eq!(p["models"][1]["egress"], "Atelier");

    let uri = format!("/api/llm/providers/{}", p["id"].as_str().unwrap());
    let (_, moved) = call(
        &app,
        Method::PATCH,
        &uri,
        &h.owner,
        Some(json!({ "baseUrl": "https://llm.example.com/v1" })),
    )
    .await;
    assert_eq!(moved["data"]["models"][0]["egress"], "Ollama");
    assert_eq!(moved["data"]["models"][1]["egress"], "Atelier");
}

#[tokio::test]
async fn each_person_chooses_their_own_model_and_nothing_is_active_before() {
    let Some(pool) = connect_pool("llm").await else {
        return;
    };
    let app = app(
        pool.clone(),
        LlmEngine::with_fake(FakeProvider::new(), Some(KEY)),
    );
    let h = household(&pool).await;

    let (status, mine) = call(&app, Method::GET, "/api/me/models", &h.member, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        mine["data"],
        json!({ "questionsModel": null, "documentsModel": null })
    );
    let (status, refused) = call(
        &app,
        Method::POST,
        "/api/llm/try",
        &h.member,
        Some(json!({ "purpose": "questions", "prompt": "Bonjour" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(refused["error"]["code"], "LLM_NOT_CONFIGURED");

    let p = add_provider(&app, &h.owner, openrouter()).await;
    let provider_id = p["id"].as_str().unwrap().to_string();
    let choice = json!({ "providerId": provider_id, "modelId": "qwen/vl" });
    let (status, set) = call(
        &app,
        Method::PUT,
        "/api/me/models",
        &h.member,
        Some(json!({ "documentsModel": choice })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{set}");
    assert_eq!(set["data"]["documentsModel"], choice);
    assert_eq!(set["data"]["questionsModel"], Value::Null);
    // Someone else's choice is untouched.
    let (_, owners) = call(&app, Method::GET, "/api/me/models", &h.owner, None).await;
    assert_eq!(owners["data"]["documentsModel"], Value::Null);

    let (status, unknown) = call(
        &app,
        Method::PUT,
        "/api/me/models",
        &h.member,
        Some(json!({ "questionsModel": { "providerId": provider_id, "modelId": "gpt-9" } })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        unknown["error"]["code"],
        "VALIDATION_ERROR_LLM_MODEL_UNKNOWN"
    );

    // The owner drops the model from the list: the choice is gone too.
    let uri = format!("/api/llm/providers/{provider_id}");
    call(
        &app,
        Method::PATCH,
        &uri,
        &h.owner,
        Some(json!({ "models": [{ "id": "mistral/small" }] })),
    )
    .await;
    let (_, after) = call(&app, Method::GET, "/api/me/models", &h.member, None).await;
    assert_eq!(after["data"]["documentsModel"], Value::Null);
}

#[tokio::test]
async fn a_test_question_streams_through_the_chosen_model_and_is_journaled() {
    let Some(pool) = connect_pool("llm").await else {
        return;
    };
    let fake = FakeProvider::new();
    let app = app(pool.clone(), LlmEngine::with_fake(fake.clone(), Some(KEY)));
    let h = household(&pool).await;
    let p = add_provider(&app, &h.owner, openrouter()).await;
    let provider_id = p["id"].as_str().unwrap().to_string();
    call(
        &app,
        Method::PUT,
        "/api/me/models",
        &h.member,
        Some(
            json!({ "questionsModel": { "providerId": provider_id, "modelId": "mistral/small" } }),
        ),
    )
    .await;

    fake.push(vec![FakeStep::text("Bonjour"), FakeStep::text(" !")]);
    let (status, sse) = raw(
        &app,
        Method::POST,
        "/api/llm/try",
        &h.member,
        Some(json!({ "purpose": "questions", "prompt": "Dis bonjour" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sse}");
    let events: Vec<(String, Value)> = sse
        .split("\n\n")
        .filter_map(|block| {
            let event = block.lines().find_map(|l| l.strip_prefix("event: "))?;
            let data = block.lines().find_map(|l| l.strip_prefix("data: "))?;
            Some((event.to_string(), serde_json::from_str(data).unwrap()))
        })
        .collect();
    let names: Vec<&str> = events.iter().map(|(e, _)| e.as_str()).collect();
    assert_eq!(names, ["model", "token", "token", "done"], "{sse}");
    assert_eq!(events[0].1["label"], "Mistral Small");
    assert_eq!(events[0].1["egress"], "OpenRouter");
    assert!(events[0].1.get("baseUrl").is_none());
    assert_eq!(events[1].1["text"], "Bonjour");
    assert_eq!(events[3].1["stop"], "end_turn");

    // The engine opened the sealed key and sent the prompt to that model.
    let sent = fake.requests();
    let last = sent.last().unwrap();
    assert_eq!(last.api_key.as_deref(), Some(API_KEY));
    assert_eq!(last.model, "mistral/small");
    assert_eq!(
        last.request.messages,
        vec![ChatMessage::user_text("Dis bonjour")]
    );

    // Journal: who, which model, where; never what was asked.
    let details: Value = sqlx::query_scalar(
        "SELECT details FROM audit_events WHERE event = 'model_called' AND actor_id = $1 ORDER BY id DESC LIMIT 1",
    )
    .bind(h.member_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(details["model"], "mistral/small");
    assert_eq!(details["egress"], "OpenRouter");
    assert_eq!(details["purpose"], "questions");
    assert!(!details.to_string().contains("bonjour"), "{details}");
}

#[tokio::test]
async fn a_remote_model_without_a_price_is_neither_offered_nor_chosen_nor_called() {
    let Some(pool) = connect_pool("llm").await else {
        return;
    };
    let fake = FakeProvider::new();
    let app = app(pool.clone(), LlmEngine::with_fake(fake.clone(), Some(KEY)));
    let h = household(&pool).await;
    let p = add_provider(
        &app,
        &h.owner,
        json!({
            "name": "Unpriced", "kind": "openai_compatible", "baseUrl": "https://unpriced.example.com/v1",
            "apiKey": API_KEY,
            "models": [ { "id": "free-lunch" }, { "id": "priced", "price": { "input": 1, "output": 2 } } ]
        }),
    )
    .await;
    let provider_id = p["id"].as_str().unwrap().to_string();
    assert_eq!(p["models"][0]["needsPrice"], true);
    assert_eq!(p["models"][1]["needsPrice"], false);

    let (_, models) = raw(&app, Method::GET, "/api/llm/models", &h.member, None).await;
    assert!(
        models.contains("\"priced\"") && !models.contains("free-lunch"),
        "{models}"
    );
    let (status, refused) = call(
        &app,
        Method::PUT,
        "/api/me/models",
        &h.member,
        Some(json!({ "questionsModel": { "providerId": provider_id, "modelId": "free-lunch" } })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(refused["error"]["code"], "LLM_MODEL_UNPRICED");

    // A choice made while it had a price stops working once it loses it.
    call(
        &app,
        Method::PUT,
        "/api/me/models",
        &h.member,
        Some(json!({ "questionsModel": { "providerId": provider_id, "modelId": "priced" } })),
    )
    .await;
    call(
        &app,
        Method::PATCH,
        &format!("/api/llm/providers/{provider_id}"),
        &h.owner,
        Some(json!({ "models": [{ "id": "priced" }] })),
    )
    .await;
    let calls_before = fake.requests().len();
    let (status, refused) = call(
        &app,
        Method::POST,
        "/api/llm/try",
        &h.member,
        Some(json!({ "purpose": "questions", "prompt": "Bonjour" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(refused["error"]["code"], "LLM_MODEL_UNPRICED");
    assert_eq!(fake.requests().len(), calls_before, "nothing left");
}

#[tokio::test]
async fn a_provider_test_reports_the_refusal_code() {
    let Some(pool) = connect_pool("llm").await else {
        return;
    };
    let fake = FakeProvider::new();
    let app = app(pool.clone(), LlmEngine::with_fake(fake.clone(), Some(KEY)));
    let h = household(&pool).await;
    let id = add_provider(&app, &h.owner, openrouter()).await["id"]
        .as_str()
        .unwrap()
        .to_string();
    let uri = format!("/api/llm/providers/{id}/test");

    let (_, ok) = call(&app, Method::POST, &uri, &h.owner, None).await;
    assert_eq!(ok["data"], json!({ "ok": true, "code": null }));
    fake.push_probe(Err(LlmErrorCode::AuthFailed));
    let (_, refused) = call(&app, Method::POST, &uri, &h.owner, None).await;
    assert_eq!(
        refused["data"],
        json!({ "ok": false, "code": "LLM_AUTH_FAILED" })
    );
    assert_eq!(fake.probed()[0].api_key.as_deref(), Some(API_KEY));
}

#[tokio::test]
async fn without_a_server_secret_no_api_key_is_stored() {
    let Some(pool) = connect_pool("llm").await else {
        return;
    };
    let app = app(
        pool.clone(),
        LlmEngine::with_fake(FakeProvider::new(), None),
    );
    let h = household(&pool).await;
    let (status, refused) = call(
        &app,
        Method::POST,
        "/api/llm/providers",
        &h.owner,
        Some(openrouter()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(refused["error"]["code"], "LLM_SERVER_SECRET_MISSING");
    // A keyless local provider still works.
    let local = json!({ "name": "Ollama", "kind": "openai_compatible", "baseUrl": "http://localhost:11434/v1" });
    add_provider(&app, &h.owner, local).await;
}

/// Sets `user`'s questions model to a fresh provider's `model`.
async fn choose(pool: &PgPool, engine: &LlmEngine, user: Uuid, capabilities: Value) {
    use devotion_back::services::llm::providers;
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
        user,
        serde_json::from_value(json!({ "questionsModel": { "providerId": p.id, "modelId": "m" } }))
            .unwrap(),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn a_tool_call_goes_out_and_its_result_comes_back_for_the_next_round() {
    let Some(pool) = connect_pool("llm").await else {
        return;
    };
    let fake = FakeProvider::new();
    let engine = LlmEngine::with_fake(fake.clone(), Some(KEY));
    let user = create_user(
        &pool,
        &format!("llm-tools-{}@example.test", Uuid::new_v4()),
        false,
    )
    .await;
    choose(&pool, &engine, user, json!(["text"])).await;

    fake.push(vec![
        FakeStep::text("Je cherche"),
        FakeStep::tool_call("c1", "search", json!({ "q": "factures" })),
    ]);
    fake.push(vec![FakeStep::text("Deux factures.")]);
    let session = engine.open(&pool, user, Purpose::Questions).await.unwrap();
    let tools = vec![ToolSpec {
        name: "search".into(),
        description: "Search the person's data".into(),
        parameters: json!({ "type": "object", "properties": { "q": { "type": "string" } } }),
    }];
    let mut req = ChatRequest {
        messages: vec![ChatMessage::user_text("Mes factures ?")],
        tools,
        ..Default::default()
    };

    let first: Vec<ChatEvent> = session
        .stream(req.clone(), CancellationToken::new())
        .await
        .unwrap()
        .map(Result::unwrap)
        .collect()
        .await;
    let ChatEvent::ToolCall(call) = &first[1] else {
        panic!("{first:?}")
    };
    assert_eq!(call.arguments, json!({ "q": "factures" }));
    assert_eq!(
        first[2],
        ChatEvent::Done {
            stop: StopReason::ToolUse
        }
    );

    req.messages.push(ChatMessage::Assistant {
        text: "Je cherche".into(),
        tool_calls: vec![call.clone()],
    });
    req.messages.push(ChatMessage::ToolResult {
        call_id: call.id.clone(),
        content: "[2 entries]".into(),
    });
    let second: Vec<ChatEvent> = session
        .stream(req, CancellationToken::new())
        .await
        .unwrap()
        .map(Result::unwrap)
        .collect()
        .await;
    assert_eq!(
        second,
        vec![
            ChatEvent::Text("Deux factures.".into()),
            ChatEvent::Done {
                stop: StopReason::EndTurn
            }
        ]
    );
    let sent = fake.requests();
    assert_eq!(
        sent[1].request.messages.last(),
        Some(&ChatMessage::ToolResult {
            call_id: "c1".into(),
            content: "[2 entries]".into()
        })
    );
}

#[tokio::test]
async fn a_silent_model_times_out_a_cancelled_one_stops_and_images_need_vision() {
    let Some(pool) = connect_pool("llm").await else {
        return;
    };
    let fake = FakeProvider::new();
    let limits = Limits {
        first_event: Duration::from_millis(100),
        idle: Duration::from_millis(100),
        total: Duration::from_secs(5),
    };
    let engine = LlmEngine::with_fake(fake.clone(), Some(KEY)).with_limits(limits);
    let user = create_user(
        &pool,
        &format!("llm-limits-{}@example.test", Uuid::new_v4()),
        false,
    )
    .await;
    choose(&pool, &engine, user, json!(["text"])).await;
    let session = engine.open(&pool, user, Purpose::Questions).await.unwrap();
    let req = ChatRequest {
        messages: vec![ChatMessage::user_text("?")],
        ..Default::default()
    };

    fake.push(vec![
        FakeStep::text("un"),
        FakeStep::Delay(Duration::from_secs(2)),
        FakeStep::text("deux"),
    ]);
    let out: Vec<_> = session
        .stream(req.clone(), CancellationToken::new())
        .await
        .unwrap()
        .collect()
        .await;
    assert_eq!(out.len(), 2);
    assert_eq!(out[1].as_ref().unwrap_err().code, LlmErrorCode::Timeout);

    fake.push(vec![
        FakeStep::Delay(Duration::from_secs(2)),
        FakeStep::text("trop tard"),
    ]);
    let cancel = CancellationToken::new();
    let mut stream = session.stream(req.clone(), cancel.clone()).await.unwrap();
    cancel.cancel();
    assert_eq!(
        stream.next().await.unwrap().unwrap_err().code,
        LlmErrorCode::Cancelled
    );
    assert!(stream.next().await.is_none());

    let photo = ChatRequest {
        messages: vec![ChatMessage::User {
            content: vec![ContentPart::Image {
                media_type: "image/jpeg".into(),
                data: "QUJD".into(),
            }],
        }],
        ..Default::default()
    };
    let refused = session
        .stream(photo, CancellationToken::new())
        .await
        .err()
        .unwrap();
    assert_eq!(refused.code, LlmErrorCode::VisionUnsupported);
}
