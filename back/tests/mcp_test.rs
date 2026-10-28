//! intelligence/open-to-external-agents — an MCP client works in a
//! person's space through `/api/mcp`, with an agent token, through the
//! assistant's own tools: reads as the person, writes inside a task under
//! the risk rule, answered by the person in Devotion, undoable.
//!
//! Drives the real router (caller-identity middleware + `api::mcp`) with
//! JSON-RPC over HTTP, the way an MCP client does.

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use axum::routing::{get, post};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{MAX_TEST_BODY, connect_pool, create_user, session};

use devotion_back::api::rest;
use devotion_back::services::assistant;
use devotion_back::services::auth::AuthState;
use devotion_back::services::llm::LlmEngine;
use devotion_back::services::llm::fake::FakeProvider;
use devotion_back::services::permission_service::{PermissionGraph, PermissionGraphExt};

const KEY: &[u8] = &[53u8; 32];

fn app(pool: PgPool) -> Router {
    let graph_pool = pool.clone();
    let engine = LlmEngine::with_fake(FakeProvider::new(), Some(KEY));
    Router::new()
        .route(
            "/api/agent-tokens",
            post(rest::agent_tokens::create).get(rest::agent_tokens::list),
        )
        .route(
            "/api/agent-tokens/{id}",
            axum::routing::delete(rest::agent_tokens::revoke),
        )
        .route("/api/assistant/tasks/{id}", get(rest::assistant::get))
        .route(
            "/api/assistant/tasks/{id}/decide",
            post(rest::assistant::decide),
        )
        .route(
            "/api/assistant/tasks/{id}/retry",
            post(rest::assistant::retry),
        )
        .route(
            "/api/assistant/tasks/{id}/undo",
            post(rest::assistant::undo),
        )
        .with_state(pool.clone())
        .merge(devotion_back::api::mcp::router(
            pool.clone(),
            vec!["localhost".into()],
        ))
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
    let text = String::from_utf8_lossy(&bytes).into_owned();
    (
        status,
        serde_json::from_str(&text).unwrap_or(Value::String(text)),
    )
}

async fn rest(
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

fn mcp_request(token: Option<&str>, method: &str, params: Value) -> Request<Body> {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    let mut req = Request::builder()
        .method("POST")
        .uri("/api/mcp")
        .header(header::HOST, "localhost")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream");
    if let Some(t) = token {
        req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    req.body(Body::from(body.to_string())).unwrap()
}

async fn rpc(app: &Router, token: &str, method: &str, params: Value) -> Value {
    let (status, body) = send(app, mcp_request(Some(token), method, params)).await;
    assert_eq!(status, StatusCode::OK, "{method}: {body}");
    assert!(body.get("error").is_none(), "{method}: {body}");
    body["result"].clone()
}

/// Call a tool; `(is_error, parsed JSON result)`.
async fn tool(app: &Router, token: &str, name: &str, args: Value) -> (bool, Value) {
    let result = rpc(
        app,
        token,
        "tools/call",
        json!({ "name": name, "arguments": args }),
    )
    .await;
    let text = result["content"][0]["text"].as_str().unwrap_or_default();
    (
        result["isError"].as_bool().unwrap_or(false),
        serde_json::from_str(text).unwrap_or(Value::String(text.into())),
    )
}

async fn ok_tool(app: &Router, token: &str, name: &str, args: Value) -> Value {
    let (is_error, v) = tool(app, token, name, args).await;
    assert!(!is_error, "{name} failed: {v}");
    v
}

struct Person {
    id: Uuid,
    session: String,
    agent: String,
}

/// A person with a session (the Settings screen) and an agent token
/// minted through it.
async fn person(app: &Router, pool: &PgPool, name: &str) -> Person {
    let id = create_user(pool, &format!("{name}-{}@mcp.test", Uuid::new_v4()), false).await;
    let session = session(pool, KEY, id).await.access_token;
    let (status, body) = rest(
        app,
        Method::POST,
        "/api/agent-tokens",
        &session,
        Some(json!({ "name": "Claude Code", "lifetimeDays": 30 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let agent = body["data"]["token"].as_str().unwrap().to_string();
    Person { id, session, agent }
}

fn uuid_of(v: &Value) -> Uuid {
    Uuid::parse_str(v.as_str().expect("uuid string")).unwrap()
}

// =====================================================================
// The door
// =====================================================================

#[tokio::test]
async fn the_mcp_door_takes_an_agent_token_and_nothing_else() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "door").await;

    let (status, _) = send(&app, mcp_request(None, "tools/list", json!({}))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // A session token does not open the agent door…
    let (status, _) = send(
        &app,
        mcp_request(Some(&me.session), "tools/list", json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // …and an agent token opens nothing else, not even its own listing.
    let (status, _) = rest(&app, Method::GET, "/api/agent-tokens", &me.agent, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    rpc(&app, &me.agent, "tools/list", json!({})).await;

    let (_, listed) = rest(&app, Method::GET, "/api/agent-tokens", &me.session, None).await;
    let token_id = listed["data"][0]["id"].as_str().unwrap().to_string();
    assert!(
        listed["data"][0].get("token").is_none(),
        "never shown twice"
    );
    let (status, _) = rest(
        &app,
        Method::DELETE,
        &format!("/api/agent-tokens/{token_id}"),
        &me.session,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(&app, mcp_request(Some(&me.agent), "tools/list", json!({}))).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "a revoked token stops at once"
    );
}

#[tokio::test]
async fn the_tools_are_the_assistants_and_writes_need_a_task() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "tools").await;
    let listed = rpc(&app, &me.agent, "tools/list", json!({})).await;
    let tools = listed["tools"].as_array().unwrap();
    let find = |n: &str| tools.iter().find(|t| t["name"] == n).cloned();
    for read in [
        "list_databases",
        "search",
        "search_titles",
        "read_entries",
        "read_block",
    ] {
        let t = find(read).unwrap_or_else(|| panic!("{read} missing"));
        assert_eq!(t["annotations"]["readOnlyHint"], true, "{read}");
    }
    let create = find("create_entries").expect("create_entries");
    assert_eq!(create["inputSchema"]["required"][0], "taskId");
    assert!(find("share_plan").is_none(), "the plan is start_task's");

    let (is_error, v) = tool(
        &app,
        &me.agent,
        "create_page",
        json!({ "title": "x", "markdown": "y" }),
    )
    .await;
    assert!(is_error);
    assert_eq!(v["error"], "invalid_arguments");
}

// =====================================================================
// Reads and writes
// =====================================================================

#[tokio::test]
async fn an_agent_reads_and_writes_only_what_its_person_can() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let alice = person(&app, &pool, "alice").await;
    let bob = person(&app, &pool, "bob").await;

    let task = ok_tool(
        &app,
        &alice.agent,
        "start_task",
        json!({ "request": "Crée une base Lectures" }),
    )
    .await;
    let made = ok_tool(
        &app,
        &alice.agent,
        "create_database",
        json!({ "taskId": task["taskId"], "title": "Lectures", "columns": [] }),
    )
    .await;
    assert_eq!(made["status"], "done", "{made}");
    let db = uuid_of(&made["result"]["databaseId"]);

    let (is_error, v) = tool(&app, &bob.agent, "read_block", json!({ "id": db })).await;
    assert!(is_error);
    assert_eq!(v["error"], "not_found");
    // Bob cannot write into it either, nor use Alice's task.
    let bob_task = ok_tool(&app, &bob.agent, "start_task", json!({ "request": "x" })).await;
    let (_, v) = tool(
        &app,
        &bob.agent,
        "create_entries",
        json!({ "taskId": bob_task["taskId"], "databaseId": db, "rows": [{ "title": "Dune", "values": {} }] }),
    )
    .await;
    assert_eq!(v["result"]["error"], "not_found", "{v}");
    let (is_error, v) = tool(
        &app,
        &bob.agent,
        "task_status",
        json!({ "taskId": task["taskId"] }),
    )
    .await;
    assert!(is_error);
    assert_eq!(v["error"], "not_found");

    let read = ok_tool(&app, &alice.agent, "read_block", json!({ "id": db })).await;
    assert_eq!(read["title"], "Lectures", "{read}");
}

#[tokio::test]
async fn changing_what_exists_waits_for_the_person_and_undo_puts_it_back() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "risk").await;

    // A first task creates a database and one sure entry: both run alone.
    let first = ok_tool(
        &app,
        &me.agent,
        "start_task",
        json!({ "request": "Mes livres" }),
    )
    .await;
    let made = ok_tool(
        &app,
        &me.agent,
        "create_database",
        json!({
            "taskId": first["taskId"],
            "title": "Livres",
            "columns": [{ "name": "Statut", "type": "select", "options": ["À lire", "Lu"] }]
        }),
    )
    .await;
    let db = made["result"]["databaseId"].clone();
    let entry = ok_tool(
        &app,
        &me.agent,
        "create_entries",
        json!({ "taskId": first["taskId"], "databaseId": db, "rows": [{ "title": "Dune", "values": { "Statut": "À lire" } }] }),
    )
    .await;
    assert_eq!(entry["status"], "done", "{entry}");
    let entry_id = entry["result"]["entries"][0]["id"].clone();
    assert!(entry_id.is_string(), "{entry}");
    ok_tool(
        &app,
        &me.agent,
        "finish_task",
        json!({ "taskId": first["taskId"], "summary": "Base créée." }),
    )
    .await;

    // A second task changes that entry: it is not its own, so it waits.
    let second = ok_tool(
        &app,
        &me.agent,
        "start_task",
        json!({ "request": "Marque Dune comme lu" }),
    )
    .await;
    let task_id = second["taskId"].as_str().unwrap().to_string();
    let asked = ok_tool(
        &app,
        &me.agent,
        "update_entries",
        json!({ "taskId": task_id, "updates": [{ "entryId": entry_id, "values": { "Statut": "Lu" } }] }),
    )
    .await;
    assert_eq!(asked["status"], "waiting", "{asked}");
    let read = ok_tool(&app, &me.agent, "read_block", json!({ "id": entry_id })).await;
    assert_eq!(
        read["values"]["Statut"], "À lire",
        "nothing written before the answer"
    );

    // The agent cannot push on, nor close the task under the person.
    let (_, v) = tool(
        &app,
        &me.agent,
        "create_page",
        json!({ "taskId": task_id, "title": "x", "markdown": "y" }),
    )
    .await;
    assert_eq!(v["error"], "TASK_WAITING", "{v}");
    let (_, v) = tool(&app, &me.agent, "finish_task", json!({ "taskId": task_id })).await;
    assert_eq!(v["error"], "TASK_WAITING", "{v}");

    // The person approves in Devotion; the agent reads the outcome.
    let (_, view) = rest(
        &app,
        Method::GET,
        &format!("/api/assistant/tasks/{task_id}"),
        &me.session,
        None,
    )
    .await;
    assert_eq!(view["data"]["driver"], "agent");
    assert_eq!(view["data"]["model"]["label"], "Claude Code");
    let call_id = view["data"]["pending"]["callId"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, body) = rest(
        &app,
        Method::POST,
        &format!("/api/assistant/tasks/{task_id}/decide"),
        &me.session,
        Some(json!({ "callId": call_id, "answer": "approve" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let state = ok_tool(&app, &me.agent, "task_status", json!({ "taskId": task_id })).await;
    assert_eq!(state["status"], "running", "{state}");
    assert_eq!(state["calls"][0]["status"], "done", "{state}");
    let read = ok_tool(&app, &me.agent, "read_block", json!({ "id": entry_id })).await;
    assert_eq!(read["values"]["Statut"], "Lu");
    ok_tool(&app, &me.agent, "finish_task", json!({ "taskId": task_id })).await;

    // "Undo everything" covers what the agent did.
    let (status, body) = rest(
        &app,
        Method::POST,
        &format!("/api/assistant/tasks/{task_id}/undo"),
        &me.session,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let read = ok_tool(&app, &me.agent, "read_block", json!({ "id": entry_id })).await;
    assert_eq!(read["values"]["Statut"], "À lire");
}

#[tokio::test]
async fn an_agent_task_is_never_resumed_by_the_model_nor_cut_by_a_restart() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "restart").await;
    let task = ok_tool(
        &app,
        &me.agent,
        "start_task",
        json!({ "request": "Une page" }),
    )
    .await;
    let id = task["taskId"].as_str().unwrap().to_string();

    assistant::interrupt_running(&pool, Some(me.id))
        .await
        .unwrap();
    let state = ok_tool(&app, &me.agent, "task_status", json!({ "taskId": id })).await;
    assert_eq!(
        state["status"], "running",
        "a restart leaves an open agent task"
    );

    let (status, body) = rest(
        &app,
        Method::POST,
        &format!("/api/assistant/tasks/{id}/retry"),
        &me.session,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "TASK_NOT_RESUMABLE", "{body}");

    let page = ok_tool(
        &app,
        &me.agent,
        "create_page",
        json!({ "taskId": id, "title": "Notes", "markdown": "# Notes\n\nBonjour." }),
    )
    .await;
    assert_eq!(page["status"], "done", "{page}");
}

#[tokio::test]
async fn an_agent_never_acts_inside_a_task_of_the_model() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "model").await;
    let task = Uuid::new_v4();
    devotion_back::db::assistant::insert(&pool, task, me.id, "x", &json!({}), "model")
        .await
        .unwrap();
    let (_, v) = tool(
        &app,
        &me.agent,
        "create_page",
        json!({ "taskId": task, "title": "x", "markdown": "y" }),
    )
    .await;
    assert_eq!(v["error"], "not_found", "{v}");
}
