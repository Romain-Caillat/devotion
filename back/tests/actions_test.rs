//! editor/run-action-buttons — `POST /api/blocks/{hostId}/actions/run`.
//!
//! Fixture: a person (`owner`) with a page `Home` holding the button and
//! a database `Meetings` (Date: date, Status: text). A second person
//! gets some role per test.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::post;
use devotion_back::services::auth::CallerIdentity;
use devotion_back::services::permission_service::PermissionGraph;
use devotion_back::services::{block_service, collection_service};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{connect_pool, user_identity};

fn app(pool: &PgPool, who: &CallerIdentity) -> Router {
    use devotion_back::api::rest::actions;
    let router = Router::new()
        .route("/api/blocks/{id}/actions/run", post(actions::run))
        .with_state(pool.clone())
        .layer(axum::Extension(who.clone()));
    common::as_test_user(router, pool.clone())
}

async fn run(pool: &PgPool, who: &CallerIdentity, host: Uuid, body: Value) -> (StatusCode, Value) {
    let req = Request::builder()
        .method("POST")
        .uri(format!("/api/blocks/{host}/actions/run"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app(pool, who).oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), common::MAX_TEST_BODY)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn program(steps: Value) -> Value {
    json!({
        "label": "New meeting",
        "actions": { "version": 1, "steps": steps },
        "clock": {
            "today": "2026-09-27",
            "now": "2026-09-27T00:30:00+02:00",
            "todayText": "27 September 2026",
            "nowText": "27 September 2026 00:30"
        }
    })
}

async fn person(pool: &PgPool, name: &str) -> Uuid {
    let id = common::create_user(
        pool,
        &format!("actions-{}@example.test", Uuid::new_v4()),
        false,
    )
    .await;
    sqlx::query("UPDATE users SET name = $2 WHERE id = $1")
        .bind(id)
        .bind(name)
        .execute(pool)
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

struct Fixture {
    owner: Uuid,
    home: Uuid,
    meetings: Uuid,
}

async fn fixture(pool: &PgPool) -> Fixture {
    let owner = person(pool, "Romain").await;
    let graph = PermissionGraph::empty();
    let home = block_service::create_page(pool, owner, &graph)
        .await
        .unwrap()
        .id;
    let meetings = collection_service::create_database(pool, owner, &graph, None)
        .await
        .unwrap()
        .id;
    for (name, ty) in [("Date", "date"), ("Status", "text")] {
        collection_service::add_property(
            pool,
            meetings,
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
    Fixture {
        owner,
        home,
        meetings,
    }
}

async fn block(pool: &PgPool, id: Uuid) -> Value {
    let row: (Value, bool) = sqlx::query_as("SELECT properties, alive FROM blocks WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap();
    json!({ "properties": row.0, "alive": row.1 })
}

async fn entries_of(pool: &PgPool, database: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM blocks WHERE parent_id = $1 AND type = 'page' AND alive",
    )
    .bind(database)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn last_audit(pool: &PgPool, host: Uuid) -> (String, Value) {
    sqlx::query_as(
        "SELECT event, details FROM audit_events WHERE object_id = $1 ORDER BY occurred_at DESC, id DESC LIMIT 1",
    )
    .bind(host)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn agenda() -> Value {
    json!([
        { "type": "h2", "id": "n1", "children": [{ "text": "Agenda {date}" }] },
        { "type": "p", "children": [{ "text": "Taken by {me}" }] }
    ])
}

#[tokio::test]
async fn new_meeting_creates_the_entry_fills_it_and_opens_it() {
    let Some(pool) = connect_pool("actions").await else {
        return;
    };
    let f = fixture(&pool).await;
    let (status, body) = run(
        &pool,
        &user_identity(f.owner),
        f.home,
        program(json!([
            { "type": "createEntry", "id": "a", "databaseId": f.meetings,
              "title": "Meeting {today}", "values": { "Date": "{today}", "Status": "Planned" } },
            { "type": "insertContent", "id": "b", "target": { "kind": "previous" }, "content": agenda() },
            { "type": "open", "id": "c", "target": { "kind": "previous" } }
        ])),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let data = &body["data"];
    assert_eq!(data["outcome"], "done", "{body}");
    let entry: Uuid = data["steps"][0]["blockId"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(data["open"], json!({ "kind": "page", "pageId": entry }));

    let stored = block(&pool, entry).await;
    let props = &stored["properties"];
    assert_eq!(props["title"], "Meeting 27 September 2026");
    // The clicker's day, not the server's UTC one (still the 26th).
    assert_eq!(props["values"]["Date"], "2026-09-27T00:00:00Z");
    assert_eq!(props["values"]["Status"], "Planned");
    let content = props["content"].as_array().unwrap();
    assert_eq!(
        content.len(),
        2,
        "the blank first line is replaced: {content:?}"
    );
    assert_eq!(
        content[0]["children"][0]["text"],
        "Agenda 27 September 2026"
    );
    assert_eq!(content[1]["children"][0]["text"], "Taken by Romain");
    assert!(content[0].get("id").is_none(), "copied nodes are new nodes");

    let (event, details) = last_audit(&pool, f.home).await;
    assert_eq!(event, "action_run");
    assert_eq!(details["outcome"], "done");
    assert_eq!(details["label"], "New meeting");
}

#[tokio::test]
async fn insert_here_hands_the_nodes_to_the_editor_and_leaves_the_body_alone() {
    let Some(pool) = connect_pool("actions").await else {
        return;
    };
    let f = fixture(&pool).await;
    let before = block(&pool, f.home).await["properties"]["content"].clone();
    let (status, body) = run(
        &pool,
        &user_identity(f.owner),
        f.home,
        program(json!([
            { "type": "insertContent", "id": "a", "target": { "kind": "here" }, "content": agenda() }
        ])),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let insert = &body["data"]["steps"][0]["insert"];
    assert_eq!(insert[0]["children"][0]["text"], "Agenda 27 September 2026");
    assert_eq!(block(&pool, f.home).await["properties"]["content"], before);
}

#[tokio::test]
async fn a_template_page_is_copied_under_the_chosen_page_with_a_new_title() {
    let Some(pool) = connect_pool("actions").await else {
        return;
    };
    let f = fixture(&pool).await;
    let graph = PermissionGraph::empty();
    let template = block_service::create_page(&pool, f.owner, &graph)
        .await
        .unwrap()
        .id;
    block_service::update_block_properties(
        &pool,
        template,
        json!({ "title": "Weekly review", "content": agenda() }),
        f.owner,
    )
    .await
    .unwrap();
    let (status, body) = run(
        &pool,
        &user_identity(f.owner),
        f.home,
        program(json!([
            { "type": "duplicatePage", "id": "a", "templateId": template, "parentId": f.home,
              "title": "Review {today}" }
        ])),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["outcome"], "done", "{body}");
    let copy: Uuid = body["data"]["steps"][0]["blockId"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let (parent, props): (Option<Uuid>, Value) =
        sqlx::query_as("SELECT parent_id, properties FROM blocks WHERE id = $1")
            .bind(copy)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(parent, Some(f.home));
    assert_eq!(props["title"], "Review 27 September 2026");
    assert_eq!(
        props["content"][0]["children"][0]["text"], "Agenda {date}",
        "a copy keeps its text"
    );
}

#[tokio::test]
async fn a_template_holding_a_database_is_refused_with_its_own_reason() {
    let Some(pool) = connect_pool("actions").await else {
        return;
    };
    let f = fixture(&pool).await;
    let graph = PermissionGraph::empty();
    let template = block_service::create_page(&pool, f.owner, &graph)
        .await
        .unwrap()
        .id;
    collection_service::create_database(&pool, f.owner, &graph, Some(template))
        .await
        .unwrap();
    let (_, body) = run(
        &pool,
        &user_identity(f.owner),
        f.home,
        program(json!([{ "type": "duplicatePage", "id": "a", "templateId": template }])),
    )
    .await;
    assert_eq!(body["data"]["outcome"], "failed", "{body}");
    assert_eq!(body["data"]["steps"][0]["code"], "ACTION_CANNOT_COPY_PAGE");
}

#[tokio::test]
async fn a_button_in_an_entry_sets_that_entrys_property_and_not_a_plain_pages() {
    let Some(pool) = connect_pool("actions").await else {
        return;
    };
    let f = fixture(&pool).await;
    let graph = PermissionGraph::build_from_db(&pool).await.unwrap();
    let entry = collection_service::create_entry(
        &pool,
        f.meetings,
        Some("Kick-off".into()),
        serde_json::Map::new(),
        &graph,
    )
    .await
    .unwrap()
    .id;
    let set_done = program(json!([
        { "type": "setProperty", "id": "a", "target": { "kind": "here" }, "property": "status", "value": "Done" },
        { "type": "setProperty", "id": "b", "target": { "kind": "previous" }, "property": "Date", "value": "{now}" }
    ]));
    let (status, body) = run(&pool, &user_identity(f.owner), entry, set_done.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["outcome"], "done", "{body}");
    let values = block(&pool, entry).await["properties"]["values"].clone();
    assert_eq!(values["Status"], "Done");
    assert_eq!(values["Date"], "2026-09-26T22:30:00Z");

    let (_, body) = run(&pool, &user_identity(f.owner), f.home, set_done).await;
    assert_eq!(body["data"]["outcome"], "failed");
    assert_eq!(body["data"]["steps"][0]["code"], "ACTION_NOT_AN_ENTRY");
}

#[tokio::test]
async fn a_refused_step_stops_the_run_and_what_ran_stays_done() {
    let Some(pool) = connect_pool("actions").await else {
        return;
    };
    let f = fixture(&pool).await;
    let guest = person(&pool, "Alex").await;
    share(&pool, f.home, "editor", guest).await;
    share(&pool, f.meetings, "viewer", guest).await;
    let (status, body) = run(
        &pool,
        &user_identity(guest),
        f.home,
        program(json!([
            { "type": "insertContent", "id": "a", "target": { "kind": "page", "pageId": f.home }, "content": agenda() },
            { "type": "createEntry", "id": "b", "databaseId": f.meetings },
            { "type": "open", "id": "c", "target": { "kind": "previous" } }
        ])),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let data = &body["data"];
    assert_eq!(data["outcome"], "failed");
    assert_eq!(data["failedStep"], 2);
    let statuses: Vec<&str> = data["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["status"].as_str().unwrap())
        .collect();
    assert_eq!(statuses, ["done", "failed", "skipped"]);
    assert_eq!(data["steps"][1]["code"], "INSUFFICIENT_ROLE");
    assert!(data.get("open").is_none(), "a failed run opens nothing");
    assert_eq!(entries_of(&pool, f.meetings).await, 0);
    let content = block(&pool, f.home).await["properties"]["content"].clone();
    assert_eq!(
        content[0]["children"][0]["text"], "Agenda 27 September 2026",
        "step 1 stays done"
    );

    let (event, details) = last_audit(&pool, f.home).await;
    assert_eq!(event, "action_run");
    assert_eq!(details["outcome"], "failed");
    assert_eq!(details["failedStep"], 2);
    assert_eq!(details["failedType"], "createEntry");
}

#[tokio::test]
async fn a_deleted_database_and_an_unreadable_one_fail_the_same_way() {
    let Some(pool) = connect_pool("actions").await else {
        return;
    };
    let f = fixture(&pool).await;
    let create = program(json!([{ "type": "createEntry", "id": "a", "databaseId": f.meetings }]));

    let stranger = person(&pool, "Sam").await;
    share(&pool, f.home, "viewer", stranger).await;
    let (_, unreadable) = run(&pool, &user_identity(stranger), f.home, create.clone()).await;

    block_service::delete_block(&pool, f.meetings)
        .await
        .unwrap();
    let (_, deleted) = run(&pool, &user_identity(f.owner), f.home, create).await;

    assert_eq!(unreadable["data"]["steps"][0]["code"], "NOT_FOUND");
    assert_eq!(deleted["data"]["steps"][0]["code"], "NOT_FOUND");
}

#[tokio::test]
async fn a_host_the_clicker_cannot_read_is_not_found() {
    let Some(pool) = connect_pool("actions").await else {
        return;
    };
    let f = fixture(&pool).await;
    let stranger = person(&pool, "Sam").await;
    let (status, _) = run(
        &pool,
        &user_identity(stranger),
        f.home,
        program(json!([{ "type": "open", "id": "a", "target": { "kind": "url", "url": "https://example.test" } }])),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_address_opens_only_over_http() {
    let Some(pool) = connect_pool("actions").await else {
        return;
    };
    let f = fixture(&pool).await;
    let who = user_identity(f.owner);
    let (status, body) = run(
        &pool,
        &who,
        f.home,
        program(json!([{ "type": "open", "id": "a", "target": { "kind": "url", "url": "https://example.test/x" } }])),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["data"]["open"],
        json!({ "kind": "url", "url": "https://example.test/x" })
    );

    let (status, _) = run(
        &pool,
        &who,
        f.home,
        program(json!([{ "type": "open", "id": "a", "target": { "kind": "url", "url": "javascript:alert(1)" } }])),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

/// A template page owned by `owner`, holding `content`.
async fn template_page(pool: &PgPool, owner: Uuid, content: Value) -> Uuid {
    let graph = PermissionGraph::empty();
    let template = block_service::create_page(pool, owner, &graph)
        .await
        .unwrap()
        .id;
    block_service::update_block_properties(
        pool,
        template,
        json!({ "title": "Agenda", "content": content }),
        owner,
    )
    .await
    .unwrap();
    template
}

#[tokio::test]
async fn a_template_page_fills_the_new_entry_with_its_current_body() {
    let Some(pool) = connect_pool("actions").await else {
        return;
    };
    let f = fixture(&pool).await;
    let mut body = agenda().as_array().unwrap().clone();
    body.push(json!({ "type": "linked_view", "linkedViewId": "v", "children": [{ "text": "" }] }));
    let template = template_page(&pool, f.owner, json!(body)).await;
    // Changed again after the button was set up, through its live
    // document: the run takes the body as it is now.
    let docs = devotion_back::services::live_doc_service::LiveDocs::global();
    docs.join(&pool, template).await.unwrap();
    docs.leave(template).await;
    let mut edited = body.clone();
    edited.insert(
        0,
        json!({ "type": "p", "children": [{ "text": "Room {me}" }] }),
    );
    docs.write_body(&pool, template, None, &edited, f.owner)
        .await
        .unwrap();

    let (status, body) = run(
        &pool,
        &user_identity(f.owner),
        f.home,
        program(json!([
            { "type": "createEntry", "id": "a", "databaseId": f.meetings, "title": "Meeting" },
            { "type": "insertTemplate", "id": "b", "target": { "kind": "previous" }, "templateId": template }
        ])),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["outcome"], "done", "{body}");
    let entry: Uuid = body["data"]["steps"][0]["blockId"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let content = block(&pool, entry).await["properties"]["content"]
        .as_array()
        .unwrap()
        .clone();
    let texts: Vec<&str> = content
        .iter()
        .map(|n| n["children"][0]["text"].as_str().unwrap())
        .collect();
    assert_eq!(
        texts,
        ["Room Romain", "Agenda 27 September 2026", "Taken by Romain"],
        "{content:?}"
    );
    assert!(
        content.iter().all(|n| n.get("id").is_none()),
        "copied nodes are new nodes"
    );
    // The template itself keeps its variables.
    let kept = block(&pool, template).await["properties"]["content"].clone();
    assert_eq!(kept[1]["children"][0]["text"], "Agenda {date}");
}

#[tokio::test]
async fn a_template_inserted_here_goes_back_to_the_editor() {
    let Some(pool) = connect_pool("actions").await else {
        return;
    };
    let f = fixture(&pool).await;
    let template = template_page(&pool, f.owner, agenda()).await;
    let before = block(&pool, f.home).await["properties"]["content"].clone();
    let (_, body) = run(
        &pool,
        &user_identity(f.owner),
        f.home,
        program(json!([
            { "type": "insertTemplate", "id": "a", "target": { "kind": "here" }, "templateId": template }
        ])),
    )
    .await;
    let insert = &body["data"]["steps"][0]["insert"];
    assert_eq!(
        insert[0]["children"][0]["text"], "Agenda 27 September 2026",
        "{body}"
    );
    assert_eq!(block(&pool, f.home).await["properties"]["content"], before);
}

#[tokio::test]
async fn an_unreadable_or_deleted_template_fails_as_not_found_and_writes_nothing() {
    let Some(pool) = connect_pool("actions").await else {
        return;
    };
    let f = fixture(&pool).await;
    let guest = person(&pool, "Alex").await;
    share(&pool, f.home, "editor", guest).await;
    let private = template_page(&pool, f.owner, agenda()).await;
    let insert = |template: Uuid| {
        program(json!([
            { "type": "insertTemplate", "id": "a", "target": { "kind": "page", "pageId": f.home }, "templateId": template }
        ]))
    };
    let before = block(&pool, f.home).await["properties"]["content"].clone();

    let (_, unreadable) = run(&pool, &user_identity(guest), f.home, insert(private)).await;
    assert_eq!(unreadable["data"]["outcome"], "failed", "{unreadable}");
    assert_eq!(unreadable["data"]["steps"][0]["code"], "NOT_FOUND");

    block_service::delete_block(&pool, private).await.unwrap();
    let (_, deleted) = run(&pool, &user_identity(f.owner), f.home, insert(private)).await;
    assert_eq!(
        deleted["data"]["steps"][0]["code"], "NOT_FOUND",
        "{deleted}"
    );

    assert_eq!(block(&pool, f.home).await["properties"]["content"], before);
}

#[tokio::test]
async fn a_readable_template_still_needs_the_right_to_edit_the_target() {
    let Some(pool) = connect_pool("actions").await else {
        return;
    };
    let f = fixture(&pool).await;
    let guest = person(&pool, "Alex").await;
    let template = template_page(&pool, f.owner, agenda()).await;
    share(&pool, template, "viewer", guest).await;
    share(&pool, f.home, "viewer", guest).await;
    let before = block(&pool, f.home).await["properties"]["content"].clone();
    let (_, body) = run(
        &pool,
        &user_identity(guest),
        f.home,
        program(json!([
            { "type": "insertTemplate", "id": "a", "target": { "kind": "page", "pageId": f.home }, "templateId": template }
        ])),
    )
    .await;
    assert_eq!(
        body["data"]["steps"][0]["code"], "INSUFFICIENT_ROLE",
        "{body}"
    );
    assert_eq!(block(&pool, f.home).await["properties"]["content"], before);
}
