//! access/register-devices — `/api/devices/*`.
//!
//! Managing devices (list, register, rename, revoke, renew a pairing
//! link) is for the signed-in owner only; a device never reaches these
//! routes (the middleware hides them from devices). Pairing and
//! forgetting a device cookie are public: the new device has no
//! identity yet, and the single-use code it carries is the grant.

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use super::access::Access;
use super::auth::{is_https_request, refresh_cookie_value};
use super::response::{created, ok};
use super::share_tokens::FrontendOrigin;
use super::throttle::Throttle;
use crate::error::AppError;
use crate::middleware::auth::DEVICE_COOKIE;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::auth::AuthState;
use crate::services::device_service::{
    self, DeviceKind, DeviceView, NewDevice, Paired, Registered,
};
use crate::services::throttle_service::{self, Surface};

/// Ten years: a wall display must not ask for anything, ever. Revoking
/// the device is what ends it.
const DEVICE_COOKIE_MAX_AGE_SECS: i64 = 10 * 365 * 24 * 60 * 60;

fn device_cookie_value(token: &str, secure: bool) -> String {
    let secure_flag = if secure { "; Secure" } else { "" };
    format!(
        "{DEVICE_COOKIE}={token}; Path=/api; HttpOnly{secure_flag}; SameSite=Strict; Max-Age={DEVICE_COOKIE_MAX_AGE_SECS}"
    )
}

fn clearing_device_cookie(secure: bool) -> String {
    let secure_flag = if secure { "; Secure" } else { "" };
    format!("{DEVICE_COOKIE}=; Path=/api; HttpOnly{secure_flag}; SameSite=Strict; Max-Age=0")
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RegisteredOutput {
    device: DeviceView,
    /// Open this on the new device. Shown once.
    pairing_url: String,
    pairing_expires_at: Option<DateTime<Utc>>,
}

fn registered_output(origin: &FrontendOrigin, r: Registered) -> RegisteredOutput {
    RegisteredOutput {
        pairing_url: format!("{}/pair/{}", origin.0.trim_end_matches('/'), r.raw_code),
        pairing_expires_at: r.device.pairing_expires_at,
        device: r.device,
    }
}

// GET /api/devices
pub async fn list(State(pool): State<PgPool>, access: Access) -> Result<Response, AppError> {
    let owner = access.user_id()?;
    Ok(ok(device_service::list(&pool, owner).await?).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CreateDeviceBody {
    pub name: String,
    pub kind: DeviceKind,
    #[serde(default)]
    pub allowed_databases: Vec<Uuid>,
    #[serde(default)]
    pub allowed_dashboards: Vec<Uuid>,
    #[serde(default)]
    pub allowed_actions: Vec<String>,
}

// POST /api/devices
pub async fn create(
    State(pool): State<PgPool>,
    Extension(auth_state): Extension<AuthState>,
    Extension(origin): Extension<FrontendOrigin>,
    access: Access,
    Json(body): Json<CreateDeviceBody>,
) -> Result<Response, AppError> {
    access.user_id()?;
    let registered = device_service::register(
        &pool,
        &auth_state.hmac_key,
        access.graph.as_ref(),
        &access.caller,
        NewDevice {
            name: body.name,
            kind: body.kind,
            allowed_databases: body.allowed_databases,
            allowed_dashboards: body.allowed_dashboards,
            allowed_actions: body.allowed_actions,
        },
    )
    .await?;
    audit_service::record(
        &pool,
        AuditEvent::DeviceRegistered,
        Actor::caller(&access.caller),
        Some(registered.device.id),
        serde_json::json!({
            "name": registered.device.name,
            "kind": registered.device.kind,
            "allowedActions": registered.device.allowed_actions,
        }),
    )
    .await;
    Ok(created(registered_output(&origin, registered)).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenameDeviceBody {
    pub name: String,
}

// PATCH /api/devices/{id}
pub async fn rename(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
    Json(body): Json<RenameDeviceBody>,
) -> Result<Response, AppError> {
    let owner = access.user_id()?;
    Ok(ok(device_service::rename(&pool, owner, id, &body.name).await?).into_response())
}

// DELETE /api/devices/{id}
pub async fn revoke(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
) -> Result<Response, AppError> {
    let owner = access.user_id()?;
    device_service::revoke(&pool, owner, id).await?;
    audit_service::record(
        &pool,
        AuditEvent::DeviceRevoked,
        Actor::caller(&access.caller),
        Some(id),
        serde_json::json!({}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

// POST /api/devices/{id}/pairing
pub async fn renew_pairing(
    State(pool): State<PgPool>,
    Extension(auth_state): Extension<AuthState>,
    Extension(origin): Extension<FrontendOrigin>,
    Path(id): Path<Uuid>,
    access: Access,
) -> Result<Response, AppError> {
    let owner = access.user_id()?;
    let registered = device_service::renew_pairing(&pool, &auth_state.hmac_key, owner, id).await?;
    Ok(ok(registered_output(&origin, registered)).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairBody {
    pub code: String,
}

/// Same shape as a sign-in for a trusted device (it is one), plus the
/// kind so the client knows where to go next.
#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(crate) enum PairOutput {
    Trusted {
        user: crate::services::auth::UserPublic,
        access_token: String,
        refresh_token: String,
        access_expires_at: DateTime<Utc>,
    },
    Restricted {
        #[serde(rename = "deviceId")]
        device_id: Uuid,
        name: String,
    },
}

// POST /api/devices/pair — public.
pub async fn pair(
    Extension(auth_state): Extension<AuthState>,
    throttle: Throttle,
    headers: HeaderMap,
    Json(body): Json<PairBody>,
) -> Result<Response, AppError> {
    let secure = is_https_request(&headers);
    // access/rate-limit-sign-in — per address: the code names no account.
    let ticket = throttle.begin(Surface::Pairing, None)?;
    let paired =
        match device_service::pair(&auth_state.pool, &auth_state.hmac_key, &body.code).await {
            Ok(paired) => {
                ticket.succeeded();
                paired
            }
            Err(AppError::Unauthorized(code)) => {
                throttle_service::record_lockouts(&auth_state.pool, ticket.failed()).await;
                return Err(AppError::Unauthorized(code));
            }
            Err(other) => return Err(other),
        };
    let (cookie, output) = paired_output(&auth_state.pool, paired, secure, "link").await;
    Ok((StatusCode::OK, [(header::SET_COOKIE, cookie)], Json(output)).into_response())
}

/// The cookie and body a newly paired device receives, with its journal
/// line. `via` says how it got in: a pairing `link`, or an `approval`
/// from a trusted device (access/sign-in-without-password).
pub(crate) async fn paired_output(
    pool: &PgPool,
    paired: Paired,
    secure: bool,
    via: &str,
) -> (String, PairOutput) {
    match paired {
        Paired::Trusted(login) => {
            // A trusted device is a sign-in of its owner.
            audit_service::record(
                pool,
                AuditEvent::DevicePaired,
                Actor::user(login.user.id),
                None,
                serde_json::json!({ "kind": "trusted", "via": via }),
            )
            .await;
            let cookie = refresh_cookie_value(&login.refresh_token, secure);
            (
                cookie,
                PairOutput::Trusted {
                    user: login.user,
                    access_token: login.access_token,
                    refresh_token: login.refresh_token,
                    access_expires_at: login.access_expires_at,
                },
            )
        }
        Paired::Restricted {
            device_id,
            name,
            raw_token,
        } => {
            audit_service::record(
                pool,
                AuditEvent::DevicePaired,
                Actor::device(device_id),
                Some(device_id),
                serde_json::json!({ "kind": "restricted", "name": name, "via": via }),
            )
            .await;
            // The token goes into an HttpOnly cookie only: script on the
            // kiosk can use the device while the page is open, never
            // carry its credential away.
            let cookie = device_cookie_value(&raw_token, secure);
            (cookie, PairOutput::Restricted { device_id, name })
        }
    }
}

// POST /api/devices/unpair — public. Forgets the device cookie on this
// browser (after a revoke, or to turn a kiosk back into a normal
// browser). It does not revoke anything: only the owner does that.
pub async fn unpair(headers: HeaderMap) -> Response {
    let cookie = clearing_device_cookie(is_https_request(&headers));
    (StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]).into_response()
}

// GET /api/devices/me — the calling restricted device only.
pub async fn me(State(pool): State<PgPool>, access: Access) -> Result<Response, AppError> {
    let info = device_service::describe_self(&pool, access.graph.as_ref(), &access.caller).await?;
    Ok(ok(info).into_response())
}
