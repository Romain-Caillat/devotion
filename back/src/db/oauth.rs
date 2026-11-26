//! intelligence/connect-claude-everywhere — OAuth clients, codes and
//! grants. Pure SQL: validation, hashing and lifetimes live in
//! `services::oauth_service`.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;

fn internal(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |e| AppError::InternalError(format!("{what}: {e}"))
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ClientRow {
    pub id: String,
    pub name: String,
    pub redirect_uris: Vec<String>,
}

pub(crate) async fn insert_client(
    pool: &PgPool,
    id: &str,
    name: &str,
    redirect_uris: &[String],
) -> Result<(), AppError> {
    sqlx::query("INSERT INTO oauth_clients (id, name, redirect_uris) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(name)
        .bind(redirect_uris)
        .execute(pool)
        .await
        .map_err(internal("insert oauth client"))?;
    Ok(())
}

pub(crate) async fn find_client(pool: &PgPool, id: &str) -> Result<Option<ClientRow>, AppError> {
    sqlx::query_as::<_, ClientRow>(
        "SELECT id, name, redirect_uris FROM oauth_clients WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(internal("find oauth client"))
}

pub(crate) async fn count_clients(pool: &PgPool) -> Result<i64, AppError> {
    sqlx::query_scalar("SELECT count(*) FROM oauth_clients")
        .fetch_one(pool)
        .await
        .map_err(internal("count oauth clients"))
}

pub(crate) async fn insert_code(
    pool: &PgPool,
    code_hash: &str,
    client_id: &str,
    user_id: Uuid,
    redirect_uri: &str,
    code_challenge: &str,
    expires_at: DateTime<Utc>,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO oauth_codes (code_hash, client_id, user_id, redirect_uri, code_challenge, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(code_hash)
    .bind(client_id)
    .bind(user_id)
    .bind(redirect_uri)
    .bind(code_challenge)
    .bind(expires_at)
    .execute(pool)
    .await
    .map_err(internal("insert oauth code"))?;
    Ok(())
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct CodeRow {
    pub client_id: String,
    pub user_id: Uuid,
    pub redirect_uri: String,
    pub code_challenge: String,
}

/// Spend a code: marks it used and returns it, once. An unknown,
/// expired or already spent code returns `None`.
pub(crate) async fn take_code(pool: &PgPool, code_hash: &str) -> Result<Option<CodeRow>, AppError> {
    sqlx::query_as::<_, CodeRow>(
        "UPDATE oauth_codes SET used_at = now()
         WHERE code_hash = $1 AND used_at IS NULL AND expires_at > now()
         RETURNING client_id, user_id, redirect_uri, code_challenge",
    )
    .bind(code_hash)
    .fetch_optional(pool)
    .await
    .map_err(internal("take oauth code"))
}

/// Old codes are useless; drop them while minting new ones.
pub(crate) async fn purge_codes(pool: &PgPool) -> Result<(), AppError> {
    sqlx::query("DELETE FROM oauth_codes WHERE expires_at < now() - interval '1 day'")
        .execute(pool)
        .await
        .map_err(internal("purge oauth codes"))?;
    Ok(())
}

/// A grant: an agent token row carrying a refresh token.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn insert_grant(
    pool: &PgPool,
    user_id: Uuid,
    client_id: &str,
    name: &str,
    token_hash: &str,
    expires_at: DateTime<Utc>,
    refresh_hash: &str,
    refresh_expires_at: DateTime<Utc>,
) -> Result<Uuid, AppError> {
    sqlx::query_scalar(
        "INSERT INTO agent_tokens
           (user_id, name, token_hash, expires_at, oauth_client_id, refresh_hash, refresh_expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(user_id)
    .bind(name)
    .bind(token_hash)
    .bind(expires_at)
    .bind(client_id)
    .bind(refresh_hash)
    .bind(refresh_expires_at)
    .fetch_one(pool)
    .await
    .map_err(internal("insert oauth grant"))
}

/// How long a rotated-out refresh token is still honoured: room for a
/// client that never received the answer to retry.
pub const REFRESH_GRACE_SECS: i32 = 60;

/// What presenting a refresh token came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rotation {
    /// Rotated: new access and refresh hashes on the same row.
    Rotated(Uuid),
    /// The token was the previous one, past its grace: the grant was
    /// revoked (`(token id, owner)`), the refresh refused.
    Reused(Uuid, Uuid),
    /// Unknown, revoked, expired, or another client's.
    Refused,
}

/// Rotate a live grant found by its refresh hash. The current token
/// rotates and the one it replaces is kept for [`REFRESH_GRACE_SECS`];
/// the previous token within its grace rotates again (the client lost
/// the answer); past it, the grant is revoked (a replay).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn rotate_grant(
    pool: &PgPool,
    old_refresh_hash: &str,
    client_id: &str,
    token_hash: &str,
    expires_at: DateTime<Utc>,
    refresh_hash: &str,
    refresh_expires_at: DateTime<Utc>,
) -> Result<Rotation, AppError> {
    let rotated: Option<Uuid> = sqlx::query_scalar(
        "UPDATE agent_tokens
         SET token_hash = $3, expires_at = $4, refresh_hash = $5, refresh_expires_at = $6,
             prev_refresh_hash = $1,
             prev_refresh_until = now() + make_interval(secs => $7)
         WHERE refresh_hash = $1 AND oauth_client_id = $2
           AND revoked_at IS NULL AND refresh_expires_at > now()
         RETURNING id",
    )
    .bind(old_refresh_hash)
    .bind(client_id)
    .bind(token_hash)
    .bind(expires_at)
    .bind(refresh_hash)
    .bind(refresh_expires_at)
    .bind(f64::from(REFRESH_GRACE_SECS))
    .fetch_optional(pool)
    .await
    .map_err(internal("rotate oauth grant"))?;
    if let Some(id) = rotated {
        return Ok(Rotation::Rotated(id));
    }
    // The previous token, within its grace: the client never got the
    // answer. The token issued then is dropped for the new one.
    let retried: Option<Uuid> = sqlx::query_scalar(
        "UPDATE agent_tokens
         SET token_hash = $3, expires_at = $4, refresh_hash = $5, refresh_expires_at = $6
         WHERE prev_refresh_hash = $1 AND oauth_client_id = $2
           AND prev_refresh_until > now()
           AND revoked_at IS NULL AND refresh_expires_at > now()
         RETURNING id",
    )
    .bind(old_refresh_hash)
    .bind(client_id)
    .bind(token_hash)
    .bind(expires_at)
    .bind(refresh_hash)
    .bind(refresh_expires_at)
    .fetch_optional(pool)
    .await
    .map_err(internal("retry oauth grant"))?;
    if let Some(id) = retried {
        return Ok(Rotation::Rotated(id));
    }
    // The previous token past its grace: someone else holds the grant.
    let revoked: Option<(Uuid, Uuid)> = sqlx::query_as(
        "UPDATE agent_tokens SET revoked_at = now()
         WHERE prev_refresh_hash = $1 AND oauth_client_id = $2 AND revoked_at IS NULL
         RETURNING id, user_id",
    )
    .bind(old_refresh_hash)
    .bind(client_id)
    .fetch_optional(pool)
    .await
    .map_err(internal("revoke replayed oauth grant"))?;
    Ok(match revoked {
        Some((id, user_id)) => Rotation::Reused(id, user_id),
        None => Rotation::Refused,
    })
}
