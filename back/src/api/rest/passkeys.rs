//! access/sign-in-without-password — passkey endpoints.
//!
//! Public (no identity yet):
//! - `POST /api/auth/passkey/options` → a sign-in challenge;
//! - `POST /api/auth/passkey` → `{ ceremonyId, credential }`: a session
//!   (same response and refresh cookie as a password sign-in);
//! - `POST /api/auth/app-sign-in` → `{ ceremonyId, credential,
//!   challenge }`: the same sign-in made in the system sheet for the
//!   installed app, answered with `{ code }` (access/sign-in-from-app);
//! - `POST /api/auth/app-sign-in/exchange` → `{ code, verifier }`: the
//!   app's session (no cookie: the app keeps its token in the keychain).
//!
//! The signed-in user's own passkeys (user only: a device or a guest
//! never reaches them; the middleware hides them from devices):
//! - `GET    /api/passkeys`, `PATCH|DELETE /api/passkeys/{id}`;
//! - `POST   /api/passkeys/options` → `{ stepUp? }`: a registration
//!   challenge (a step-up is required once a passkey exists);
//! - `POST   /api/passkeys` → `{ ceremonyId, credential, name }`;
//! - `POST   /api/passkeys/step-up` → `{ purpose, requestId?, number? }`:
//!   a fresh assertion challenge, for adding a passkey or approving a
//!   device. Approving takes the number the new device shows: a wrong
//!   one is 403 `WRONG_APPROVAL_NUMBER`, the last wrong one 403
//!   `APPROVAL_NUMBER_EXHAUSTED` (the request is closed; later calls
//!   404). `{ purpose: "approve_member", requestId: <invitation id>,
//!   number }` does the same for a household join request
//!   (access/manage-household).

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Deserialize;
use sqlx::PgPool;
use uuid::Uuid;
use webauthn_rs::prelude::PublicKeyCredential;

use super::access::Access;
use super::auth::{LoginResponse, is_https_request, refresh_cookie_value};
use super::response::{created, ok};
use super::throttle::Throttle;
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::auth::AuthState;
use crate::services::device_request_service::{self, NumberCheck};
use crate::services::household_service;
use crate::services::passkey_service::{self, PasskeyState, StepUpProof, StepUpPurpose};
use crate::services::throttle_service::{self, Surface};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SignInBody {
    pub ceremony_id: String,
    pub credential: PublicKeyCredential,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AppSignInBody {
    pub ceremony_id: String,
    pub credential: PublicKeyCredential,
    pub challenge: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AppCodeBody {
    pub code: String,
    pub verifier: String,
}

// Not derived: the code and the secret stay out of logs.
impl std::fmt::Debug for AppCodeBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppCodeBody").finish_non_exhaustive()
    }
}

async fn record_failed_sign_in(
    auth_state: &AuthState,
    lockouts: Vec<throttle_service::Lockout>,
    via_app: bool,
) {
    let details = if via_app {
        serde_json::json!({ "method": "passkey", "via": "app" })
    } else {
        serde_json::json!({ "method": "passkey" })
    };
    audit_service::record(
        &auth_state.pool,
        AuditEvent::SignInFailed,
        Actor::anonymous(""),
        None,
        details,
    )
    .await;
    throttle_service::record_lockouts(&auth_state.pool, lockouts).await;
}

// POST /api/auth/passkey/options — public.
pub async fn sign_in_options(
    Extension(passkeys): Extension<PasskeyState>,
) -> Result<Response, AppError> {
    Ok(ok(passkey_service::begin_sign_in(&passkeys)?).into_response())
}

// POST /api/auth/passkey — public.
pub async fn sign_in(
    Extension(auth_state): Extension<AuthState>,
    Extension(passkeys): Extension<PasskeyState>,
    throttle: Throttle,
    headers: HeaderMap,
    Json(body): Json<SignInBody>,
) -> Result<Response, AppError> {
    // Per address: a passkey names no account until it is verified.
    let ticket = throttle.begin(Surface::Passkey, None)?;
    let (login, passkey_name) = match passkey_service::finish_sign_in(
        &auth_state.pool,
        &auth_state.hmac_key,
        &passkeys,
        &body.ceremony_id,
        &body.credential,
    )
    .await
    {
        Ok(out) => {
            ticket.succeeded();
            out
        }
        Err(AppError::Unauthorized(code)) => {
            record_failed_sign_in(&auth_state, ticket.failed(), false).await;
            return Err(AppError::Unauthorized(code));
        }
        Err(other) => return Err(other),
    };
    audit_service::record(
        &auth_state.pool,
        AuditEvent::SignIn,
        Actor::user(login.user.id),
        None,
        serde_json::json!({ "method": "passkey", "passkey": passkey_name }),
    )
    .await;
    let cookie = refresh_cookie_value(&login.refresh_token, is_https_request(&headers));
    Ok((
        StatusCode::OK,
        [(header::SET_COOKIE, cookie)],
        Json(LoginResponse::from(login)),
    )
        .into_response())
}

// POST /api/auth/app-sign-in — public. A passkey sign-in in the system
// sheet, for the installed app: the answer is a one-time code.
pub async fn app_sign_in(
    Extension(auth_state): Extension<AuthState>,
    Extension(passkeys): Extension<PasskeyState>,
    throttle: Throttle,
    Json(body): Json<AppSignInBody>,
) -> Result<Response, AppError> {
    let ticket = throttle.begin(Surface::Passkey, None)?;
    match passkey_service::finish_app_sign_in(
        &auth_state.pool,
        &passkeys,
        &body.ceremony_id,
        &body.credential,
        &body.challenge,
    )
    .await
    {
        Ok(code) => {
            ticket.succeeded();
            Ok(ok(serde_json::json!({ "code": code })).into_response())
        }
        Err(AppError::Unauthorized(code)) => {
            record_failed_sign_in(&auth_state, ticket.failed(), true).await;
            Err(AppError::Unauthorized(code))
        }
        Err(other) => Err(other),
    }
}

// POST /api/auth/app-sign-in/exchange — public. The app's code and
// secret for its session.
pub async fn app_sign_in_exchange(
    Extension(auth_state): Extension<AuthState>,
    Extension(passkeys): Extension<PasskeyState>,
    throttle: Throttle,
    Json(body): Json<AppCodeBody>,
) -> Result<Response, AppError> {
    let ticket = throttle.begin(Surface::Passkey, None)?;
    let (login, passkey_name) = match passkey_service::exchange_app_code(
        &auth_state.pool,
        &auth_state.hmac_key,
        &passkeys,
        &body.code,
        &body.verifier,
    )
    .await
    {
        Ok(out) => {
            ticket.succeeded();
            out
        }
        Err(AppError::Unauthorized(code)) => {
            record_failed_sign_in(&auth_state, ticket.failed(), true).await;
            return Err(AppError::Unauthorized(code));
        }
        Err(other) => return Err(other),
    };
    audit_service::record(
        &auth_state.pool,
        AuditEvent::SignIn,
        Actor::user(login.user.id),
        None,
        serde_json::json!({ "method": "passkey", "passkey": passkey_name, "via": "app" }),
    )
    .await;
    Ok(Json(LoginResponse::from(login)).into_response())
}

// GET /api/passkeys
pub async fn list(State(pool): State<PgPool>, access: Access) -> Result<Response, AppError> {
    let user = access.user_id()?;
    Ok(ok(passkey_service::list(&pool, user).await?).into_response())
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase", default)]
pub struct RegistrationOptionsBody {
    pub step_up: Option<StepUpProof>,
}

// POST /api/passkeys/options
pub async fn registration_options(
    State(pool): State<PgPool>,
    Extension(passkeys): Extension<PasskeyState>,
    access: Access,
    body: Option<Json<RegistrationOptionsBody>>,
) -> Result<Response, AppError> {
    let user = access.user_id()?;
    let step_up = body.and_then(|Json(b)| b.step_up);
    Ok(
        ok(passkey_service::begin_registration(&pool, &passkeys, user, step_up).await?)
            .into_response(),
    )
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RegisterBody {
    pub ceremony_id: String,
    pub credential: passkey_service::NewCredential,
    pub name: String,
}

// POST /api/passkeys
pub async fn register(
    State(pool): State<PgPool>,
    Extension(passkeys): Extension<PasskeyState>,
    access: Access,
    Json(body): Json<RegisterBody>,
) -> Result<Response, AppError> {
    let user = access.user_id()?;
    let passkey = passkey_service::finish_registration(
        &pool,
        &passkeys,
        user,
        &body.ceremony_id,
        &body.credential,
        &body.name,
    )
    .await?;
    audit_service::record(
        &pool,
        AuditEvent::PasskeyAdded,
        Actor::caller(&access.caller),
        None,
        serde_json::json!({ "name": passkey.name }),
    )
    .await;
    Ok(created(passkey).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenameBody {
    pub name: String,
}

// PATCH /api/passkeys/{id}
pub async fn rename(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
    Json(body): Json<RenameBody>,
) -> Result<Response, AppError> {
    let user = access.user_id()?;
    Ok(ok(passkey_service::rename(&pool, user, id, &body.name).await?).into_response())
}

// DELETE /api/passkeys/{id}
pub async fn remove(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
) -> Result<Response, AppError> {
    let user = access.user_id()?;
    let removed = passkey_service::remove(&pool, user, id).await?;
    let mut details = serde_json::json!({ "name": removed.name });
    // access/enforce-encryption-tiers — the key copies it held went with
    // it: say which (level and version only).
    if !removed.key_copies.is_empty() {
        details["keyCopies"] = removed
            .key_copies
            .iter()
            .map(|(level, version)| serde_json::json!({ "level": level, "keyVersion": version }))
            .collect();
    }
    audit_service::record(
        &pool,
        AuditEvent::PasskeyRemoved,
        Actor::caller(&access.caller),
        None,
        details,
    )
    .await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepUpFor {
    AddPasskey,
    Approve,
    /// access/manage-household — `requestId` is the invitation's id.
    ApproveMember,
    /// access/enforce-encryption-tiers — adding or removing a wrapped key.
    ManageKeys,
    /// access/enforce-encryption-tiers — lowering a column's protection.
    LowerProtection,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct StepUpBody {
    pub purpose: StepUpFor,
    #[serde(default)]
    pub request_id: Option<Uuid>,
    /// Approving only: the number typed on the approving device.
    #[serde(default)]
    pub number: Option<i32>,
}

// POST /api/passkeys/step-up
pub async fn step_up_options(
    State(pool): State<PgPool>,
    Extension(passkeys): Extension<PasskeyState>,
    access: Access,
    Json(body): Json<StepUpBody>,
) -> Result<Response, AppError> {
    let user = access.user_id()?;
    let purpose = match (body.purpose, body.request_id, body.number) {
        (StepUpFor::AddPasskey, None, None) => StepUpPurpose::AddPasskey,
        (StepUpFor::ManageKeys, None, None) => StepUpPurpose::ManageKeys,
        (StepUpFor::LowerProtection, None, None) => StepUpPurpose::LowerProtection,
        (StepUpFor::Approve, Some(id), Some(number)) => {
            // Someone else's or a closed request: 404, before the number
            // is even compared. A wrong number: no challenge.
            match device_request_service::check_number(&pool, &access.caller, id, number).await? {
                NumberCheck::Match => {}
                NumberCheck::Miss { closed: false } => {
                    return Err(AppError::Forbidden("WRONG_APPROVAL_NUMBER".into()));
                }
                NumberCheck::Miss { closed: true } => {
                    audit_service::record(
                        &pool,
                        AuditEvent::DeviceRequestDenied,
                        Actor::caller(&access.caller),
                        None,
                        serde_json::json!({ "requestId": id, "reason": "wrong_number" }),
                    )
                    .await;
                    return Err(AppError::Forbidden("APPROVAL_NUMBER_EXHAUSTED".into()));
                }
            }
            StepUpPurpose::Approve(id)
        }
        (StepUpFor::ApproveMember, Some(id), Some(number)) => {
            match household_service::check_number(&pool, &access.caller, id, number).await? {
                NumberCheck::Match => {}
                NumberCheck::Miss { closed: false } => {
                    return Err(AppError::Forbidden("WRONG_APPROVAL_NUMBER".into()));
                }
                NumberCheck::Miss { closed: true } => {
                    audit_service::record(
                        &pool,
                        AuditEvent::MemberJoinDenied,
                        Actor::caller(&access.caller),
                        None,
                        serde_json::json!({ "invitationId": id, "reason": "wrong_number" }),
                    )
                    .await;
                    return Err(AppError::Forbidden("APPROVAL_NUMBER_EXHAUSTED".into()));
                }
            }
            StepUpPurpose::ApproveMember(id)
        }
        _ => {
            return Err(AppError::ValidationError(
                "requestId and number are required to approve, and only then".into(),
            ));
        }
    };
    Ok(ok(passkey_service::begin_step_up(&pool, &passkeys, user, purpose).await?).into_response())
}
