//! platform/work-offline — the server half: idempotent creates, per-cell
//! `base` with last-writer-wins and `superseded`, the delta and
//! reconcile reads, and the per-database offline policy. Through the
//! real middleware, handlers and permission graph, as a signed-in person
//! and as a restricted device.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::routing::{get, post, put};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::sync::broadcast;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{connect_pool, create_user, session};

use devotion_back::api::graphql::{DevotionSchema, build_schema};
use devotion_back::api::rest;
use devotion_back::events::BlockChangeEvent;
use devotion_back::services::auth::{AuthState, CallerIdentity};
use devotion_back::services::permission_service::PermissionGraph;

const KEY: &[u8] = &[9u8; 32];
const IV: &str = "AAECAwQFBgcICQoL";

struct Env {
    pool: PgPool,
    app: Router,
}

async fn graphql_handler(
    schema: axum::Extension<DevotionSchema>,
    axum::Extension(caller): axum::Extension<CallerIdentity>,
    req: async_graphql_axum::GraphQLRequest,
) -> async_graphql_axum::GraphQLResponse {
    schema.execute(req.into_inner().data(caller)).await.into()
}

async fn setup() -> Option<Env> {
    let pool = connect_pool("offline").await?;
    let graph = Arc::new(PermissionGraph::empty());
    let (events, _) = broadcast::channel::<BlockChangeEvent>(64);
    let schema = build_schema(pool.clone(), events, graph.clone());
    let app = Router::new()
        .route("/api/devices", post(rest::devices::create))
        .route("/api/devices/pair", post(rest::devices::pair))
        .route("/api/blocks/pages", post(rest::blocks::create_page))
        .route(
            "/api/blocks/collections",
            post(rest::collections::create_database),
        )
        .route(
            "/api/blocks/{id}",
            get(rest::blocks::get_block)
                .patch(rest::blocks::update_block)
                .delete(rest::blocks::delete_block),
        )
        .route(
            "/api/blocks/{id}/properties",
            post(rest::collections::add_property),
        )
        .route(
            "/api/blocks/{id}/property-protection",
            put(rest::collections::set_property_protection),
        )
        .route(
            "/api/blocks/{id}/offline",
            put(rest::collections::set_offline_policy),
        )
        .route(
            "/api/blocks/{id}/views",
            post(rest::collections::create_view),
        )
        .route(
            "/api/blocks/{id}/view",
            axum::routing::delete(rest::collections::delete_view),
        )
        .route(
            "/api/blocks/{id}/entries",
            post(rest::collections::create_entry),
        )
        .route(
            "/api/blocks/{id}/values",
            axum::routing::patch(rest::collections::update_entry_values),
        )
        .route("/api/graphql", post(graphql_handler))
        .with_state(pool.clone())
        .layer(axum::Extension(schema))
        .layer(axum::middleware::from_fn(
            devotion_back::middleware::auth::caller_identity_middleware,
        ))
        .layer(axum::Extension(AuthState {
            pool: pool.clone(),
            hmac_key: KEY.to_vec(),
        }))
        .layer(axum::Extension(
            devotion_back::services::throttle_service::SignInThrottle::default(),
        ))
        .layer(axum::Extension(graph))
        // Lowering a column's protection takes a passkey gesture: the
        // route needs the relying party even when nothing lowers here.
        .layer(axum::Extension(
            devotion_back::services::passkey_service::PasskeyState::disabled(),
        ))
        .layer(axum::Extension(rest::share_tokens::FrontendOrigin(
            "http://app.test".into(),
        )));
    Some(Env { pool, app })
}

async fn sign_in(pool: &PgPool) -> String {
    let email = format!("offline-{}@example.test", Uuid::new_v4());
    let id = create_user(pool, &email, false).await;
    session(pool, KEY, id).await.access_token
}

#[derive(Clone, Copy)]
enum As<'a> {
    User(&'a str),
    Device(&'a str),
    Nobody,
}

async fn call_raw(
    env: &Env,
    who: As<'_>,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value, Option<String>) {
    let mut req = Request::builder().method(method).uri(uri);
    match who {
        As::User(token) => req = req.header(header::AUTHORIZATION, format!("Bearer {token}")),
        As::Device(cookie) => {
            req = req
                .header(header::COOKIE, format!("devotion_device={cookie}"))
                .header("x-device", "1")
        }
        As::Nobody => {}
    }
    let req = match body {
        Some(b) => req
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(b.to_string()))
            .unwrap(),
        None => req.body(Body::empty()).unwrap(),
    };
    let res = env.app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let set_cookie = res
        .headers()
        .get(header::SET_COOKIE)
        .map(|v| v.to_str().unwrap().to_string());
    let bytes = axum::body::to_bytes(res.into_body(), common::MAX_TEST_BODY)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        set_cookie,
    )
}

async fn call(
    env: &Env,
    who: As<'_>,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let (s, v, _) = call_raw(env, who, method, uri, body).await;
    (s, v)
}

async fn gql(env: &Env, who: As<'_>, query: &str, variables: Value) -> Value {
    let (s, v) = call(
        env,
        who,
        "POST",
        "/api/graphql",
        Some(json!({ "query": query, "variables": variables })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v
}

fn id_of(v: &Value) -> Uuid {
    v["data"]["id"].as_str().unwrap().parse().unwrap()
}

async fn database(env: &Env, token: &str, columns: &[(&str, &str)]) -> Uuid {
    let (s, db) = call(
        env,
        As::User(token),
        "POST",
        "/api/blocks/collections",
        Some(json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{db}");
    let db = id_of(&db);
    for (name, ty) in columns {
        let (s, v) = call(
            env,
            As::User(token),
            "POST",
            &format!("/api/blocks/{db}/properties"),
            Some(json!({ "name": name, "type": ty })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
    }
    db
}

async fn entry(env: &Env, token: &str, db: Uuid, body: Value) -> Uuid {
    let (s, v) = call(
        env,
        As::User(token),
        "POST",
        &format!("/api/blocks/{db}/entries"),
        Some(body),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    id_of(&v)
}

async fn values(env: &Env, who: As<'_>, entry: Uuid, body: Value) -> (StatusCode, Value) {
    call(
        env,
        who,
        "PATCH",
        &format!("/api/blocks/{entry}/values"),
        Some(body),
    )
    .await
}

async fn children_count(pool: &PgPool, parent: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM blocks WHERE parent_id = $1 AND type = 'page'")
        .bind(parent)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn history_values(pool: &PgPool, block: Uuid) -> Vec<Value> {
    sqlx::query_scalar(
        "SELECT properties FROM block_revisions WHERE block_id = $1 ORDER BY created_at, id",
    )
    .bind(block)
    .fetch_all(pool)
    .await
    .unwrap()
}

fn not_found_body() -> Value {
    json!({ "error": { "code": "NOT_FOUND", "message": "Block not found" } })
}

#[tokio::test]
async fn the_same_create_sent_three_times_yields_one_entry() {
    let Some(env) = setup().await else { return };
    let token = sign_in(&env.pool).await;
    let db = database(&env, &token, &[]).await;
    let id = Uuid::new_v4();
    let body = json!({ "id": id, "title": "Milk" });
    let mut statuses = Vec::new();
    for _ in 0..3 {
        let (s, v) = call(
            &env,
            As::User(&token),
            "POST",
            &format!("/api/blocks/{db}/entries"),
            Some(body.clone()),
        )
        .await;
        assert_eq!(id_of(&v), id, "{v}");
        statuses.push(s);
    }
    assert_eq!(
        statuses,
        vec![StatusCode::CREATED, StatusCode::OK, StatusCode::OK]
    );
    assert_eq!(children_count(&env.pool, db).await, 1);
}

#[tokio::test]
async fn a_replay_still_answers_once_its_view_is_gone() {
    let Some(env) = setup().await else { return };
    let token = sign_in(&env.pool).await;
    let me = As::User(&token);
    let db = database(&env, &token, &[]).await;
    for _ in 0..2 {
        let (s, v) = call(
            &env,
            me,
            "POST",
            &format!("/api/blocks/{db}/views"),
            Some(json!({ "viewType": "table" })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
    }
    let (_, v) = call(
        &env,
        me,
        "POST",
        &format!("/api/blocks/{db}/views"),
        Some(json!({ "viewType": "kanban" })),
    )
    .await;
    let view = id_of(&v);
    let id = Uuid::new_v4();
    let body = json!({ "id": id, "viewId": view });
    let (s, _) = call(
        &env,
        me,
        "POST",
        &format!("/api/blocks/{db}/entries"),
        Some(body.clone()),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, _) = call(
        &env,
        me,
        "DELETE",
        &format!("/api/blocks/{view}/view"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, v) = call(
        &env,
        me,
        "POST",
        &format!("/api/blocks/{db}/entries"),
        Some(body),
    )
    .await;
    assert_eq!((s, id_of(&v)), (StatusCode::OK, id), "{v}");
    assert_eq!(children_count(&env.pool, db).await, 1);
}

#[tokio::test]
async fn a_taken_id_answers_exactly_like_an_unreadable_database() {
    let Some(env) = setup().await else { return };
    let owner = sign_in(&env.pool).await;
    let stranger = sign_in(&env.pool).await;
    let db = database(&env, &owner, &[]).await;
    let other_db = database(&env, &owner, &[]).await;
    let stranger_db = database(&env, &stranger, &[]).await;
    let id = Uuid::new_v4();
    entry(&env, &owner, db, json!({ "id": id })).await;

    // What a stranger gets for a database it cannot read.
    let (s, unreadable) = call(
        &env,
        As::User(&stranger),
        "POST",
        &format!("/api/blocks/{db}/entries"),
        Some(json!({})),
    )
    .await;
    assert_eq!((s, &unreadable), (StatusCode::NOT_FOUND, &not_found_body()));

    // Another author reusing the id, in its own database.
    let (s, v) = call(
        &env,
        As::User(&stranger),
        "POST",
        &format!("/api/blocks/{stranger_db}/entries"),
        Some(json!({ "id": id })),
    )
    .await;
    assert_eq!((s, &v), (StatusCode::NOT_FOUND, &unreadable));
    // The same author, under another parent.
    let (s, v) = call(
        &env,
        As::User(&owner),
        "POST",
        &format!("/api/blocks/{other_db}/entries"),
        Some(json!({ "id": id })),
    )
    .await;
    assert_eq!((s, &v), (StatusCode::NOT_FOUND, &unreadable));
    // A page create reusing an entry's id.
    let (s, v) = call(
        &env,
        As::User(&owner),
        "POST",
        "/api/blocks/pages",
        Some(json!({ "id": id })),
    )
    .await;
    assert_eq!((s, &v), (StatusCode::NOT_FOUND, &unreadable));
    // A replay after the entry went to the trash.
    let (s, _) = call(
        &env,
        As::User(&owner),
        "DELETE",
        &format!("/api/blocks/{id}"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, v) = call(
        &env,
        As::User(&owner),
        "POST",
        &format!("/api/blocks/{db}/entries"),
        Some(json!({ "id": id })),
    )
    .await;
    assert_eq!((s, &v), (StatusCode::NOT_FOUND, &unreadable));
    assert_eq!(
        children_count(&env.pool, other_db).await + children_count(&env.pool, stranger_db).await,
        0
    );
}

#[tokio::test]
async fn pages_are_created_idempotently_at_the_root_and_under_a_page() {
    let Some(env) = setup().await else { return };
    let token = sign_in(&env.pool).await;
    let root = Uuid::new_v4();
    let (s1, _) = call(
        &env,
        As::User(&token),
        "POST",
        "/api/blocks/pages",
        Some(json!({ "id": root })),
    )
    .await;
    let (s2, v) = call(
        &env,
        As::User(&token),
        "POST",
        "/api/blocks/pages",
        Some(json!({ "id": root })),
    )
    .await;
    assert_eq!(
        (s1, s2, id_of(&v)),
        (StatusCode::CREATED, StatusCode::OK, root)
    );

    let child = Uuid::new_v4();
    let body = json!({ "id": child, "parentId": root });
    let (s1, v) = call(
        &env,
        As::User(&token),
        "POST",
        "/api/blocks/pages",
        Some(body.clone()),
    )
    .await;
    assert_eq!(v["data"]["parentId"], json!(root.to_string()));
    let (s2, _) = call(
        &env,
        As::User(&token),
        "POST",
        "/api/blocks/pages",
        Some(body),
    )
    .await;
    assert_eq!((s1, s2), (StatusCode::CREATED, StatusCode::OK));
    assert_eq!(children_count(&env.pool, root).await, 1);
    // The same id at the root is another create: refused.
    let (s, v) = call(
        &env,
        As::User(&token),
        "POST",
        "/api/blocks/pages",
        Some(json!({ "id": child })),
    )
    .await;
    assert_eq!((s, v), (StatusCode::NOT_FOUND, not_found_body()));
}

#[tokio::test]
async fn a_stale_cell_is_overwritten_reported_and_kept_in_history() {
    let Some(env) = setup().await else { return };
    let token = sign_in(&env.pool).await;
    let db = database(&env, &token, &[("Amount", "number")]).await;
    let e = entry(&env, &token, db, json!({ "values": { "Amount": 5 } })).await;

    // Another device moved the amount to 10 in the meantime.
    let (s, v) = values(
        &env,
        As::User(&token),
        e,
        json!({ "values": { "Amount": 10 } }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    // This device edited from 5 and sends 20: it wins, 10 is the loser.
    let (s, v) = values(
        &env,
        As::User(&token),
        e,
        json!({ "values": { "amount": 20 }, "base": { "Amount": 5 } }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["properties"]["values"]["Amount"], json!(20));
    assert_eq!(
        v["superseded"],
        json!([{ "cell": "Amount", "serverValue": 10 }])
    );
    // All three writes fall in one editing window: the loser survives anyway.
    let history = history_values(&env.pool, e).await;
    assert!(
        history.iter().any(|h| h["values"]["Amount"] == json!(10)),
        "{history:?}"
    );
    assert_eq!(history.last().unwrap()["values"]["Amount"], json!(20));

    // An up-to-date base (the same number written as 20.0) supersedes nothing.
    let (_, v) = values(
        &env,
        As::User(&token),
        e,
        json!({ "values": { "Amount": 30 }, "base": { "Amount": 20.0 } }),
    )
    .await;
    assert_eq!(v["superseded"], json!([]));
    // A base for a cell the write does not set is refused.
    let (s, _) = values(
        &env,
        As::User(&token),
        e,
        json!({ "values": { "Amount": 1 }, "base": { "Other": 1 } }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = values(
        &env,
        As::User(&token),
        e,
        json!({ "values": {}, "base": { "Amount": 1 } }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn multi_select_edits_merge_as_sets() {
    let Some(env) = setup().await else { return };
    let token = sign_in(&env.pool).await;
    let db = database(&env, &token, &[("Tags", "multi-select")]).await;
    let e = entry(&env, &token, db, json!({ "values": { "Tags": ["a"] } })).await;
    let me = As::User(&token);

    let (_, v) = values(
        &env,
        me,
        e,
        json!({ "values": { "Tags": ["a", "b"] }, "base": { "Tags": ["a"] } }),
    )
    .await;
    assert_eq!(v["data"]["properties"]["values"]["Tags"], json!(["a", "b"]));
    // Made on ["a"] too, on another device: both additions survive.
    let (_, v) = values(
        &env,
        me,
        e,
        json!({ "values": { "Tags": ["a", "c"] }, "base": { "Tags": ["a"] } }),
    )
    .await;
    assert_eq!(
        v["data"]["properties"]["values"]["Tags"],
        json!(["a", "b", "c"])
    );
    assert_eq!(v["superseded"], json!([]));
    // A removal made on an older set removes only what it removed.
    let (_, v) = values(
        &env,
        me,
        e,
        json!({ "values": { "Tags": [] }, "base": { "Tags": ["a"] } }),
    )
    .await;
    assert_eq!(v["data"]["properties"]["values"]["Tags"], json!(["b", "c"]));
    // Without a base the list is replaced, as before.
    let (_, v) = values(&env, me, e, json!({ "values": { "Tags": ["z"] } })).await;
    assert_eq!(v["data"]["properties"]["values"]["Tags"], json!(["z"]));
}

#[tokio::test]
async fn a_stale_title_is_overwritten_and_reported() {
    let Some(env) = setup().await else { return };
    let token = sign_in(&env.pool).await;
    let (_, page) = call(&env, As::User(&token), "POST", "/api/blocks/pages", None).await;
    let page = id_of(&page);
    let patch = |title: &str, base: Option<&str>| {
        let mut b = json!({ "properties": { "title": title } });
        if let Some(base) = base {
            b["base"] = json!({ "title": base });
        }
        b
    };
    call(
        &env,
        As::User(&token),
        "PATCH",
        &format!("/api/blocks/{page}"),
        Some(patch("Groceries", None)),
    )
    .await;
    let (s, v) = call(
        &env,
        As::User(&token),
        "PATCH",
        &format!("/api/blocks/{page}"),
        Some(patch("Shopping", Some("Untitled"))),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["properties"]["title"], "Shopping");
    assert_eq!(
        v["superseded"],
        json!([{ "cell": "title", "serverValue": "Groceries" }])
    );
    let history = history_values(&env.pool, page).await;
    assert!(
        history.iter().any(|h| h["title"] == "Groceries"),
        "{history:?}"
    );
    let (_, v) = call(
        &env,
        As::User(&token),
        "PATCH",
        &format!("/api/blocks/{page}"),
        Some(patch("Food", Some("Shopping"))),
    )
    .await;
    assert_eq!(v["superseded"], json!([]));
}

const CHANGED: &str = "query($c: ID!, $after: ChangeCursorInput, $limit: Int) {
    changedSince(collectionId: $c, after: $after, limit: $limit) {
        blocks { id type alive properties }
        nextCursor { updatedAt id }
        resumeFrom { updatedAt id }
    } }";
const IDS: &str = "query($c: ID!) { entryIds(collectionId: $c) }";

#[tokio::test]
async fn changed_since_pages_through_alive_and_trashed_entries() {
    let Some(env) = setup().await else { return };
    let token = sign_in(&env.pool).await;
    let me = As::User(&token);
    let db = database(&env, &token, &[("Amount", "number")]).await;
    let a = entry(&env, &token, db, json!({ "title": "a" })).await;
    let b = entry(&env, &token, db, json!({ "title": "b" })).await;
    let c = entry(&env, &token, db, json!({ "title": "c" })).await;
    let (s, _) = call(&env, me, "DELETE", &format!("/api/blocks/{b}"), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);

    // One entry per page, following the cursor to the end.
    let mut after = Value::Null;
    let mut seen: Vec<(String, bool)> = Vec::new();
    let mut resume: Value;
    loop {
        let v = gql(
            &env,
            me,
            CHANGED,
            json!({ "c": db, "after": after, "limit": 1 }),
        )
        .await;
        let page = &v["data"]["changedSince"];
        for blk in page["blocks"].as_array().unwrap() {
            if blk["type"] == "page" {
                seen.push((
                    blk["id"].as_str().unwrap().to_string(),
                    blk["alive"].as_bool().unwrap(),
                ));
            }
        }
        resume = page["resumeFrom"].clone();
        if page["nextCursor"].is_null() {
            break;
        }
        after = page["nextCursor"].clone();
    }
    seen.sort();
    let mut want = vec![
        (a.to_string(), true),
        (b.to_string(), false),
        (c.to_string(), true),
    ];
    want.sort();
    assert_eq!(seen, want);
    // Everything just changed: the resume point stays a minute behind,
    // so the next pass reads these rows again rather than missing one.
    let v = gql(&env, me, CHANGED, json!({ "c": db, "after": resume })).await;
    let again = v["data"]["changedSince"]["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|b| b["type"] == "page")
        .count();
    assert_eq!(again, 3);

    let v = gql(&env, me, IDS, json!({ "c": db })).await;
    let mut ids: Vec<String> = serde_json::from_value(v["data"]["entryIds"].clone()).unwrap();
    ids.sort();
    let mut want = vec![a.to_string(), c.to_string()];
    want.sort();
    assert_eq!(ids, want);

    // Someone who cannot read the database gets a plain not-found.
    let stranger = sign_in(&env.pool).await;
    for q in [CHANGED, IDS] {
        let v = gql(&env, As::User(&stranger), q, json!({ "c": db })).await;
        assert_eq!(v["errors"][0]["extensions"]["code"], "NOT_FOUND", "{v}");
    }
}

#[tokio::test]
async fn the_offline_policy_is_validated_on_both_write_paths() {
    let Some(env) = setup().await else { return };
    let token = sign_in(&env.pool).await;
    let me = As::User(&token);
    let db = database(&env, &token, &[("Amount", "number")]).await;
    let (s, v) = call(
        &env,
        me,
        "PUT",
        &format!("/api/blocks/{db}/offline"),
        Some(json!({ "offline": "always" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["properties"]["offline"], "always");
    // Strip-then-merge: the schema survives.
    assert!(
        v["data"]["properties"]["schema"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "Amount")
    );
    for bad in [json!("sometimes"), json!(null), json!(1)] {
        let (s, _) = call(
            &env,
            me,
            "PUT",
            &format!("/api/blocks/{db}/offline"),
            Some(json!({ "offline": bad.clone() })),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{bad}");
        let (s, _) = call(
            &env,
            me,
            "PATCH",
            &format!("/api/blocks/{db}"),
            Some(json!({ "properties": { "offline": bad.clone() } })),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{bad}");
    }
    let (s, v) = call(
        &env,
        me,
        "PATCH",
        &format!("/api/blocks/{db}"),
        Some(json!({ "properties": { "offline": "never" } })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["properties"]["offline"], "never");
    // Only a database carries a policy.
    let (_, page) = call(&env, me, "POST", "/api/blocks/pages", None).await;
    let page = id_of(&page);
    let (s, _) = call(
        &env,
        me,
        "PATCH",
        &format!("/api/blocks/{page}"),
        Some(json!({ "properties": { "offline": "never" } })),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = call(
        &env,
        me,
        "PUT",
        &format!("/api/blocks/{page}/offline"),
        Some(json!({ "offline": "never" })),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

fn envelope(ct: &str) -> Value {
    json!({ "v": 1, "level": "secret", "alg": "A256GCM", "kv": 1, "iv": IV, "ct": ct, "preview": 12 })
}

async fn restricted_device(env: &Env, token: &str, body: Value) -> String {
    let (s, reg) = call(env, As::User(token), "POST", "/api/devices", Some(body)).await;
    assert_eq!(s, StatusCode::CREATED, "{reg}");
    let code = reg["data"]["pairingUrl"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap()
        .to_string();
    let (s, paired, set_cookie) = call_raw(
        env,
        As::Nobody,
        "POST",
        "/api/devices/pair",
        Some(json!({ "code": code })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{paired}");
    let set_cookie = set_cookie.expect("device cookie");
    let first = set_cookie.split(';').next().unwrap();
    first.strip_prefix("devotion_device=").unwrap().to_string()
}

#[tokio::test]
async fn a_restricted_device_syncs_only_its_databases_and_never_sees_ciphertext() {
    let Some(env) = setup().await else { return };
    let token = sign_in(&env.pool).await;
    let groceries = database(&env, &token, &[("Amount", "number"), ("Code", "number")]).await;
    let finances = database(&env, &token, &[]).await;
    let (s, v) = call(
        &env,
        As::User(&token),
        "PUT",
        &format!("/api/blocks/{groceries}/property-protection"),
        Some(json!({ "name": "Code", "level": "secret" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let milk = entry(
        &env,
        &token,
        groceries,
        json!({ "values": { "Amount": 1, "Code": envelope("T3duZXJDaXBoZXJ0ZXh0Qnl0ZXM") } }),
    )
    .await;
    let cookie = restricted_device(
        &env,
        &token,
        json!({ "name": "Wall", "kind": "restricted", "allowedDatabases": [groceries],
                "allowedActions": ["create_entry", "update_entry"] }),
    )
    .await;
    let dev = As::Device(&cookie);

    // The delta of its database, redacted; the other database is not there.
    let v = gql(&env, dev, CHANGED, json!({ "c": groceries })).await;
    let blocks = v["data"]["changedSince"]["blocks"]
        .as_array()
        .unwrap()
        .clone();
    let row = blocks
        .iter()
        .find(|b| b["id"] == json!(milk.to_string()))
        .expect("milk in the delta");
    assert_eq!(
        row["properties"]["values"]["Code"]["redacted"], true,
        "{row}"
    );
    assert!(!v.to_string().contains("T3duZXJDaXBoZXJ0ZXh0Qnl0ZXM"));
    for q in [CHANGED, IDS] {
        let v = gql(&env, dev, q, json!({ "c": finances })).await;
        assert_eq!(v["errors"][0]["extensions"]["code"], "NOT_FOUND", "{v}");
    }

    // Its queued create, replayed three times: one entry.
    let id = Uuid::new_v4();
    for want in [StatusCode::CREATED, StatusCode::OK, StatusCode::OK] {
        let (s, v) = call(
            &env,
            dev,
            "POST",
            &format!("/api/blocks/{groceries}/entries"),
            Some(json!({ "id": id })),
        )
        .await;
        assert_eq!(s, want, "{v}");
    }
    assert_eq!(children_count(&env.pool, groceries).await, 2);

    // A stale edit: last writer wins, the loser comes back.
    values(
        &env,
        As::User(&token),
        milk,
        json!({ "values": { "Amount": 2 } }),
    )
    .await;
    let (s, v) = values(
        &env,
        dev,
        milk,
        json!({ "values": { "Amount": 3 }, "base": { "Amount": 1 } }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        v["superseded"],
        json!([{ "cell": "Amount", "serverValue": 2 }])
    );
    // Overwriting a protected cell never hands its old ciphertext back.
    let (s, v) = values(
        &env,
        dev,
        milk,
        json!({ "values": { "Code": envelope("RGV2aWNlQ2lwaGVydGV4dEJ5dGVz") }, "base": { "Code": null } }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["superseded"][0]["cell"], "Code", "{v}");
    assert_eq!(v["superseded"][0]["serverValue"]["redacted"], true, "{v}");
    assert!(
        !v.to_string().contains("T3duZXJDaXBoZXJ0ZXh0Qnl0ZXM"),
        "{v}"
    );
}
