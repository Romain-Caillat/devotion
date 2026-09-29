//! access/sign-in-without-password — `recovery_links` SQL adapter.
//!
//! Pure SQL: minting, the single-use rule and what a redeemed link
//! grants live in `services::recovery_service`.

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::error::AppError;

/// Store a new link for `user_id`, voiding its unused earlier ones.
pub(crate) async fn replace_for_user(
    pool: &PgPool,
    user_id: Uuid,
    token_hash: &str,
    expires_at: DateTime<Utc>,
) -> Result<Uuid, AppError> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin tx", e))?;
    sqlx::query("DELETE FROM recovery_links WHERE user_id = $1 AND used_at IS NULL")
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::internal("void recovery links", e))?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO recovery_links (user_id, token_hash, expires_at) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(user_id)
    .bind(token_hash)
    .bind(expires_at)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| AppError::internal("insert recovery link", e))?;
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit tx", e))?;
    Ok(id)
}

/// A live link (unused, unexpired): `(link id, user id, email)`.
pub(crate) async fn find_live(
    pool: &PgPool,
    token_hash: &str,
) -> Result<Option<(Uuid, Uuid, String)>, AppError> {
    sqlx::query_as(
        "SELECT r.id, r.user_id, u.email
         FROM recovery_links r JOIN users u ON u.id = r.user_id
         WHERE r.token_hash = $1 AND r.used_at IS NULL AND r.expires_at > now()",
    )
    .bind(token_hash)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::internal("find recovery link", e))
}

/// Spend a link, if still live. `Ok(false)` when it was already used,
/// expired or voided in the meantime.
pub(crate) async fn take_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    user_id: Uuid,
) -> Result<bool, AppError> {
    let row = sqlx::query(
        "UPDATE recovery_links SET used_at = now()
         WHERE id = $1 AND user_id = $2 AND used_at IS NULL AND expires_at > now()",
    )
    .bind(id)
    .bind(user_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| AppError::internal("take recovery link", e))?;
    Ok(row.rows_affected() == 1)
}
