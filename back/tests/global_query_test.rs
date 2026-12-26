//! global-query/query-across-databases — the HTTP routes over the
//! semantic index, with the permission graph rebuilt from the database
//! for every request. Content is written with plain SQL: the index
//! trigger fills the index exactly as it does for the API's writes.
//!
//! Each test works in its own far-future year so parallel tests (and
//! the semantic index suite) never see each other's rows.

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::routing::{get, post};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{connect_pool, read_json, user_identity};

use devotion_back::api::rest;
use devotion_back::middleware::auth::{DeviceRoute, device_route};
use devotion_back::services::permission_service::{PermissionGraph, PermissionGraphExt};

/// The caller is named by `x-test-user`; without it there is no
/// identity at all.
fn app(pool: PgPool) -> Router {
    use axum::extract::Request as AxumRequest;
    use axum::middleware::Next;
    let graph_pool = pool.clone();
    Router::new()
        .route("/api/global-query", post(rest::global_query::query))
        .route(
            "/api/global-query/sources",
            get(rest::global_query::sources),
        )
        .with_state(pool)
        .layer(axum::middleware::from_fn(
            move |mut req: AxumRequest, next: Next| {
                let pool = graph_pool.clone();
                async move {
                    let user = req
                        .headers()
                        .get("x-test-user")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.parse::<Uuid>().ok());
                    if let Some(user) = user {
                        req.extensions_mut().insert(user_identity(user));
                    }
                    let graph = PermissionGraph::build_from_db(&pool).await.expect("graph");
                    req.extensions_mut()
                        .insert::<PermissionGraphExt>(std::sync::Arc::new(graph));
                    next.run(req).await
                }
            },
        ))
}

async fn call(
    pool: &PgPool,
    user: Option<Uuid>,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    if let Some(u) = user {
        req = req.header("x-test-user", u.to_string());
    }
    let req = match body {
        Some(b) => req
            .header("content-type", "application/json")
            .body(Body::from(b.to_string()))
            .unwrap(),
        None => req.body(Body::empty()).unwrap(),
    };
    let res = app(pool.clone()).oneshot(req).await.unwrap();
    let status = res.status();
    let body = read_json(res).await;
    (status, body)
}

async fn query(pool: &PgPool, user: Uuid, body: Value) -> (StatusCode, Value) {
    call(
        pool,
        Some(user),
        Method::POST,
        "/api/global-query",
        Some(body),
    )
    .await
}

async fn grant(pool: &PgPool, block: Uuid, relation: &str, user: Uuid) {
    sqlx::query(
        "INSERT INTO permissions (object_type, object_id, relation, subject_type, subject_id) \
         VALUES ('block', $1, $2, 'user', $3)",
    )
    .bind(block)
    .bind(relation)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
}

/// A database owned by `owner` with this schema.
async fn database(pool: &PgPool, owner: Uuid, title: &str, schema: Value) -> Uuid {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO blocks (type, properties) VALUES ('collection', $1) RETURNING id",
    )
    .bind(json!({ "title": title, "schema": schema }))
    .fetch_one(pool)
    .await
    .unwrap();
    grant(pool, id, "owner", owner).await;
    id
}

async fn entry(pool: &PgPool, db: Uuid, title: &str, values: Value) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO blocks (type, parent_id, properties) VALUES ('page', $1, $2) RETURNING id",
    )
    .bind(db)
    .bind(json!({ "title": title, "values": values }))
    .fetch_one(pool)
    .await
    .unwrap()
}

fn tagged(name: &str, ty: &str, tag: &str) -> Value {
    json!({ "name": name, "type": ty, "semanticTags": [tag] })
}

fn year(y: u32) -> Value {
    json!([
        { "kind": "date", "op": "gte", "value": format!("{y}-01-01T00:00:00Z") },
        { "kind": "date", "op": "lt", "value": format!("{}-01-01T00:00:00Z", y + 1) },
    ])
}

fn titles(body: &Value) -> Vec<String> {
    body["data"]["matches"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["entryTitle"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn one_question_over_three_databases_gives_one_answer_without_what_the_reader_cannot_see() {
    let Some(pool) = connect_pool("global_query").await else {
        return;
    };
    let alice = Uuid::new_v4();
    let bob = Uuid::new_v4();
    // Three databases, three different names for "the date it is due".
    let bills = database(
        &pool,
        alice,
        "Bills",
        json!([tagged("Due", "date", "is-deadline")]),
    )
    .await;
    let admin = database(
        &pool,
        alice,
        "Admin",
        json!([tagged("Deadline", "date", "is-deadline")]),
    )
    .await;
    let bobs = database(
        &pool,
        bob,
        "Bob's",
        json!([tagged("When", "date", "is-deadline")]),
    )
    .await;
    entry(
        &pool,
        bills,
        "Electricity",
        json!({ "Due": "2397-03-10T00:00:00Z" }),
    )
    .await;
    entry(
        &pool,
        admin,
        "Passport",
        json!({ "Deadline": "2397-02-01T00:00:00Z" }),
    )
    .await;
    entry(
        &pool,
        bobs,
        "Bob's secret",
        json!({ "When": "2397-02-15T00:00:00Z" }),
    )
    .await;
    entry(
        &pool,
        bills,
        "Last year",
        json!({ "Due": "2396-12-31T00:00:00Z" }),
    )
    .await;

    let body = json!({ "tags": ["is-deadline"], "conditions": year(2397) });
    let (status, res) = query(&pool, alice, body.clone()).await;
    assert_eq!(status, StatusCode::OK, "{res}");
    // One list, in date order, across databases; Bob's entry absent.
    assert_eq!(titles(&res), vec!["Passport", "Electricity"]);
    let dbs: Vec<&str> = res["data"]["databases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["title"].as_str().unwrap())
        .collect();
    assert_eq!(dbs.len(), 2);
    assert!(dbs.contains(&"Bills") && dbs.contains(&"Admin"));
    assert_eq!(res["data"]["truncated"], false);

    // Bob sees only his own; a stranger sees nothing.
    let (_, res) = query(&pool, bob, body.clone()).await;
    assert_eq!(titles(&res), vec!["Bob's secret"]);
    let (_, res) = query(&pool, Uuid::new_v4(), body.clone()).await;
    assert!(titles(&res).is_empty());
    assert!(res["data"]["databases"].as_array().unwrap().is_empty());

    // Once Bob shares his database, Alice's answer includes it.
    grant(&pool, bobs, "viewer", alice).await;
    let (_, res) = query(&pool, alice, body).await;
    assert_eq!(
        titles(&res),
        vec!["Passport", "Bob's secret", "Electricity"]
    );
}

#[tokio::test]
async fn comparison_operators_work_on_dates_numbers_and_text() {
    let Some(pool) = connect_pool("global_query").await else {
        return;
    };
    let me = Uuid::new_v4();
    let db = database(
        &pool,
        me,
        "Mixed",
        json!([
            tagged("Due", "date", "is-deadline"),
            tagged("Cost", "number", "is-amount"),
            tagged("Place", "text", "is-location"),
        ]),
    )
    .await;
    entry(
        &pool,
        db,
        "a",
        json!({ "Due": "2398-01-05T00:00:00Z", "Cost": 10, "Place": "Paris 100% centre" }),
    )
    .await;
    entry(
        &pool,
        db,
        "b",
        json!({ "Due": "2398-01-06T00:00:00Z", "Cost": 25.5, "Place": "Lyon" }),
    )
    .await;
    entry(
        &pool,
        db,
        "c",
        json!({ "Due": "2398-01-07T00:00:00Z", "Cost": 99, "Place": "Paris 1000 nord" }),
    )
    .await;

    let q = |tag: &str, conditions: Value| json!({ "tags": [tag], "conditions": conditions });
    let (_, r) = query(
        &pool,
        me,
        q(
            "is-deadline",
            json!([
                { "kind": "date", "op": "eq", "value": "2398-01-06T00:00:00Z" }
            ]),
        ),
    )
    .await;
    assert_eq!(titles(&r), vec!["b"]);
    let (_, r) = query(
        &pool,
        me,
        q(
            "is-deadline",
            json!([
                { "kind": "date", "op": "gt", "value": "2398-01-05T00:00:00Z" },
                { "kind": "date", "op": "lte", "value": "2398-01-07T00:00:00Z" }
            ]),
        ),
    )
    .await;
    assert_eq!(titles(&r), vec!["b", "c"]);

    let (_, r) = query(
        &pool,
        me,
        q(
            "is-amount",
            json!([
                { "kind": "number", "op": "gte", "value": "25.5" }
            ]),
        ),
    )
    .await;
    assert_eq!(titles(&r), vec!["b", "c"]);
    assert_eq!(r["data"]["matches"][0]["valueNumber"], "25.5");
    let (_, r) = query(
        &pool,
        me,
        q(
            "is-amount",
            json!([
                { "kind": "number", "op": "ne", "value": "25.5" },
                { "kind": "number", "op": "lt", "value": "100" }
            ]),
        ),
    )
    .await;
    assert_eq!(titles(&r), vec!["a", "c"]);

    // `%` is literal: "100%" matches only "Paris 100% centre".
    let (_, r) = query(
        &pool,
        me,
        q(
            "is-location",
            json!([
                { "kind": "text", "op": "contains", "value": "100%" }
            ]),
        ),
    )
    .await;
    assert_eq!(titles(&r), vec!["a"]);
    let (_, r) = query(
        &pool,
        me,
        q(
            "is-location",
            json!([
                { "kind": "text", "op": "contains", "value": "PARIS" }
            ]),
        ),
    )
    .await;
    // Text order follows the database collation: compare as a set.
    let mut got = titles(&r);
    got.sort();
    assert_eq!(got, vec!["a", "c"]);
    let (_, r) = query(
        &pool,
        me,
        q(
            "is-location",
            json!([
                { "kind": "text", "op": "eq", "value": "Lyon" }
            ]),
        ),
    )
    .await;
    assert_eq!(titles(&r), vec!["b"]);

    // A date condition never matches an amount: nothing comes back.
    let (_, r) = query(&pool, me, q("is-amount", year(2398))).await;
    assert!(titles(&r).is_empty());

    // Several tags at once, and the limit reports truncation.
    let (_, r) = query(
        &pool,
        me,
        json!({ "tags": ["is-amount", "is-deadline"], "limit": 4 }),
    )
    .await;
    assert_eq!(r["data"]["matches"].as_array().unwrap().len(), 4);
    assert_eq!(r["data"]["truncated"], true);
}

#[tokio::test]
async fn a_trashed_entry_or_database_drops_out() {
    let Some(pool) = connect_pool("global_query").await else {
        return;
    };
    let me = Uuid::new_v4();
    let db = database(&pool, me, "T", json!([tagged("Due", "date", "is-event")])).await;
    let gone = entry(&pool, db, "gone", json!({ "Due": "2399-01-01T00:00:00Z" })).await;
    entry(&pool, db, "kept", json!({ "Due": "2399-01-02T00:00:00Z" })).await;
    sqlx::query("UPDATE blocks SET alive = false WHERE id = $1")
        .bind(gone)
        .execute(&pool)
        .await
        .unwrap();
    let body = json!({ "tags": ["is-event"], "conditions": year(2399) });
    let (_, r) = query(&pool, me, body.clone()).await;
    assert_eq!(titles(&r), vec!["kept"]);
    sqlx::query("UPDATE blocks SET alive = false WHERE id = $1")
        .bind(db)
        .execute(&pool)
        .await
        .unwrap();
    let (_, r) = query(&pool, me, body).await;
    assert!(titles(&r).is_empty());
}

#[tokio::test]
async fn bad_requests_are_refused_and_anonymous_callers_are_not_let_in() {
    let Some(pool) = connect_pool("global_query").await else {
        return;
    };
    let me = Uuid::new_v4();
    for body in [
        json!({ "tags": [] }),
        json!({ "tags": ["is-birthday"] }),
        json!({ "tags": ["is-deadline"], "conditions": [{ "kind": "date", "op": "gte", "value": "tomorrow" }] }),
        json!({ "tags": ["is-deadline"], "conditions": [{ "kind": "date", "op": "contains", "value": "2026-01-01T00:00:00Z" }] }),
        json!({ "tags": ["is-amount"], "conditions": [{ "kind": "number", "op": "gt", "value": "ten" }] }),
        json!({ "tags": ["is-amount"], "conditions": [{ "kind": "colour", "op": "eq", "value": "red" }] }),
        json!({ "tags": ["is-deadline"], "extra": true }),
    ] {
        let (status, res) = query(&pool, me, body.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body} -> {res}");
    }
    let (status, _) = call(
        &pool,
        me.into(),
        Method::GET,
        "/api/global-query/sources?tags=nope",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = call(
        &pool,
        None,
        Method::POST,
        "/api/global-query",
        Some(json!({ "tags": ["is-deadline"] })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(
        &pool,
        None,
        Method::GET,
        "/api/global-query/sources?tags=is-deadline",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // A restricted wall reaches neither route.
    assert_eq!(
        device_route(&Method::POST, "/api/global-query"),
        DeviceRoute::Hidden
    );
    assert_eq!(
        device_route(&Method::GET, "/api/global-query/sources"),
        DeviceRoute::Hidden
    );
}

#[tokio::test]
async fn sources_list_the_readable_databases_that_carry_the_tags() {
    let Some(pool) = connect_pool("global_query").await else {
        return;
    };
    let me = Uuid::new_v4();
    let other = Uuid::new_v4();
    let mine = database(&pool, me, "Mine", json!([
        tagged("Due", "date", "is-deadline"),
        { "name": "Notes", "type": "text" },
        { "name": "Secret", "type": "date", "semanticTags": ["is-event"], "decorators": ["zero-knowledge"] },
    ])).await;
    let shared = database(
        &pool,
        other,
        "Shared",
        json!([tagged("On", "date", "is-event")]),
    )
    .await;
    grant(&pool, shared, "viewer", me).await;
    database(
        &pool,
        other,
        "Hidden",
        json!([tagged("On", "date", "is-event")]),
    )
    .await;
    database(
        &pool,
        me,
        "Untagged",
        json!([{ "name": "Due", "type": "date" }]),
    )
    .await;

    let (status, r) = call(
        &pool,
        Some(me),
        Method::GET,
        "/api/global-query/sources?tags=is-deadline,is-event",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    let list = r["data"].as_array().unwrap();
    let by_title = |t: &str| list.iter().find(|s| s["title"] == t);
    assert_eq!(list.len(), 2, "{r}");
    let m = by_title("Mine").unwrap();
    assert_eq!(m["id"], mine.to_string());
    assert_eq!(m["canWrite"], true);
    // Only the tagged, indexed property: never the zero-knowledge one.
    assert_eq!(
        m["properties"],
        json!([{ "name": "Due", "type": "date", "tags": ["is-deadline"] }])
    );
    assert_eq!(by_title("Shared").unwrap()["canWrite"], false);
}

#[tokio::test]
async fn a_date_known_by_its_hint_only_says_so() {
    let Some(pool) = connect_pool("global_query").await else {
        return;
    };
    let owner = Uuid::new_v4();
    let db = database(
        &pool,
        owner,
        "Papers",
        json!([tagged("Expiry", "date", "is-deadline")]),
    )
    .await;
    entry(
        &pool,
        db,
        "Card",
        json!({ "Expiry": "2391-01-05T00:00:00Z" }),
    )
    .await;
    entry(
        &pool,
        db,
        "Passport",
        json!({ "Expiry": { "v": 1, "level": "secret", "alg": "A256GCM", "kv": 1,
            "iv": "AAAAAAAAAAAAAAAA", "ct": "Y2lwaGVy", "preview": "2391-02-05T00:00:00Z" } }),
    )
    .await;
    let (status, body) = query(
        &pool,
        owner,
        json!({ "tags": ["is-deadline"], "conditions": year(2391) }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(titles(&body), ["Card", "Passport"]);
    let matches = &body["data"]["matches"];
    assert!(matches[0].get("protected").is_none(), "{body}");
    assert_eq!(matches[1]["protected"], true, "{body}");
}
