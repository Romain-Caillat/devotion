//! intelligence/open-to-external-agents — `agent_tokens` SQL adapter.
//!
//! Pure SQL: hashing, name and lifetime rules live in
//! `services::agent_token_service`.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct AgentTokenRow {
    pub id: Uuid,
    pub name: String,
    pub expires_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
    /// intelligence/connect-claude-everywhere — granted through OAuth
    /// (a connector) rather than minted by hand.
    pub connector: bool,
}

/// A connector's grant lives as long as its refresh token: that is the
/// date the person sees, not the hour-long access token's.
const COLUMNS: &str = "id, name, COALESCE(refresh_expires_at, expires_at) AS expires_at, \
    created_at, last_used_at, oauth_client_id IS NOT NULL AS connector";

pub(crate) async fn insert(
    pool: &PgPool,
    user_id: Uuid,
    name: &str,
    token_hash: &str,
    expires_at: DateTime<Utc>,
) -> Result<AgentTokenRow, AppError> {
    sqlx::query_as::<_, AgentTokenRow>(&format!(
        "INSERT INTO agent_tokens (user_id, name, token_hash, expires_at) VALUES ($1, $2, $3, $4)
         RETURNING {COLUMNS}"
    ))
    .bind(user_id)
    .bind(name)
    .bind(token_hash)
    .bind(expires_at)
    .fetch_one(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("insert agent token: {e}")))
}

/// The live (non-revoked, unexpired) tokens of one user, newest first.
pub(crate) async fn list_active_for_user(
    pool: &PgPool,
    user_id: Uuid,
) -> Result<Vec<AgentTokenRow>, AppError> {
    sqlx::query_as::<_, AgentTokenRow>(&format!(
        "SELECT {COLUMNS} FROM agent_tokens
         WHERE user_id = $1 AND revoked_at IS NULL
           AND COALESCE(refresh_expires_at, expires_at) > now()
         ORDER BY created_at DESC"
    ))
    .bind(user_id)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("list agent tokens: {e}")))
}

/// Revoke `id` if it is a live token of `user_id`. Returns whether a row
/// changed, so another user's id and an unknown id look the same.
pub(crate) async fn revoke(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<bool, AppError> {
    let result = sqlx::query(
        "UPDATE agent_tokens SET revoked_at = now()
         WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL",
    )
    .bind(id)
    .bind(user_id)
    .execute(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("revoke agent token: {e}")))?;
    Ok(result.rows_affected() > 0)
}

/// Authentication hot path: the live, unexpired token with this hash.
/// Returns `(token_id, user_id, name, expires_at, is_oauth_grant)`.
pub(crate) async fn find_active_by_hash(
    pool: &PgPool,
    token_hash: &str,
) -> Result<Option<(Uuid, Uuid, String, DateTime<Utc>, bool)>, AppError> {
    sqlx::query_as::<_, (Uuid, Uuid, String, DateTime<Utc>, bool)>(
        "SELECT id, user_id, name, expires_at, oauth_client_id IS NOT NULL FROM agent_tokens
         WHERE token_hash = $1 AND revoked_at IS NULL AND expires_at > now()",
    )
    .bind(token_hash)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("agent token lookup: {e}")))
}

pub(crate) async fn touch_last_used(pool: &PgPool, id: Uuid) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE agent_tokens SET last_used_at = now()
         WHERE id = $1 AND (last_used_at IS NULL OR last_used_at < now() - interval '1 minute')",
    )
    .bind(id)
    .execute(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("touch agent token: {e}")))?;
    Ok(())
}
