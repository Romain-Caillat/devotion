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
use devotion_back::services::permission_service::{PermissionGraph, Relation};
use devotion_back::services::{block_service, collection_service};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{TEST_USER_ID, connect_pool, read_json};

fn app(pool: PgPool) -> Router {
    let router = Router::new()
        .route(
            "/api/blocks/pages/tree",
            get(devotion_back::api::rest::blocks::list_page_tree),
        )
        .route(
            "/api/blocks/pages/search",
            get(devotion_back::api::rest::blocks::search_pages),
        )
        .route(
            "/api/blocks/trash",
            get(devotion_back::api::rest::blocks::list_trashed_pages),
        )
        .route(
            "/api/blocks/{id}",
            get(devotion_back::api::rest::blocks::get_block),
        )
        .route(
            "/api/blocks/{id}/move",
            axum::routing::patch(devotion_back::api::rest::blocks::move_page),
        )
        .route(
            "/api/blocks/{id}/properties",
            post(devotion_back::api::rest::collections::add_property),
        )
        .route(
            "/api/blocks/{id}/values",
            axum::routing::patch(devotion_back::api::rest::collections::update_entry_values),
        )
        .route(
            "/api/blocks/{id}/property-calculation",
            axum::routing::patch(
                devotion_back::api::rest::collections::update_property_calculation,
            ),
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
        .execute(async_graphql::Request::new(query).data(who.clone()))
        .await
}

async fn insert_user(pool: &PgPool) -> Uuid {
    let (id,): (Uuid,) = sqlx::query_as("INSERT INTO users (email) VALUES ($1) RETURNING id")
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
    collection_service::create_database(pool, TEST_USER_ID, &PermissionGraph::empty(), None)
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
        &devotion_back::services::permission_service::PermissionGraph::empty(),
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
        pool,
        tasks,
        "Link",
        "relation",
        vec![],
        vec![],
        vec![],
        vec![],
        Some(secrets),
        None,
        None,
    )
    .await
    .unwrap();
    let marker = format!("vis{}", &Uuid::new_v4().simple().to_string()[..10]);
    let secret = new_entry(pool, secrets, &format!("{marker} secret"), json!({})).await;
    let linked_task = new_entry(
        pool,
        tasks,
        &format!("{marker} linked"),
        json!({ "Link": secret.to_string() }),
    )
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
    block["properties"]
        .get("values")
        .cloned()
        .unwrap_or(Value::Null)
}

#[tokio::test]
async fn relation_to_an_unreadable_entry_reads_as_an_empty_cell() {
    let Some(pool) = connect_pool("visibility").await else {
        return;
    };
    let f = fixture(&pool, "viewer").await;

    let (status, body) = get_json(
        as_user(&pool, &f.guest),
        &format!("/api/blocks/{}", f.linked_task),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        values_of(&body["data"]).get("Link").is_none(),
        "the link is absent, not greyed: {body}"
    );
    assert!(
        !body.to_string().contains(&f.secret.to_string()),
        "the hidden id never leaves the server"
    );

    // The owner still sees it.
    let (_, own) = get_json(app(pool.clone()), &format!("/api/blocks/{}", f.linked_task)).await;
    assert_eq!(values_of(&own["data"])["Link"], f.secret.to_string());
}

#[tokio::test]
async fn sidebar_tree_never_lists_or_points_at_hidden_objects() {
    let Some(pool) = connect_pool("visibility").await else {
        return;
    };
    let f = fixture(&pool, "viewer").await;

    let (_, body) = get_json(as_user(&pool, &f.guest), "/api/blocks/pages/tree").await;
    let text = body.to_string();
    assert!(text.contains(&f.tasks.to_string()));
    assert!(text.contains(&f.linked_task.to_string()));
    assert!(
        !text.contains(&f.secrets.to_string()),
        "hidden database absent"
    );
    assert!(
        !text.contains(&f.secret.to_string()),
        "hidden entry absent, even as a link target"
    );
}

#[tokio::test]
async fn filters_treat_a_hidden_link_as_empty() {
    let Some(pool) = connect_pool("visibility").await else {
        return;
    };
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
    assert!(
        ids(&not_empty).is_empty(),
        "no entry has a link the reader can see"
    );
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
    let probe = gql(
        &pool,
        &f.guest,
        &query("EQUALS", &format!(", value: \"{}\"", f.secret)),
    )
    .await;
    assert!(
        ids(&probe).is_empty(),
        "equals on a hidden id matches nothing"
    );

    // The unfiltered list carries no link either.
    let all = gql(
        &pool,
        &f.guest,
        &format!(
            "query {{ collectionEntries(collectionId: \"{}\") {{ id properties }} }}",
            f.tasks
        ),
    )
    .await;
    let text = all.data.into_json().unwrap().to_string();
    assert!(!text.contains(&f.secret.to_string()));
}

#[tokio::test]
async fn resolving_a_hidden_id_answers_like_a_missing_one() {
    let Some(pool) = connect_pool("visibility").await else {
        return;
    };
    let f = fixture(&pool, "viewer").await;
    let random = Uuid::new_v4();

    let res = gql(
        &pool,
        &f.guest,
        &format!(
            "query {{ blocksByIds(ids: [\"{}\", \"{random}\", \"{}\"]) {{ id }} }}",
            f.secret, f.plain_task
        ),
    )
    .await;
    assert!(res.errors.is_empty(), "errors: {:?}", res.errors);
    let data = res.data.into_json().unwrap();
    assert_eq!(
        data["blocksByIds"],
        json!([{ "id": f.plain_task.to_string() }])
    );

    // Direct reads: same status, same body.
    let (hidden_status, hidden_body) = get_json(
        as_user(&pool, &f.guest),
        &format!("/api/blocks/{}", f.secret),
    )
    .await;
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
        hidden.errors[0]
            .extensions
            .as_ref()
            .and_then(|e| e.get("code"))
            .cloned(),
        missing.errors[0]
            .extensions
            .as_ref()
            .and_then(|e| e.get("code"))
            .cloned(),
    );
}

#[tokio::test]
async fn search_never_returns_hidden_pages_and_they_do_not_crowd_results_out() {
    let Some(pool) = connect_pool("visibility").await else {
        return;
    };
    let f = fixture(&pool, "viewer").await;
    // More hidden matches than one result page holds.
    for i in 0..(block_service::SEARCH_RESULT_LIMIT + 5) {
        let page = block_service::create_page(&pool, TEST_USER_ID, &PermissionGraph::empty())
            .await
            .unwrap();
        block_service::update_block_properties(
            &pool,
            page.id,
            json!({ "title": format!("{} hidden {i}", f.marker) }),
            uuid::Uuid::new_v4(),
        )
        .await
        .unwrap();
    }

    let (status, body) = get_json(
        as_user(&pool, &f.guest),
        &format!("/api/blocks/pages/search?q={}", f.marker),
    )
    .await;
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
    assert_eq!(
        ids, want,
        "only the shared tasks, never the secret or the private pages"
    );
    assert!(!body.to_string().contains(&f.secret.to_string()));

    // The owner's page is capped, not unbounded.
    let (_, own) = get_json(
        app(pool.clone()),
        &format!("/api/blocks/pages/search?q={}", f.marker),
    )
    .await;
    assert_eq!(
        own["data"].as_array().unwrap().len(),
        block_service::SEARCH_RESULT_LIMIT
    );
}

#[tokio::test]
async fn a_relation_cannot_target_a_hidden_database() {
    let Some(pool) = connect_pool("visibility").await else {
        return;
    };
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
    assert_eq!(
        hidden.1["error"]["code"],
        "VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND"
    );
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
    let Some(pool) = connect_pool("visibility").await else {
        return;
    };
    let f = fixture(&pool, "editor").await;
    collection_service::add_property(
        &pool,
        f.tasks,
        "Note",
        "text",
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

    let res = as_user(&pool, &f.guest)
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/blocks/{}/values", f.linked_task))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "values": { "Note": "hello" } }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = read_json(res).await;
    assert_eq!(
        values_of(&body["data"]),
        json!({ "Note": "hello" }),
        "the echo hides the link"
    );

    // The owner's link survives the second user's edit.
    let (_, own) = get_json(app(pool.clone()), &format!("/api/blocks/{}", f.linked_task)).await;
    assert_eq!(values_of(&own["data"])["Link"], f.secret.to_string());
    assert_eq!(values_of(&own["data"])["Note"], "hello");
}

/// databases/compute-columns × access/hide-inaccessible-objects —
/// formulas, rollups, in-memory filters and footer totals are computed
/// on rows already stripped for the reader: the second user gets
/// exactly what they would get if the hidden link had never existed.
#[tokio::test]
async fn computed_columns_never_count_or_reveal_a_hidden_link() {
    use devotion_back::services::compute_service::Viewer;
    use devotion_back::services::view_service;
    use devotion_shared::models::property::{Aggregate, RollupConfig};
    use devotion_shared::models::view::{Filter, FilterOperator, ViewConfig};

    let Some(pool) = connect_pool("visibility").await else {
        return;
    };
    let f = fixture(&pool, "viewer").await;

    // Tasks: a formula over the Link, and a "values" total on it.
    collection_service::add_property(
        &pool,
        f.tasks,
        "Linked",
        "formula",
        vec![],
        vec![],
        vec![],
        vec![],
        None,
        Some(r#"if_else(empty(prop("Link")), "no", "yes")"#.into()),
        None,
    )
    .await
    .unwrap();
    collection_service::update_property_calculation(
        &pool,
        f.tasks,
        "Link",
        None,
        None,
        Some(Some(Aggregate::CountValues)),
    )
    .await
    .unwrap();

    // Projects (shared): each project rolls up how many of its tasks
    // carry a Link.
    let projects = new_database(&pool).await;
    share(&pool, projects, "viewer", f.guest.subject_id).await;
    collection_service::add_property(
        &pool,
        f.tasks,
        "Project",
        "relation",
        vec![],
        vec![],
        vec![],
        vec![],
        Some(projects),
        None,
        None,
    )
    .await
    .unwrap();
    let project = new_entry(&pool, projects, &format!("{} project", f.marker), json!({})).await;
    for task in [f.linked_task, f.plain_task] {
        collection_service::update_entry_values(
            &pool,
            task,
            json!({ "Project": project.to_string() })
                .as_object()
                .cloned()
                .unwrap(),
            uuid::Uuid::new_v4(),
        )
        .await
        .unwrap();
    }
    collection_service::add_property(
        &pool,
        projects,
        "Linked tasks",
        "rollup",
        vec![],
        vec![],
        vec![],
        vec![],
        None,
        None,
        Some(RollupConfig {
            source_collection_id: f.tasks,
            relation_property: "Project".into(),
            target_property: Some("Link".into()),
            function: Aggregate::CountValues,
        }),
    )
    .await
    .unwrap();

    let graph = std::sync::Arc::new(PermissionGraph::build_from_db(&pool).await.unwrap());
    let owner = Viewer::new(graph.clone(), common::test_user());
    let other = Viewer::new(graph, f.guest.clone());

    let cell = |rows: &[devotion_back::db::blocks::BlockRow], id: Uuid, col: &str| -> Value {
        let row = rows.iter().find(|r| r.id == id).expect("row listed");
        row.properties
            .get("values")
            .and_then(|v| v.get(col))
            .cloned()
            .unwrap_or(Value::Null)
    };
    let all = ViewConfig::default();
    let linked_only = ViewConfig {
        filters: vec![Filter {
            property: "Linked".into(),
            operator: FilterOperator::Equals,
            value: Some(json!("yes")),
        }],
        ..ViewConfig::default()
    };

    // Owner: the link exists and is counted everywhere.
    let own = view_service::list_filtered_entries(&pool, &owner, f.tasks, &all)
        .await
        .unwrap();
    assert_eq!(cell(&own, f.linked_task, "Linked"), json!("yes"));
    let own_filtered = view_service::list_filtered_entries(&pool, &owner, f.tasks, &linked_only)
        .await
        .unwrap();
    assert_eq!(own_filtered.len(), 1);
    let own_totals = view_service::collection_totals(&pool, &owner, f.tasks, vec![])
        .await
        .unwrap();
    assert_eq!(own_totals["Link"], json!(1));
    let own_projects = view_service::list_filtered_entries(&pool, &owner, projects, &all)
        .await
        .unwrap();
    assert_eq!(cell(&own_projects, project, "Linked tasks"), json!(1));

    // Second user: as if the link had never been set.
    let theirs = view_service::list_filtered_entries(&pool, &other, f.tasks, &all)
        .await
        .unwrap();
    assert_eq!(
        cell(&theirs, f.linked_task, "Linked"),
        json!("no"),
        "formula reads the stripped cell"
    );
    assert_eq!(cell(&theirs, f.linked_task, "Link"), Value::Null);
    let theirs_filtered = view_service::list_filtered_entries(&pool, &other, f.tasks, &linked_only)
        .await
        .unwrap();
    assert!(
        theirs_filtered.is_empty(),
        "an in-memory filter cannot find the hidden link"
    );
    let their_totals = view_service::collection_totals(&pool, &other, f.tasks, vec![])
        .await
        .unwrap();
    assert_eq!(
        their_totals["Link"],
        json!(0),
        "the footer does not count the hidden link"
    );
    let their_projects = view_service::list_filtered_entries(&pool, &other, projects, &all)
        .await
        .unwrap();
    assert_eq!(
        cell(&their_projects, project, "Linked tasks"),
        json!(0),
        "a rollup does not count links the reader cannot follow"
    );
    let text = format!("{theirs:?}{theirs_filtered:?}{their_totals:?}{their_projects:?}");
    assert!(
        !text.contains(&f.secret.to_string()),
        "the hidden id never leaves the server"
    );

    // The single-entry REST read agrees with the list.
    let (_, body) = get_json(
        as_user(&pool, &f.guest),
        &format!("/api/blocks/{}", f.linked_task),
    )
    .await;
    assert_eq!(values_of(&body["data"])["Linked"], "no");

    // A rollup over the private database: nothing counted, and the
    // shared database's schema does not name the private one.
    collection_service::add_property(
        &pool,
        f.secrets,
        "Task",
        "relation",
        vec![],
        vec![],
        vec![],
        vec![],
        Some(f.tasks),
        None,
        None,
    )
    .await
    .unwrap();
    collection_service::update_entry_values(
        &pool,
        f.secret,
        json!({ "Task": f.linked_task.to_string() })
            .as_object()
            .cloned()
            .unwrap(),
        uuid::Uuid::new_v4(),
    )
    .await
    .unwrap();
    collection_service::add_property(
        &pool,
        f.tasks,
        "Secrets",
        "rollup",
        vec![],
        vec![],
        vec![],
        vec![],
        None,
        None,
        Some(RollupConfig {
            source_collection_id: f.secrets,
            relation_property: "Task".into(),
            target_property: None,
            function: Aggregate::Count,
        }),
    )
    .await
    .unwrap();
    let graph = std::sync::Arc::new(PermissionGraph::build_from_db(&pool).await.unwrap());
    let owner = Viewer::new(graph.clone(), common::test_user());
    let other = Viewer::new(graph, f.guest.clone());
    let own = view_service::list_filtered_entries(&pool, &owner, f.tasks, &all)
        .await
        .unwrap();
    assert_eq!(cell(&own, f.linked_task, "Secrets"), json!(1));
    let theirs = view_service::list_filtered_entries(&pool, &other, f.tasks, &all)
        .await
        .unwrap();
    assert_eq!(cell(&theirs, f.linked_task, "Secrets"), json!(0));
    let (_, db) = get_json(
        as_user(&pool, &f.guest),
        &format!("/api/blocks/{}", f.tasks),
    )
    .await;
    assert!(db["data"]["properties"]["schema"].is_array(), "{db}");
    assert!(
        !db.to_string().contains(&f.secrets.to_string()),
        "the rollup does not name the private database: {db}"
    );
}

/// The compute-columns routes go through `Access` like every other
/// block route: a stranger gets a 404, a reader a 403 on writes, and
/// the GraphQL reads answer NOT_FOUND for a database the caller cannot
/// read and never list one among the incoming relations.
#[tokio::test]
async fn compute_column_routes_are_gated_by_access() {
    let Some(pool) = connect_pool("visibility").await else {
        return;
    };
    let f = fixture(&pool, "viewer").await;
    // Secrets links back to Tasks: an incoming relation the reader of
    // Tasks must not learn about.
    collection_service::add_property(
        &pool,
        f.secrets,
        "Task",
        "relation",
        vec![],
        vec![],
        vec![],
        vec![],
        Some(f.tasks),
        None,
        None,
    )
    .await
    .unwrap();

    let calc = |who: Option<&CallerIdentity>| {
        let router = match who {
            Some(w) => as_user(&pool, w),
            None => app(pool.clone()),
        };
        let req = Request::builder()
            .method("PATCH")
            .uri(format!("/api/blocks/{}/property-calculation", f.tasks))
            .header("content-type", "application/json")
            .body(Body::from(
                json!({ "name": "Link", "total": "count_values" }).to_string(),
            ))
            .unwrap();
        async move { router.oneshot(req).await.unwrap().status() }
    };
    let stranger = common::user_identity(Uuid::new_v4());
    assert_eq!(calc(Some(&stranger)).await, StatusCode::NOT_FOUND);
    assert_eq!(
        calc(Some(&f.guest)).await,
        StatusCode::FORBIDDEN,
        "a reader cannot change a total"
    );
    assert_eq!(calc(None).await, StatusCode::OK, "the owner can");

    let code = |res: &async_graphql::Response| format!("{:?}", res.errors);
    for field in ["collectionTotals", "incomingRelations"] {
        let q = |id: Uuid| {
            let sel = if field == "collectionTotals" {
                ""
            } else {
                " { id }"
            };
            format!("query {{ {field}(collectionId: \"{id}\"){sel} }}")
        };
        let hidden = gql(&pool, &f.guest, &q(f.secrets)).await;
        assert!(
            code(&hidden).contains("NOT_FOUND"),
            "{field} on a hidden database: {:?}",
            hidden.errors
        );
        let by_stranger = gql(&pool, &stranger, &q(f.tasks)).await;
        assert!(
            code(&by_stranger).contains("NOT_FOUND"),
            "{field} for a stranger: {:?}",
            by_stranger.errors
        );
    }
    let incoming = gql(
        &pool,
        &f.guest,
        &format!(
            "query {{ incomingRelations(collectionId: \"{}\") {{ id properties }} }}",
            f.tasks
        ),
    )
    .await;
    assert!(incoming.errors.is_empty(), "{:?}", incoming.errors);
    let text = incoming.data.into_json().unwrap().to_string();
    assert!(
        !text.contains(&f.secrets.to_string()),
        "a hidden database is not a rollup source: {text}"
    );
    let totals = gql(
        &pool,
        &f.guest,
        &format!(
            "query {{ collectionTotals(collectionId: \"{}\") }}",
            f.tasks
        ),
    )
    .await;
    assert!(totals.errors.is_empty(), "{:?}", totals.errors);
    assert_eq!(
        totals.data.into_json().unwrap()["collectionTotals"]["Link"],
        json!(0)
    );
}

async fn move_to(
    pool: &PgPool,
    who: &CallerIdentity,
    id: Uuid,
    parent: Option<Uuid>,
) -> StatusCode {
    let req = Request::builder()
        .method("PATCH")
        .uri(format!("/api/blocks/{id}/move"))
        .header("content-type", "application/json")
        .body(Body::from(
            json!({ "parentId": parent, "sortOrder": 1.0 }).to_string(),
        ))
        .unwrap();
    as_user(pool, who).oneshot(req).await.unwrap().status()
}

async fn role_of(pool: &PgPool, user: Uuid, block: Uuid) -> Option<Relation> {
    PermissionGraph::build_from_db(pool)
        .await
        .unwrap()
        .effective_relation(user, block)
        .await
}

/// Roles come down from the parent: an editor who could move a page
/// under one of their own would become its owner.
#[tokio::test]
async fn only_the_owner_moves_a_page_to_another_parent() {
    let Some(pool) = connect_pool("visibility").await else {
        return;
    };
    let none = PermissionGraph::empty();
    let (alice, bob) = (insert_user(&pool).await, insert_user(&pool).await);
    let page = async |user| {
        block_service::create_page(&pool, user, &none)
            .await
            .unwrap()
            .id
    };
    let (shared, bobs, alices) = (page(alice).await, page(bob).await, page(alice).await);
    let child = page(alice).await;
    let database = collection_service::create_database(&pool, alice, &none, None)
        .await
        .unwrap()
        .id;
    let entry = new_entry(&pool, database, "Row", json!({})).await;
    let (as_alice, as_bob) = (common::user_identity(alice), common::user_identity(bob));
    assert_eq!(
        move_to(&pool, &as_alice, child, Some(shared)).await,
        StatusCode::OK
    );
    for relation in ["editor", "admin"] {
        share(&pool, shared, relation, bob).await;
        assert_eq!(
            move_to(&pool, &as_bob, child, Some(bobs)).await,
            StatusCode::FORBIDDEN,
            "{relation}"
        );
        assert_eq!(
            move_to(&pool, &as_bob, child, None).await,
            StatusCode::FORBIDDEN
        );
        // Reordering in place stays an edit.
        assert_eq!(
            move_to(&pool, &as_bob, child, Some(shared)).await,
            StatusCode::OK
        );
    }
    assert_ne!(role_of(&pool, bob, child).await, Some(Relation::Owner));

    // An entry has no owner of its own: moved out, it must not be lost.
    assert_eq!(
        move_to(&pool, &as_alice, entry, Some(alices)).await,
        StatusCode::OK
    );
    assert_eq!(move_to(&pool, &as_alice, entry, None).await, StatusCode::OK);
    assert_eq!(role_of(&pool, alice, entry).await, Some(Relation::Owner));
}

#[tokio::test]
async fn crossed_moves_never_make_a_loop() {
    let Some(pool) = connect_pool("visibility").await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let user = insert_user(&pool).await;
    for _ in 0..10 {
        let a = block_service::create_page(&pool, user, &graph)
            .await
            .unwrap()
            .id;
        let b = block_service::create_page(&pool, user, &graph)
            .await
            .unwrap()
            .id;
        let (one, two) = tokio::join!(
            block_service::move_page(&pool, a, Some(b), 0.0, &graph),
            block_service::move_page(&pool, b, Some(a), 0.0, &graph),
        );
        assert!(one.is_ok() != two.is_ok(), "exactly one move wins");
    }
}
