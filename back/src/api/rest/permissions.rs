//! Story 4.3 — `/api/permissions/*` + `/api/groups/*` REST handlers.
//!
//! Every handler in this module is strict-auth: a missing
//! `Authorization` header results in `401 INVALID_ACCESS_TOKEN` via
//! `caller_or_unauthorized`. The permission graph extension is also
//! required (the service layer needs it for `effective_relation`,
//! mirror writes, etc.); a missing graph extension is a wiring bug
//! and surfaces as `500 INTERNAL_ERROR`.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;
use crate::middleware::auth::caller_or_unauthorized;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::auth::CallerIdentity;
use crate::services::permission_service::{
    self, PermissionGraphExt, PermissionRow, PermissionSubjectType, Relation,
    HOUSEHOLD_GROUP_NAME,
};

use super::response::{created, ok};

fn require_graph(
    graph: Option<Extension<PermissionGraphExt>>,
) -> Result<PermissionGraphExt, AppError> {
    graph
        .map(|Extension(g)| g)
        .ok_or_else(|| AppError::InternalError("permission graph not mounted".into()))
}

// =====================================================================
// POST /api/permissions
// =====================================================================

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct GrantBody {
    pub object_id: Uuid,
    pub relation: String,
    pub subject_type: String,
    pub subject_id: Uuid,
}

#[derive(Debug, Serialize)]
struct GrantOutput {
    id: Uuid,
}

pub async fn grant(
    State(pool): State<PgPool>,
    graph: Option<Extension<PermissionGraphExt>>,
    caller: Option<Extension<CallerIdentity>>,
    Json(body): Json<GrantBody>,
) -> Result<Response, AppError> {
    let caller = caller_or_unauthorized(caller)?;
    let graph = require_graph(graph)?;

    let relation = Relation::from_wire_str(&body.relation).ok_or_else(|| {
        AppError::ValidationError(format!("Invalid relation '{}'", body.relation))
    })?;
    let subject_type = PermissionSubjectType::from_wire_str(&body.subject_type).ok_or_else(|| {
        AppError::ValidationError(format!("Invalid subjectType '{}'", body.subject_type))
    })?;

    let tuple_id = permission_service::grant(
        &pool,
        graph.as_ref(),
        caller.subject_id,
        body.object_id,
        relation,
        subject_type,
        body.subject_id,
    )
    .await?;

    Ok(created(GrantOutput { id: tuple_id }).into_response())
}

// =====================================================================
// DELETE /api/permissions/{tuple_id}
// =====================================================================

pub async fn revoke(
    State(pool): State<PgPool>,
    graph: Option<Extension<PermissionGraphExt>>,
    caller: Option<Extension<CallerIdentity>>,
    Path(tuple_id): Path<Uuid>,
) -> Result<Response, AppError> {
    let caller = caller_or_unauthorized(caller)?;
    let graph = require_graph(graph)?;
    let _outcome =
        permission_service::revoke(&pool, graph.as_ref(), caller.subject_id, tuple_id).await?;
    Ok((StatusCode::NO_CONTENT, ()).into_response())
}

// =====================================================================
// GET /api/permissions/by-object/{object_id}
// =====================================================================

pub async fn list_by_object(
    State(pool): State<PgPool>,
    graph: Option<Extension<PermissionGraphExt>>,
    caller: Option<Extension<CallerIdentity>>,
    Path(object_id): Path<Uuid>,
) -> Result<Response, AppError> {
    let caller = caller_or_unauthorized(caller)?;
    let graph = require_graph(graph)?;
    let rows: Vec<PermissionRow> =
        permission_service::list_by_object(&pool, graph.as_ref(), caller.subject_id, object_id)
            .await?;
    Ok(ok(rows).into_response())
}

// =====================================================================
// POST /api/groups/household — idempotent create
// =====================================================================

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct HouseholdOutput {
    id: Uuid,
    name: String,
}

pub async fn create_household(
    State(pool): State<PgPool>,
    graph: Option<Extension<PermissionGraphExt>>,
    caller: Option<Extension<CallerIdentity>>,
) -> Result<Response, AppError> {
    let _caller = caller_or_unauthorized(caller)?;
    let graph = require_graph(graph)?;
    let id = permission_service::get_or_create_household_group(
        &pool,
        graph.as_ref(),
        HOUSEHOLD_GROUP_NAME,
    )
    .await?;
    Ok(created(HouseholdOutput {
        id,
        name: HOUSEHOLD_GROUP_NAME.into(),
    })
    .into_response())
}

// =====================================================================
// GET /api/groups/household/members
// =====================================================================

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MemberRow {
    user_id: Uuid,
    email: String,
}

pub async fn list_household_members(
    State(pool): State<PgPool>,
    graph: Option<Extension<PermissionGraphExt>>,
    caller: Option<Extension<CallerIdentity>>,
) -> Result<Response, AppError> {
    let _caller = caller_or_unauthorized(caller)?;
    let _graph = require_graph(graph)?;
    let group_id =
        permission_service::get_or_create_household_group(&pool, _graph.as_ref(), HOUSEHOLD_GROUP_NAME)
            .await?;
    let rows = permission_service::list_household_members(&pool, group_id).await?;
    let out: Vec<MemberRow> = rows
        .into_iter()
        .map(|(user_id, email)| MemberRow { user_id, email })
        .collect();
    Ok(ok(out).into_response())
}

// =====================================================================
// POST /api/groups/{group_id}/members
// =====================================================================

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AddMemberBody {
    pub user_id: Uuid,
}

pub async fn add_member(
    State(pool): State<PgPool>,
    graph: Option<Extension<PermissionGraphExt>>,
    caller: Option<Extension<CallerIdentity>>,
    Path(group_id): Path<Uuid>,
    Json(body): Json<AddMemberBody>,
) -> Result<Response, AppError> {
    let caller = caller_or_unauthorized(caller)?;
    let graph = require_graph(graph)?;
    let inserted =
        permission_service::add_household_member(&pool, graph.as_ref(), group_id, body.user_id)
            .await?;
    if inserted {
        record_membership(&pool, &caller, AuditEvent::GroupMemberAdded, group_id, body.user_id).await;
    }
    Ok((
        StatusCode::CREATED,
        Json(json!({ "data": { "inserted": inserted } })),
    )
        .into_response())
}

// =====================================================================
// DELETE /api/groups/{group_id}/members/{user_id}
// =====================================================================

pub async fn remove_member(
    State(pool): State<PgPool>,
    graph: Option<Extension<PermissionGraphExt>>,
    caller: Option<Extension<CallerIdentity>>,
    Path((group_id, user_id)): Path<(Uuid, Uuid)>,
) -> Result<Response, AppError> {
    let caller = caller_or_unauthorized(caller)?;
    let graph = require_graph(graph)?;
    let removed =
        permission_service::remove_household_member(&pool, graph.as_ref(), group_id, user_id)
            .await?;
    if !removed {
        return Err(AppError::NotFound("Group membership not found".into()));
    }
    record_membership(&pool, &caller, AuditEvent::GroupMemberRemoved, group_id, user_id).await;
    Ok((StatusCode::NO_CONTENT, ()).into_response())
}

/// access/build-audit-log — a membership change is a permission change
/// (every grant to the group follows the member).
async fn record_membership(
    pool: &PgPool,
    caller: &CallerIdentity,
    event: AuditEvent,
    group_id: Uuid,
    user_id: Uuid,
) {
    let member = crate::db::permissions::find_user_email_by_id(pool, user_id).await.ok().flatten();
    let group = crate::db::permissions::find_group_name_by_id(pool, group_id).await.ok().flatten();
    audit_service::record(
        pool,
        event,
        Actor::caller(caller),
        None,
        json!({ "groupId": group_id, "groupName": group, "userId": user_id, "userLabel": member }),
    )
    .await;
}

// =====================================================================
// GET /api/users — minimal {id, email} list for the v1 user picker.
// =====================================================================

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct UserRow {
    id: Uuid,
    email: String,
}

pub async fn list_users(
    State(pool): State<PgPool>,
    caller: Option<Extension<CallerIdentity>>,
) -> Result<Response, AppError> {
    let _caller = caller_or_unauthorized(caller)?;
    let rows = crate::db::permissions::list_users(&pool).await?;
    let out: Vec<UserRow> = rows
        .into_iter()
        .map(|(id, email)| UserRow { id, email })
        .collect();
    Ok(ok(out).into_response())
}
