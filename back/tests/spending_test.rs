//! intelligence/cap-model-spending — the household's month counts what
//! the provider reports it consumed, at the price the owner entered, and
//! at the cap no paid call leaves.
//!
//! The cap and the month are household-wide, and the test database is
//! shared: this binary holds a single test, which starts from an empty
//! month and puts the default cap back when it ends.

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
use devotion_back::services::llm::types::{ChatMessage, ChatRequest, LlmErrorCode};
use devotion_back::services::llm::{LlmEngine, Purpose};
use devotion_back::services::permission_service::{PermissionGraph, PermissionGraphExt};

const KEY: &[u8] = &[29u8; 32];
const DEFAULT_CAP_MICROS: i64 = 10_000_000;

fn app(pool: PgPool, engine: LlmEngine) -> Router {
    let graph_pool = pool.clone();
    Router::new()
        .route("/api/llm/providers", post(rest::llm::create_provider))
        .route(
            "/api/llm/spending",
            get(rest::llm::household_spending).put(rest::llm::set_spending_cap),
        )
        .route("/api/me/spending", get(rest::llm::my_spending))
        .route("/api/llm/try", post(rest::llm::try_model))
        .route("/api/questions", post(rest::questions::ask))
        .route("/api/assistant/tasks", post(rest::assistant::start))
        .route("/api/assistant/tasks/{id}", get(rest::assistant::get))
        .route(
            "/api/assistant/tasks/{id}/retry",
            post(rest::assistant::retry),
        )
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

async fn call(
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

async fn json_call(
    app: &Router,
    method: Method,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let (status, text) = call(app, method, uri, token, body).await;
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

async fn reset(pool: &PgPool) {
    sqlx::query("DELETE FROM llm_usage")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM llm_cap_reached")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE llm_spending_settings SET monthly_cap_micros = $1")
        .bind(DEFAULT_CAP_MICROS)
        .execute(pool)
        .await
        .unwrap();
}

/// `event` lines whose actor is `actor` (the journal outlives each run).
async fn journal_count(pool: &PgPool, event: &str, actor: Uuid) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM audit_events WHERE event = $1 AND actor_id = $2")
        .bind(event)
        .bind(actor)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A question to the paid model, consuming 300k tokens in and 100k
/// out: 0.30 € + 0.20 € at 1 € / 2 € per million.
async fn ask_paid(app: &Router, fake: &FakeProvider, token: &str) -> (StatusCode, String) {
    fake.push(vec![
        FakeStep::usage(300_000, 1),
        FakeStep::text("Bonjour"),
        FakeStep::usage(300_000, 100_000),
    ]);
    call(
        app,
        Method::POST,
        "/api/llm/try",
        token,
        Some(json!({ "purpose": "questions", "prompt": "Bonjour" })),
    )
    .await
}

#[tokio::test]
async fn the_month_counts_reported_usage_and_the_cap_stops_every_paid_call() {
    let Some(pool) = connect_pool("spending").await else {
        return;
    };
    reset(&pool).await;
    let fake = FakeProvider::new();
    let engine = LlmEngine::with_fake(fake.clone(), Some(KEY));
    let app = app(pool.clone(), engine.clone());

    let owner_id = create_user(
        &pool,
        &format!("spend-owner-{}@example.test", Uuid::new_v4()),
        true,
    )
    .await;
    let member_id = create_user(
        &pool,
        &format!("spend-member-{}@example.test", Uuid::new_v4()),
        false,
    )
    .await;
    let owner = session(&pool, KEY, owner_id).await.access_token;
    let member = session(&pool, KEY, member_id).await.access_token;

    let (status, created) = json_call(
        &app,
        Method::POST,
        "/api/llm/providers",
        &owner,
        Some(json!({
            "name": "Cloud", "kind": "openai_compatible", "baseUrl": "https://cloud.example.com/v1",
            "apiKey": "sk-test-0123456789abcdef",
            "models": [ { "id": "paid", "price": { "input": 1, "output": 2 } } ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let paid_provider = created["data"]["id"].as_str().unwrap().to_string();
    let (status, created) = json_call(
        &app,
        Method::POST,
        "/api/llm/providers",
        &owner,
        Some(json!({
            "name": "Home", "kind": "openai_compatible", "baseUrl": "http://localhost:11434/v1",
            "models": [ { "id": "llama" } ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let home_provider = created["data"]["id"].as_str().unwrap().to_string();
    json_call(
        &app,
        Method::PUT,
        "/api/me/models",
        &member,
        Some(json!({
            "questionsModel": { "providerId": paid_provider, "modelId": "paid" },
            "documentsModel": { "providerId": home_provider, "modelId": "llama" }
        })),
    )
    .await;

    // The owner sets the cap at 1 € (journaled, from the default).
    let (status, set) = json_call(
        &app,
        Method::PUT,
        "/api/llm/spending",
        &owner,
        Some(json!({ "monthlyCapEuros": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{set}");
    assert_eq!(set["data"]["capMicros"], 1_000_000);
    let changed: Value = sqlx::query_scalar(
        "SELECT details FROM audit_events WHERE event = 'model_spending_cap_changed' AND actor_id = $1",
    )
    .bind(owner_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        changed,
        json!({ "fromMicros": DEFAULT_CAP_MICROS, "toMicros": 1_000_000 })
    );
    // Only the owner sees or sets the household's figures.
    let (status, _) = call(&app, Method::GET, "/api/llm/spending", &member, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &app,
        Method::PUT,
        "/api/llm/spending",
        &member,
        Some(json!({ "monthlyCapEuros": 500 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // One call: the running usage reports fold into one count of 0.50 €.
    let (status, sse) = ask_paid(&app, &fake, &member).await;
    assert_eq!(status, StatusCode::OK, "{sse}");
    assert!(
        !sse.contains("usage"),
        "usage never reaches a screen: {sse}"
    );
    let (_, house) = json_call(&app, Method::GET, "/api/llm/spending", &owner, None).await;
    assert_eq!(house["data"]["monthTotalMicros"], 500_000, "{house}");
    assert_eq!(house["data"]["capReached"], false);
    assert_eq!(
        house["data"]["byPerson"][0]["userId"],
        member_id.to_string()
    );
    let (_, mine) = json_call(&app, Method::GET, "/api/me/spending", &member, None).await;
    assert_eq!(
        mine["data"],
        json!({ "monthTotalMicros": 500_000, "capReached": false })
    );
    let (_, owners) = json_call(&app, Method::GET, "/api/me/spending", &owner, None).await;
    assert_eq!(owners["data"]["monthTotalMicros"], 0);

    // A task's session opened before the cap is reached…
    let task_session = engine
        .open(&pool, member_id, Purpose::Questions)
        .await
        .unwrap();

    // …the second call reaches the cap, journaled once.
    let (status, _) = ask_paid(&app, &fake, &member).await;
    assert_eq!(status, StatusCode::OK);
    let (_, house) = json_call(&app, Method::GET, "/api/llm/spending", &owner, None).await;
    assert_eq!(house["data"]["monthTotalMicros"], 1_000_000);
    assert_eq!(house["data"]["capReached"], true);
    assert_eq!(
        journal_count(&pool, "model_spending_cap_reached", member_id).await,
        1
    );

    // At the cap: the next question is refused before anything leaves…
    let sent = fake.requests().len();
    let (status, refused) = json_call(
        &app,
        Method::POST,
        "/api/questions",
        &member,
        Some(json!({ "question": "Mes factures ?" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(refused["error"]["code"], "LLM_SPENDING_CAP_REACHED");
    // …and the task's next round stops too.
    let paused = task_session
        .stream(
            ChatRequest {
                messages: vec![ChatMessage::user_text("Étape suivante")],
                ..Default::default()
            },
            CancellationToken::new(),
        )
        .await
        .err()
        .expect("refused at the cap");
    assert_eq!(paused.code, LlmErrorCode::SpendingCapReached);
    assert_eq!(fake.requests().len(), sent, "no paid call left");
    assert_eq!(
        journal_count(&pool, "model_spending_cap_reached", member_id).await,
        1,
        "reached once per month and cap"
    );

    // A model that stays home is free: it still answers at the cap.
    let home = engine
        .open(&pool, member_id, Purpose::Documents)
        .await
        .unwrap();
    let out: Vec<_> = home
        .stream(
            ChatRequest {
                messages: vec![ChatMessage::user_text("?")],
                ..Default::default()
            },
            CancellationToken::new(),
        )
        .await
        .unwrap()
        .collect()
        .await;
    assert!(out.iter().all(Result::is_ok));

    // Raising the cap lets calls leave again.
    json_call(
        &app,
        Method::PUT,
        "/api/llm/spending",
        &owner,
        Some(json!({ "monthlyCapEuros": 2.5 })),
    )
    .await;
    let (status, _) = ask_paid(&app, &fake, &member).await;
    assert_eq!(status, StatusCode::OK);

    // A provider that reports nothing counts 0, flagged for the owner.
    fake.push(vec![FakeStep::text("silence")]);
    call(
        &app,
        Method::POST,
        "/api/llm/try",
        &member,
        Some(json!({ "purpose": "questions", "prompt": "?" })),
    )
    .await;
    let (_, house) = json_call(&app, Method::GET, "/api/llm/spending", &owner, None).await;
    assert_eq!(house["data"]["monthTotalMicros"], 1_500_000);
    assert_eq!(house["data"]["unreportedCalls"], 1);

    // A task that reaches the cap pauses at its next round, and resumes
    // once the cap is raised.
    fake.push(vec![
        FakeStep::usage(1_000_000, 0),
        FakeStep::tool_call("plan", "share_plan", json!({ "steps": ["Créer la page"] })),
    ]);
    let boundary = "b";
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/assistant/tasks")
        .header(header::AUTHORIZATION, format!("Bearer {member}"))
        .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"request\"\r\n\r\nCrée une page\r\n--{boundary}--\r\n"
        )))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let task: Value = serde_json::from_slice(
        &axum::body::to_bytes(res.into_body(), MAX_TEST_BODY)
            .await
            .unwrap(),
    )
    .unwrap();
    let uri = format!(
        "/api/assistant/tasks/{}",
        task["data"]["id"].as_str().unwrap()
    );
    let mut paused = Value::Null;
    for _ in 0..200 {
        let (_, t) = json_call(&app, Method::GET, &uri, &member, None).await;
        if t["data"]["status"] != "running" {
            paused = t["data"].clone();
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert_eq!(paused["status"], "paused", "{paused}");
    assert_eq!(paused["errorCode"], "LLM_SPENDING_CAP_REACHED");
    json_call(
        &app,
        Method::PUT,
        "/api/llm/spending",
        &owner,
        Some(json!({ "monthlyCapEuros": 10 })),
    )
    .await;
    fake.push(vec![FakeStep::text("Fait.")]);
    let (status, _) = json_call(&app, Method::POST, &format!("{uri}/retry"), &member, None).await;
    assert_eq!(status, StatusCode::OK);
    let mut resumed = Value::Null;
    for _ in 0..200 {
        let (_, t) = json_call(&app, Method::GET, &uri, &member, None).await;
        if t["data"]["status"] != "running" {
            resumed = t["data"].clone();
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert_eq!(resumed["status"], "done", "{resumed}");

    // A cap in fractions of a cent is refused.
    let (status, bad) = json_call(
        &app,
        Method::PUT,
        "/api/llm/spending",
        &owner,
        Some(json!({ "monthlyCapEuros": 1.234 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(bad["error"]["code"], "VALIDATION_ERROR_LLM_SPENDING_CAP");

    // intelligence/cache-model-calls — input read from the provider's
    // cache costs its cache-read price, input written to it its
    // cache-write price, and the owner sees the share read from cache.
    let (status, created) = json_call(
        &app,
        Method::POST,
        "/api/llm/providers",
        &owner,
        Some(json!({
            "name": "Cached", "kind": "openai_compatible", "baseUrl": "https://cached.example.com/v1",
            "apiKey": "sk-test-0123456789abcdef",
            "models": [ { "id": "cached", "price": { "input": 1, "output": 2, "cacheRead": 0.1, "cacheWrite": 1.5 } } ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["data"]["models"][0]["price"]["cacheRead"], 0.1);
    let cached_provider = created["data"]["id"].as_str().unwrap().to_string();
    let (status, _) = json_call(
        &app,
        Method::PUT,
        "/api/me/models",
        &member,
        Some(json!({
            "questionsModel": { "providerId": cached_provider, "modelId": "cached" },
            "documentsModel": { "providerId": home_provider, "modelId": "llama" }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, before) = json_call(&app, Method::GET, "/api/llm/spending", &owner, None).await;
    fake.push(vec![
        FakeStep::cached_usage(1_000_000, 800_000, 100_000, 0),
        FakeStep::text("Oui"),
    ]);
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/llm/try",
        &member,
        Some(json!({ "purpose": "questions", "prompt": "?" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, after) = json_call(&app, Method::GET, "/api/llm/spending", &owner, None).await;
    let delta = |k: &str| after["data"][k].as_i64().unwrap() - before["data"][k].as_i64().unwrap();
    // 100k plain × 1 € + 800k read × 0.10 € + 100k written × 1.50 €
    assert_eq!(
        delta("monthTotalMicros"),
        100_000 + 80_000 + 150_000,
        "{after}"
    );
    assert_eq!(delta("monthInputTokens"), 1_000_000);
    assert_eq!(delta("monthCacheReadTokens"), 800_000);

    reset(&pool).await;
}
