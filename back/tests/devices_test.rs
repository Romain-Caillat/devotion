//! access/register-devices + access/enforce-device-scope — integration
//! tests through the real middleware, handlers and permission graph.
//!
//! The owner has a real session (the harness opens it), creates content through
//! the API (so the graph carries the real owner tuples), registers a
//! device, pairs it through the public pairing route, and the device
//! then talks to the server with its cookie, exactly like a wall.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::routing::{get, post};
use futures_util::StreamExt;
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
use devotion_back::middleware::auth::{DeviceRoute, device_route};
use devotion_back::services::auth::{AuthState, CallerIdentity};
use devotion_back::services::device_service;
use devotion_back::services::permission_service::{PermissionGraph, Relation};

const KEY: &[u8] = &[7u8; 32];

struct Env {
    pool: PgPool,
    app: Router,
    graph: Arc<PermissionGraph>,
    events: broadcast::Sender<BlockChangeEvent>,
    schema: DevotionSchema,
}

async fn graphql_handler(
    schema: axum::Extension<DevotionSchema>,
    axum::Extension(caller): axum::Extension<CallerIdentity>,
    req: async_graphql_axum::GraphQLRequest,
) -> async_graphql_axum::GraphQLResponse {
    schema.execute(req.into_inner().data(caller)).await.into()
}

async fn setup() -> Option<Env> {
    let pool = connect_pool("devices").await?;
    let graph = Arc::new(PermissionGraph::empty());
    let (events, _) = broadcast::channel(64);
    let schema = build_schema(pool.clone(), events.clone(), graph.clone());
    let app = Router::new()
        .route("/api/auth/refresh", post(rest::auth::refresh))
        .route(
            "/api/devices",
            get(rest::devices::list).post(rest::devices::create),
        )
        .route("/api/devices/pair", post(rest::devices::pair))
        .route("/api/devices/unpair", post(rest::devices::unpair))
        .route("/api/devices/me", get(rest::devices::me))
        .route(
            "/api/devices/{id}",
            axum::routing::patch(rest::devices::rename).delete(rest::devices::revoke),
        )
        .route(
            "/api/devices/{id}/pairing",
            post(rest::devices::renew_pairing),
        )
        .route("/api/blocks/pages", post(rest::blocks::create_page))
        .route("/api/blocks/pages/tree", get(rest::blocks::list_page_tree))
        .route("/api/blocks/pages/search", get(rest::blocks::search_pages))
        .route(
            "/api/blocks/collections",
            post(rest::collections::create_database),
        )
        .route(
            "/api/blocks/dashboards",
            post(rest::blocks::create_dashboard),
        )
        .route(
            "/api/blocks/{id}",
            get(rest::blocks::get_block).patch(rest::blocks::update_block),
        )
        .route(
            "/api/blocks/{id}/entries",
            post(rest::collections::create_entry),
        )
        .route(
            "/api/blocks/{id}/values",
            axum::routing::patch(rest::collections::update_entry_values),
        )
        .route("/api/blocks/trash", get(rest::blocks::list_trashed_pages))
        .route("/api/blocks/{id}/history", get(rest::history::list))
        .route("/api/share-tokens", post(rest::share_tokens::create))
        .route(
            "/api/permissions/by-object/{object_id}",
            get(rest::permissions::list_by_object),
        )
        .route("/api/graphql", post(graphql_handler))
        .with_state(pool.clone())
        .layer(axum::Extension(schema.clone()))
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
        .layer(axum::Extension(graph.clone()))
        .layer(axum::Extension(rest::share_tokens::FrontendOrigin(
            "http://app.test".into(),
        )));
    Some(Env {
        pool,
        app,
        graph,
        events,
        schema,
    })
}

async fn fresh_user(pool: &PgPool) -> (Uuid, String) {
    let email = format!("device-test-{}@example.test", Uuid::new_v4());
    (create_user(pool, &email, false).await, email)
}

/// A signed-in owner: returns (user id, access token).
async fn sign_in(pool: &PgPool) -> (Uuid, String) {
    let (id, _) = fresh_user(pool).await;
    (id, session(pool, KEY, id).await.access_token)
}

enum As<'a> {
    User(&'a str),
    Device(&'a str),
    Nobody,
}

async fn call(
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
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json, set_cookie)
}

/// A created block's id, or a registered device's (`data.device.id`).
fn id_of(v: &Value) -> Uuid {
    let data = &v["data"];
    data["id"]
        .as_str()
        .or_else(|| data["device"]["id"].as_str())
        .unwrap()
        .parse()
        .unwrap()
}

/// Owner content: an allowed database (with one entry), an allowed
/// dashboard, a private database (with one entry) and a private page.
struct Content {
    groceries: Uuid,
    milk: Uuid,
    kitchen: Uuid,
    finances: Uuid,
    salary: Uuid,
    diary: Uuid,
    tag: String,
}

async fn seed(env: &Env, token: &str) -> Content {
    let tag = Uuid::new_v4().simple().to_string();
    let (_, groceries, _) = call(
        env,
        As::User(token),
        "POST",
        "/api/blocks/collections",
        Some(json!({})),
    )
    .await;
    let groceries = id_of(&groceries);
    let (_, finances, _) = call(
        env,
        As::User(token),
        "POST",
        "/api/blocks/collections",
        Some(json!({})),
    )
    .await;
    let finances = id_of(&finances);
    let (s, milk, _) = call(
        env,
        As::User(token),
        "POST",
        &format!("/api/blocks/{groceries}/entries"),
        Some(json!({ "title": format!("milk {tag}") })),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{milk}");
    let (_, salary, _) = call(
        env,
        As::User(token),
        "POST",
        &format!("/api/blocks/{finances}/entries"),
        Some(json!({ "title": format!("salary {tag}") })),
    )
    .await;
    let (_, kitchen, _) = call(env, As::User(token), "POST", "/api/blocks/dashboards", None).await;
    let (_, diary, _) = call(env, As::User(token), "POST", "/api/blocks/pages", None).await;
    Content {
        groceries,
        milk: id_of(&milk),
        kitchen: id_of(&kitchen),
        finances,
        salary: id_of(&salary),
        diary: id_of(&diary),
        tag,
    }
}

fn code_of(registered: &Value) -> String {
    let url = registered["data"]["pairingUrl"].as_str().unwrap();
    assert!(url.starts_with("http://app.test/pair/"), "{url}");
    url.rsplit('/').next().unwrap().to_string()
}

fn cookie_value(set_cookie: &str, name: &str) -> String {
    let first = set_cookie.split(';').next().unwrap();
    first.strip_prefix(&format!("{name}=")).unwrap().to_string()
}

/// Register a restricted device and pair it; returns (device id, cookie).
async fn restricted_device(env: &Env, token: &str, body: Value) -> (Uuid, String) {
    let (s, reg, _) = call(env, As::User(token), "POST", "/api/devices", Some(body)).await;
    assert_eq!(s, StatusCode::CREATED, "{reg}");
    let (s, paired, set_cookie) = call(
        env,
        As::Nobody,
        "POST",
        "/api/devices/pair",
        Some(json!({ "code": code_of(&reg) })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{paired}");
    assert_eq!(paired["kind"], "restricted");
    let set_cookie = set_cookie.expect("device cookie");
    assert!(set_cookie.contains("HttpOnly"), "{set_cookie}");
    (id_of(&reg), cookie_value(&set_cookie, "devotion_device"))
}

#[tokio::test]
async fn restricted_device_sees_its_allowlist_only_and_loses_everything_on_revoke() {
    let Some(env) = setup().await else { return };
    let (_owner, token) = sign_in(&env.pool).await;
    let c = seed(&env, &token).await;
    let (device_id, cookie) = restricted_device(
        &env,
        &token,
        json!({
            "name": "Kitchen wall",
            "kind": "restricted",
            "allowedDatabases": [c.groceries],
            "allowedDashboards": [c.kitchen],
        }),
    )
    .await;
    let dev = || As::Device(&cookie);

    // Allowed: the database, its entries, the dashboard.
    for id in [c.groceries, c.milk, c.kitchen] {
        let (s, _, _) = call(&env, dev(), "GET", &format!("/api/blocks/{id}"), None).await;
        assert_eq!(s, StatusCode::OK, "allowed block {id}");
    }
    // Everything else: the same "not found" as a block that never existed.
    for id in [c.finances, c.salary, c.diary, Uuid::new_v4()] {
        let (s, _, _) = call(&env, dev(), "GET", &format!("/api/blocks/{id}"), None).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "out-of-scope block {id}");
    }

    // The page tree and search only return what is in scope.
    let (_, tree, _) = call(&env, dev(), "GET", "/api/blocks/pages/tree", None).await;
    let ids: Vec<&str> = tree["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&c.groceries.to_string().as_str()));
    for hidden in [c.finances, c.salary, c.diary] {
        assert!(
            !ids.contains(&hidden.to_string().as_str()),
            "tree leaks {hidden}"
        );
    }
    let search = |who| {
        let uri = format!("/api/blocks/pages/search?q={}", c.tag);
        let env = &env;
        async move {
            let (s, found, _) = call(env, who, "GET", &uri, None).await;
            assert_eq!(s, StatusCode::OK);
            found["data"]
                .as_array()
                .unwrap()
                .iter()
                .map(|b| b["id"].as_str().unwrap().to_string())
                .collect::<Vec<String>>()
        }
    };
    // The owner's search finds both entries; the device's only the allowed one.
    let owner_found = search(As::User(&token)).await;
    assert!(
        owner_found.contains(&c.salary.to_string()) && owner_found.contains(&c.milk.to_string())
    );
    let device_found = search(dev()).await;
    assert_eq!(
        device_found,
        vec![c.milk.to_string()],
        "search must only find the allowed entry"
    );

    // GraphQL: a batch read keeps only the allowed id; the owner's role
    // does not transfer to the device.
    let q = json!({ "query": format!(
        "{{ blocksByIds(ids: [\"{}\", \"{}\", \"{}\"]) {{ id }} effectiveRoleOnBlock(blockId: \"{}\") }}",
        c.groceries, c.finances, c.diary, c.groceries
    ) });
    let (_, gql, _) = call(&env, dev(), "POST", "/api/graphql", Some(q)).await;
    let got: Vec<&str> = gql["data"]["blocksByIds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["id"].as_str().unwrap())
        .collect();
    assert_eq!(got, vec![c.groceries.to_string().as_str()]);
    assert_eq!(gql["data"]["effectiveRoleOnBlock"], "none");

    // Read-only: any write is refused explicitly, whatever the target.
    for (method, uri, body) in [
        (
            "PATCH",
            format!("/api/blocks/{}", c.groceries),
            json!({ "properties": { "title": "x" } }),
        ),
        (
            "PATCH",
            format!("/api/blocks/{}", c.finances),
            json!({ "properties": { "title": "x" } }),
        ),
        (
            "POST",
            format!("/api/blocks/{}/entries", c.groceries),
            json!({ "title": "eggs" }),
        ),
        (
            "PATCH",
            format!("/api/blocks/{}/values", c.milk),
            json!({ "values": {} }),
        ),
        ("POST", "/api/blocks/pages".to_string(), json!({})),
    ] {
        let (s, body, _) = call(&env, dev(), method, &uri, Some(body)).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{method} {uri}");
        assert_eq!(
            body["error"]["code"], "READONLY_DEVICE",
            "{method} {uri}: {body}"
        );
    }

    // Administration is invisible (every route here is mounted and would
    // answer something else without the device gate).
    for (method, uri) in [
        ("GET", "/api/devices".to_string()),
        ("POST", "/api/devices".to_string()),
        ("GET", format!("/api/permissions/by-object/{}", c.groceries)),
        ("POST", "/api/share-tokens".to_string()),
        ("GET", "/api/blocks/trash".to_string()),
        ("GET", format!("/api/blocks/{}/history", c.milk)),
    ] {
        let (s, _, _) = call(&env, dev(), method, &uri, Some(json!({}))).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{method} {uri}");
    }

    // The device knows which dashboards it can show.
    let (s, me, _) = call(&env, dev(), "GET", "/api/devices/me", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(me["data"]["name"], "Kitchen wall");
    assert_eq!(me["data"]["dashboards"][0]["id"], c.kitchen.to_string());
    assert_eq!(me["data"]["dashboards"].as_array().unwrap().len(), 1);
    // And which databases it may keep a copy of.
    assert_eq!(me["data"]["databases"], json!([c.groceries.to_string()]));

    // The owner sees it in the list, with its last activity.
    let (_, list, _) = call(&env, As::User(&token), "GET", "/api/devices", None).await;
    let row = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["id"] == device_id.to_string())
        .unwrap()
        .clone();
    assert_eq!(row["kind"], "restricted");
    assert_eq!(row["status"], "paired");
    assert!(row["lastSeenAt"].is_string());

    // Revoke: the very next request is refused.
    let (s, _, _) = call(
        &env,
        As::User(&token),
        "DELETE",
        &format!("/api/devices/{device_id}"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    for uri in [
        format!("/api/blocks/{}", c.groceries),
        "/api/devices/me".to_string(),
    ] {
        let (s, body, _) = call(&env, dev(), "GET", &uri, None).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{uri}");
        assert_eq!(body["error"]["code"], "INVALID_DEVICE_TOKEN");
    }
    let (_, list, _) = call(&env, As::User(&token), "GET", "/api/devices", None).await;
    assert!(
        !list["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["id"] == device_id.to_string())
    );
    // A revoked kiosk can still forget its cookie.
    let (s, _, set_cookie) = call(&env, dev(), "POST", "/api/devices/unpair", None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(set_cookie.unwrap().contains("Max-Age=0"));
}

#[tokio::test]
async fn pairing_code_is_single_use() {
    let Some(env) = setup().await else { return };
    let (_owner, token) = sign_in(&env.pool).await;
    let c = seed(&env, &token).await;
    let (_, reg, _) = call(
        &env,
        As::User(&token),
        "POST",
        "/api/devices",
        Some(json!({ "name": "Hall", "kind": "restricted", "allowedDashboards": [c.kitchen] })),
    )
    .await;
    let code = code_of(&reg);
    let (s, _, _) = call(
        &env,
        As::Nobody,
        "POST",
        "/api/devices/pair",
        Some(json!({ "code": code })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, body, _) = call(
        &env,
        As::Nobody,
        "POST",
        "/api/devices/pair",
        Some(json!({ "code": code })),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "INVALID_PAIRING_CODE");
    // A paired device gets no second link.
    let (s, _, _) = call(
        &env,
        As::User(&token),
        "POST",
        &format!("/api/devices/{}/pairing", id_of(&reg)),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn device_write_actions_stay_inside_databases_the_owner_can_edit() {
    let Some(env) = setup().await else { return };
    let (owner, token) = sign_in(&env.pool).await;
    let c = seed(&env, &token).await;
    // A database someone else owns and shares with the owner read-only.
    let (_other, other_token) = sign_in(&env.pool).await;
    let (_, shared, _) = call(
        &env,
        As::User(&other_token),
        "POST",
        "/api/blocks/collections",
        Some(json!({})),
    )
    .await;
    let shared = id_of(&shared);
    env.graph
        .add_tuple(
            shared,
            devotion_back::services::permission_service::PermissionTuple {
                id: Uuid::new_v4(),
                relation: Relation::Viewer,
                subject_type:
                    devotion_back::services::permission_service::PermissionSubjectType::User,
                subject_id: owner,
                granted_by: None,
            },
        )
        .await;

    let (_, cookie) = restricted_device(
        &env,
        &token,
        json!({
            "name": "Fridge",
            "kind": "restricted",
            "allowedDatabases": [c.groceries, shared],
            "allowedActions": ["create_entry"],
        }),
    )
    .await;
    let dev = || As::Device(&cookie);

    let (s, created, _) = call(
        &env,
        dev(),
        "POST",
        &format!("/api/blocks/{}/entries", c.groceries),
        Some(json!({ "title": "eggs" })),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{created}");
    // The new entry is readable by the device right away.
    let (s, _, _) = call(
        &env,
        dev(),
        "GET",
        &format!("/api/blocks/{}", id_of(&created)),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    // The owner may only read `shared`: so may the device.
    let (s, _, _) = call(&env, dev(), "GET", &format!("/api/blocks/{shared}"), None).await;
    assert_eq!(s, StatusCode::OK);
    let (s, body, _) = call(
        &env,
        dev(),
        "POST",
        &format!("/api/blocks/{shared}/entries"),
        Some(json!({ "title": "x" })),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "READONLY_DEVICE");
    // Out of scope: not found, even with the action.
    let (s, _, _) = call(
        &env,
        dev(),
        "POST",
        &format!("/api/blocks/{}/entries", c.finances),
        Some(json!({ "title": "x" })),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // An action it does not hold.
    let (s, body, _) = call(
        &env,
        dev(),
        "PATCH",
        &format!("/api/blocks/{}/values", c.milk),
        Some(json!({ "values": {} })),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(body["error"]["code"], "READONLY_DEVICE");
}

#[tokio::test]
async fn device_access_follows_the_owner_losing_access() {
    let Some(env) = setup().await else { return };
    let (owner, token) = sign_in(&env.pool).await;
    let (_other, other_token) = sign_in(&env.pool).await;
    let (_, shared, _) = call(
        &env,
        As::User(&other_token),
        "POST",
        "/api/blocks/collections",
        Some(json!({})),
    )
    .await;
    let shared = id_of(&shared);
    let tuple_id = Uuid::new_v4();
    env.graph
        .add_tuple(
            shared,
            devotion_back::services::permission_service::PermissionTuple {
                id: tuple_id,
                relation: Relation::Viewer,
                subject_type:
                    devotion_back::services::permission_service::PermissionSubjectType::User,
                subject_id: owner,
                granted_by: None,
            },
        )
        .await;
    let (_, cookie) = restricted_device(
        &env,
        &token,
        json!({ "name": "Tablet", "kind": "restricted", "allowedDatabases": [shared] }),
    )
    .await;
    let (s, _, _) = call(
        &env,
        As::Device(&cookie),
        "GET",
        &format!("/api/blocks/{shared}"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    env.graph.remove_tuple_by_id(tuple_id).await;
    let (s, _, _) = call(
        &env,
        As::Device(&cookie),
        "GET",
        &format!("/api/blocks/{shared}"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn registration_validates_the_allowlist() {
    let Some(env) = setup().await else { return };
    let (_owner, token) = sign_in(&env.pool).await;
    let c = seed(&env, &token).await;
    let (_other, other_token) = sign_in(&env.pool).await;
    let (_, foreign, _) = call(
        &env,
        As::User(&other_token),
        "POST",
        "/api/blocks/collections",
        Some(json!({})),
    )
    .await;
    let foreign = id_of(&foreign);
    let cases = [
        // A dashboard listed as a database.
        (
            json!({ "name": "a", "kind": "restricted", "allowedDatabases": [c.kitchen] }),
            StatusCode::BAD_REQUEST,
        ),
        // Someone else's database: same answer as a missing one.
        (
            json!({ "name": "a", "kind": "restricted", "allowedDatabases": [foreign] }),
            StatusCode::NOT_FOUND,
        ),
        (
            json!({ "name": "a", "kind": "restricted", "allowedDatabases": [Uuid::new_v4()] }),
            StatusCode::NOT_FOUND,
        ),
        // Nothing allowed.
        (
            json!({ "name": "a", "kind": "restricted" }),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({ "name": "a", "kind": "restricted", "allowedDashboards": [c.kitchen], "allowedActions": ["delete_everything"] }),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({ "name": "a", "kind": "trusted", "allowedDashboards": [c.kitchen] }),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({ "name": "  ", "kind": "trusted" }),
            StatusCode::BAD_REQUEST,
        ),
    ];
    for (body, expected) in cases {
        let (s, res, _) = call(
            &env,
            As::User(&token),
            "POST",
            "/api/devices",
            Some(body.clone()),
        )
        .await;
        assert_eq!(s, expected, "{body} → {res}");
    }
    // A stray field is refused, never dropped.
    let (s, _, _) = call(
        &env,
        As::User(&token),
        "POST",
        "/api/devices",
        Some(json!({ "name": "a", "kind": "trusted", "admin": true })),
    )
    .await;
    assert!(s.is_client_error());
}

#[tokio::test]
async fn owners_only_manage_their_own_devices() {
    let Some(env) = setup().await else { return };
    let (_owner, token) = sign_in(&env.pool).await;
    let (_other, other_token) = sign_in(&env.pool).await;
    let (_, reg, _) = call(
        &env,
        As::User(&token),
        "POST",
        "/api/devices",
        Some(json!({ "name": "Phone", "kind": "trusted" })),
    )
    .await;
    let id = id_of(&reg);
    let (s, _, _) = call(
        &env,
        As::User(&other_token),
        "PATCH",
        &format!("/api/devices/{id}"),
        Some(json!({ "name": "mine" })),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _, _) = call(
        &env,
        As::User(&other_token),
        "DELETE",
        &format!("/api/devices/{id}"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, list, _) = call(&env, As::User(&other_token), "GET", "/api/devices", None).await;
    assert!(list["data"].as_array().unwrap().is_empty());
    let (s, renamed, _) = call(
        &env,
        As::User(&token),
        "PATCH",
        &format!("/api/devices/{id}"),
        Some(json!({ "name": "Work phone" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(renamed["data"]["name"], "Work phone");
    assert_eq!(renamed["data"]["status"], "pending");
}

#[tokio::test]
async fn trusted_device_signs_in_as_its_owner_until_revoked() {
    let Some(env) = setup().await else { return };
    let (_owner, token) = sign_in(&env.pool).await;
    let c = seed(&env, &token).await;
    let (_, reg, _) = call(
        &env,
        As::User(&token),
        "POST",
        "/api/devices",
        Some(json!({ "name": "Phone", "kind": "trusted" })),
    )
    .await;
    let device_id = id_of(&reg);
    let (s, paired, set_cookie) = call(
        &env,
        As::Nobody,
        "POST",
        "/api/devices/pair",
        Some(json!({ "code": code_of(&reg) })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{paired}");
    assert_eq!(paired["kind"], "trusted");
    assert!(set_cookie.unwrap().starts_with("refresh_token="));
    let device_token = paired["access_token"].as_str().unwrap().to_string();
    let refresh = paired["refresh_token"].as_str().unwrap().to_string();

    // The device is its owner: private content included.
    let (s, _, _) = call(
        &env,
        As::User(&device_token),
        "GET",
        &format!("/api/blocks/{}", c.diary),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    // Refresh rotation keeps the device tag: a revoke still ends the new session.
    let (s, rotated, _) = call(
        &env,
        As::Nobody,
        "POST",
        "/api/auth/refresh",
        Some(json!({ "refresh_token": refresh })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let rotated_token = rotated["access_token"].as_str().unwrap().to_string();
    let rotated_refresh = rotated["refresh_token"].as_str().unwrap().to_string();

    let (s, _, _) = call(
        &env,
        As::User(&token),
        "DELETE",
        &format!("/api/devices/{device_id}"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _, _) = call(
        &env,
        As::User(&rotated_token),
        "GET",
        &format!("/api/blocks/{}", c.diary),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _, _) = call(
        &env,
        As::Nobody,
        "POST",
        "/api/auth/refresh",
        Some(json!({ "refresh_token": rotated_refresh })),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    // The token rotated a moment ago gets no grace once the device is revoked.
    let (s, _, _) = call(
        &env,
        As::Nobody,
        "POST",
        "/api/auth/refresh",
        Some(json!({ "refresh_token": refresh })),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    // The owner's own session is untouched.
    let (s, _, _) = call(
        &env,
        As::User(&token),
        "GET",
        &format!("/api/blocks/{}", c.diary),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn device_subscription_filters_by_scope_and_ends_on_revoke() {
    let Some(env) = setup().await else { return };
    let (owner, token) = sign_in(&env.pool).await;
    let c = seed(&env, &token).await;
    let (_, reg, _) = call(
        &env,
        As::User(&token),
        "POST",
        "/api/devices",
        Some(json!({ "name": "Wall", "kind": "restricted", "allowedDatabases": [c.groceries] })),
    )
    .await;
    let device_id = id_of(&reg);
    let paired = device_service::pair(&env.pool, KEY, &code_of(&reg))
        .await
        .unwrap();
    let raw = match paired {
        device_service::Paired::Restricted { raw_token, .. } => raw_token,
        _ => panic!("restricted expected"),
    };
    let identity = device_service::identity_for_device_token(&env.pool, KEY, &env.graph, &raw)
        .await
        .unwrap()
        .expect("device identity");

    let request =
        async_graphql::Request::new("subscription { blockChanged { id } }").data(identity);
    let mut stream = env.schema.execute_stream(request);
    let event = |id: Uuid| BlockChangeEvent {
        id: id.to_string(),
        event_type: "UPDATE".into(),
        block_type: "page".into(),
        parent_id: None,
        collection_id: None,
    };
    // The resolver subscribes to the channel on the first poll: poll once
    // (nothing to deliver yet) before sending anything.
    let idle = tokio::time::timeout(std::time::Duration::from_millis(200), stream.next()).await;
    assert!(idle.is_err(), "no event was sent yet");
    env.events.send(event(c.salary)).unwrap();
    env.events.send(event(c.milk)).unwrap();
    let first = tokio::time::timeout(std::time::Duration::from_secs(5), stream.next())
        .await
        .expect("an event")
        .expect("stream open");
    assert_eq!(
        first.data.into_json().unwrap()["blockChanged"]["id"],
        c.milk.to_string()
    );

    device_service::revoke(&env.pool, owner, device_id)
        .await
        .unwrap();
    env.events.send(event(c.milk)).unwrap();
    let next = tokio::time::timeout(std::time::Duration::from_secs(5), stream.next())
        .await
        .expect("stream reacts");
    assert!(next.is_none(), "a revoked device's subscription must end");
}

#[test]
fn device_routes_are_read_only_and_hide_administration() {
    use axum::http::Method;
    let id = Uuid::new_v4();
    assert_eq!(
        device_route(&Method::GET, &format!("/api/blocks/{id}")),
        DeviceRoute::Read
    );
    assert_eq!(
        device_route(&Method::GET, "/api/blocks/pages/tree"),
        DeviceRoute::Read
    );
    assert_eq!(
        device_route(&Method::POST, "/api/graphql"),
        DeviceRoute::Read
    );
    assert_eq!(
        device_route(&Method::POST, &format!("/api/blocks/{id}/entries")),
        DeviceRoute::Action("create_entry")
    );
    assert_eq!(
        device_route(&Method::DELETE, &format!("/api/blocks/{id}")),
        DeviceRoute::ReadOnly
    );
    assert_eq!(
        device_route(&Method::GET, &format!("/api/blocks/{id}/history/{id}")),
        DeviceRoute::Hidden
    );
    assert_eq!(
        device_route(&Method::GET, "/api/some-future-admin-route"),
        DeviceRoute::Hidden
    );
    assert_eq!(
        device_route(&Method::POST, "/api/files/upload"),
        DeviceRoute::Hidden
    );
    assert_eq!(
        device_route(&Method::GET, "/api/collab/x"),
        DeviceRoute::Hidden
    );
}

#[tokio::test]
async fn registering_pairing_and_revoking_a_device_are_journaled() {
    let Some(env) = setup().await else { return };
    let (owner, token) = sign_in(&env.pool).await;
    let c = seed(&env, &token).await;
    let (_, reg, _) = call(
        &env,
        As::User(&token),
        "POST",
        "/api/devices",
        Some(
            json!({ "name": "Hall wall", "kind": "restricted", "allowedDashboards": [c.kitchen] }),
        ),
    )
    .await;
    let id = id_of(&reg);
    let (s, _, _) = call(
        &env,
        As::Nobody,
        "POST",
        "/api/devices/pair",
        Some(json!({ "code": code_of(&reg) })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = call(
        &env,
        As::User(&token),
        "DELETE",
        &format!("/api/devices/{id}"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let rows: Vec<(String, String, Option<Uuid>)> = sqlx::query_as(
        "SELECT event, actor_type, actor_id FROM audit_events WHERE object_id = $1 ORDER BY id",
    )
    .bind(id)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![
            (
                "device_registered".to_string(),
                "user".to_string(),
                Some(owner)
            ),
            ("device_paired".to_string(), "device".to_string(), Some(id)),
            (
                "device_revoked".to_string(),
                "user".to_string(),
                Some(owner)
            ),
        ]
    );
    // The pairing code never lands in the journal.
    let (n,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM audit_events WHERE details::text LIKE '%' || $1 || '%'",
    )
    .bind(code_of(&reg))
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(n, 0);
}
