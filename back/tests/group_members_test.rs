//! access/gate-group-membership — only an instance administrator
//! changes a group's membership. Everyone a group holds grants for
//! follows its members, so letting anyone add themselves would hand
//! them every page shared with the household.
//!
//! A stranger (neither administrator nor member) gets the same 404 as
//! an unknown group; a member gets 403; a share-link guest is refused
//! outright. Each test mints its own users and group, and asserts the
//! membership table, not only the status code.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{delete, get, post};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{connect_pool, user_identity};

use devotion_back::services::auth::{CallerIdentity, DeviceLevel, SubjectType};
use devotion_back::services::permission_service::{PermissionGraph, PermissionGraphExt};

async fn setup() -> Option<(PgPool, PermissionGraphExt)> {
    let pool = connect_pool("group_members").await?;
    let graph = Arc::new(PermissionGraph::build_from_db(&pool).await.expect("graph"));
    Some((pool, graph))
}

async fn fresh_user(pool: &PgPool, admin: bool) -> Uuid {
    let (id,): (Uuid,) =
        sqlx::query_as("INSERT INTO users (email, is_admin) VALUES ($1, $2) RETURNING id")
            .bind(format!("group-{}@example.test", Uuid::new_v4()))
            .bind(admin)
            .fetch_one(pool)
            .await
            .expect("insert user");
    id
}

async fn fresh_group(pool: &PgPool) -> Uuid {
    let (id,): (Uuid,) = sqlx::query_as("INSERT INTO groups (name) VALUES ($1) RETURNING id")
        .bind(format!("group-test-{}", Uuid::new_v4().simple()))
        .fetch_one(pool)
        .await
        .expect("insert group");
    id
}

async fn join(pool: &PgPool, group: Uuid, user: Uuid) {
    sqlx::query("INSERT INTO group_members (group_id, user_id) VALUES ($1, $2)")
        .bind(group)
        .bind(user)
        .execute(pool)
        .await
        .expect("insert member");
}

async fn is_member(pool: &PgPool, group: Uuid, user: Uuid) -> bool {
    sqlx::query_scalar::<_, i32>("SELECT 1 FROM group_members WHERE group_id = $1 AND user_id = $2")
        .bind(group)
        .bind(user)
        .fetch_optional(pool)
        .await
        .unwrap()
        .is_some()
}

async fn cleanup(pool: &PgPool, group: Uuid) {
    sqlx::query("DELETE FROM groups WHERE id = $1")
        .bind(group)
        .execute(pool)
        .await
        .unwrap();
}

fn guest() -> CallerIdentity {
    CallerIdentity {
        subject_id: Uuid::new_v4(),
        subject_type: SubjectType::Guest,
        device_id: None,
        device_level: DeviceLevel::Trusted,
        allowed_databases: None,
        allowed_dashboards: None,
        allowed_actions: None,
        scoped_blocks: Some(vec![]),
        expires_at: Some(chrono::Utc::now() + chrono::Duration::hours(1)),
        agent: None,
    }
}

fn app(pool: &PgPool, graph: &PermissionGraphExt, caller: CallerIdentity) -> Router {
    use devotion_back::api::rest::permissions as p;
    Router::new()
        .route(
            "/api/groups/household/members",
            get(p::list_household_members),
        )
        .route("/api/groups/{group_id}/members", post(p::add_member))
        .route(
            "/api/groups/{group_id}/members/{user_id}",
            delete(p::remove_member),
        )
        .route("/api/users", get(p::list_users))
        .with_state(pool.clone())
        .layer(axum::Extension(caller))
        .layer(axum::Extension::<PermissionGraphExt>(graph.clone()))
}

async fn call(
    pool: &PgPool,
    graph: &PermissionGraphExt,
    caller: CallerIdentity,
    method: &str,
    uri: String,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(b) => {
            req = req.header("content-type", "application/json");
            Body::from(b.to_string())
        }
        None => Body::empty(),
    };
    let res = app(pool, graph, caller)
        .oneshot(req.body(body).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), common::MAX_TEST_BODY)
        .await
        .unwrap();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json)
}

async fn add(
    pool: &PgPool,
    graph: &PermissionGraphExt,
    caller: CallerIdentity,
    group: Uuid,
    user: Uuid,
) -> (StatusCode, Value) {
    call(
        pool,
        graph,
        caller,
        "POST",
        format!("/api/groups/{group}/members"),
        Some(json!({ "userId": user })),
    )
    .await
}

async fn remove(
    pool: &PgPool,
    graph: &PermissionGraphExt,
    caller: CallerIdentity,
    group: Uuid,
    user: Uuid,
) -> (StatusCode, Value) {
    call(
        pool,
        graph,
        caller,
        "DELETE",
        format!("/api/groups/{group}/members/{user}"),
        None,
    )
    .await
}

#[tokio::test]
async fn a_stranger_cannot_add_themselves_to_a_group() {
    let Some((pool, graph)) = setup().await else {
        return;
    };
    let member = fresh_user(&pool, false).await;
    let stranger = fresh_user(&pool, false).await;
    let group = fresh_group(&pool).await;
    join(&pool, group, member).await;

    let (status, _) = add(&pool, &graph, user_identity(stranger), group, stranger).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(
        !is_member(&pool, group, stranger).await,
        "the stranger must not have joined"
    );
    cleanup(&pool, group).await;
}

#[tokio::test]
async fn a_stranger_probing_an_unknown_user_sees_the_same_404() {
    let Some((pool, graph)) = setup().await else {
        return;
    };
    let stranger = fresh_user(&pool, false).await;
    let group = fresh_group(&pool).await;

    // The gate runs before the body is validated: no 400 "User not
    // found" that would tell a stranger the group exists.
    let (status, _) = add(
        &pool,
        &graph,
        user_identity(stranger),
        group,
        Uuid::new_v4(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    cleanup(&pool, group).await;
}

#[tokio::test]
async fn a_stranger_cannot_remove_a_member() {
    let Some((pool, graph)) = setup().await else {
        return;
    };
    let member = fresh_user(&pool, false).await;
    let stranger = fresh_user(&pool, false).await;
    let group = fresh_group(&pool).await;
    join(&pool, group, member).await;

    let (status, _) = remove(&pool, &graph, user_identity(stranger), group, member).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(
        is_member(&pool, group, member).await,
        "the member must still belong"
    );
    cleanup(&pool, group).await;
}

#[tokio::test]
async fn a_member_who_is_not_an_administrator_gets_403() {
    let Some((pool, graph)) = setup().await else {
        return;
    };
    let member = fresh_user(&pool, false).await;
    let other = fresh_user(&pool, false).await;
    let outsider = fresh_user(&pool, false).await;
    let group = fresh_group(&pool).await;
    join(&pool, group, member).await;
    join(&pool, group, other).await;

    let (status, body) = add(&pool, &graph, user_identity(member), group, outsider).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        body["error"]["code"], "INSUFFICIENT_ROLE_TO_MANAGE_GROUP",
        "body: {body}"
    );
    assert!(!is_member(&pool, group, outsider).await);

    let (status, _) = remove(&pool, &graph, user_identity(member), group, other).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(is_member(&pool, group, other).await);
    cleanup(&pool, group).await;
}

#[tokio::test]
async fn an_administrator_adds_and_removes_members() {
    let Some((pool, graph)) = setup().await else {
        return;
    };
    let admin = fresh_user(&pool, true).await;
    let newcomer = fresh_user(&pool, false).await;
    let group = fresh_group(&pool).await;

    let (status, body) = add(&pool, &graph, user_identity(admin), group, newcomer).await;
    assert_eq!(status, StatusCode::CREATED, "body: {body}");
    assert!(is_member(&pool, group, newcomer).await);

    let (status, _) = remove(&pool, &graph, user_identity(admin), group, newcomer).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(!is_member(&pool, group, newcomer).await);
    cleanup(&pool, group).await;
}

#[tokio::test]
async fn a_share_link_guest_can_neither_add_members_nor_list_users() {
    let Some((pool, graph)) = setup().await else {
        return;
    };
    let target = fresh_user(&pool, false).await;
    let group = fresh_group(&pool).await;

    let (status, _) = add(&pool, &graph, guest(), group, target).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(!is_member(&pool, group, target).await);

    let (status, body) = call(&pool, &graph, guest(), "GET", "/api/users".into(), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(
        body.get("data").is_none(),
        "no email may leak to a guest: {body}"
    );
    cleanup(&pool, group).await;
}

#[tokio::test]
async fn a_stranger_cannot_read_the_household_roster() {
    let Some((pool, graph)) = setup().await else {
        return;
    };
    let stranger = fresh_user(&pool, false).await;
    let admin = fresh_user(&pool, true).await;

    let (status, _) = call(
        &pool,
        &graph,
        user_identity(stranger),
        "GET",
        "/api/groups/household/members".into(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, body) = call(
        &pool,
        &graph,
        user_identity(admin),
        "GET",
        "/api/groups/household/members".into(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
}
