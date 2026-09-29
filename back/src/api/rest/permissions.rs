//! Story 4.3 — `/api/permissions/*` + `/api/groups/*` REST handlers.
//!
//! Every handler in this module takes the `Access` extractor and
//! requires a signed-in user (`Access::user_id`): a share-link guest or
//! a device is refused with `401 INVALID_ACCESS_TOKEN`, like a missing
//! token. Object-level rules (role on the block, group management)
//! live in `permission_service`.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::auth::CallerIdentity;
use crate::services::permission_service::{
    self, HOUSEHOLD_GROUP_NAME, PermissionRow, PermissionSubjectType, Relation,
};

use super::access::Access;
use super::response::{created, ok};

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
    access: Access,
    Json(body): Json<GrantBody>,
) -> Result<Response, AppError> {
    let caller_id = access.user_id()?;

    let relation = Relation::from_wire_str(&body.relation).ok_or_else(|| {
        AppError::ValidationError(format!("Invalid relation '{}'", body.relation))
    })?;
    let subject_type =
        PermissionSubjectType::from_wire_str(&body.subject_type).ok_or_else(|| {
            AppError::ValidationError(format!("Invalid subjectType '{}'", body.subject_type))
        })?;

    crate::services::linked_view_service::refuse_as_share_target(&pool, body.object_id).await?;
    let tuple_id = permission_service::grant(
        &pool,
        &access.graph,
        caller_id,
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
    access: Access,
    Path(tuple_id): Path<Uuid>,
) -> Result<Response, AppError> {
    let caller_id = access.user_id()?;
    let _outcome = permission_service::revoke(&pool, &access.graph, caller_id, tuple_id).await?;
    Ok((StatusCode::NO_CONTENT, ()).into_response())
}

// =====================================================================
// GET /api/permissions/by-object/{object_id}
// =====================================================================

pub async fn list_by_object(
    State(pool): State<PgPool>,
    access: Access,
    Path(object_id): Path<Uuid>,
) -> Result<Response, AppError> {
    let caller_id = access.user_id()?;
    crate::services::linked_view_service::refuse_as_share_target(&pool, object_id).await?;
    let rows: Vec<PermissionRow> =
        permission_service::list_by_object(&pool, &access.graph, caller_id, object_id).await?;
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
    access: Access,
) -> Result<Response, AppError> {
    access.user_id()?;
    let id = permission_service::get_or_create_household_group(
        &pool,
        &access.graph,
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
    access: Access,
) -> Result<Response, AppError> {
    let caller_id = access.user_id()?;
    let group_id = permission_service::get_or_create_household_group(
        &pool,
        &access.graph,
        HOUSEHOLD_GROUP_NAME,
    )
    .await?;
    let rows = permission_service::list_household_members(&pool, caller_id, group_id).await?;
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
    access: Access,
    Path(group_id): Path<Uuid>,
    Json(body): Json<AddMemberBody>,
) -> Result<Response, AppError> {
    let caller_id = access.user_id()?;
    let inserted = permission_service::add_household_member(
        &pool,
        &access.graph,
        caller_id,
        group_id,
        body.user_id,
    )
    .await?;
    if inserted {
        record_membership(
            &pool,
            &access.caller,
            AuditEvent::GroupMemberAdded,
            group_id,
            body.user_id,
        )
        .await;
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
    access: Access,
    Path((group_id, user_id)): Path<(Uuid, Uuid)>,
) -> Result<Response, AppError> {
    let caller_id = access.user_id()?;
    let removed = permission_service::remove_household_member(
        &pool,
        &access.graph,
        caller_id,
        group_id,
        user_id,
    )
    .await?;
    if !removed {
        return Err(AppError::NotFound("Group membership not found".into()));
    }
    record_membership(
        &pool,
        &access.caller,
        AuditEvent::GroupMemberRemoved,
        group_id,
        user_id,
    )
    .await;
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
    let member = crate::db::permissions::find_user_email_by_id(pool, user_id)
        .await
        .ok()
        .flatten();
    let group = crate::db::permissions::find_group_name_by_id(pool, group_id)
        .await
        .ok()
        .flatten();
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

pub async fn list_users(State(pool): State<PgPool>, access: Access) -> Result<Response, AppError> {
    access.user_id()?;
    let rows = crate::db::permissions::list_users(&pool).await?;
    let out: Vec<UserRow> = rows
        .into_iter()
        .map(|(id, email)| UserRow { id, email })
        .collect();
    Ok(ok(out).into_response())
}
