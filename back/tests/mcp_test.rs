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
        .route("/api/agent-access", get(rest::agent_tokens::access))
        .route(
            "/api/agent-tokens/{id}/activity",
            get(rest::agent_tokens::activity),
        )
        .route("/api/agent-touch/{id}", get(rest::agent_tokens::touch))
        .route(
            "/api/assistant/tasks/{id}/undo-change",
            post(rest::assistant::undo_change),
        )
        .route("/api/permissions", post(rest::permissions::grant))
        .route(
            "/api/permissions/{id}",
            axum::routing::delete(rest::permissions::revoke),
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
            None,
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
    // intelligence/let-agents-continue-their-work — taskId is optional.
    assert!(create["inputSchema"]["properties"]["taskId"].is_object());
    assert_ne!(create["inputSchema"]["required"][0], "taskId");
    assert!(find("share_plan").is_none(), "the plan is start_task's");

    // Without a task, the first write opens one; the next joins it.
    let a = ok_tool(
        &app,
        &me.agent,
        "create_page",
        json!({ "title": "x", "markdown": "y" }),
    )
    .await;
    let b = ok_tool(
        &app,
        &me.agent,
        "create_page",
        json!({ "title": "z", "markdown": "y" }),
    )
    .await;
    assert_eq!(a["status"], "done", "{a}");
    assert_eq!(a["taskId"], b["taskId"]);

    // Every call is journaled: the tool, never its arguments.
    let journaled: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT details FROM audit_events WHERE event = 'agent_called' AND actor_id = $1",
    )
    .bind(me.id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(
        journaled.iter().any(|d| d["tool"] == "create_page"),
        "{journaled:?}"
    );
    assert!(
        journaled
            .iter()
            .all(|d| !d.to_string().contains("markdown"))
    );

    // Left idle, it closes on its own; the next write opens another.
    sqlx::query("UPDATE assistant_tasks SET updated_at = now() - interval '1 hour' WHERE id = $1")
        .bind(uuid_of(&a["taskId"]))
        .execute(&pool)
        .await
        .unwrap();
    let c = ok_tool(
        &app,
        &me.agent,
        "create_page",
        json!({ "title": "w", "markdown": "y" }),
    )
    .await;
    assert_ne!(c["taskId"], a["taskId"]);
    let status: String = sqlx::query_scalar("SELECT status FROM assistant_tasks WHERE id = $1")
        .bind(uuid_of(&a["taskId"]))
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(status, "done");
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
    // intelligence/guide-agents-to-devotion — the result links to it.
    assert_eq!(made["links"][0]["title"], "Lectures", "{made}");
    assert_eq!(
        made["links"][0]["url"],
        format!("http://localhost/database/{db}").as_str()
    );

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

    // The person retouched it since (intelligence/let-agents-continue-
    // their-work: until then it would stay the agent's to change).
    retouched_by_the_person(&pool, &entry_id).await;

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

// =====================================================================
// intelligence/deposit-a-reflection — views
// =====================================================================

#[tokio::test]
async fn an_agent_shows_a_database_in_views_without_waiting() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "views").await;
    let task = ok_tool(
        &app,
        &me.agent,
        "start_task",
        json!({ "request": "Plan Amsterdam" }),
    )
    .await;
    let made = ok_tool(
        &app,
        &me.agent,
        "create_database",
        json!({
            "taskId": task["taskId"],
            "title": "Étapes",
            "columns": [
                { "name": "Quand", "type": "date" },
                { "name": "Quartier", "type": "select", "options": ["Jordaan", "De Pijp"] }
            ],
            "views": [
                { "type": "calendar", "name": "Calendrier", "groupBy": "quand" },
                { "type": "table", "name": "Par jour", "sorts": [{ "property": "Quand", "direction": "asc" }] }
            ]
        }),
    )
    .await;
    assert_eq!(made["status"], "done", "{made}");
    let views = made["result"]["views"].as_array().unwrap();
    assert_eq!(views.len(), 2, "{made}");
    assert_eq!(views[0]["type"], "calendar");
    let db = made["result"]["databaseId"].clone();

    // On an existing database too, at once.
    let more = ok_tool(
        &app,
        &me.agent,
        "create_view",
        json!({ "taskId": task["taskId"], "databaseId": db, "views": [
            { "type": "gallery", "name": "Galerie" },
            { "type": "kanban", "groupBy": "Quartier" }
        ] }),
    )
    .await;
    assert_eq!(more["status"], "done", "{more}");
    assert_eq!(more["result"]["views"].as_array().unwrap().len(), 2);

    let views_now = || async {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM blocks WHERE parent_id = $1 AND type = 'collection-view' AND alive",
        )
        .bind(uuid_of(&db))
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    let before = views_now().await;
    assert!(before >= 4, "{before}");
    // A view on a column that does not exist is refused, nothing made.
    let (is_error, bad) = tool(
        &app,
        &me.agent,
        "create_view",
        json!({ "taskId": task["taskId"], "databaseId": db, "views": [
            { "type": "kanban", "groupBy": "Nope" }
        ] }),
    )
    .await;
    assert!(is_error || bad["result"]["error"].is_string(), "{bad}");
    assert_eq!(views_now().await, before);
}

#[tokio::test]
async fn images_go_only_on_what_the_task_created_and_only_from_the_web() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "images").await;
    let task = ok_tool(&app, &me.agent, "start_task", json!({ "request": "Plan" })).await;
    let page = ok_tool(
        &app,
        &me.agent,
        "create_page",
        json!({ "taskId": task["taskId"], "title": "Amsterdam", "markdown": "Résumé" }),
    )
    .await;
    let page_id = page["result"]["pageId"].clone();
    assert!(page_id.is_string(), "{page}");

    let other = ok_tool(&app, &me.agent, "start_task", json!({ "request": "Autre" })).await;
    let v = ok_tool(
        &app,
        &me.agent,
        "add_images",
        json!({ "taskId": other["taskId"], "images": [
            { "blockId": Uuid::new_v4(), "url": "https://example.com/a.jpg" }
        ] }),
    )
    .await;
    assert_eq!(
        v["result"]["images"][0]["error"], "not_created_by_this_task",
        "{v}"
    );

    // A private address is refused by the outbound guard, never fetched.
    let v = ok_tool(
        &app,
        &me.agent,
        "add_images",
        json!({ "taskId": task["taskId"], "images": [
            { "blockId": page_id, "url": "http://127.0.0.1/a.jpg" }
        ] }),
    )
    .await;
    let err = v["result"]["images"][0]["error"]
        .as_str()
        .unwrap_or_default();
    assert!(err.contains("private"), "{v}");
    assert!(!err.contains("127.0.0.1"));
}

#[tokio::test]
async fn entries_in_a_database_the_task_made_are_written_at_once_doubts_ticked() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "deposit").await;
    let task = ok_tool(&app, &me.agent, "start_task", json!({ "request": "Plan" })).await;
    let db = ok_tool(
        &app,
        &me.agent,
        "create_database",
        json!({ "taskId": task["taskId"], "title": "Étapes",
                "columns": [{ "name": "Quand", "type": "date" }, { "name": "Lieu", "type": "text" }] }),
    )
    .await["result"]["databaseId"]
        .clone();
    let made = ok_tool(
        &app,
        &me.agent,
        "create_entries",
        json!({ "taskId": task["taskId"], "databaseId": db, "rows": [
            { "title": "Rijksmuseum", "values": { "Quand": "2026-12-03", "Lieu": "Museumplein" } },
            { "title": "Croisière", "values": { "Quand": "mardi", "Lieu": "Centraal" } }
        ] }),
    )
    .await;
    assert_eq!(made["status"], "done", "{made}");
    assert_eq!(made["result"]["toCheck"][0]["title"], "Croisière", "{made}");
    let read = ok_tool(&app, &me.agent, "read_entries", json!({ "databaseId": db })).await;
    let text = read.to_string();
    assert!(text.contains("À vérifier"), "{read}");
    let entries = read["entries"].as_array().cloned().unwrap_or_default();
    let ticked = entries
        .iter()
        .filter(|e| e.to_string().contains("\"À vérifier\":true"))
        .count();
    assert_eq!(ticked, 1, "{read}");
}

#[tokio::test]
async fn a_reflection_is_deposited_in_one_call() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "oneshot").await;
    let task = ok_tool(
        &app,
        &me.agent,
        "start_task",
        json!({ "request": "Dépose le plan" }),
    )
    .await;
    let args = json!({
        "taskId": task["taskId"],
        "title": "Amsterdam",
        "markdown": "Trois jours, musées et canaux.",
        "databases": [{
            "title": "Étapes",
            "columns": [{ "name": "Quand", "type": "date" }, { "name": "Lien", "type": "text" }],
            "views": [{ "type": "calendar", "groupBy": "Quand" }, { "type": "gallery" }],
            "entries": [
                { "title": "Rijksmuseum", "values": { "Quand": "2026-12-03", "Lien": "https://www.rijksmuseum.nl" },
                  "image": "http://127.0.0.1/r.jpg" },
                { "title": "Vondelpark", "values": { "Quand": "jeudi" } }
            ]
        }]
    });
    let done = ok_tool(&app, &me.agent, "deposit", args.clone()).await;
    assert_eq!(done["status"], "done", "{done}");
    let r = &done["result"];
    assert_eq!(r["title"], "Amsterdam");
    assert!(r.get("problems").is_none(), "{done}");
    assert_eq!(r["databases"][0]["entries"], 2, "{done}");
    assert_eq!(r["databases"][0]["views"].as_array().unwrap().len(), 2);
    assert_eq!(r["databases"][0]["toCheck"][0]["title"], "Vondelpark");
    // The image from a private address was not kept, and said so.
    assert!(r["imagesNotKept"].is_array(), "{done}");
    assert!(done["links"][0]["url"].as_str().unwrap().contains("/page/"));

    // The database sits inside the page.
    let db = uuid_of(&r["databases"][0]["databaseId"]);
    let parent: Option<Uuid> = sqlx::query_scalar("SELECT parent_id FROM blocks WHERE id = $1")
        .bind(db)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(parent, Some(uuid_of(&r["pageId"])));
}

#[tokio::test]
async fn an_agent_goes_on_changing_its_own_work_until_the_person_retouches_it() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "continue").await;
    let first = ok_tool(&app, &me.agent, "start_task", json!({ "request": "Plan" })).await;
    let done = ok_tool(
        &app,
        &me.agent,
        "deposit",
        json!({ "taskId": first["taskId"], "title": "Rome", "markdown": "x",
                "databases": [{ "title": "Étapes", "columns": [{ "name": "Quand", "type": "date" }],
                                "entries": [{ "title": "Colisée", "values": { "Quand": "2027-01-10" } }] }] }),
    )
    .await;
    let db = done["result"]["databases"][0]["databaseId"].clone();
    let read = ok_tool(&app, &me.agent, "read_entries", json!({ "databaseId": db })).await;
    let entry = read["entries"][0]["id"].clone();
    assert!(entry.is_string(), "{read}");
    ok_tool(
        &app,
        &me.agent,
        "finish_task",
        json!({ "taskId": first["taskId"] }),
    )
    .await;

    // Another conversation: its own work, changed at once; more entries too.
    let second = ok_tool(
        &app,
        &me.agent,
        "start_task",
        json!({ "request": "Décale" }),
    )
    .await;
    let moved = ok_tool(
        &app,
        &me.agent,
        "update_entries",
        json!({ "taskId": second["taskId"], "updates": [{ "entryId": entry, "values": { "Quand": "2027-01-11" } }] }),
    )
    .await;
    assert_eq!(moved["status"], "done", "{moved}");
    let added = ok_tool(
        &app,
        &me.agent,
        "create_entries",
        json!({ "taskId": second["taskId"], "databaseId": db, "rows": [
            { "title": "Forum", "values": {} }, { "title": "Panthéon", "values": {} }
        ] }),
    )
    .await;
    assert_eq!(added["status"], "done", "{added}");
    ok_tool(
        &app,
        &me.agent,
        "finish_task",
        json!({ "taskId": second["taskId"] }),
    )
    .await;

    // The person retouches the entry: it is theirs again, a change waits.
    retouched_by_the_person(&pool, &entry).await;
    let third = ok_tool(
        &app,
        &me.agent,
        "start_task",
        json!({ "request": "Re-décale" }),
    )
    .await;
    let asked = ok_tool(
        &app,
        &me.agent,
        "update_entries",
        json!({ "taskId": third["taskId"], "updates": [{ "entryId": entry, "values": { "Quand": "2027-01-12" } }] }),
    )
    .await;
    assert_eq!(asked["status"], "waiting", "{asked}");
}

/// The agent's writes look older than the block's last change: someone's
/// hand came after them. (`blocks.updated_at` is the store's own clock,
/// so the agent's record is moved back instead.)
async fn retouched_by_the_person(pool: &PgPool, id: &Value) {
    sqlx::query(
        "UPDATE assistant_task_changes SET created_at = created_at - interval '1 hour'
         WHERE block_id = $1",
    )
    .bind(uuid_of(id))
    .execute(pool)
    .await
    .unwrap();
}

// calendar-server/enrich-calendar-events — a deposited plan rings.
#[tokio::test]
async fn a_deposited_plan_carries_place_notes_and_alarm_to_the_calendar() {
    use devotion_back::services::caldav_service;
    use devotion_back::services::wording::Language;
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "calendar").await;
    let done = ok_tool(
        &app,
        &me.agent,
        "deposit",
        json!({ "title": "Lisbonne", "markdown": "x", "databases": [{
            "title": "Étapes",
            "columns": [{ "name": "Quand", "type": "date" }, { "name": "Lieu", "type": "text" },
                        { "name": "Lien", "type": "text" }],
            "calendar": { "location": "lieu", "description": "Lien", "alarmMinutes": 30 },
            "entries": [{ "title": "Belém", "values": {
                "Quand": "2027-02-01", "Lieu": "Torre de Belém", "Lien": "https://example.org/belem" } }]
        }] }),
    )
    .await;
    assert!(done["result"].get("problems").is_none(), "{done}");
    let db = uuid_of(&done["result"]["databases"][0]["databaseId"]);
    let collection = devotion_back::db::blocks::get_block(&pool, db)
        .await
        .unwrap();
    let calendar = caldav_service::calendars_of(&collection, Language::Fr)
        .into_iter()
        .next()
        .expect("a calendar for the date column");
    let entries = caldav_service::entries_of(&pool, &calendar).await.unwrap();
    let event = caldav_service::event_of(&calendar, &entries[0]).expect("an event");
    assert!(
        event.ics.contains("LOCATION:Torre de Belém"),
        "{}",
        event.ics
    );
    assert!(
        event.ics.contains("DESCRIPTION:https://example.org/belem"),
        "{}",
        event.ics
    );
    assert!(event.ics.contains("TRIGGER:-PT30M"), "{}", event.ics);
}

// =====================================================================
// intelligence/share-with-agents — Claude sees what was shared with it
// =====================================================================

/// A page `me` makes in Devotion, titled, with nothing shared.
async fn own_page(pool: &PgPool, me: &Person, parent: Option<Uuid>, title: &str) -> Uuid {
    let graph = PermissionGraph::build_from_db(pool).await.unwrap();
    let (page, _) =
        devotion_back::services::block_service::create_page_as(pool, None, parent, me.id, &graph)
            .await
            .unwrap();
    sqlx::query("UPDATE blocks SET properties = properties || jsonb_build_object('title', $2::text) WHERE id = $1")
        .bind(page.id)
        .bind(title)
        .execute(pool)
        .await
        .unwrap();
    page.id
}

/// `me`'s agent subject on `channel`, as the interface gets it.
async fn agent_subject(app: &Router, me: &Person, channel: &str) -> String {
    let (status, body) = rest(app, Method::GET, "/api/agent-access", &me.session, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["data"]["subjects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["channel"] == channel)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string()
}

async fn share(
    app: &Router,
    me: &Person,
    object: Uuid,
    subject_type: &str,
    subject: &str,
    relation: &str,
) -> (StatusCode, Value) {
    rest(
        app,
        Method::POST,
        "/api/permissions",
        &me.session,
        Some(json!({ "objectId": object, "relation": relation,
                     "subjectType": subject_type, "subjectId": subject })),
    )
    .await
}

#[tokio::test]
async fn an_agent_sees_only_what_its_person_shared_with_it() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "share").await;
    let trip = own_page(&pool, &me, None, "Voyages").await;
    let day = own_page(&pool, &me, Some(trip), "Jour 1").await;

    // Nothing shared: the agent finds nothing, though its person can.
    let (is_error, v) = tool(&app, &me.agent, "read_block", json!({ "id": day })).await;
    assert!(is_error, "{v}");
    assert_eq!(v["error"], "not_found");
    let found = ok_tool(&app, &me.agent, "search_titles", json!({ "text": "Jour" })).await;
    assert!(!found.to_string().contains(&day.to_string()), "{found}");

    // Shared as Viewer: it reads the page and what lies below…
    let claude = agent_subject(&app, &me, "local").await;
    let (status, body) = share(&app, &me, trip, "agent", &claude, "viewer").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let viewer_tuple = body["data"]["id"].as_str().unwrap().to_string();
    let read = ok_tool(&app, &me.agent, "read_block", json!({ "id": day })).await;
    assert_eq!(read["title"], "Jour 1", "{read}");
    // …but writes nothing there.
    let (_, v) = tool(
        &app,
        &me.agent,
        "create_page",
        json!({ "title": "Jour 2", "markdown": "x", "parentPageId": trip }),
    )
    .await;
    assert_eq!(v["result"]["error"], "not_found", "{v}");

    // Shared as Editor, it writes there.
    let (status, body) = share(&app, &me, trip, "agent", &claude, "editor").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let editor_tuple = body["data"]["id"].as_str().unwrap().to_string();
    let made = ok_tool(
        &app,
        &me.agent,
        "create_page",
        json!({ "title": "Jour 2", "markdown": "x", "parentPageId": trip }),
    )
    .await;
    assert_eq!(made["status"], "done", "{made}");

    // What is shared shows in the interface's list.
    let (_, access) = rest(&app, Method::GET, "/api/agent-access", &me.session, None).await;
    assert!(
        access["data"]["shared"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["blockId"] == trip.to_string().as_str() && s["channel"] == "local"),
        "{access}"
    );

    // Taken back, the next call finds nothing again.
    for t in [viewer_tuple, editor_tuple] {
        let (status, body) = rest(
            &app,
            Method::DELETE,
            &format!("/api/permissions/{t}"),
            &me.session,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    }
    let (is_error, v) = tool(&app, &me.agent, "read_block", json!({ "id": day })).await;
    assert!(is_error, "{v}");
}

#[tokio::test]
async fn what_an_agent_creates_is_its_own_and_the_mobile_one_starts_empty() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "own").await;
    let made = ok_tool(
        &app,
        &me.agent,
        "create_database",
        json!({ "title": "Lectures", "columns": [{ "name": "Auteur", "type": "text" }] }),
    )
    .await;
    assert_eq!(made["status"], "done", "{made}");
    let db = uuid_of(&made["result"]["databaseId"]);
    // It goes on working in it…
    let rows = ok_tool(
        &app,
        &me.agent,
        "create_entries",
        json!({ "databaseId": db, "rows": [{ "title": "Dune", "values": { "Auteur": "Herbert" } }] }),
    )
    .await;
    assert_eq!(rows["status"], "done", "{rows}");
    let (_, access) = rest(&app, Method::GET, "/api/agent-access", &me.session, None).await;
    let shared = access["data"]["shared"].as_array().unwrap().clone();
    assert!(
        shared
            .iter()
            .any(|s| s["blockId"] == db.to_string().as_str()
                && s["channel"] == "local"
                && s["relation"] == "editor"),
        "{access}"
    );

    // …while the same person's mobile Claude (an OAuth grant) sees none
    // of it: each channel is shared separately.
    let client = format!("client-{}", Uuid::new_v4());
    sqlx::query("INSERT INTO oauth_clients (id, name, redirect_uris) VALUES ($1, 'Claude', ARRAY['https://claude.ai/cb'])")
        .bind(&client)
        .execute(&pool)
        .await
        .unwrap();
    let mobile = me.agent.clone();
    sqlx::query("UPDATE agent_tokens SET oauth_client_id = $2 WHERE user_id = $1")
        .bind(me.id)
        .bind(&client)
        .execute(&pool)
        .await
        .unwrap();
    let (is_error, v) = tool(&app, &mobile, "read_block", json!({ "id": db })).await;
    assert!(is_error, "{v}");
    assert_eq!(v["error"], "not_found");
}

#[tokio::test]
async fn a_person_shares_with_their_own_agent_never_beyond_themselves() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let alice = person(&app, &pool, "alice-share").await;
    let bob = person(&app, &pool, "bob-share").await;
    let notes = own_page(&pool, &alice, None, "Notes").await;

    // Bob, a mere Viewer, may still let his own Claude read it…
    let (status, body) = share(&app, &alice, notes, "user", &bob.id.to_string(), "viewer").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let bobs_claude = agent_subject(&app, &bob, "local").await;
    let (status, body) = share(&app, &bob, notes, "agent", &bobs_claude, "viewer").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let read = ok_tool(&app, &bob.agent, "read_block", json!({ "id": notes })).await;
    assert_eq!(read["title"], "Notes", "{read}");
    // …never further than he goes himself,
    let (status, _) = share(&app, &bob, notes, "agent", &bobs_claude, "editor").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // and an agent never above Editor.
    let alices_claude = agent_subject(&app, &alice, "local").await;
    let (status, _) = share(&app, &alice, notes, "agent", &alices_claude, "admin").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // Someone else's agent is never a target, even for the owner.
    let (status, _) = share(&app, &alice, notes, "agent", &bobs_claude, "editor").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_protected_value_never_reaches_an_agent_not_even_its_preview() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "secret").await;
    let db = ok_tool(
        &app,
        &me.agent,
        "create_database",
        json!({ "title": "Comptes", "columns": [{ "name": "IBAN", "type": "text" }] }),
    )
    .await["result"]["databaseId"]
        .clone();
    ok_tool(
        &app,
        &me.agent,
        "create_entries",
        json!({ "databaseId": db, "rows": [{ "title": "Banque", "values": { "IBAN": "FR76 0000" } }] }),
    )
    .await;
    // The person protects the cell (as the device would: an envelope
    // with a clear preview).
    let envelope = json!({ "v": 1, "level": "secret", "alg": "A256GCM", "kv": 1,
                           "iv": "AAECAwQFBgcICQoL", "ct": "c2VjcmV0", "preview": "…0099" });
    let protected = sqlx::query(
        "UPDATE blocks SET properties = jsonb_set(properties, '{values}',
           (SELECT jsonb_object_agg(k, $2::jsonb) FROM jsonb_object_keys(properties->'values') k))
         WHERE parent_id = $1 AND properties ? 'values'",
    )
    .bind(uuid_of(&db))
    .bind(&envelope)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(protected.rows_affected(), 1, "the cell was protected");
    let read = ok_tool(&app, &me.agent, "read_entries", json!({ "databaseId": db })).await;
    let text = read.to_string();
    assert!(text.contains("Banque"), "{read}");
    assert!(!text.contains("0099"), "the preview leaked: {read}");
    assert!(!text.contains("c2VjcmV0"), "the ciphertext leaked: {read}");
}

// =====================================================================
// intelligence/show-agent-activity — what an agent read, did, waits for
// =====================================================================

async fn token_id(app: &Router, me: &Person) -> String {
    let (_, listed) = rest(app, Method::GET, "/api/agent-tokens", &me.session, None).await;
    listed["data"][0]["id"].as_str().unwrap().to_string()
}

async fn activity(app: &Router, me: &Person, token: &str) -> Value {
    let (status, body) = rest(
        app,
        Method::GET,
        &format!("/api/agent-tokens/{token}/activity"),
        &me.session,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["data"].clone()
}

#[tokio::test]
async fn the_activity_panel_shows_reads_and_changes_one_undoable_at_a_time() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "activity").await;
    let token = token_id(&app, &me).await;
    let notes = own_page(&pool, &me, None, "Notes de voyage").await;
    let claude = agent_subject(&app, &me, "local").await;
    share(&app, &me, notes, "agent", &claude, "viewer").await;

    ok_tool(&app, &me.agent, "read_block", json!({ "id": notes })).await;
    let page = ok_tool(
        &app,
        &me.agent,
        "create_page",
        json!({ "title": "Programme", "markdown": "Lundi : musée" }),
    )
    .await;
    let made = ok_tool(
        &app,
        &me.agent,
        "create_database",
        json!({ "title": "Étapes", "columns": [] }),
    )
    .await;
    let page_id = page["result"]["pageId"].as_str().unwrap().to_string();
    let db = made["result"]["databaseId"].as_str().unwrap().to_string();

    let a = activity(&app, &me, &token).await;
    assert_eq!(a["agent"]["name"], "Claude Code", "{a}");
    assert_eq!(a["counts"]["reads"], 1, "the page it read: {a}");
    assert_eq!(a["reads"][0]["block"]["title"], "Notes de voyage", "{a}");
    assert_eq!(a["counts"]["done"], 2, "{a}");
    let task = &a["tasks"][0];
    let kinds: Vec<&str> = task["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["kind"].as_str().unwrap())
        .collect();
    assert!(
        kinds.contains(&"created_page") && kinds.contains(&"created_database"),
        "{a}"
    );

    // The mark on what it made.
    let (status, touch) = rest(
        &app,
        Method::GET,
        &format!("/api/agent-touch/{db}"),
        &me.session,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{touch}");
    assert_eq!(touch["data"]["kind"], "created", "{touch}");
    assert_eq!(touch["data"]["tokenId"], token.as_str());
    let (_, touch) = rest(
        &app,
        Method::GET,
        &format!("/api/agent-touch/{notes}"),
        &me.session,
        None,
    )
    .await;
    assert!(touch["data"].is_null(), "only read, not touched: {touch}");

    // One line undone: the page goes, the database stays.
    let op = task["changes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "created_page")
        .unwrap()["opKey"]
        .as_str()
        .unwrap()
        .to_string();
    let task_id = task["id"].as_str().unwrap();
    let (status, out) = rest(
        &app,
        Method::POST,
        &format!("/api/assistant/tasks/{task_id}/undo-change"),
        &me.session,
        Some(json!({ "opKey": op })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{out}");
    assert_eq!(out["data"]["undone"], true, "{out}");
    let alive = |id: &str| {
        let pool = pool.clone();
        let id = Uuid::parse_str(id).unwrap();
        async move {
            sqlx::query_scalar::<_, bool>("SELECT alive FROM blocks WHERE id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    assert!(!alive(&page_id).await, "the page went to the trash");
    assert!(alive(&db).await, "the database stayed");
    let (status, _) = rest(
        &app,
        Method::POST,
        &format!("/api/assistant/tasks/{task_id}/undo-change"),
        &me.session,
        Some(json!({ "opKey": op })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "not twice");
    let a = activity(&app, &me, &token).await;
    assert_eq!(a["counts"]["done"], 1, "{a}");

    // Someone else never sees this agent's activity.
    let other = person(&app, &pool, "nosy").await;
    let (status, _) = rest(
        &app,
        Method::GET,
        &format!("/api/agent-tokens/{token}/activity"),
        &other.session,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_call_from_a_new_address_raises_an_alert() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "alert").await;
    let token = token_id(&app, &me).await;
    let token_uuid = Uuid::parse_str(&token).unwrap();
    for (from, ago) in [("100.100.1.2", "5 days"), ("203.0.113.9", "1 hour")] {
        sqlx::query(
            "INSERT INTO audit_events (occurred_at, event, actor_type, actor_id, object_id, details)
             VALUES (now() - $4::interval, 'agent_called', 'user', $1, $2,
                     jsonb_build_object('tool', 'search', 'from', $3::text))",
        )
        .bind(me.id)
        .bind(token_uuid)
        .bind(from)
        .bind(ago)
        .execute(&pool)
        .await
        .unwrap();
    }
    let a = activity(&app, &me, &token).await;
    let alerts = a["alerts"].as_array().unwrap();
    assert_eq!(alerts.len(), 1, "{a}");
    assert_eq!(alerts[0]["kind"], "newAddress");
    assert_eq!(alerts[0]["address"], "203.0.113.9");
}

// =====================================================================
// intelligence/attach-files-from-agents — an agent sends a file it has
// =====================================================================

/// The smallest bytes `infer` recognises as a PNG.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0";

/// PUT `bytes` at the address `request_upload` answered, with no
/// identity at all.
async fn put_upload(app: &Router, asked: &Value, bytes: &[u8]) -> (StatusCode, Value) {
    let url = asked["url"].as_str().expect("an address");
    let path = url.strip_prefix("http://localhost").expect("our origin");
    let req = Request::builder()
        .method(Method::PUT)
        .uri(path)
        .body(Body::from(bytes.to_vec()))
        .unwrap();
    send(app, req).await
}

async fn sent(app: &Router, me: &Person, name: &str, bytes: &[u8]) -> Value {
    let asked = ok_tool(app, &me.agent, "request_upload", json!({ "name": name })).await;
    let (status, body) = put_upload(app, &asked, bytes).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    asked["uploadId"].clone()
}

async fn body_types(pool: &PgPool, page: &Value) -> Vec<String> {
    let row = devotion_back::db::blocks::get_block(pool, uuid_of(page))
        .await
        .unwrap();
    row.properties["content"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["type"].as_str().unwrap_or("p").to_string())
        .collect()
}

#[tokio::test]
async fn a_file_sent_once_goes_under_its_heading_and_undo_takes_it_back() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "files").await;
    let page = ok_tool(
        &app,
        &me.agent,
        "create_page",
        json!({ "title": "Serveur", "markdown": "Intro\n\n## Schéma\n\nTexte\n\n## Suite\n\nFin" }),
    )
    .await;
    let page_id = page["result"]["pageId"].clone();
    let before = body_types(&pool, &page_id).await;

    let png = sent(&app, &me, "/home/x/schema.png", PNG).await;
    let doc = sent(&app, &me, "notes.md", b"# Notes").await;
    let pdf = sent(&app, &me, "plan.pdf", b"%PDF-1.7\n").await;
    let v = ok_tool(
        &app,
        &me.agent,
        "add_files",
        json!({ "files": [
            { "pageId": page_id, "uploadId": png, "underHeading": "schéma", "caption": "Le serveur" },
            { "pageId": page_id, "uploadId": doc, "underHeading": "Schéma" },
            { "pageId": page_id, "uploadId": pdf },
        ] }),
    )
    .await;
    assert_eq!(v["status"], "done", "{v}");
    assert_eq!(v["result"]["files"][0]["name"], "schema.png", "{v}");
    let row = devotion_back::db::blocks::get_block(&pool, uuid_of(&page_id))
        .await
        .unwrap();
    let body = row.properties["content"].as_array().unwrap();
    let at = body
        .iter()
        .position(|n| n["type"] == "h2")
        .expect("the heading");
    assert_eq!(body[at + 1]["type"], "img", "{body:?}");
    assert_eq!(body[at + 1]["caption"][0]["text"], "Le serveur");
    assert_eq!(body[at + 2]["type"], "file", "{body:?}");
    assert_eq!(body[at + 2]["name"], "notes.md");
    assert_eq!(body.last().unwrap()["name"], "plan.pdf");
    assert_eq!(body.len(), before.len() + 3);

    // Taken back: the files leave, the text stays.
    let task = v["taskId"].as_str().unwrap();
    let changes: Vec<String> = sqlx::query_scalar(
        "SELECT op_key FROM assistant_task_changes WHERE task_id = $1 AND kind = 'added_file'",
    )
    .bind(uuid_of(&v["taskId"]))
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(changes.len(), 3);
    for op in changes {
        let (status, out) = rest(
            &app,
            Method::POST,
            &format!("/api/assistant/tasks/{task}/undo-change"),
            &me.session,
            Some(json!({ "opKey": op })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{out}");
    }
    assert_eq!(body_types(&pool, &page_id).await, before);
}

#[tokio::test]
async fn an_upload_address_takes_one_accepted_file_then_nothing() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "upload").await;
    let asked = ok_tool(
        &app,
        &me.agent,
        "request_upload",
        json!({ "name": "a.png" }),
    )
    .await;
    // Refused by its type: the address still serves for the right file.
    let (status, body) = put_upload(&app, &asked, b"<html><script>1</script></html>").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (status, _) = put_upload(&app, &asked, PNG).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _) = put_upload(&app, &asked, PNG).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "used once");

    // The token is stored hashed only.
    let raw = asked["url"].as_str().unwrap().rsplit('/').next().unwrap();
    let clear: i64 = sqlx::query_scalar("SELECT count(*) FROM agent_uploads WHERE token_hash = $1")
        .bind(raw)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(clear, 0);

    // Expired, or its agent revoked: gone.
    let late = ok_tool(
        &app,
        &me.agent,
        "request_upload",
        json!({ "name": "b.png" }),
    )
    .await;
    sqlx::query("UPDATE agent_uploads SET expires_at = now() - interval '1 minute' WHERE id = $1")
        .bind(uuid_of(&late["uploadId"]))
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(put_upload(&app, &late, PNG).await.0, StatusCode::NOT_FOUND);
    let last = ok_tool(
        &app,
        &me.agent,
        "request_upload",
        json!({ "name": "c.png" }),
    )
    .await;
    let token = token_id(&app, &me).await;
    let (status, _) = rest(
        &app,
        Method::DELETE,
        &format!("/api/agent-tokens/{token}"),
        &me.session,
        None,
    )
    .await;
    assert!(status.is_success());
    assert_eq!(put_upload(&app, &last, PNG).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_file_waits_for_the_person_on_their_page_and_never_crosses_people() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "filesmine").await;
    let other = person(&app, &pool, "filesother").await;
    let page = ok_tool(
        &app,
        &me.agent,
        "create_page",
        json!({ "title": "Carnet", "markdown": "Texte" }),
    )
    .await;
    let page_id = page["result"]["pageId"].clone();
    let task_id = page["taskId"].as_str().unwrap().to_string();
    let mine = sent(&app, &me, "a.png", PNG).await;

    // Someone else's upload, a raw file id, someone else's page: nothing.
    let theirs = sent(&app, &other, "b.png", PNG).await;
    let raw_file: Uuid = sqlx::query_scalar("SELECT file_id FROM agent_uploads WHERE id = $1")
        .bind(uuid_of(&theirs))
        .fetch_one(&pool)
        .await
        .unwrap();
    for id in [theirs, json!(raw_file)] {
        let v = ok_tool(
            &app,
            &me.agent,
            "add_files",
            json!({ "files": [{ "pageId": page_id, "uploadId": id }] }),
        )
        .await;
        assert_eq!(v["result"]["files"][0]["error"], "upload_not_found", "{v}");
    }
    let (_, v) = tool(
        &app,
        &other.agent,
        "add_files",
        json!({ "files": [{ "pageId": page_id, "url": "https://example.com/a.png" }] }),
    )
    .await;
    assert_eq!(v["result"]["error"], "not_found", "{v}");

    // A private address is never fetched, a missing heading is said.
    let v = ok_tool(
        &app,
        &me.agent,
        "add_files",
        json!({ "files": [{ "pageId": page_id, "url": "http://127.0.0.1/a.pdf" }] }),
    )
    .await;
    let err = v["result"]["files"][0]["error"].as_str().unwrap();
    assert!(err.contains("private") && !err.contains("127.0.0.1"), "{v}");
    let (_, v) = tool(
        &app,
        &me.agent,
        "add_files",
        json!({ "files": [{ "pageId": page_id, "uploadId": mine, "underHeading": "Nope" }] }),
    )
    .await;
    assert_eq!(v["result"]["error"], "invalid_arguments", "{v}");

    // The person wrote in it since, in a task of its own: approval first.
    ok_tool(&app, &me.agent, "finish_task", json!({ "taskId": task_id })).await;
    retouched_by_the_person(&pool, &page_id).await;
    let before = body_types(&pool, &page_id).await;
    let asked = ok_tool(
        &app,
        &me.agent,
        "add_files",
        json!({ "files": [{ "pageId": page_id, "uploadId": mine }] }),
    )
    .await;
    assert_eq!(asked["status"], "waiting", "{asked}");
    assert_eq!(body_types(&pool, &page_id).await, before);
    let task = asked["taskId"].as_str().unwrap();
    let (_, view) = rest(
        &app,
        Method::GET,
        &format!("/api/assistant/tasks/{task}"),
        &me.session,
        None,
    )
    .await;
    let pending = &view["data"]["pending"];
    assert_eq!(
        pending["items"][0]["changes"][0]["column"], "a.png",
        "{view}"
    );
    let (status, body) = rest(
        &app,
        Method::POST,
        &format!("/api/assistant/tasks/{task}/decide"),
        &me.session,
        Some(json!({ "callId": pending["callId"], "answer": "approve" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body_types(&pool, &page_id).await.len(), before.len() + 1);
}

#[tokio::test]
async fn an_uploaded_image_can_be_a_cover_a_document_cannot() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "cover").await;
    let page = ok_tool(
        &app,
        &me.agent,
        "create_page",
        json!({ "title": "x", "markdown": "y" }),
    )
    .await;
    let page_id = page["result"]["pageId"].clone();
    let png = sent(&app, &me, "a.png", PNG).await;
    let txt = sent(&app, &me, "a.txt", b"bonjour").await;
    let v = ok_tool(
        &app,
        &me.agent,
        "add_images",
        json!({ "images": [
            { "blockId": page_id, "uploadId": txt },
            { "blockId": page_id, "uploadId": png },
        ] }),
    )
    .await;
    assert_eq!(v["result"]["images"][0]["error"], "not an image", "{v}");
    assert_eq!(v["result"]["images"][1]["status"], "done", "{v}");
}

/// The person closes or reloads the page while a slow server writes what
/// they approved: the request is dropped, the work is not.
#[tokio::test]
async fn an_approval_finishes_when_the_person_leaves_meanwhile() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "leaves").await;
    let page = ok_tool(
        &app,
        &me.agent,
        "create_page",
        json!({ "title": "Carnet", "markdown": "Texte" }),
    )
    .await;
    let page_id = page["result"]["pageId"].clone();
    ok_tool(
        &app,
        &me.agent,
        "finish_task",
        json!({ "taskId": page["taskId"] }),
    )
    .await;
    retouched_by_the_person(&pool, &page_id).await;
    let before = body_types(&pool, &page_id).await;
    let png = sent(&app, &me, "a.png", PNG).await;
    let asked = ok_tool(
        &app,
        &me.agent,
        "add_files",
        json!({ "files": [{ "pageId": page_id, "uploadId": png }] }),
    )
    .await;
    assert_eq!(asked["status"], "waiting", "{asked}");
    let uri = format!(
        "/api/assistant/tasks/{}/decide",
        asked["taskId"].as_str().unwrap()
    );

    // The page's row is held: the write waits, and the person leaves.
    let mut slow = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM blocks WHERE id = $1 FOR UPDATE")
        .bind(uuid_of(&page_id))
        .execute(&mut *slow)
        .await
        .unwrap();
    let left = tokio::time::timeout(
        std::time::Duration::from_millis(700),
        rest(
            &app,
            Method::POST,
            &uri,
            &me.session,
            Some(json!({ "callId": asked["callId"], "answer": "approve" })),
        ),
    )
    .await;
    assert!(left.is_err(), "answered before the page was free: {left:?}");
    slow.rollback().await.unwrap();

    let mut status = Value::Null;
    for _ in 0..50 {
        status = ok_tool(
            &app,
            &me.agent,
            "task_status",
            json!({ "taskId": asked["taskId"] }),
        )
        .await;
        if status["calls"][0]["status"] == "done" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(status["calls"][0]["status"], "done", "{status}");
    assert_eq!(body_types(&pool, &page_id).await.len(), before.len() + 1);
}

// =====================================================================
// dashboards/dashboards-from-agents
// =====================================================================

const PANELS: [&str; 8] = [
    "services",
    "minecraft",
    "jellyfin",
    "netbird",
    "downloads",
    "music",
    "deploys",
    "server",
];

fn live(panel: &str) -> Value {
    json!({ "type": "live", "config": { "panel": panel } })
}

/// No widget leaves the 12 × 12 grid nor covers another.
fn assert_tidy(widgets: &Value) {
    let boxes: Vec<[u64; 4]> = widgets
        .as_array()
        .unwrap()
        .iter()
        .map(|w| {
            let n = |k: &str| w[k].as_u64().unwrap();
            [n("x"), n("y"), n("x") + 3 * n("w"), n("y") + n("h")]
        })
        .collect();
    for (i, a) in boxes.iter().enumerate() {
        assert!(a[2] <= 12 && a[3] <= 12, "{widgets}");
        for b in &boxes[..i] {
            let apart = a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1];
            assert!(apart, "{widgets}");
        }
    }
}

async fn dashboards_of(pool: &PgPool, me: &Person) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM blocks WHERE type = 'dashboard' AND created_by = $1 AND alive",
    )
    .bind(me.id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn approve(app: &Router, me: &Person, task: &Value) {
    let uri = format!("/api/assistant/tasks/{}", task.as_str().unwrap());
    let (_, view) = rest(app, Method::GET, &uri, &me.session, None).await;
    let (status, body) = rest(
        app,
        Method::POST,
        &format!("{uri}/decide"),
        &me.session,
        Some(json!({ "callId": view["data"]["pending"]["callId"], "answer": "approve" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

async fn undo_all(app: &Router, me: &Person, task: &Value) -> Value {
    ok_tool(app, &me.agent, "finish_task", json!({ "taskId": task })).await;
    let uri = format!("/api/assistant/tasks/{}/undo", task.as_str().unwrap());
    let (status, body) = rest(app, Method::POST, &uri, &me.session, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["data"]["undoReport"].clone()
}

#[tokio::test]
async fn an_agent_makes_a_dashboard_then_goes_on_changing_it() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "dash").await;
    let title = format!("Serveur {}", Uuid::new_v4());
    let made = ok_tool(
        &app,
        &me.agent,
        "create_dashboard",
        json!({ "title": title, "widgets": PANELS.map(|p| {
            let mut widget = live(p);
            (widget["w"], widget["h"]) = (json!(2), json!(3));
            widget
        }) }),
    )
    .await;
    assert_eq!(made["status"], "done", "{made}");
    let id = made["result"]["dashboardId"].clone();
    let url = made["links"][0]["url"].as_str().unwrap();
    assert!(
        url.ends_with(&format!("/dashboard/{}", id.as_str().unwrap())),
        "{url}"
    );
    assert_eq!(made["result"]["widgets"].as_array().unwrap().len(), 8);
    assert_tidy(&made["result"]["widgets"]);

    // Another conversation finds it by its title and reads its widgets.
    ok_tool(
        &app,
        &me.agent,
        "finish_task",
        json!({ "taskId": made["taskId"] }),
    )
    .await;
    let found = ok_tool(&app, &me.agent, "search_titles", json!({ "text": title })).await;
    assert_eq!(found["results"][0]["id"], id, "{found}");
    assert_eq!(found["results"][0]["kind"], "dashboard");
    let read = ok_tool(&app, &me.agent, "read_block", json!({ "id": id })).await;
    assert_eq!(read["widgets"], made["result"]["widgets"], "{read}");
    let widget = |i: usize| read["widgets"][i]["widget"].clone();

    // The grid is full: a ninth is refused, and so is a pile.
    for bad in [
        json!({ "add": [live("server")] }),
        json!({ "change": [{ "widget": widget(0), "x": 6 }] }),
        json!({ "title": "x", "change": [{ "widget": widget(0), "config": { "panel": "nope" } }] }),
        json!({ "remove": [widget(0), Uuid::new_v4()] }),
        json!({}),
    ] {
        let mut args = bad.clone();
        args["dashboardId"] = id.clone();
        let (is_error, v) = tool(&app, &me.agent, "update_dashboard", args).await;
        assert!(is_error, "{bad}: {v}");
        assert!(v["result"]["detail"].is_string(), "{bad}: {v}");
    }
    let same = ok_tool(&app, &me.agent, "read_block", json!({ "id": id })).await;
    assert_eq!(same, read, "a refused call changes nothing");

    // Its own work: changed at once, all in one call, twice in a row.
    let changed = ok_tool(
        &app,
        &me.agent,
        "update_dashboard",
        json!({
            "dashboardId": id, "title": "En direct",
            "remove": [widget(0)],
            "change": [
                { "widget": widget(1), "x": 0, "y": 0 },
                { "widget": widget(2), "config": { "panel": "services" } }
            ],
            "add": [{ "type": "text", "config": { "markdown": "Note" } }]
        }),
    )
    .await;
    assert_eq!(changed["status"], "done", "{changed}");
    let read = ok_tool(&app, &me.agent, "read_block", json!({ "id": id })).await;
    assert_eq!(read["title"], "En direct");
    assert_eq!(read["widgets"].as_array().unwrap().len(), 8);
    assert_eq!(read["widgets"][0]["x"], 0);
    assert_eq!(read["widgets"][1]["config"]["panel"], "services");
    assert_eq!(read["widgets"][7]["config"]["markdown"], "Note");
    assert_tidy(&read["widgets"]);
    let again = ok_tool(
        &app,
        &me.agent,
        "update_dashboard",
        json!({ "dashboardId": id, "title": "Encore" }),
    )
    .await;
    assert_eq!(again["status"], "done", "{again}");

    // Undo puts the previous title and widgets back.
    let report = undo_all(&app, &me, &again["taskId"]).await;
    assert_eq!(report["undone"], 2, "{report}");
    let read = ok_tool(&app, &me.agent, "read_block", json!({ "id": id })).await;
    assert_eq!(read, same);
}

#[tokio::test]
async fn one_bad_widget_and_no_dashboard_is_made() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "dashbad").await;
    let other = person(&app, &pool, "dashother").await;
    let theirs = ok_tool(
        &app,
        &other.agent,
        "create_database",
        json!({ "title": "Secret", "columns": [] }),
    )
    .await["result"]["databaseId"]
        .clone();
    for bad in [
        live("nope"),
        json!({ "type": "list" }),
        json!({ "type": "text", "config": { "markdown": "x" }, "x": 11, "y": 0 }),
        json!({ "type": "text", "config": { "markdown": "x" }, "x": 1 }),
        json!({ "type": "list", "databaseId": theirs }),
        json!({ "type": "nope" }),
    ] {
        let (is_error, v) = tool(
            &app,
            &me.agent,
            "create_dashboard",
            json!({ "title": "T", "widgets": [live("services"), bad] }),
        )
        .await;
        assert!(is_error, "{bad}: {v}");
        assert!(!v.to_string().contains("Secret"), "{v}");
    }
    assert_eq!(dashboards_of(&pool, &me).await, 0);
    let recorded: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM assistant_task_changes c
         JOIN assistant_tasks t ON t.id = c.task_id WHERE t.user_id = $1",
    )
    .bind(me.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(recorded, 0);
}

#[tokio::test]
async fn the_persons_dashboard_waits_for_them_and_undo_keeps_their_edits() {
    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "dashmine").await;
    let graph = PermissionGraph::build_from_db(&pool).await.unwrap();
    let mine = devotion_back::services::block_service::create_dashboard(&pool, me.id, &graph)
        .await
        .unwrap()
        .id;
    let add = json!({ "dashboardId": mine, "add": [live("services")] });

    // Not shared, then shared to read only: as if it did not exist.
    let claude = agent_subject(&app, &me, "local").await;
    let (_, v) = tool(&app, &me.agent, "update_dashboard", add.clone()).await;
    assert_eq!(v["result"]["error"], "not_found", "{v}");
    share(&app, &me, mine, "agent", &claude, "viewer").await;
    let (_, v) = tool(&app, &me.agent, "update_dashboard", add.clone()).await;
    assert_eq!(v["result"]["error"], "not_found", "{v}");

    let (status, body) = share(&app, &me, mine, "agent", &claude, "editor").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let asked = ok_tool(&app, &me.agent, "update_dashboard", add).await;
    assert_eq!(asked["status"], "waiting", "{asked}");
    let read = ok_tool(&app, &me.agent, "read_block", json!({ "id": mine })).await;
    assert_eq!(read["widgets"], json!([]), "nothing before the answer");
    approve(&app, &me, &asked["taskId"]).await;
    let read = ok_tool(&app, &me.agent, "read_block", json!({ "id": mine })).await;
    assert_eq!(read["widgets"][0]["config"]["panel"], "services", "{read}");

    // The person renames it: undo leaves it all as they made it.
    devotion_back::services::block_service::update_block_properties(
        &pool,
        mine,
        json!({ "title": "À moi" }),
        me.id,
    )
    .await
    .unwrap();
    let report = undo_all(&app, &me, &asked["taskId"]).await;
    assert_eq!(report["kept"][0]["reason"], "edited", "{report}");
    let after = ok_tool(&app, &me.agent, "read_block", json!({ "id": mine })).await;
    assert_eq!(after["title"], "À moi");
    assert_eq!(after["widgets"], read["widgets"]);
}

#[tokio::test]
async fn a_database_not_shared_with_the_agent_stays_unnamed_even_after_approval() {
    use devotion_back::services::{block_service, widget_service};
    use devotion_shared::models::widget::WidgetType;

    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "dashsecret").await;
    let graph = PermissionGraph::build_from_db(&pool).await.unwrap();
    let mine = block_service::create_dashboard(&pool, me.id, &graph)
        .await
        .unwrap()
        .id;
    let secret: Uuid = sqlx::query_scalar(
        "INSERT INTO blocks (type, properties, created_by)
         VALUES ('collection', '{\"title\": \"Salaires\", \"schema\": []}', $1) RETURNING id",
    )
    .bind(me.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    widget_service::add_widget(&pool, mine, WidgetType::List, Some(secret), None, None)
        .await
        .unwrap();
    let claude = agent_subject(&app, &me, "local").await;
    share(&app, &me, mine, "agent", &claude, "editor").await;

    let read = ok_tool(&app, &me.agent, "read_block", json!({ "id": mine })).await;
    assert_eq!(read["widgets"][0]["notShared"], true, "{read}");
    let widget = read["widgets"][0]["widget"].clone();
    // It can be moved; its settings cannot be touched blind.
    let (_, v) = tool(
        &app,
        &me.agent,
        "update_dashboard",
        json!({ "dashboardId": mine, "change": [{ "widget": widget, "config": {} }] }),
    )
    .await;
    assert_eq!(v["result"]["error"], "not_found", "{v}");
    let asked = ok_tool(
        &app,
        &me.agent,
        "update_dashboard",
        json!({ "dashboardId": mine, "change": [{ "widget": widget, "x": 6 }], "add": [live("server")] }),
    )
    .await;
    assert_eq!(asked["status"], "waiting", "{asked}");
    approve(&app, &me, &asked["taskId"]).await;

    let status = ok_tool(
        &app,
        &me.agent,
        "task_status",
        json!({ "taskId": asked["taskId"] }),
    )
    .await;
    let read = ok_tool(&app, &me.agent, "read_block", json!({ "id": mine })).await;
    assert_eq!(read["widgets"][0]["x"], 6, "{read}");
    for told in [&read, &status, &asked] {
        let told = told.to_string();
        assert!(!told.contains("Salaires"), "{told}");
        assert!(!told.contains(&secret.to_string()), "{told}");
    }
}

#[tokio::test]
async fn a_dashboard_call_replayed_makes_nothing_twice() {
    use devotion_back::services::assistant::actions::{self, Ctx, Outcome};
    use devotion_back::services::auth::{CallerIdentity, DeviceLevel, SubjectType};
    use devotion_back::services::compute_service::Viewer;
    use devotion_back::services::llm::types::ToolCall;

    let Some(pool) = connect_pool("mcp").await else {
        return;
    };
    let app = app(pool.clone());
    let me = person(&app, &pool, "dashreplay").await;
    let task = ok_tool(&app, &me.agent, "start_task", json!({ "request": "x" })).await;
    let graph = PermissionGraph::build_from_db(&pool).await.unwrap();
    let caller = CallerIdentity {
        subject_id: me.id,
        subject_type: SubjectType::User,
        device_id: None,
        device_level: DeviceLevel::Trusted,
        allowed_databases: None,
        allowed_dashboards: None,
        allowed_actions: None,
        scoped_blocks: None,
        expires_at: None,
        agent: None,
    };
    let viewer = Viewer::new(std::sync::Arc::new(graph), caller);
    let ctx = Ctx {
        pool: &pool,
        viewer: &viewer,
        user_id: me.id,
        task_id: uuid_of(&task["taskId"]),
        model_id: "test",
    };
    let run = async |id: &str, name: &str, arguments: Value| {
        let call = ToolCall {
            id: id.into(),
            name: name.into(),
            arguments,
        };
        match actions::run(&ctx, &call, false).await {
            Outcome::Done { result, .. } => serde_json::from_str::<Value>(&result).unwrap(),
            Outcome::Ask(_) => panic!("asked"),
        }
    };
    let create = json!({ "title": "T", "widgets": [live("services")] });
    let made = run("c1", "create_dashboard", create.clone()).await;
    assert_eq!(run("c1", "create_dashboard", create).await, made);
    assert_eq!(dashboards_of(&pool, &me).await, 1);
    let add = json!({ "dashboardId": made["dashboardId"], "add": [live("server")] });
    let grown = run("c2", "update_dashboard", add.clone()).await;
    assert_eq!(run("c2", "update_dashboard", add).await, grown);
    let widgets: i32 = sqlx::query_scalar(
        "SELECT jsonb_array_length(properties->'layout') FROM blocks WHERE id = $1",
    )
    .bind(uuid_of(&made["dashboardId"]))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(widgets, 2);

    // Undone whole, the dashboard goes too.
    let report = undo_all(&app, &me, &task["taskId"]).await;
    assert_eq!(report["undone"], 2, "{report}");
    assert_eq!(dashboards_of(&pool, &me).await, 0);
}
