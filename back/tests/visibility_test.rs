//! access/hide-inaccessible-objects — a second household member who
//! searches, completes or counts never perceives what they cannot read.
//!
//! Fixture: the owner (`TEST_USER_ID`) keeps a private database
//! `Secrets` and shares a database `Tasks` with a second user. A task
//! links to a secret through a Relation property. The second user sees
//! the task, never the secret — not its title, not its id, not even
//! that the cell holds something.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{get, post};
use devotion_back::services::auth::CallerIdentity;
use devotion_back::services::permission_service::PermissionGraph;
use devotion_back::services::{block_service, collection_service};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{TEST_USER_ID, connect_pool, read_json};

fn app(pool: PgPool) -> Router {
    let router = Router::new()
        .route("/api/blocks/pages/tree", get(devotion_back::api::rest::blocks::list_page_tree))
        .route("/api/blocks/pages/search", get(devotion_back::api::rest::blocks::search_pages))
        .route("/api/blocks/trash", get(devotion_back::api::rest::blocks::list_trashed_pages))
        .route("/api/blocks/{id}", get(devotion_back::api::rest::blocks::get_block))
        .route(
            "/api/blocks/{id}/properties",
            post(devotion_back::api::rest::collections::add_property),
        )
        .route(
            "/api/blocks/{id}/values",
            axum::routing::patch(devotion_back::api::rest::collections::update_entry_values),
        )
        .with_state(pool.clone());
    common::as_test_user(router, pool)
}

fn as_user(pool: &PgPool, who: &CallerIdentity) -> Router {
    app(pool.clone()).layer(axum::Extension(who.clone()))
}

async fn get_json(router: Router, uri: &str) -> (StatusCode, Value) {
    let res = router
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    (status, read_json(res).await)
}

async fn gql(pool: &PgPool, who: &CallerIdentity, query: &str) -> async_graphql::Response {
    let graph = std::sync::Arc::new(PermissionGraph::build_from_db(pool).await.unwrap());
    let (tx, _rx) = tokio::sync::broadcast::channel(16);
    let schema = devotion_back::api::graphql::build_schema(pool.clone(), tx, graph);
    schema
        .execute(async_graphql::Request::new(query).data::<Option<CallerIdentity>>(Some(who.clone())))
        .await
}

async fn insert_user(pool: &PgPool) -> Uuid {
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO users (email, password_hash) VALUES ($1, 'x') RETURNING id",
    )
    .bind(format!("visibility-{}@example.test", Uuid::new_v4()))
    .fetch_one(pool)
    .await
    .unwrap();
    id
}

async fn share(pool: &PgPool, object: Uuid, relation: &str, user: Uuid) {
    sqlx::query(
        "INSERT INTO permissions (object_type, object_id, relation, subject_type, subject_id) \
         VALUES ('block', $1, $2, 'user', $3)",
    )
    .bind(object)
    .bind(relation)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
}

async fn new_database(pool: &PgPool) -> Uuid {
    collection_service::create_database(pool, Some(TEST_USER_ID), Some(&PermissionGraph::empty()), None)
        .await
        .unwrap()
        .id
}

async fn new_entry(pool: &PgPool, collection: Uuid, title: &str, values: Value) -> Uuid {
    collection_service::create_entry(
        pool,
        collection,
        Some(title.to_string()),
        values.as_object().cloned().unwrap_or_default(),
        None,
    )
    .await
    .unwrap()
    .id
}

struct Fixture {
    guest: CallerIdentity,
    tasks: Uuid,
    secrets: Uuid,
    secret: Uuid,
    linked_task: Uuid,
    plain_task: Uuid,
    marker: String,
}

/// Owner: `Tasks` (shared with the second user as `relation`) and
/// `Secrets` (private). `linked_task` → `secret` through `Link`.
async fn fixture(pool: &PgPool, relation: &str) -> Fixture {
    let other = insert_user(pool).await;
    let tasks = new_database(pool).await;
    let secrets = new_database(pool).await;
    collection_service::add_property(
        pool, tasks, "Link", "relation", vec![], vec![], vec![], vec![], Some(secrets),
    )
    .await
    .unwrap();
    let marker = format!("vis{}", &Uuid::new_v4().simple().to_string()[..10]);
    let secret = new_entry(pool, secrets, &format!("{marker} secret"), json!({})).await;
    let linked_task =
        new_entry(pool, tasks, &format!("{marker} linked"), json!({ "Link": secret.to_string() }))
            .await;
    let plain_task = new_entry(pool, tasks, &format!("{marker} plain"), json!({})).await;
    share(pool, tasks, relation, other).await;
    Fixture {
        guest: common::user_identity(other),
        tasks,
        secrets,
        secret,
        linked_task,
        plain_task,
        marker,
    }
}

fn values_of(block: &Value) -> Value {
    block["properties"].get("values").cloned().unwrap_or(Value::Null)
}

#[tokio::test]
async fn relation_to_an_unreadable_entry_reads_as_an_empty_cell() {
    let Some(pool) = connect_pool("visibility").await else { return };
    let f = fixture(&pool, "viewer").await;

    let (status, body) = get_json(as_user(&pool, &f.guest), &format!("/api/blocks/{}", f.linked_task)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        values_of(&body["data"]).get("Link").is_none(),
        "the link is absent, not greyed: {body}"
    );
    assert!(!body.to_string().contains(&f.secret.to_string()), "the hidden id never leaves the server");

    // The owner still sees it.
    let (_, own) = get_json(app(pool.clone()), &format!("/api/blocks/{}", f.linked_task)).await;
    assert_eq!(values_of(&own["data"])["Link"], f.secret.to_string());
}

#[tokio::test]
async fn sidebar_tree_never_lists_or_points_at_hidden_objects() {
    let Some(pool) = connect_pool("visibility").await else { return };
    let f = fixture(&pool, "viewer").await;

    let (_, body) = get_json(as_user(&pool, &f.guest), "/api/blocks/pages/tree").await;
    let text = body.to_string();
    assert!(text.contains(&f.tasks.to_string()));
    assert!(text.contains(&f.linked_task.to_string()));
    assert!(!text.contains(&f.secrets.to_string()), "hidden database absent");
    assert!(!text.contains(&f.secret.to_string()), "hidden entry absent, even as a link target");
}

#[tokio::test]
async fn filters_treat_a_hidden_link_as_empty() {
    let Some(pool) = connect_pool("visibility").await else { return };
    let f = fixture(&pool, "viewer").await;
    let ids = |res: &async_graphql::Response| -> Vec<String> {
        assert!(res.errors.is_empty(), "errors: {:?}", res.errors);
        let data = res.data.clone().into_json().unwrap();
        data["collectionEntries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["id"].as_str().unwrap().to_string())
            .collect()
    };
    let query = |op: &str, value: &str| {
        format!(
            "query {{ collectionEntries(collectionId: \"{}\", filters: [{{ property: \"Link\", operator: {op}{value} }}]) {{ id properties }} }}",
            f.tasks
        )
    };

    // "Link is not empty" must not single out the task whose link is hidden.
    let not_empty = gql(&pool, &f.guest, &query("IS_NOT_EMPTY", "")).await;
    assert!(ids(&not_empty).is_empty(), "no entry has a link the reader can see");
    let owner = common::test_user();
    let owner_not_empty = gql(&pool, &owner, &query("IS_NOT_EMPTY", "")).await;
    assert_eq!(ids(&owner_not_empty), vec![f.linked_task.to_string()]);

    // "Link is empty" counts both tasks, exactly as the reader sees them.
    let empty = gql(&pool, &f.guest, &query("IS_EMPTY", "")).await;
    let mut got = ids(&empty);
    got.sort();
    let mut want = vec![f.linked_task.to_string(), f.plain_task.to_string()];
    want.sort();
    assert_eq!(got, want);

    // Knowing the hidden id does not help either.
    let probe = gql(&pool, &f.guest, &query("EQUALS", &format!(", value: \"{}\"", f.secret))).await;
    assert!(ids(&probe).is_empty(), "equals on a hidden id matches nothing");

    // The unfiltered list carries no link either.
    let all = gql(
        &pool,
        &f.guest,
        &format!("query {{ collectionEntries(collectionId: \"{}\") {{ id properties }} }}", f.tasks),
    )
    .await;
    let text = all.data.into_json().unwrap().to_string();
    assert!(!text.contains(&f.secret.to_string()));
}

#[tokio::test]
async fn resolving_a_hidden_id_answers_like_a_missing_one() {
    let Some(pool) = connect_pool("visibility").await else { return };
    let f = fixture(&pool, "viewer").await;
    let random = Uuid::new_v4();

    let res = gql(
        &pool,
        &f.guest,
        &format!("query {{ blocksByIds(ids: [\"{}\", \"{random}\", \"{}\"]) {{ id }} }}", f.secret, f.plain_task),
    )
    .await;
    assert!(res.errors.is_empty(), "errors: {:?}", res.errors);
    let data = res.data.into_json().unwrap();
    assert_eq!(data["blocksByIds"], json!([{ "id": f.plain_task.to_string() }]));

    // Direct reads: same status, same body.
    let (hidden_status, hidden_body) =
        get_json(as_user(&pool, &f.guest), &format!("/api/blocks/{}", f.secret)).await;
    let (random_status, random_body) =
        get_json(as_user(&pool, &f.guest), &format!("/api/blocks/{random}")).await;
    assert_eq!(hidden_status, StatusCode::NOT_FOUND);
    assert_eq!((hidden_status, hidden_body), (random_status, random_body));

    // Relation picker on the hidden database: same error as a random id.
    let picker = |id: Uuid| {
        format!("query {{ searchCollectionEntries(collectionId: \"{id}\", query: \"\") {{ id }} }}")
    };
    let hidden = gql(&pool, &f.guest, &picker(f.secrets)).await;
    let missing = gql(&pool, &f.guest, &picker(random)).await;
    assert_eq!(hidden.errors.len(), 1);
    assert_eq!(hidden.errors[0].message, missing.errors[0].message);
    assert_eq!(
        hidden.errors[0].extensions.as_ref().and_then(|e| e.get("code")).cloned(),
        missing.errors[0].extensions.as_ref().and_then(|e| e.get("code")).cloned(),
    );
}

#[tokio::test]
async fn search_never_returns_hidden_pages_and_they_do_not_crowd_results_out() {
    let Some(pool) = connect_pool("visibility").await else { return };
    let f = fixture(&pool, "viewer").await;
    // More hidden matches than one result page holds.
    for i in 0..(block_service::SEARCH_RESULT_LIMIT + 5) {
        let page = block_service::create_page(&pool, Some(TEST_USER_ID), Some(&PermissionGraph::empty()))
            .await
            .unwrap();
        block_service::update_block_properties(
            &pool,
            page.id,
            json!({ "title": format!("{} hidden {i}", f.marker) }),
        )
        .await
        .unwrap();
    }

    let (status, body) =
        get_json(as_user(&pool, &f.guest), &format!("/api/blocks/pages/search?q={}", f.marker)).await;
    assert_eq!(status, StatusCode::OK);
    let mut ids: Vec<String> = body["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["id"].as_str().unwrap().to_string())
        .collect();
    ids.sort();
    let mut want = vec![f.linked_task.to_string(), f.plain_task.to_string()];
    want.sort();
    assert_eq!(ids, want, "only the shared tasks, never the secret or the private pages");
    assert!(!body.to_string().contains(&f.secret.to_string()));

    // The owner's page is capped, not unbounded.
    let (_, own) = get_json(app(pool.clone()), &format!("/api/blocks/pages/search?q={}", f.marker)).await;
    assert_eq!(own["data"].as_array().unwrap().len(), block_service::SEARCH_RESULT_LIMIT);
}

#[tokio::test]
async fn a_relation_cannot_target_a_hidden_database() {
    let Some(pool) = connect_pool("visibility").await else { return };
    let f = fixture(&pool, "editor").await;
    let add = |target: Uuid| {
        let router = as_user(&pool, &f.guest);
        let uri = format!("/api/blocks/{}/properties", f.tasks);
        async move {
            let res = router
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(uri)
                        .header("content-type", "application/json")
                        .body(Body::from(
                            json!({ "name": "Probe", "type": "relation", "targetCollectionId": target })
                                .to_string(),
                        ))
                        .unwrap(),
                )
                .await
                .unwrap();
            let status = res.status();
            (status, read_json(res).await)
        }
    };
    let secrets = f.secrets;
    let random = Uuid::new_v4();
    let hidden = add(secrets).await;
    let missing = add(random).await;
    assert_eq!(hidden.0, StatusCode::BAD_REQUEST);
    assert_eq!(hidden.1["error"]["code"], "VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND");
    // Same answer, modulo the id the caller sent.
    let normalise = |body: &Value, id: Uuid| body.to_string().replace(&id.to_string(), "<id>");
    assert_eq!(hidden.0, missing.0);
    assert_eq!(
        normalise(&hidden.1, secrets),
        normalise(&missing.1, random),
        "a hidden database answers exactly like a missing one"
    );
}

#[tokio::test]
async fn editing_another_cell_keeps_the_hidden_link() {
    let Some(pool) = connect_pool("visibility").await else { return };
    let f = fixture(&pool, "editor").await;
    collection_service::add_property(
        &pool, f.tasks, "Note", "text", vec![], vec![], vec![], vec![], None,
    )
    .await
    .unwrap();

    let res = as_user(&pool, &f.guest)
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/blocks/{}/values", f.linked_task))
                .header("content-type", "application/json")
                .body(Body::from(json!({ "values": { "Note": "hello" } }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = read_json(res).await;
    assert_eq!(values_of(&body["data"]), json!({ "Note": "hello" }), "the echo hides the link");

    // The owner's link survives the second user's edit.
    let (_, own) = get_json(app(pool.clone()), &format!("/api/blocks/{}", f.linked_task)).await;
    assert_eq!(values_of(&own["data"])["Link"], f.secret.to_string());
    assert_eq!(values_of(&own["data"])["Note"], "hello");
}
