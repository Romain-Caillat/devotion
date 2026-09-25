//! platform/deploy-self-hosted — first-start setup endpoints.
//!
//! `GET  /api/setup` → `{ needs_setup }`: the login screen asks it to
//!   send a fresh install to the setup screen.
//! `POST /api/setup` → creates the owner account (see
//!   `services::setup_service`); the client then signs in normally.
//!
//! Both are on the public allowlist: nobody has an identity before the
//! first account exists. They take no `Access` because they touch no
//! block; the setup code is the authorization.

use std::sync::Arc;

use axum::response::IntoResponse;
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::json;

use crate::api::rest::response;
use crate::api::rest::throttle::Throttle;
use crate::error::AppError;
use crate::services::auth::AuthState;
use crate::services::permission_service::{self, PermissionGraph};
use crate::services::setup_service::{self, SetupState};
use crate::services::throttle_service::{self, Surface};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupBody {
    pub token: String,
    pub email: String,
    pub password: String,
}

pub async fn status(
    Extension(auth_state): Extension<AuthState>,
) -> Result<impl IntoResponse, AppError> {
    let needs_setup = setup_service::needs_setup(&auth_state.pool).await?;
    Ok(response::ok(json!({ "needs_setup": needs_setup })))
}

pub async fn complete(
    Extension(auth_state): Extension<AuthState>,
    Extension(setup): Extension<SetupState>,
    graph: Option<Extension<Arc<PermissionGraph>>>,
    throttle: Throttle,
    Json(body): Json<SetupBody>,
) -> Result<impl IntoResponse, AppError> {
    // access/rate-limit-sign-in — per address: nobody has an account yet.
    let ticket = throttle.begin(Surface::Setup, None)?;
    let user = match setup_service::create_owner(
        &auth_state.pool,
        &auth_state.hmac_key,
        &setup,
        &body.token,
        &body.email,
        &body.password,
    )
    .await
    {
        Ok(user) => {
            ticket.succeeded();
            user
        }
        Err(AppError::Forbidden(code)) if code == "INVALID_SETUP_TOKEN" => {
            throttle_service::record_lockouts(&auth_state.pool, ticket.failed()).await;
            return Err(AppError::Forbidden(code));
        }
        // Anything else (setup closed, a short password) says nothing
        // about the code: the dropped ticket gives the attempt back.
        Err(other) => return Err(other),
    };
    // Pages created before any account existed (a restored or
    // pre-permissions database) go to the new owner, as they would
    // have at the next boot.
    if let Some(Extension(graph)) = graph {
        permission_service::backfill_orphan_owners(&auth_state.pool, &graph).await?;
    }
    Ok(response::created(json!({ "user": user })))
}
