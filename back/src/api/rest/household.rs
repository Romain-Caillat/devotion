//! access/manage-household — household endpoints.
//!
//! Public, for the invited person's device (no identity yet; the
//! invitation code, then the poll secret, is the grant):
//! - `POST /api/auth/join/options` → `{ code }`: `{ name, email,
//!   ceremonyId, options }` (a passkey registration challenge). The code
//!   is not spent yet. Throttled per address; a bad code is 401
//!   `INVALID_INVITATION`.
//! - `POST /api/auth/join` → `{ ceremonyId, credential }`: spends the
//!   code, returns `{ secret, matchNumber, expiresAt }`.
//! - `POST /api/auth/join/collect` → `{ secret }`: `{ status: "pending" }`,
//!   `{ status: "closed" }`, or `{ status: "approved", kind: "trusted",
//!   user, access_token, … }` with the refresh cookie.
//!
//! Private, signed-in users only (guests 401; restricted devices never
//! reach `/api/household/*`, see `middleware::auth::device_route`):
//! - `GET    /api/household/members` — any member;
//! - `DELETE /api/household/members/{userId}` — administrator;
//! - `GET    /api/household/invitations` — administrator;
//! - `POST   /api/household/invitations` → `{ name, email }`;
//! - `DELETE /api/household/invitations/{id}`;
//! - `POST   /api/household/invitations/{id}/approve` → `{ stepUp }`
//!   (the challenge comes from `POST /api/passkeys/step-up` with
//!   `{ purpose: "approve_member", requestId: <id>, number }`);
//! - `POST   /api/household/invitations/{id}/deny`.

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;
use webauthn_rs::prelude::RegisterPublicKeyCredential;

use super::access::Access;
use super::auth::is_https_request;
use super::devices::{PairOutput, paired_output};
use super::response::{created, ok};
use super::share_tokens::FrontendOrigin;
use super::throttle::Throttle;
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::auth::AuthState;
use crate::services::device_request_service::describe_user_agent;
use crate::services::household_service::{self, Collected, InvitationView};
use crate::services::passkey_service::{PasskeyState, StepUpProof};
use crate::services::throttle_service::{self, Surface};

// ------------------------------------------------------------ public

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JoinOptionsBody {
    pub code: String,
}

// POST /api/auth/join/options — public.
pub async fn join_options(
    Extension(auth_state): Extension<AuthState>,
    Extension(passkeys): Extension<PasskeyState>,
    throttle: Throttle,
    Json(body): Json<JoinOptionsBody>,
) -> Result<Response, AppError> {
    // Per address: a code names no account until it is checked.
    let ticket = throttle.begin(Surface::Invitation, None)?;
    match household_service::begin_join(
        &auth_state.pool,
        &auth_state.hmac_key,
        &passkeys,
        &body.code,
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

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct JoinBody {
    pub ceremony_id: String,
    pub credential: RegisterPublicKeyCredential,
}

// POST /api/auth/join — public.
pub async fn join(
    Extension(auth_state): Extension<AuthState>,
    Extension(passkeys): Extension<PasskeyState>,
    headers: HeaderMap,
    Json(body): Json<JoinBody>,
) -> Result<Response, AppError> {
    let description = describe_user_agent(
        headers
            .get(header::USER_AGENT)
            .and_then(|v| v.to_str().ok()),
    );
    let (requested, invitation) = household_service::finish_join(
        &auth_state.pool,
        &auth_state.hmac_key,
        &passkeys,
        &body.ceremony_id,
        &body.credential,
        &description,
    )
    .await?;
    audit_service::record(
        &auth_state.pool,
        AuditEvent::MemberJoinRequested,
        Actor::anonymous(&invitation.email),
        None,
        json!({ "invitationId": invitation.id, "name": invitation.name, "description": description }),
    )
    .await;
    Ok(ok(requested).into_response())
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

// POST /api/auth/join/collect — public.
pub async fn collect(
    Extension(auth_state): Extension<AuthState>,
    headers: HeaderMap,
    Json(body): Json<CollectBody>,
) -> Result<Response, AppError> {
    match household_service::collect(&auth_state.pool, &auth_state.hmac_key, &body.secret).await? {
        Collected::Pending => Ok(ok(json!({ "status": "pending" })).into_response()),
        Collected::Closed => Ok(ok(json!({ "status": "closed" })).into_response()),
        Collected::Approved { paired } => {
            let (cookie, output) = paired_output(
                &auth_state.pool,
                paired,
                is_https_request(&headers),
                "household_join",
            )
            .await;
            Ok((
                StatusCode::OK,
                [(header::SET_COOKIE, cookie)],
                Json(json!({ "data": Approved { status: "approved", output } })),
            )
                .into_response())
        }
    }
}

// ------------------------------------------------------------ members

// GET /api/household/members
pub async fn list_members(
    State(pool): State<PgPool>,
    access: Access,
) -> Result<Response, AppError> {
    access.user_id()?;
    Ok(ok(household_service::list_members(&pool).await?).into_response())
}

// DELETE /api/household/members/{user_id}
pub async fn remove_member(
    State(pool): State<PgPool>,
    Path(user_id): Path<Uuid>,
    access: Access,
) -> Result<Response, AppError> {
    access.user_id()?;
    let removed =
        household_service::remove(&pool, access.graph.as_ref(), &access.caller, user_id).await?;
    audit_service::record(
        &pool,
        AuditEvent::MemberRemoved,
        Actor::caller(&access.caller),
        None,
        serde_json::to_value(&removed).unwrap_or_default(),
    )
    .await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

// ------------------------------------------------------------ invitations

// GET /api/household/invitations
pub async fn list_invitations(
    State(pool): State<PgPool>,
    access: Access,
) -> Result<Response, AppError> {
    access.user_id()?;
    Ok(ok(household_service::list_invitations(&pool, &access.caller).await?).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InviteBody {
    pub name: String,
    pub email: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct InvitedOutput {
    invitation: InvitationView,
    /// Hand this to the person. Shown once.
    join_url: String,
}

// POST /api/household/invitations
pub async fn invite(
    State(pool): State<PgPool>,
    Extension(auth_state): Extension<AuthState>,
    Extension(origin): Extension<FrontendOrigin>,
    access: Access,
    Json(body): Json<InviteBody>,
) -> Result<Response, AppError> {
    access.user_id()?;
    let invited = household_service::invite(
        &pool,
        &auth_state.hmac_key,
        &access.caller,
        &body.name,
        &body.email,
    )
    .await?;
    audit_service::record(
        &pool,
        AuditEvent::MemberInvited,
        Actor::caller(&access.caller),
        None,
        json!({
            "invitationId": invited.invitation.id,
            "name": invited.invitation.name,
            "email": invited.invitation.email,
        }),
    )
    .await;
    let join_url = format!(
        "{}/join?code={}",
        origin.0.trim_end_matches('/'),
        invited.code
    );
    Ok(created(InvitedOutput {
        invitation: invited.invitation,
        join_url,
    })
    .into_response())
}

async fn record_invitation(
    pool: &PgPool,
    access: &Access,
    event: AuditEvent,
    inv: &InvitationView,
) {
    audit_service::record(
        pool,
        event,
        Actor::caller(&access.caller),
        None,
        json!({ "invitationId": inv.id, "name": inv.name, "email": inv.email }),
    )
    .await;
}

// DELETE /api/household/invitations/{id}
pub async fn revoke_invitation(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
) -> Result<Response, AppError> {
    access.user_id()?;
    let inv = household_service::revoke(&pool, &access.caller, id).await?;
    record_invitation(&pool, &access, AuditEvent::MemberInvitationRevoked, &inv).await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ApproveBody {
    pub step_up: StepUpProof,
}

// POST /api/household/invitations/{id}/approve
pub async fn approve(
    State(pool): State<PgPool>,
    Extension(passkeys): Extension<PasskeyState>,
    Path(id): Path<Uuid>,
    access: Access,
    Json(body): Json<ApproveBody>,
) -> Result<Response, AppError> {
    access.user_id()?;
    let member = household_service::approve(
        &pool,
        access.graph.as_ref(),
        &passkeys,
        &access.caller,
        id,
        body.step_up,
    )
    .await?;
    audit_service::record(
        &pool,
        AuditEvent::MemberApproved,
        Actor::caller(&access.caller),
        None,
        json!({ "invitationId": id, "userId": member.id, "name": member.name, "email": member.email }),
    )
    .await;
    Ok(ok(member).into_response())
}

// POST /api/household/invitations/{id}/deny
pub async fn deny(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
) -> Result<Response, AppError> {
    access.user_id()?;
    let inv = household_service::deny(&pool, &access.caller, id).await?;
    record_invitation(&pool, &access, AuditEvent::MemberJoinDenied, &inv).await;
    Ok(StatusCode::NO_CONTENT.into_response())
}
