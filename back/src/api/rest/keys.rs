//! access/enforce-encryption-tiers — the signed-in user's wrapped level
//! keys (user only: a device or a guest never reaches them, they hold no
//! key). Ciphertext in, ciphertext out; see `services::key_service`.
//!
//! - `GET    /api/keys` → every copy (the client picks the ones its
//!   passkeys or the paper card can open);
//! - `POST   /api/keys` → `{ copies: [{ level, keyVersion, keyId, wrapper,
//!   alg, salt, iv, ct }], stepUp }` → the new copies. One or two copies
//!   (one per level), all bound to the passkey that signed; a card copy
//!   replaces the previous card. The step-up comes from
//!   `POST /api/passkeys/step-up { purpose: "manage_keys" }`;
//! - `DELETE /api/keys/{id}` → `{ stepUp }`.
//!
//! Each add and remove goes to the audit log (`key_copies_added`,
//! `recovery_card_replaced`, `key_copy_removed`): who, which passkey or
//! the card, which level and version, approved with which passkey. Never
//! a salt, an IV, a ciphertext or a key id.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Deserialize;
use sqlx::PgPool;
use uuid::Uuid;

use super::access::Access;
use super::response::{created, ok};
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::key_service::{self, NewCopies};
use crate::services::passkey_service::{PasskeyState, StepUpProof};

pub async fn list(State(pool): State<PgPool>, access: Access) -> Result<Response, AppError> {
    let user = access.user_id()?;
    Ok(ok(key_service::list(&pool, user).await?).into_response())
}

pub async fn add(
    State(pool): State<PgPool>,
    Extension(passkeys): Extension<PasskeyState>,
    access: Access,
    Json(body): Json<NewCopies>,
) -> Result<Response, AppError> {
    let user = access.user_id()?;
    let added = key_service::add(&pool, &passkeys, user, body).await?;
    let event = if added.replaced_card {
        AuditEvent::RecoveryCardReplaced
    } else {
        AuditEvent::KeyCopiesAdded
    };
    audit_service::record(
        &pool,
        event,
        Actor::caller(&access.caller),
        None,
        key_service::added_details(&added),
    )
    .await;
    Ok(created(added.copies).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RemoveBody {
    pub step_up: StepUpProof,
}

pub async fn remove(
    State(pool): State<PgPool>,
    Extension(passkeys): Extension<PasskeyState>,
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<RemoveBody>,
) -> Result<Response, AppError> {
    let user = access.user_id()?;
    let removed = key_service::remove(&pool, &passkeys, user, id, body.step_up).await?;
    audit_service::record(
        &pool,
        AuditEvent::KeyCopyRemoved,
        Actor::caller(&access.caller),
        None,
        key_service::removed_details(&removed),
    )
    .await;
    Ok(StatusCode::NO_CONTENT.into_response())
}
