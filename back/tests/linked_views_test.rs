//! databases/embed-linked-views — a database shown inside another page.
//!
//! Fixture: the owner (`TEST_USER_ID`) has a page `Project` and a root
//! database `Tasks`. A linked view of `Tasks` sits in `Project`. A second
//! household member gets some role on each, per test.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{delete, get, patch, post};
use devotion_back::services::auth::CallerIdentity;
use devotion_back::services::permission_service::PermissionGraph;
use devotion_back::services::{block_service, collection_service};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{TEST_USER_ID, connect_pool};

fn app(pool: PgPool) -> Router {
    use devotion_back::api::rest::{blocks, collections, linked_views};
    let router = Router::new()
        .route(
            "/api/blocks/{id}",
            get(blocks::get_block)
                .patch(blocks::update_block)
                .delete(blocks::delete_block),
        )
        .route("/api/blocks/{id}/live-state", post(blocks::push_live_state))
        .route("/api/blocks/{id}/restore", post(blocks::restore_page))
        .route(
            "/api/blocks/{id}/permanent",
            delete(blocks::permanent_delete_block),
        )
        .route("/api/blocks/{id}/duplicate", post(blocks::duplicate_page))
        .route("/api/blocks/{id}/entries", post(collections::create_entry))
        .route(
            "/api/blocks/{id}/view-config",
            patch(collections::update_view_config),
        )
        .route("/api/blocks/{id}/linked-views", post(linked_views::create))
        .route(
            "/api/blocks/{id}/linked-view-config",
            patch(linked_views::update_config),
        )
        .route(
            "/api/blocks/{id}/linked-view-copy",
            post(linked_views::copy),
        )
        .with_state(pool.clone());
    common::as_test_user(router, pool)
}

fn as_user(pool: &PgPool, who: &CallerIdentity) -> Router {
    app(pool.clone()).layer(axum::Extension(who.clone()))
}

async fn call(router: Router, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let builder = Request::builder().method(method).uri(uri);
    let req = match body {
        Some(b) => builder
            .header("content-type", "application/json")
            .body(Body::from(b.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    };
    let res = router.oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), common::MAX_TEST_BODY)
        .await
        .unwrap();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json)
}

async fn owner_call(
    pool: &PgPool,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    call(app(pool.clone()), method, uri, body).await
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
    common::create_user(
        pool,
        &format!("linked-{}@example.test", Uuid::new_v4()),
        false,
    )
    .await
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

struct Fixture {
    page: Uuid,
    tasks: Uuid,
    view: Uuid,
}

/// `Project` (page) holding a linked view of `Tasks` (root database with
/// Status text, Estimate number, Due date, Tags multi-select).
async fn fixture(pool: &PgPool) -> Fixture {
    let graph = PermissionGraph::empty();
    let page = block_service::create_page(pool, TEST_USER_ID, &graph)
        .await
        .unwrap()
        .id;
    let tasks = collection_service::create_database(pool, TEST_USER_ID, &graph, None)
        .await
        .unwrap()
        .id;
    for (name, ty) in [("Status", "text"), ("Estimate", "number"), ("Due", "date")] {
        collection_service::add_property(
            pool,
            tasks,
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
    collection_service::add_property(
        pool,
        tasks,
        "Tags",
        "multi-select",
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
    let (status, body) = owner_call(
        pool,
        "POST",
        &format!("/api/blocks/{page}/linked-views"),
        Some(json!({ "sourceCollectionId": tasks })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let view = body["data"]["id"].as_str().unwrap().parse().unwrap();
    Fixture { page, tasks, view }
}

async fn set_filters(pool: &PgPool, view: Uuid, filters: Value) {
    let (status, body) = owner_call(
        pool,
        "PATCH",
        &format!("/api/blocks/{view}/linked-view-config"),
        Some(json!({ "filters": filters })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

async fn stored(pool: &PgPool, id: Uuid) -> Option<(bool, Value)> {
    sqlx::query_as::<_, (bool, Value)>("SELECT alive, properties FROM blocks WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_new_linked_view_copies_the_first_view_then_lives_on_its_own() {
    let Some(pool) = connect_pool("linked_views").await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let page = block_service::create_page(&pool, TEST_USER_ID, &graph)
        .await
        .unwrap()
        .id;
    let tasks = collection_service::create_database(&pool, TEST_USER_ID, &graph, None)
        .await
        .unwrap()
        .id;
    collection_service::add_property(
        &pool,
        tasks,
        "Status",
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
    // The database's first view filters on Status.
    let views = devotion_back::services::view_service::list_views(&pool, &graph, tasks)
        .await
        .unwrap();
    let native = views[0].id;
    let (status, _) = owner_call(
        &pool,
        "PATCH",
        &format!("/api/blocks/{native}/view-config"),
        Some(
            json!({ "filters": [{ "property": "Status", "operator": "equals", "value": "open" }] }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = owner_call(
        &pool,
        "POST",
        &format!("/api/blocks/{page}/linked-views"),
        Some(json!({ "sourceCollectionId": tasks })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let view: Uuid = body["data"]["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(
        body["data"]["properties"]["filters"][0]["value"],
        json!("open")
    );

    // Changing the linked view never touches the database's own view.
    set_filters(&pool, view, json!([])).await;
    let (_, native_props) = stored(&pool, native).await.unwrap();
    assert_eq!(native_props["filters"][0]["value"], json!("open"));
    let (_, view_props) = stored(&pool, view).await.unwrap();
    assert!(view_props.get("filters").is_none());
    assert_eq!(view_props["sourceCollectionId"], json!(tasks.to_string()));
}

#[tokio::test]
async fn a_page_reader_who_cannot_read_the_source_sees_nothing() {
    let Some(pool) = connect_pool("linked_views").await else {
        return;
    };
    let f = fixture(&pool).await;
    let reader = insert_user(&pool).await;
    share(&pool, f.page, "editor", reader).await;
    let who = common::user_identity(reader);

    // REST: every route answers as for a block that never existed —
    // including the writes a page editor could otherwise attempt (404,
    // never a 403 that would confirm the view is there).
    let missing = Uuid::new_v4();
    let (absent_status, absent_body) = call(
        as_user(&pool, &who),
        "GET",
        &format!("/api/blocks/{missing}"),
        None,
    )
    .await;
    for (method, uri, body) in [
        ("GET", format!("/api/blocks/{}", f.view), None),
        (
            "PATCH",
            format!("/api/blocks/{}/linked-view-config", f.view),
            Some(json!({})),
        ),
        (
            "POST",
            format!("/api/blocks/{}/linked-view-copy", f.view),
            Some(json!({ "parentId": f.page })),
        ),
        ("DELETE", format!("/api/blocks/{}", f.view), None),
        ("POST", format!("/api/blocks/{}/live-state", f.view), None),
        (
            "PATCH",
            format!("/api/blocks/{}/view-config", f.view),
            Some(json!({})),
        ),
    ] {
        let (status, json) = call(as_user(&pool, &who), method, &uri, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {uri}: {json}");
        assert_eq!(status, absent_status);
        assert_eq!(
            json["error"]["code"], absent_body["error"]["code"],
            "{method} {uri}"
        );
    }

    // GraphQL, single and batched.
    let res = gql(
        &pool,
        &who,
        &format!(
            r#"{{ linkedView(id: "{}") {{ view {{ id }} source {{ id }} }} }}"#,
            f.view
        ),
    )
    .await;
    assert_eq!(res.errors.len(), 1);
    assert_eq!(
        res.errors[0]
            .extensions
            .as_ref()
            .unwrap()
            .get("code")
            .unwrap()
            .to_string(),
        "\"NOT_FOUND\""
    );
    let res = gql(
        &pool,
        &who,
        &format!(r#"{{ block(id: "{}") {{ id properties }} }}"#, f.view),
    )
    .await;
    assert_eq!(res.errors.len(), 1, "{:?}", res.data);
    let res = gql(
        &pool,
        &who,
        &format!(
            r#"{{ blocksByIds(ids: ["{}", "{}"]) {{ id }} }}"#,
            f.view, f.page
        ),
    )
    .await;
    let ids = res.data.into_json().unwrap()["blocksByIds"].to_string();
    assert!(!ids.contains(&f.view.to_string()), "{ids}");
    assert!(ids.contains(&f.page.to_string()), "{ids}");
    let res = gql(
        &pool,
        &who,
        &format!(r#"{{ effectiveRoleOnBlock(blockId: "{}") }}"#, f.view),
    )
    .await;
    assert_eq!(
        res.data.into_json().unwrap()["effectiveRoleOnBlock"],
        json!("none")
    );

    // Once the source is readable, the same reader sees the view.
    share(&pool, f.tasks, "viewer", reader).await;
    let (status, _) = call(
        as_user(&pool, &who),
        "GET",
        &format!("/api/blocks/{}", f.view),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let res = gql(
        &pool,
        &who,
        &format!(
            r#"{{ linkedView(id: "{}") {{ source {{ id }} }} }}"#,
            f.view
        ),
    )
    .await;
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    assert_eq!(
        res.data.into_json().unwrap()["linkedView"]["source"]["id"],
        json!(f.tasks.to_string())
    );
}

#[tokio::test]
async fn the_source_can_never_be_retargeted() {
    let Some(pool) = connect_pool("linked_views").await else {
        return;
    };
    let f = fixture(&pool).await;
    let graph = PermissionGraph::empty();
    let other_db = collection_service::create_database(&pool, TEST_USER_ID, &graph, None)
        .await
        .unwrap()
        .id;
    let (status, _) = owner_call(
        &pool,
        "PATCH",
        &format!("/api/blocks/{}", f.view),
        Some(json!({ "properties": { "sourceCollectionId": other_db.to_string() } })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = owner_call(
        &pool,
        "PATCH",
        &format!("/api/blocks/{}/linked-view-config", f.view),
        Some(json!({ "sourceCollectionId": other_db })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // Settings do not go through the generic PATCH either.
    let (status, _) = owner_call(
        &pool,
        "PATCH",
        &format!("/api/blocks/{}", f.view),
        Some(json!({ "properties": { "title": "renamed" } })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, props) = stored(&pool, f.view).await.unwrap();
    assert_eq!(props["sourceCollectionId"], json!(f.tasks.to_string()));
    assert!(props.get("title").is_none());
}

#[tokio::test]
async fn settings_follow_the_page_and_entries_follow_the_source() {
    let Some(pool) = connect_pool("linked_views").await else {
        return;
    };
    let f = fixture(&pool).await;

    // Page viewer, source editor: entries yes, settings no.
    let entry_editor = insert_user(&pool).await;
    share(&pool, f.page, "viewer", entry_editor).await;
    share(&pool, f.tasks, "editor", entry_editor).await;
    let who = common::user_identity(entry_editor);
    let (status, body) = call(
        as_user(&pool, &who),
        "POST",
        &format!("/api/blocks/{}/entries", f.tasks),
        Some(json!({ "title": "From the page", "viewId": f.view })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(
        body["data"]["parentId"],
        json!(f.tasks.to_string()),
        "created in the source"
    );
    let (status, _) = call(
        as_user(&pool, &who),
        "PATCH",
        &format!("/api/blocks/{}/linked-view-config", f.view),
        Some(json!({ "viewType": "kanban" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Page editor, source viewer: settings yes, entries no.
    let layout_editor = insert_user(&pool).await;
    share(&pool, f.page, "editor", layout_editor).await;
    share(&pool, f.tasks, "viewer", layout_editor).await;
    let who = common::user_identity(layout_editor);
    let (status, body) = call(
        as_user(&pool, &who),
        "PATCH",
        &format!("/api/blocks/{}/linked-view-config", f.view),
        Some(
            json!({ "filters": [{ "property": "Status", "operator": "equals", "value": "done" }] }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _) = call(
        as_user(&pool, &who),
        "POST",
        &format!("/api/blocks/{}/entries", f.tasks),
        Some(json!({ "viewId": f.view })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_new_entry_is_prefilled_from_unambiguous_filters_only() {
    let Some(pool) = connect_pool("linked_views").await else {
        return;
    };
    let f = fixture(&pool).await;
    set_filters(
        &pool,
        f.view,
        json!([
            { "property": "status", "operator": "equals", "value": "open" },
            { "property": "Tags", "operator": "contains_all", "value": ["home", "work"] },
            { "property": "Due", "operator": "after", "value": "2026-01-01T00:00:00Z" },
            { "property": "Estimate", "operator": "gt", "value": 3 },
        ]),
    )
    .await;
    let (status, body) = owner_call(
        &pool,
        "POST",
        &format!("/api/blocks/{}/entries", f.tasks),
        Some(json!({ "viewId": f.view })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let values = &body["data"]["properties"]["values"];
    assert_eq!(values["Status"], json!("open"));
    assert_eq!(values["Tags"], json!(["home", "work"]));
    assert!(
        values.get("Due").is_none(),
        "`after` guesses nothing: {values}"
    );
    assert!(
        values.get("Estimate").is_none(),
        "`gt` guesses nothing: {values}"
    );

    // What the person typed wins over the filter.
    let (_, body) = owner_call(
        &pool,
        "POST",
        &format!("/api/blocks/{}/entries", f.tasks),
        Some(json!({ "viewId": f.view, "values": { "Status": "draft" } })),
    )
    .await;
    assert_eq!(
        body["data"]["properties"]["values"]["Status"],
        json!("draft")
    );
    assert_eq!(
        body["data"]["properties"]["values"]["Tags"],
        json!(["home", "work"])
    );

    // Two `equals` on one column cannot both hold: nothing is guessed.
    set_filters(
        &pool,
        f.view,
        json!([
            { "property": "Status", "operator": "equals", "value": "open" },
            { "property": "Status", "operator": "equals", "value": "done" },
            { "property": "Tags", "operator": "contains_any", "value": ["home", "work"] },
        ]),
    )
    .await;
    let (_, body) = owner_call(
        &pool,
        "POST",
        &format!("/api/blocks/{}/entries", f.tasks),
        Some(json!({ "viewId": f.view })),
    )
    .await;
    assert!(body["data"]["properties"].get("values").is_none(), "{body}");

    // A view of another database is refused.
    let graph = PermissionGraph::empty();
    let other = collection_service::create_database(&pool, TEST_USER_ID, &graph, None)
        .await
        .unwrap()
        .id;
    let (status, _) = owner_call(
        &pool,
        "POST",
        &format!("/api/blocks/{other}/entries"),
        Some(json!({ "viewId": f.view })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_same_prefill_applies_to_a_view_of_the_database_itself() {
    let Some(pool) = connect_pool("linked_views").await else {
        return;
    };
    let f = fixture(&pool).await;
    let graph = PermissionGraph::empty();
    let native = devotion_back::services::view_service::list_views(&pool, &graph, f.tasks)
        .await
        .unwrap()[0]
        .id;
    let (status, _) = owner_call(
        &pool,
        "PATCH",
        &format!("/api/blocks/{native}/view-config"),
        Some(json!({ "filters": [{ "property": "Estimate", "operator": "equals", "value": 5 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = owner_call(
        &pool,
        "POST",
        &format!("/api/blocks/{}/entries", f.tasks),
        Some(json!({ "viewId": native })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["data"]["properties"]["values"]["Estimate"], json!(5));
}

#[tokio::test]
async fn trashing_the_source_hides_its_linked_views_and_restoring_brings_them_back() {
    let Some(pool) = connect_pool("linked_views").await else {
        return;
    };
    let f = fixture(&pool).await;
    set_filters(
        &pool,
        f.view,
        json!([{ "property": "Status", "operator": "equals", "value": "open" }]),
    )
    .await;

    let (status, _) = owner_call(&pool, "DELETE", &format!("/api/blocks/{}", f.tasks), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = owner_call(&pool, "GET", &format!("/api/blocks/{}", f.view), None).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "hidden while the source is in the trash"
    );

    let (status, _) = owner_call(
        &pool,
        "POST",
        &format!("/api/blocks/{}/restore", f.tasks),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = owner_call(&pool, "GET", &format!("/api/blocks/{}", f.view), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["data"]["properties"]["filters"][0]["value"],
        json!("open"),
        "settings kept"
    );
}

#[tokio::test]
async fn trashing_the_page_takes_its_linked_views_and_leaves_the_source() {
    let Some(pool) = connect_pool("linked_views").await else {
        return;
    };
    let f = fixture(&pool).await;
    let (status, _) = owner_call(&pool, "DELETE", &format!("/api/blocks/{}", f.page), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(stored(&pool, f.view).await.unwrap().0, false);
    assert_eq!(stored(&pool, f.tasks).await.unwrap().0, true);
    let (status, _) = owner_call(
        &pool,
        "POST",
        &format!("/api/blocks/{}/restore", f.page),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(stored(&pool, f.view).await.unwrap().0, true);
}

#[tokio::test]
async fn purging_the_source_removes_its_linked_views_and_their_grants() {
    let Some(pool) = connect_pool("linked_views").await else {
        return;
    };
    let f = fixture(&pool).await;
    let stray = insert_user(&pool).await;
    // A tuple on the linked view (written behind the API's back) must not
    // outlive it: there is no FK on `object_id`.
    share(&pool, f.view, "viewer", stray).await;

    owner_call(&pool, "DELETE", &format!("/api/blocks/{}", f.tasks), None).await;
    let (status, _) = owner_call(
        &pool,
        "DELETE",
        &format!("/api/blocks/{}/permanent", f.tasks),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    assert!(
        stored(&pool, f.view).await.is_none(),
        "the linked view is gone for good"
    );
    let (tuples,): (i64,) = sqlx::query_as("SELECT count(*) FROM permissions WHERE object_id = $1")
        .bind(f.view)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(tuples, 0);
    assert_eq!(
        stored(&pool, f.page).await.unwrap().0,
        true,
        "the page stays"
    );
}

#[tokio::test]
async fn a_duplicated_page_gets_its_own_linked_views() {
    let Some(pool) = connect_pool("linked_views").await else {
        return;
    };
    let f = fixture(&pool).await;
    set_filters(
        &pool,
        f.view,
        json!([{ "property": "Status", "operator": "equals", "value": "open" }]),
    )
    .await;
    let body = json!([
        { "type": "p", "children": [{ "text": "Tasks of the project" }] },
        { "type": "linked_view", "linkedViewId": f.view.to_string(), "children": [{ "text": "" }] },
    ]);
    sqlx::query("UPDATE blocks SET properties = properties || jsonb_build_object('content', $2::jsonb) WHERE id = $1")
        .bind(f.page)
        .bind(&body)
        .execute(&pool)
        .await
        .unwrap();

    let (status, dup) = owner_call(
        &pool,
        "POST",
        &format!("/api/blocks/{}/duplicate", f.page),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{dup}");
    let copy_page: Uuid = dup["data"]["id"].as_str().unwrap().parse().unwrap();
    let marker = dup["data"]["properties"]["content"][1]["linkedViewId"]
        .as_str()
        .unwrap()
        .to_string();
    let copy_view: Uuid = marker.parse().unwrap();
    assert_ne!(copy_view, f.view, "the copy points at its own linked view");

    let (status, copied) =
        owner_call(&pool, "GET", &format!("/api/blocks/{copy_view}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(copied["data"]["parentId"], json!(copy_page.to_string()));
    assert_eq!(
        copied["data"]["properties"]["filters"][0]["value"],
        json!("open")
    );

    // Independent: changing the copy leaves the original alone.
    set_filters(&pool, copy_view, json!([])).await;
    let (_, original) = stored(&pool, f.view).await.unwrap();
    assert_eq!(original["filters"][0]["value"], json!("open"));
}

#[tokio::test]
async fn a_pasted_linked_view_is_copied_into_the_target_page() {
    let Some(pool) = connect_pool("linked_views").await else {
        return;
    };
    let f = fixture(&pool).await;
    let graph = PermissionGraph::empty();
    let other_page = block_service::create_page(&pool, TEST_USER_ID, &graph)
        .await
        .unwrap()
        .id;
    let (status, body) = owner_call(
        &pool,
        "POST",
        &format!("/api/blocks/{}/linked-view-copy", f.view),
        Some(json!({ "parentId": other_page })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["data"]["parentId"], json!(other_page.to_string()));
    assert_eq!(
        body["data"]["properties"]["sourceCollectionId"],
        json!(f.tasks.to_string())
    );
    assert_ne!(body["data"]["id"], json!(f.view.to_string()));
}
