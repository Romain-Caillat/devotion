//! intelligence/open-to-external-agents — `/api/agent-tokens` REST
//! handlers.
//!
//! Private routes and user-only: a share-link guest or a device cannot
//! mint a standing credential, and an agent token never reaches them
//! (the middleware accepts it on `/api/mcp` only). Each user sees and
//! revokes only their own tokens.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Deserialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::api::rest::access::Access;
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::auth::AuthState;
use crate::services::{agent_activity_service, agent_token_service, permission_service};

use super::response::{created, ok};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CreateAgentTokenBody {
    pub name: String,
    #[serde(default)]
    pub lifetime_days: Option<i64>,
}

pub async fn create(
    State(pool): State<PgPool>,
    Extension(auth_state): Extension<AuthState>,
    access: Access,
    Json(body): Json<CreateAgentTokenBody>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    let minted = agent_token_service::create(
        &pool,
        &auth_state.hmac_key,
        user_id,
        &body.name,
        body.lifetime_days,
    )
    .await?;
    // The name only: the token itself never reaches the journal.
    audit_service::record(
        &pool,
        AuditEvent::AgentTokenCreated,
        Actor::caller(&access.caller),
        Some(minted.agent_token.id),
        serde_json::json!({ "name": minted.agent_token.name }),
    )
    .await;
    Ok(created(minted).into_response())
}

pub async fn list(State(pool): State<PgPool>, access: Access) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(agent_token_service::list(&pool, user_id).await?).into_response())
}

pub async fn revoke(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    agent_token_service::revoke(&pool, user_id, id).await?;
    audit_service::record(
        &pool,
        AuditEvent::AgentTokenRevoked,
        Actor::caller(&access.caller),
        Some(id),
        serde_json::json!({}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// intelligence/share-with-agents — `GET /api/agent-access`: the
/// person's two agents (to share with them like with someone) and what
/// is shared with them directly.
pub async fn access(State(pool): State<PgPool>, access: Access) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(permission_service::agent_access(&pool, &access.graph, user_id).await?).into_response())
}

/// intelligence/show-agent-activity — `GET /api/agent-tokens/{id}/activity`:
/// what this agent read, did and waits for.
pub async fn activity(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(agent_activity_service::activity(&pool, user_id, id).await?).into_response())
}

/// intelligence/show-agent-activity — `GET /api/agent-touch/{block_id}`:
/// what an agent of the person last did to this block (`null` when
/// nothing), for its "by Claude" mark. A block the caller cannot read
/// answers 404.
pub async fn touch(
    State(pool): State<PgPool>,
    access: Access,
    Path(block_id): Path<Uuid>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    permission_service::ensure_can_read(&access.graph, &access.caller, block_id).await?;
    Ok(ok(agent_activity_service::touch(&pool, user_id, block_id).await?).into_response())
}
