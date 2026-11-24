//! `databases/compute-columns` — Formula and Rollup columns, footer
//! totals, and the rule that a rollup never counts what the reader
//! cannot see.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{patch, post};
use devotion_back::services::auth::{CallerIdentity, DeviceLevel, SubjectType};
use devotion_back::services::compute_service::Viewer;
use devotion_back::services::permission_service::PermissionGraph;
use devotion_back::services::{collection_service, view_service};
use devotion_shared::models::property::{Aggregate, RollupConfig};
use devotion_shared::models::view::{Filter, FilterOperator, Sort, SortDirection, ViewConfig};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{TEST_USER_ID, connect_pool, read_json};

async fn setup_pool() -> Option<PgPool> {
    connect_pool("compute_columns").await
}

fn app(pool: PgPool) -> Router {
    let router = Router::new()
        .route(
            "/api/blocks/{id}/properties",
            post(devotion_back::api::rest::collections::add_property),
        )
        .route(
            "/api/blocks/{id}/property-calculation",
            patch(devotion_back::api::rest::collections::update_property_calculation),
        )
        .route(
            "/api/blocks/{id}/values",
            patch(devotion_back::api::rest::collections::update_entry_values),
        )
        .with_state(pool.clone());
    common::as_test_user(router, pool)
}

async fn database(pool: &PgPool, owner: Uuid) -> Uuid {
    collection_service::create_database(pool, owner, &PermissionGraph::empty(), None)
        .await
        .unwrap()
        .id
}

async fn column(pool: &PgPool, coll: Uuid, name: &str, t: &str) {
    collection_service::add_property(
        pool,
        coll,
        name,
        t,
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

async fn relation(pool: &PgPool, coll: Uuid, name: &str, target: Uuid) {
    collection_service::add_property(
        pool,
        coll,
        name,
        "relation",
        vec![],
        vec![],
        vec![],
        vec![],
        Some(target),
        None,
        None,
    )
    .await
    .unwrap();
}

async fn formula(pool: &PgPool, coll: Uuid, name: &str, src: &str) {
    collection_service::add_property(
        pool,
        coll,
        name,
        "formula",
        vec![],
        vec![],
        vec![],
        vec![],
        None,
        Some(src.into()),
        None,
    )
    .await
    .unwrap();
}

async fn rollup(pool: &PgPool, coll: Uuid, name: &str, cfg: RollupConfig) {
    collection_service::add_property(
        pool,
        coll,
        name,
        "rollup",
        vec![],
        vec![],
        vec![],
        vec![],
        None,
        None,
        Some(cfg),
    )
    .await
    .unwrap();
}

async fn entry(pool: &PgPool, coll: Uuid, title: &str, values: Value) -> Uuid {
    collection_service::create_entry(
        pool,
        coll,
        Some(title.into()),
        values.as_object().cloned().unwrap_or_default(),
        &devotion_back::services::permission_service::PermissionGraph::empty(),
    )
    .await
    .unwrap()
    .id
}

async fn viewer_for(pool: &PgPool, caller: CallerIdentity) -> Viewer {
    let graph = PermissionGraph::build_from_db(pool).await.unwrap();
    Viewer::new(Arc::new(graph), caller)
}

fn guest(scope: Vec<Uuid>) -> CallerIdentity {
    CallerIdentity {
        subject_id: Uuid::new_v4(),
        subject_type: SubjectType::Guest,
        device_id: None,
        device_level: DeviceLevel::Guest,
        allowed_databases: None,
        allowed_dashboards: None,
        allowed_actions: None,
        scoped_blocks: Some(scope),
        expires_at: Some(chrono::Utc::now() + chrono::Duration::hours(1)),
        agent: None,
    }
}

async fn rows(
    pool: &PgPool,
    viewer: &Viewer,
    coll: Uuid,
    config: &ViewConfig,
) -> Vec<(String, Value)> {
    view_service::list_filtered_entries(pool, viewer, coll, config)
        .await
        .unwrap()
        .into_iter()
        .map(|r| {
            let title = r.properties["title"].as_str().unwrap().to_string();
            (
                title,
                r.properties.get("values").cloned().unwrap_or(json!({})),
            )
        })
        .collect()
}

fn value_of<'a>(rows: &'a [(String, Value)], title: &str, col: &str) -> &'a Value {
    let (_, values) = rows.iter().find(|(t, _)| t == title).expect("row");
    values.get(col).unwrap_or(&Value::Null)
}

/// Projects ← Tasks (Project relation, Done checkbox), with an "Open
/// tasks" rollup on Projects counting the unchecked tasks.
async fn projects_and_tasks(pool: &PgPool, tasks_owner: Uuid) -> (Uuid, Uuid, Uuid, Uuid) {
    let projects = database(pool, TEST_USER_ID).await;
    let tasks = database(pool, tasks_owner).await;
    relation(pool, tasks, "Project", projects).await;
    column(pool, tasks, "Done", "boolean").await;
    let home = entry(pool, projects, "Home", json!({})).await;
    let garden = entry(pool, projects, "Garden", json!({})).await;
    (projects, tasks, home, garden)
}

fn open_tasks(tasks: Uuid) -> RollupConfig {
    RollupConfig {
        source_collection_id: tasks,
        relation_property: "project".into(),
        target_property: Some("done".into()),
        function: Aggregate::CountUnchecked,
    }
}

#[tokio::test]
async fn expenses_show_a_formula_per_row_and_an_exact_total() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let coll = database(&pool, TEST_USER_ID).await;
    column(&pool, coll, "Amount", "number").await;
    formula(&pool, coll, "With tax", r#"round(prop("Amount") * 1.2, 2)"#).await;
    entry(&pool, coll, "Bread", json!({ "Amount": 0.1 })).await;
    entry(&pool, coll, "Milk", json!({ "Amount": 0.2 })).await;
    collection_service::update_property_calculation(
        &pool,
        coll,
        "amount",
        None,
        None,
        Some(Some(Aggregate::Sum)),
    )
    .await
    .unwrap();

    let viewer = common::test_viewer(&pool).await;
    let got = rows(&pool, &viewer, coll, &ViewConfig::default()).await;
    assert_eq!(value_of(&got, "Bread", "With tax"), &json!(0.12));
    let totals = view_service::collection_totals(&pool, &viewer, coll, vec![])
        .await
        .unwrap();
    assert_eq!(
        totals["Amount"],
        json!(0.3),
        "decimal sum, not 0.30000000000000004"
    );
}

#[tokio::test]
async fn editing_a_cell_returns_the_recomputed_formula() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let coll = database(&pool, TEST_USER_ID).await;
    column(&pool, coll, "Qty", "number").await;
    formula(&pool, coll, "Double", r#"prop("Qty") * 2"#).await;
    let id = entry(&pool, coll, "Row", json!({ "Qty": 1 })).await;

    let response = app(pool.clone())
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/blocks/{id}/values"))
                .header("content-type", "application/json")
                .body(Body::from(json!({ "values": { "Qty": 21 } }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = read_json(response).await;
    assert_eq!(body["data"]["properties"]["values"]["Double"], json!(42));

    // The computed value is never persisted.
    let stored = devotion_back::db::blocks::get_block(&pool, id)
        .await
        .unwrap();
    assert!(stored.properties["values"].get("Double").is_none());
}

#[tokio::test]
async fn a_computed_column_cannot_be_written() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let coll = database(&pool, TEST_USER_ID).await;
    formula(&pool, coll, "One", "1").await;
    let id = entry(&pool, coll, "Row", json!({})).await;
    let err = collection_service::update_entry_values(
        &pool,
        id,
        json!({ "One": 5 }).as_object().cloned().unwrap(),
        uuid::Uuid::new_v4(),
    )
    .await
    .unwrap_err();
    assert!(matches!(
        err,
        devotion_back::error::AppError::ValidationError(_)
    ));
}

#[tokio::test]
async fn a_project_counts_its_open_tasks_and_follows_task_edits() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let (projects, tasks, home, garden) = projects_and_tasks(&pool, TEST_USER_ID).await;
    rollup(&pool, projects, "Open tasks", open_tasks(tasks)).await;
    let paint = entry(
        &pool,
        tasks,
        "Paint",
        json!({ "Project": home.to_string() }),
    )
    .await;
    entry(
        &pool,
        tasks,
        "Fix sink",
        json!({ "Project": home.to_string() }),
    )
    .await;
    entry(
        &pool,
        tasks,
        "Done one",
        json!({ "Project": home.to_string(), "Done": true }),
    )
    .await;
    entry(
        &pool,
        tasks,
        "Mow",
        json!({ "Project": garden.to_string() }),
    )
    .await;
    entry(&pool, tasks, "Unlinked", json!({})).await;

    let viewer = common::test_viewer(&pool).await;
    let got = rows(&pool, &viewer, projects, &ViewConfig::default()).await;
    assert_eq!(value_of(&got, "Home", "Open tasks"), &json!(2));
    assert_eq!(value_of(&got, "Garden", "Open tasks"), &json!(1));

    collection_service::update_entry_values(
        &pool,
        paint,
        json!({ "Done": true }).as_object().cloned().unwrap(),
        uuid::Uuid::new_v4(),
    )
    .await
    .unwrap();
    let got = rows(&pool, &viewer, projects, &ViewConfig::default()).await;
    assert_eq!(value_of(&got, "Home", "Open tasks"), &json!(1));
}

#[tokio::test]
async fn a_rollup_can_sum_a_formula_of_the_linked_entries() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let (projects, tasks, home, _) = projects_and_tasks(&pool, TEST_USER_ID).await;
    column(&pool, tasks, "Hours", "number").await;
    formula(&pool, tasks, "Minutes", r#"prop("Hours") * 60"#).await;
    rollup(
        &pool,
        projects,
        "Minutes",
        RollupConfig {
            source_collection_id: tasks,
            relation_property: "Project".into(),
            target_property: Some("Minutes".into()),
            function: Aggregate::Sum,
        },
    )
    .await;
    formula(&pool, projects, "Hours back", r#"prop("Minutes") / 60"#).await;
    entry(
        &pool,
        tasks,
        "A",
        json!({ "Project": home.to_string(), "Hours": 1.5 }),
    )
    .await;
    entry(
        &pool,
        tasks,
        "B",
        json!({ "Project": home.to_string(), "Hours": 2 }),
    )
    .await;

    let viewer = common::test_viewer(&pool).await;
    let got = rows(&pool, &viewer, projects, &ViewConfig::default()).await;
    assert_eq!(value_of(&got, "Home", "Minutes"), &json!(210));
    assert_eq!(value_of(&got, "Home", "Hours back"), &json!(3.5));
}

#[tokio::test]
async fn a_rollup_never_counts_tasks_the_reader_cannot_see() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    // Tasks belong to someone else: the test user owns only Projects.
    let stranger = Uuid::new_v4();
    let (projects, tasks, home, _) = projects_and_tasks(&pool, stranger).await;
    // Defined while it was readable (service call bypasses the handler's
    // read check), then the reader lost access.
    rollup(&pool, projects, "Open tasks", open_tasks(tasks)).await;
    entry(
        &pool,
        tasks,
        "Secret 1",
        json!({ "Project": home.to_string() }),
    )
    .await;
    entry(
        &pool,
        tasks,
        "Secret 2",
        json!({ "Project": home.to_string() }),
    )
    .await;

    let viewer = common::test_viewer(&pool).await;
    let got = rows(&pool, &viewer, projects, &ViewConfig::default()).await;
    assert_eq!(value_of(&got, "Home", "Open tasks"), &json!(0));
}

#[tokio::test]
async fn a_guest_sees_only_the_linked_entries_in_their_share_scope() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let (projects, tasks, home, _) = projects_and_tasks(&pool, TEST_USER_ID).await;
    rollup(&pool, projects, "Open tasks", open_tasks(tasks)).await;
    let shared_task = entry(
        &pool,
        tasks,
        "Shared",
        json!({ "Project": home.to_string() }),
    )
    .await;
    entry(
        &pool,
        tasks,
        "Private",
        json!({ "Project": home.to_string() }),
    )
    .await;

    let only_projects = viewer_for(&pool, guest(vec![projects])).await;
    let got = rows(&pool, &only_projects, projects, &ViewConfig::default()).await;
    assert_eq!(value_of(&got, "Home", "Open tasks"), &json!(0));

    let with_one_task = viewer_for(&pool, guest(vec![projects, shared_task])).await;
    let got = rows(&pool, &with_one_task, projects, &ViewConfig::default()).await;
    assert_eq!(value_of(&got, "Home", "Open tasks"), &json!(1));
}

#[tokio::test]
async fn defining_a_rollup_over_an_unreadable_database_is_a_404() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let (projects, tasks, _, _) = projects_and_tasks(&pool, Uuid::new_v4()).await;
    let body = json!({
        "name": "Open tasks",
        "type": "rollup",
        "rollup": {
            "sourceCollectionId": tasks,
            "relationProperty": "Project",
            "targetProperty": "Done",
            "function": "count_unchecked"
        }
    });
    let request = |b: &Value| {
        Request::builder()
            .method("POST")
            .uri(format!("/api/blocks/{projects}/properties"))
            .header("content-type", "application/json")
            .body(Body::from(b.to_string()))
            .unwrap()
    };
    let unreadable = app(pool.clone()).oneshot(request(&body)).await.unwrap();
    let mut missing_body = body.clone();
    missing_body["rollup"]["sourceCollectionId"] = json!(Uuid::new_v4());
    let missing = app(pool.clone())
        .oneshot(request(&missing_body))
        .await
        .unwrap();
    assert_eq!(unreadable.status(), StatusCode::NOT_FOUND);
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert_eq!(read_json(unreadable).await, read_json(missing).await);
}

#[tokio::test]
async fn circular_formulas_are_refused_when_edited() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let coll = database(&pool, TEST_USER_ID).await;
    column(&pool, coll, "N", "number").await;
    formula(&pool, coll, "A", r#"prop("N") + 1"#).await;
    formula(&pool, coll, "B", r#"prop("A") + 1"#).await;

    let response = app(pool.clone())
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/blocks/{coll}/property-calculation"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "name": "A", "formula": "prop(\"B\") * 2" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = read_json(response).await;
    assert_eq!(body["error"]["code"], "VALIDATION_ERROR_FORMULA_CYCLE");
}

#[tokio::test]
async fn views_filter_and_sort_on_a_formula() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let coll = database(&pool, TEST_USER_ID).await;
    column(&pool, coll, "Price", "number").await;
    column(&pool, coll, "Qty", "number").await;
    formula(&pool, coll, "Line", r#"prop("Price") * prop("Qty")"#).await;
    entry(&pool, coll, "small", json!({ "Price": 2, "Qty": 1 })).await;
    entry(&pool, coll, "big", json!({ "Price": 5, "Qty": 10 })).await;
    entry(&pool, coll, "mid", json!({ "Price": 3, "Qty": 4 })).await;

    let viewer = common::test_viewer(&pool).await;
    let config = ViewConfig {
        filters: vec![Filter {
            property: "line".into(),
            operator: FilterOperator::Gt,
            value: Some(json!(5)),
        }],
        sorts: vec![Sort {
            property: "Line".into(),
            direction: SortDirection::Desc,
        }],
        ..ViewConfig::default()
    };
    let got: Vec<String> = rows(&pool, &viewer, coll, &config)
        .await
        .into_iter()
        .map(|r| r.0)
        .collect();
    assert_eq!(got, vec!["big", "mid"]);
}
