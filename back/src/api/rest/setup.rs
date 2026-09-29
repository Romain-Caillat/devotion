//! platform/deploy-self-hosted — first-start setup endpoints.
//!
//! `GET  /api/setup`         → `{ needs_setup, passkeys }`: the login screen asks
//!   it to send a fresh install to the setup screen.
//! `POST /api/setup/options` → `{ token, email }`: checks the setup code
//!   and returns the passkey registration challenge
//!   (access/sign-in-without-password).
//! `POST /api/setup`         → `{ ceremonyId, credential }`: creates the
//!   owner with that passkey, makes this browser a trusted device and
//!   signs it in (same response as a sign-in, refresh cookie included).
//!
//! All three are on the public allowlist: nobody has an identity before
//! the first account exists. They take no `Access` because they touch no
//! block; the setup code is the authorization.

use std::sync::Arc;

use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::json;
use webauthn_rs::prelude::RegisterPublicKeyCredential;

use crate::api::rest::auth::{LoginResponse, is_https_request, refresh_cookie_value};
use crate::api::rest::response;
use crate::api::rest::throttle::Throttle;
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::auth::AuthState;
use crate::services::device_request_service::describe_user_agent;
use crate::services::passkey_service::PasskeyState;
use crate::services::permission_service::{self, PermissionGraph};
use crate::services::setup_service::{self, SetupState};
use crate::services::throttle_service::{self, Surface};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupOptionsBody {
    pub token: String,
    pub email: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SetupBody {
    pub ceremony_id: String,
    pub credential: RegisterPublicKeyCredential,
}

/// `passkeys`: whether this server can use passkeys at all (its
/// relying party is configured), so the screens offer them or not.
pub async fn status(
    Extension(auth_state): Extension<AuthState>,
    Extension(passkeys): Extension<PasskeyState>,
) -> Result<impl IntoResponse, AppError> {
    let needs_setup = setup_service::needs_setup(&auth_state.pool).await?;
    Ok(response::ok(
        json!({ "needs_setup": needs_setup, "passkeys": passkeys.is_enabled() }),
    ))
}

pub async fn options(
    Extension(auth_state): Extension<AuthState>,
    Extension(setup): Extension<SetupState>,
    Extension(passkeys): Extension<PasskeyState>,
    throttle: Throttle,
    Json(body): Json<SetupOptionsBody>,
) -> Result<Response, AppError> {
    // access/rate-limit-sign-in — per address: nobody has an account yet.
    let ticket = throttle.begin(Surface::Setup, None)?;
    match setup_service::begin_owner_passkey(
        &auth_state.pool,
        &auth_state.hmac_key,
        &setup,
        &passkeys,
        &body.token,
        &body.email,
    )
    .await
    {
        Ok(challenge) => {
            ticket.succeeded();
            Ok(response::ok(challenge).into_response())
        }
        Err(AppError::Forbidden(code)) if code == "INVALID_SETUP_TOKEN" => {
            throttle_service::record_lockouts(&auth_state.pool, ticket.failed()).await;
            Err(AppError::Forbidden(code))
        }
        // Anything else (setup closed, a bad email) says nothing about
        // the code: the dropped ticket gives the attempt back.
        Err(other) => Err(other),
    }
}

pub async fn complete(
    Extension(auth_state): Extension<AuthState>,
    Extension(setup): Extension<SetupState>,
    Extension(passkeys): Extension<PasskeyState>,
    Extension(graph): Extension<Arc<PermissionGraph>>,
    headers: HeaderMap,
    Json(body): Json<SetupBody>,
) -> Result<Response, AppError> {
    let device_name = describe_user_agent(
        headers
            .get(header::USER_AGENT)
            .and_then(|v| v.to_str().ok()),
    );
    let login = setup_service::create_owner_with_passkey(
        &auth_state.pool,
        &auth_state.hmac_key,
        &setup,
        &passkeys,
        &body.ceremony_id,
        &body.credential,
        &device_name,
    )
    .await?;
    // Pages created before any account existed (a restored or
    // pre-permissions database) go to the new owner, as they would
    // have at the next boot.
    permission_service::backfill_orphan_owners(&auth_state.pool, &graph).await?;
    audit_service::record(
        &auth_state.pool,
        AuditEvent::PasskeyAdded,
        Actor::user(login.user.id),
        None,
        json!({ "name": device_name, "setup": true }),
    )
    .await;
    audit_service::record(
        &auth_state.pool,
        AuditEvent::SignIn,
        Actor::user(login.user.id),
        None,
        json!({ "method": "passkey", "setup": true }),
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
