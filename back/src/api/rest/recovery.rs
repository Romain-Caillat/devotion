//! access/sign-in-without-password — recovery link endpoints (public).
//!
//! - `POST /api/auth/recover/options` → `{ token }`: checks the link and
//!   returns `{ email, ceremonyId, options }` (a passkey registration
//!   challenge). The link is not spent yet.
//! - `POST /api/auth/recover` → `{ ceremonyId, credential }`: spends the
//!   link, stores the passkey, makes this browser a trusted device and
//!   signs it in (same response and refresh cookie as a sign-in).
//!
//! The link itself is minted on the server: `devotion-server recover
//! <email>` (see `services::recovery_service`).

use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::json;
use webauthn_rs::prelude::RegisterPublicKeyCredential;

use super::auth::{LoginResponse, is_https_request, refresh_cookie_value};
use super::response::ok;
use super::throttle::Throttle;
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::auth::AuthState;
use crate::services::device_request_service::describe_user_agent;
use crate::services::passkey_service::PasskeyState;
use crate::services::recovery_service;
use crate::services::throttle_service::{self, Surface};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecoverOptionsBody {
    pub token: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RecoverBody {
    pub ceremony_id: String,
    pub credential: RegisterPublicKeyCredential,
}

pub async fn options(
    Extension(auth_state): Extension<AuthState>,
    Extension(passkeys): Extension<PasskeyState>,
    throttle: Throttle,
    Json(body): Json<RecoverOptionsBody>,
) -> Result<Response, AppError> {
    // Per address: a link names no account until it is checked.
    let ticket = throttle.begin(Surface::Recovery, None)?;
    match recovery_service::begin(
        &auth_state.pool,
        &auth_state.hmac_key,
        &passkeys,
        &body.token,
    )
    .await
    {
        Ok(start) => {
            ticket.succeeded();
            Ok(ok(start).into_response())
        }
        Err(AppError::Unauthorized(code)) => {
            throttle_service::record_lockouts(&auth_state.pool, ticket.failed()).await;
            Err(AppError::Unauthorized(code))
        }
        Err(other) => Err(other),
    }
}

pub async fn complete(
    Extension(auth_state): Extension<AuthState>,
    Extension(passkeys): Extension<PasskeyState>,
    headers: HeaderMap,
    Json(body): Json<RecoverBody>,
) -> Result<Response, AppError> {
    let device_name = describe_user_agent(
        headers
            .get(header::USER_AGENT)
            .and_then(|v| v.to_str().ok()),
    );
    let login = recovery_service::finish(
        &auth_state.pool,
        &auth_state.hmac_key,
        &passkeys,
        &body.ceremony_id,
        &body.credential,
        &device_name,
    )
    .await?;
    audit_service::record(
        &auth_state.pool,
        AuditEvent::RecoveryLinkUsed,
        Actor::user(login.user.id),
        None,
        json!({ "name": device_name }),
    )
    .await;
    audit_service::record(
        &auth_state.pool,
        AuditEvent::PasskeyAdded,
        Actor::user(login.user.id),
        None,
        json!({ "name": device_name, "recovery": true }),
    )
    .await;
    audit_service::record(
        &auth_state.pool,
        AuditEvent::SignIn,
        Actor::user(login.user.id),
        None,
        json!({ "method": "recovery" }),
    )
    .await;
    let cookie = refresh_cookie_value(&login.refresh_token, is_https_request(&headers));
    Ok((
        StatusCode::CREATED,
        [(header::SET_COOKIE, cookie)],
        Json(LoginResponse::from(login)),
    )
        .into_response())
}
