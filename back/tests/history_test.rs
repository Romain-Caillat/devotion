//! editor/restore-page-history — a page keeps its successive states,
//! grouped per editing session, readable by whoever can read the page.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use devotion_back::services::auth::CallerIdentity;
use devotion_back::services::history_service::{self, HistoryConfig};
use devotion_back::services::pagination::Pagination;
use devotion_back::services::permission_service::PermissionGraph;
use serde_json::json;
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{TEST_USER_ID, connect_pool, read_json};

fn app(pool: PgPool) -> Router {
    let router = Router::new()
        .route(
            "/api/blocks/{id}",
            get(devotion_back::api::rest::blocks::get_block)
                .patch(devotion_back::api::rest::blocks::update_block),
        )
        .route(
            "/api/blocks/{id}/values",
            axum::routing::patch(devotion_back::api::rest::collections::update_entry_values),
        )
        .route(
            "/api/blocks/{id}/history",
            get(devotion_back::api::rest::history::list),
        )
        .route(
            "/api/blocks/{id}/history/{revision_id}",
            get(devotion_back::api::rest::history::get),
        )
        .with_state(pool.clone());
    common::as_test_user(router, pool)
}

fn as_caller(pool: &PgPool, caller: CallerIdentity) -> Router {
    app(pool.clone()).layer(axum::Extension(caller))
}

async fn new_page(pool: &PgPool) -> Uuid {
    devotion_back::services::block_service::create_page(
        pool,
        TEST_USER_ID,
        &PermissionGraph::empty(),
    )
    .await
    .unwrap()
    .id
}

async fn patch(router: Router, id: Uuid, properties: serde_json::Value) -> StatusCode {
    router
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/blocks/{id}"))
                .header("content-type", "application/json")
                .body(Body::from(json!({ "properties": properties }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap()
        .status()
}

async fn fetch(router: Router, uri: String) -> (StatusCode, serde_json::Value) {
    let response = router
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let json = if status == StatusCode::OK {
        read_json(response).await
    } else {
        serde_json::Value::Null
    };
    (status, json)
}

async fn history(pool: &PgPool, id: Uuid) -> Vec<serde_json::Value> {
    let (status, json) = fetch(app(pool.clone()), format!("/api/blocks/{id}/history")).await;
    assert_eq!(status, StatusCode::OK);
    json["data"].as_array().unwrap().clone()
}

fn author_ids(revision: &serde_json::Value) -> Vec<String> {
    revision["authors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["id"].as_str().unwrap().to_string())
        .collect()
}

fn titles(revisions: &[serde_json::Value]) -> Vec<&str> {
    revisions
        .iter()
        .map(|r| r["title"].as_str().unwrap_or(""))
        .collect()
}

/// Pretend every version of this page was made `minutes` earlier.
async fn age(pool: &PgPool, id: Uuid, minutes: i64) {
    sqlx::query(
        "UPDATE block_revisions SET created_at = created_at - make_interval(mins => $2::int),
                                    updated_at = updated_at - make_interval(mins => $2::int)
         WHERE block_id = $1",
    )
    .bind(id)
    .bind(minutes as i32)
    .execute(pool)
    .await
    .unwrap();
}

async fn grant(pool: &PgPool, object: Uuid, relation: &str, user: Uuid) {
    devotion_back::db::permissions::insert_tuple(
        pool, "block", object, relation, "user", user, None,
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn saves_in_one_sitting_make_one_version_after_the_original() {
    let Some(pool) = connect_pool("history").await else {
        return;
    };
    let id = new_page(&pool).await;

    for title in ["D", "Dr", "Draft"] {
        assert_eq!(
            patch(app(pool.clone()), id, json!({ "title": title })).await,
            StatusCode::OK
        );
    }
    let content = json!([{ "type": "p", "children": [{ "text": "hello" }] }]);
    assert_eq!(
        patch(app(pool.clone()), id, json!({ "content": content })).await,
        StatusCode::OK
    );

    let revisions = history(&pool, id).await;
    assert_eq!(
        titles(&revisions),
        ["Draft", ""],
        "the edit, then the page as it was"
    );
    assert_eq!(author_ids(&revisions[0]), [TEST_USER_ID.to_string()]);
    assert!(author_ids(&revisions[1]).is_empty());

    let (_, detail) = fetch(
        app(pool.clone()),
        format!(
            "/api/blocks/{id}/history/{}",
            revisions[0]["id"].as_str().unwrap()
        ),
    )
    .await;
    assert_eq!(detail["data"]["properties"]["content"], content);
    assert_eq!(detail["data"]["previousProperties"]["title"], "");
}

#[tokio::test]
async fn yesterdays_state_is_kept_once_editing_resumes() {
    let Some(pool) = connect_pool("history").await else {
        return;
    };
    let id = new_page(&pool).await;
    patch(app(pool.clone()), id, json!({ "title": "Yesterday" })).await;
    age(&pool, id, 24 * 60).await;

    patch(app(pool.clone()), id, json!({ "title": "Today" })).await;

    let revisions = history(&pool, id).await;
    assert_eq!(titles(&revisions), ["Today", "Yesterday", ""]);
}

#[tokio::test]
async fn editing_together_shares_a_version_but_an_echoed_save_credits_nobody() {
    let Some(pool) = connect_pool("history").await else {
        return;
    };
    let id = new_page(&pool).await;
    let partner = Uuid::new_v4();
    grant(&pool, id, "editor", partner).await;
    let as_partner = || as_caller(&pool, common::user_identity(partner));
    let me = TEST_USER_ID.to_string();

    patch(app(pool.clone()), id, json!({ "title": "Mine" })).await;
    // A second open editor saves the body it just received.
    assert_eq!(
        patch(as_partner(), id, json!({ "title": "Mine" })).await,
        StatusCode::OK
    );
    let revisions = history(&pool, id).await;
    assert_eq!(titles(&revisions), ["Mine", ""]);
    assert_eq!(author_ids(&revisions[0]), std::slice::from_ref(&me));

    // A real edit in the same sitting joins the version.
    patch(as_partner(), id, json!({ "title": "Ours" })).await;
    let revisions = history(&pool, id).await;
    assert_eq!(titles(&revisions), ["Ours", ""]);
    assert_eq!(author_ids(&revisions[0]), [me.clone(), partner.to_string()]);
    assert_eq!(
        revisions[0]["authors"][0]["email"],
        serde_json::Value::Null,
        "not a users row"
    );

    // Later on, it is a version of its own.
    age(&pool, id, 60).await;
    patch(as_partner(), id, json!({ "title": "Theirs" })).await;
    let revisions = history(&pool, id).await;
    assert_eq!(titles(&revisions), ["Theirs", "Ours", ""]);
    assert_eq!(author_ids(&revisions[0]), [partner.to_string()]);
}

#[tokio::test]
async fn favouriting_a_page_is_not_a_version() {
    let Some(pool) = connect_pool("history").await else {
        return;
    };
    let id = new_page(&pool).await;
    patch(
        app(pool.clone()),
        id,
        json!({ "favoritedAt": "2026-09-25T10:00:00Z" }),
    )
    .await;
    assert!(history(&pool, id).await.is_empty());
}

#[tokio::test]
async fn history_follows_read_access_and_refuses_share_links() {
    let Some(pool) = connect_pool("history").await else {
        return;
    };
    let id = new_page(&pool).await;
    patch(app(pool.clone()), id, json!({ "title": "Secret" })).await;
    let revision = history(&pool, id).await[0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let list_uri = format!("/api/blocks/{id}/history");
    let get_uri = format!("/api/blocks/{id}/history/{revision}");

    let stranger = common::user_identity(Uuid::new_v4());
    assert_eq!(
        fetch(as_caller(&pool, stranger.clone()), list_uri.clone())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        fetch(as_caller(&pool, stranger), get_uri.clone()).await.0,
        StatusCode::NOT_FOUND
    );

    let viewer = Uuid::new_v4();
    grant(&pool, id, "viewer", viewer).await;
    let (status, json) = fetch(
        as_caller(&pool, common::user_identity(viewer)),
        get_uri.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["data"]["properties"]["title"], "Secret");
    // Reading is not writing: the viewer still cannot restore.
    assert_eq!(
        patch(
            as_caller(&pool, common::user_identity(viewer)),
            id,
            json!({ "title": "x" })
        )
        .await,
        StatusCode::FORBIDDEN
    );

    let mut guest = common::user_identity(Uuid::new_v4());
    guest.subject_type = devotion_back::services::auth::SubjectType::Guest;
    guest.scoped_blocks = Some(vec![id]);
    assert_eq!(
        fetch(as_caller(&pool, guest.clone()), list_uri).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        fetch(as_caller(&pool, guest), get_uri).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn a_version_only_opens_through_its_own_page() {
    let Some(pool) = connect_pool("history").await else {
        return;
    };
    let mine = new_page(&pool).await;
    let other = new_page(&pool).await;
    patch(app(pool.clone()), other, json!({ "title": "Other" })).await;
    let foreign = history(&pool, other).await[0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let (status, _) = fetch(
        app(pool.clone()),
        format!("/api/blocks/{mine}/history/{foreign}"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn editing_an_entry_value_is_a_version() {
    let Some(pool) = connect_pool("history").await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let collection = devotion_back::services::collection_service::create_database(
        &pool,
        TEST_USER_ID,
        &graph,
        None,
    )
    .await
    .unwrap();
    devotion_back::services::collection_service::add_property(
        &pool,
        collection.id,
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
    let mut values = serde_json::Map::new();
    values.insert("Note".into(), json!("first"));
    let entry = devotion_back::services::collection_service::create_entry(
        &pool,
        collection.id,
        Some("Row".into()),
        values,
        &graph,
    )
    .await
    .unwrap();

    let mut change = serde_json::Map::new();
    change.insert("Note".into(), json!("second"));
    devotion_back::services::collection_service::update_entry_values(
        &pool,
        entry.id,
        change,
        TEST_USER_ID,
    )
    .await
    .unwrap();

    let revisions = history_service::list(&pool, entry.id, &Pagination::parse(None, None).unwrap())
        .await
        .unwrap()
        .items;
    assert_eq!(revisions.len(), 2);
    let newest = history_service::get(&pool, entry.id, revisions[0].id)
        .await
        .unwrap();
    assert_eq!(newest.properties["values"]["Note"], "second");
    assert_eq!(
        newest.previous_properties.unwrap()["values"]["Note"],
        "first"
    );
}

#[tokio::test]
async fn retention_drops_superseded_versions_but_never_the_current_one() {
    let Some(pool) = connect_pool("history").await else {
        return;
    };
    const DAY: i64 = 24 * 60;
    let busy = new_page(&pool).await;
    patch(app(pool.clone()), busy, json!({ "title": "Old" })).await;
    age(&pool, busy, 200 * DAY).await;
    patch(app(pool.clone()), busy, json!({ "title": "Kept" })).await;
    age(&pool, busy, 100 * DAY).await;
    patch(app(pool.clone()), busy, json!({ "title": "Now" })).await;

    let dormant = new_page(&pool).await;
    patch(
        app(pool.clone()),
        dormant,
        json!({ "title": "Untouched for a year" }),
    )
    .await;
    age(&pool, dormant, 365 * DAY).await;

    let forever = HistoryConfig {
        retention_days: None,
    };
    history_service::purge(&pool, &forever, chrono::Utc::now())
        .await
        .unwrap();
    assert_eq!(history(&pool, busy).await.len(), 4, "0 keeps everything");

    let ninety = HistoryConfig {
        retention_days: Some(90),
    };
    history_service::purge(&pool, &ninety, chrono::Utc::now())
        .await
        .unwrap();

    assert_eq!(
        titles(&history(&pool, busy).await),
        ["Now", "Kept"],
        "Kept was current until today, so it is still within retention"
    );
    assert_eq!(
        titles(&history(&pool, dormant).await),
        ["Untouched for a year"]
    );
}

/// Integration: page history x compute-columns x hide-inaccessible.
/// A version of an entry holds stored values only (never a formula
/// result); a reader who cannot see a linked entry does not find the
/// link in an old version either; and restoring goes through the
/// ordinary gated values PATCH, leaving computed columns unstored.
#[tokio::test]
async fn entry_versions_hold_no_computed_value_and_hide_unreadable_links() {
    use devotion_back::services::collection_service;
    let Some(pool) = connect_pool("history").await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let tasks = collection_service::create_database(&pool, TEST_USER_ID, &graph, None)
        .await
        .unwrap()
        .id;
    let secrets = collection_service::create_database(&pool, TEST_USER_ID, &graph, None)
        .await
        .unwrap()
        .id;
    collection_service::add_property(
        &pool,
        tasks,
        "Amount",
        "number",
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
    collection_service::add_property(
        &pool,
        tasks,
        "Double",
        "formula",
        vec![],
        vec![],
        vec![],
        vec![],
        None,
        Some(r#"prop("Amount") * 2"#.into()),
        None,
    )
    .await
    .unwrap();
    collection_service::add_property(
        &pool,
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
    let secret = collection_service::create_entry(
        &pool,
        secrets,
        Some("hidden".into()),
        Default::default(),
        &graph,
    )
    .await
    .unwrap()
    .id;
    let mut values = serde_json::Map::new();
    values.insert("Amount".into(), json!(1));
    values.insert("Link".into(), json!(secret.to_string()));
    let entry = collection_service::create_entry(&pool, tasks, Some("Row".into()), values, &graph)
        .await
        .unwrap()
        .id;

    let values_patch = |router: Router, body: serde_json::Value| async move {
        let res = router
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/blocks/{entry}/values"))
                    .header("content-type", "application/json")
                    .body(Body::from(json!({ "values": body }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = res.status();
        (status, read_json(res).await)
    };
    let (status, _) = values_patch(app(pool.clone()), json!({ "Amount": 5 })).await;
    assert_eq!(status, StatusCode::OK);

    let revisions = history(&pool, entry).await;
    assert_eq!(revisions.len(), 2);
    let oldest = revisions[1]["id"].as_str().unwrap().to_string();
    let newest = revisions[0]["id"].as_str().unwrap().to_string();
    let get_uri = |rev: &str| format!("/api/blocks/{entry}/history/{rev}");

    // The owner's version: stored values only, link included.
    let (_, own) = fetch(app(pool.clone()), get_uri(&newest)).await;
    let own_values = &own["data"]["properties"]["values"];
    assert_eq!(own_values["Amount"], json!(5));
    assert_eq!(own_values["Link"], json!(secret.to_string()));
    assert!(
        own_values.get("Double").is_none(),
        "a version never stores a formula result: {own}"
    );

    // A reader of Tasks who cannot read Secrets: no link, in either
    // the version or the one before it.
    let reader = Uuid::new_v4();
    grant(&pool, tasks, "viewer", reader).await;
    let (status, theirs) = fetch(
        as_caller(&pool, common::user_identity(reader)),
        get_uri(&newest),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(theirs["data"]["properties"]["values"]["Amount"], json!(5));
    assert!(
        theirs["data"]["properties"]["values"].get("Link").is_none(),
        "{theirs}"
    );
    assert!(
        theirs["data"]["previousProperties"]["values"]
            .get("Link")
            .is_none(),
        "{theirs}"
    );
    assert!(
        !theirs.to_string().contains(&secret.to_string()),
        "the hidden id never leaves: {theirs}"
    );

    // Restore the oldest version the way the client does: an ordinary,
    // write-gated values PATCH. A viewer is refused; the owner is not.
    let (_, old) = fetch(app(pool.clone()), get_uri(&oldest)).await;
    assert_eq!(old["data"]["properties"]["values"]["Amount"], json!(1));
    let (status, _) = values_patch(
        as_caller(&pool, common::user_identity(reader)),
        json!({ "Amount": 1 }),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "a reader of the page cannot restore it"
    );
    let (status, restored) = values_patch(app(pool.clone()), json!({ "Amount": 1 })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        restored["data"]["properties"]["values"]["Double"],
        json!(2),
        "computed on read"
    );

    let (raw,): (serde_json::Value,) =
        sqlx::query_as("SELECT properties FROM blocks WHERE id = $1")
            .bind(entry)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(raw["values"]["Amount"], json!(1));
    assert!(
        raw["values"].get("Double").is_none(),
        "computed columns stay out of storage: {raw}"
    );
    assert_eq!(
        raw["values"]["Link"],
        json!(secret.to_string()),
        "the restore kept the link"
    );
    let latest = history(&pool, entry).await;
    let (_, latest) = fetch(
        app(pool.clone()),
        get_uri(latest[0]["id"].as_str().unwrap()),
    )
    .await;
    assert!(
        latest["data"]["properties"]["values"]
            .get("Double")
            .is_none()
    );
}

/// A database with a Select column "Status" (options Open, Done) and a
/// Text column "Note". Returns the collection and the option ids.
async fn status_database(pool: &PgPool) -> (Uuid, Uuid, Uuid) {
    use devotion_back::services::collection_service;
    use devotion_shared::models::property::SelectOption;
    let graph = PermissionGraph::empty();
    let collection = collection_service::create_database(pool, TEST_USER_ID, &graph, None)
        .await
        .unwrap()
        .id;
    let open = SelectOption::new("Open", None);
    let done = SelectOption::new("Done", None);
    let (open_id, done_id) = (open.id, done.id);
    collection_service::add_property(
        pool,
        collection,
        "Status",
        "select",
        vec![],
        vec![],
        vec![],
        vec![open, done],
        None,
        None,
        None,
    )
    .await
    .unwrap();
    collection_service::add_property(
        pool,
        collection,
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
    (collection, open_id, done_id)
}

async fn new_entry(pool: &PgPool, collection: Uuid, status: &str) -> Uuid {
    let mut values = serde_json::Map::new();
    values.insert("Status".into(), json!(status));
    devotion_back::services::collection_service::create_entry(
        pool,
        collection,
        Some("Row".into()),
        values,
        &PermissionGraph::empty(),
    )
    .await
    .unwrap()
    .id
}

async fn set_values(pool: &PgPool, entry: Uuid, values: serde_json::Value) {
    devotion_back::services::collection_service::update_entry_values(
        pool,
        entry,
        values.as_object().unwrap().clone(),
        TEST_USER_ID,
    )
    .await
    .unwrap();
}

async fn rename_options(pool: &PgPool, collection: Uuid, options: &[(Uuid, &str)]) {
    use devotion_shared::models::property::SelectOption;
    let options = options
        .iter()
        .map(|(id, name)| SelectOption {
            id: *id,
            name: name.to_string(),
            color: None,
        })
        .collect();
    devotion_back::services::collection_service::update_property_options(
        pool, collection, "Status", options,
    )
    .await
    .unwrap();
}

async fn version_values(pool: &PgPool, entry: Uuid) -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    for summary in history_service::list(pool, entry, &Pagination::parse(None, None).unwrap())
        .await
        .unwrap()
        .items
    {
        let detail = history_service::get(pool, entry, summary.id).await.unwrap();
        out.push(detail.properties["values"].clone());
    }
    out
}

async fn current_values(pool: &PgPool, entry: Uuid) -> serde_json::Value {
    let (raw,): (serde_json::Value,) =
        sqlx::query_as("SELECT properties FROM blocks WHERE id = $1")
            .bind(entry)
            .fetch_one(pool)
            .await
            .unwrap();
    raw["values"].clone()
}

/// Renaming a Select option relabels the entries' past versions too, so
/// restoring a version from before the rename is accepted.
#[tokio::test]
async fn a_version_from_before_an_option_rename_can_still_be_restored() {
    let Some(pool) = connect_pool("history").await else {
        return;
    };
    let (collection, open, done) = status_database(&pool).await;
    let entry = new_entry(&pool, collection, "Open").await;
    set_values(&pool, entry, json!({ "Status": "Done" })).await;

    rename_options(&pool, collection, &[(open, "To do"), (done, "Done")]).await;

    let versions = version_values(&pool, entry).await;
    assert_eq!(versions.len(), 2);
    assert_eq!(
        versions[1]["Status"],
        json!("To do"),
        "the old version follows the rename"
    );

    // Restore it the way the client does: the version's values, PATCHed.
    let res = app(pool.clone())
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/blocks/{entry}/values"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "values": { "Status": versions[1]["Status"] } }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(current_values(&pool, entry).await["Status"], json!("To do"));
}

/// The entry's newest version stays equal to what the entry holds: the
/// rename does not show up as a change nobody made.
#[tokio::test]
async fn an_option_rename_leaves_no_phantom_change_in_history() {
    let Some(pool) = connect_pool("history").await else {
        return;
    };
    let (collection, open, done) = status_database(&pool).await;
    let entry = new_entry(&pool, collection, "Open").await;
    set_values(&pool, entry, json!({ "Note": "started" })).await;

    rename_options(&pool, collection, &[(open, "To do"), (done, "Done")]).await;

    let versions = version_values(&pool, entry).await;
    assert_eq!(versions.len(), 2, "a relabel is not a new version");
    assert_eq!(versions[0], current_values(&pool, entry).await);
    assert_eq!(versions[0]["Status"], json!("To do"));
}

/// Swapping two option names swaps them everywhere; no entry or version
/// is renamed twice and ends up merged into the other option.
#[tokio::test]
async fn swapping_two_option_names_does_not_merge_them() {
    let Some(pool) = connect_pool("history").await else {
        return;
    };
    let (collection, open, done) = status_database(&pool).await;
    let was_open = new_entry(&pool, collection, "Open").await;
    let was_done = new_entry(&pool, collection, "Done").await;
    set_values(&pool, was_open, json!({ "Note": "a" })).await;
    set_values(&pool, was_done, json!({ "Note": "b" })).await;

    rename_options(&pool, collection, &[(open, "Done"), (done, "Open")]).await;

    assert_eq!(
        current_values(&pool, was_open).await["Status"],
        json!("Done")
    );
    assert_eq!(
        current_values(&pool, was_done).await["Status"],
        json!("Open")
    );
    for v in version_values(&pool, was_open).await {
        assert_eq!(v["Status"], json!("Done"), "{v}");
    }
    for v in version_values(&pool, was_done).await {
        assert_eq!(v["Status"], json!("Open"), "{v}");
    }
}
