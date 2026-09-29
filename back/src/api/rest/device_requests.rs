//! access/sign-in-without-password — new-device sign-in requests.
//!
//! Public, for the new device (it has no identity yet; its secret is
//! the grant):
//! - `POST /api/auth/device-requests` → `{ email }`: `{ secret,
//!   matchNumber, expiresAt }`, the same for any email;
//! - `POST /api/auth/device-requests/collect` → `{ secret }`:
//!   `{ status: "pending" }`, `{ status: "closed" }`, or
//!   `{ status: "approved", kind, … }` with the same body and cookie as
//!   `/api/devices/pair`.
//!
//! Private, for a trusted signed-in session of the named account (the
//! middleware hides `/api/devices/*` from restricted devices; guests are
//! refused by `Access::user_id`):
//! - `GET  /api/devices/requests`;
//!   (never the number: the approver types it to get the step-up
//!   challenge, see `passkeys::step_up_options`);
//! - `POST /api/devices/requests/{id}/approve` → `{ stepUp, kind, name?,
//!   allowedDatabases?, allowedDashboards?, allowedActions? }`;
//! - `POST /api/devices/requests/{id}/deny`.

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use super::access::Access;
use super::auth::is_https_request;
use super::devices::{PairOutput, paired_output};
use super::response::ok;
use super::throttle::Throttle;
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::auth::AuthState;
use crate::services::device_request_service::{self, Approval, Collected};
use crate::services::device_service::{DeviceKind, NewDevice};
use crate::services::passkey_service::{PasskeyState, StepUpProof};
use crate::services::throttle_service::{self, Surface};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateBody {
    pub email: String,
}

// POST /api/auth/device-requests — public.
pub async fn create(
    Extension(auth_state): Extension<AuthState>,
    throttle: Throttle,
    headers: HeaderMap,
    Json(body): Json<CreateBody>,
) -> Result<Response, AppError> {
    // Every request counts, per address and per typed account: the
    // budget caps both a flood of rows and a flood of approval prompts
    // on the owner's devices.
    let ticket = throttle.begin(Surface::DeviceRequest, Some(&body.email))?;
    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok());
    let (created, user_id) = device_request_service::create(
        &auth_state.pool,
        &auth_state.hmac_key,
        &body.email,
        user_agent,
    )
    .await?;
    throttle_service::record_lockouts(&auth_state.pool, ticket.failed()).await;
    let actor = match user_id {
        Some(id) => Actor::user(id),
        None => Actor::anonymous(&body.email),
    };
    audit_service::record(
        &auth_state.pool,
        AuditEvent::DeviceRequested,
        actor,
        None,
        serde_json::json!({
            "description": device_request_service::describe_user_agent(user_agent),
            "knownAccount": user_id.is_some(),
        }),
    )
    .await;
    Ok(ok(created).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CollectBody {
    pub secret: String,
}

#[derive(Serialize)]
struct Approved {
    status: &'static str,
    #[serde(flatten)]
    output: PairOutput,
}

// POST /api/auth/device-requests/collect — public.
pub async fn collect(
    Extension(auth_state): Extension<AuthState>,
    headers: HeaderMap,
    Json(body): Json<CollectBody>,
) -> Result<Response, AppError> {
    match device_request_service::collect(&auth_state.pool, &auth_state.hmac_key, &body.secret)
        .await?
    {
        Collected::Pending => Ok(ok(serde_json::json!({ "status": "pending" })).into_response()),
        Collected::Closed => Ok(ok(serde_json::json!({ "status": "closed" })).into_response()),
        Collected::Approved { paired } => {
            let (cookie, output) = paired_output(
                &auth_state.pool,
                paired,
                is_https_request(&headers),
                "approval",
            )
            .await;
            Ok((
                StatusCode::OK,
                [(header::SET_COOKIE, cookie)],
                Json(serde_json::json!({ "data": Approved { status: "approved", output } })),
            )
                .into_response())
        }
    }
}

// GET /api/devices/requests
pub async fn list(State(pool): State<PgPool>, access: Access) -> Result<Response, AppError> {
    access.user_id()?;
    Ok(ok(device_request_service::list_pending(&pool, &access.caller).await?).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ApproveBody {
    pub step_up: StepUpProof,
    pub kind: DeviceKind,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub allowed_databases: Vec<Uuid>,
    #[serde(default)]
    pub allowed_dashboards: Vec<Uuid>,
    #[serde(default)]
    pub allowed_actions: Vec<String>,
}

// POST /api/devices/requests/{id}/approve
pub async fn approve(
    State(pool): State<PgPool>,
    Extension(passkeys): Extension<PasskeyState>,
    Path(id): Path<Uuid>,
    access: Access,
    Json(body): Json<ApproveBody>,
) -> Result<Response, AppError> {
    access.user_id()?;
    let pending = device_request_service::list_pending(&pool, &access.caller).await?;
    let description = pending
        .iter()
        .find(|r| r.id == id)
        .map(|r| r.description.clone())
        .unwrap_or_default();
    let name = body
        .name
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| description.clone());
    let device = device_request_service::approve(
        &pool,
        access.graph.as_ref(),
        &passkeys,
        &access.caller,
        id,
        Approval {
            step_up: body.step_up,
            device: NewDevice {
                name,
                kind: body.kind,
                allowed_databases: body.allowed_databases,
                allowed_dashboards: body.allowed_dashboards,
                allowed_actions: body.allowed_actions,
            },
        },
    )
    .await?;
    audit_service::record(
        &pool,
        AuditEvent::DeviceRequestApproved,
        Actor::caller(&access.caller),
        None,
        serde_json::json!({
            "requestId": id,
            "description": description,
            "name": device.name,
            "kind": device.kind.as_wire_str(),
            "allowedActions": device.allowed_actions,
        }),
    )
    .await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

// POST /api/devices/requests/{id}/deny
pub async fn deny(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
) -> Result<Response, AppError> {
    access.user_id()?;
    device_request_service::deny(&pool, &access.caller, id).await?;
    audit_service::record(
        &pool,
        AuditEvent::DeviceRequestDenied,
        Actor::caller(&access.caller),
        None,
        serde_json::json!({ "requestId": id }),
    )
    .await;
    Ok(StatusCode::NO_CONTENT.into_response())
}
