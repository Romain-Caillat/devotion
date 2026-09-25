//! calendar-server/serve-caldav — `app_passwords` SQL adapter.
//!
//! Pure SQL: hashing, name validation and ownership rules live in
//! `services::app_password_service`.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct AppPasswordRow {
    pub id: Uuid,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

pub(crate) async fn insert(
    pool: &PgPool,
    user_id: Uuid,
    name: &str,
    token_hash: &str,
) -> Result<AppPasswordRow, AppError> {
    sqlx::query_as::<_, AppPasswordRow>(
        "INSERT INTO app_passwords (user_id, name, token_hash) VALUES ($1, $2, $3)
         RETURNING id, name, created_at, last_used_at",
    )
    .bind(user_id)
    .bind(name)
    .bind(token_hash)
    .fetch_one(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("insert app password: {e}")))
}

/// The live (non-revoked) passwords of one user, newest first.
pub(crate) async fn list_active_for_user(
    pool: &PgPool,
    user_id: Uuid,
) -> Result<Vec<AppPasswordRow>, AppError> {
    sqlx::query_as::<_, AppPasswordRow>(
        "SELECT id, name, created_at, last_used_at FROM app_passwords
         WHERE user_id = $1 AND revoked_at IS NULL
         ORDER BY created_at DESC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("list app passwords: {e}")))
}

/// Revoke `id` if it is a live password of `user_id`. Returns whether a
/// row changed, so another user's id and an unknown id look the same.
pub(crate) async fn revoke(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<bool, AppError> {
    let result = sqlx::query(
        "UPDATE app_passwords SET revoked_at = now()
         WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL",
    )
    .bind(id)
    .bind(user_id)
    .execute(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("revoke app password: {e}")))?;
    Ok(result.rows_affected() > 0)
}

/// Authentication hot path: the live password with this hash, joined to
/// its owner's email. Returns `(password_id, user_id, email)`.
pub(crate) async fn find_active_by_hash(
    pool: &PgPool,
    token_hash: &str,
) -> Result<Option<(Uuid, Uuid, String)>, AppError> {
    sqlx::query_as::<_, (Uuid, Uuid, String)>(
        "SELECT p.id, p.user_id, u.email FROM app_passwords p
         JOIN users u ON u.id = p.user_id
         WHERE p.token_hash = $1 AND p.revoked_at IS NULL",
    )
    .bind(token_hash)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("app password lookup: {e}")))
}

pub(crate) async fn touch_last_used(pool: &PgPool, id: Uuid) -> Result<(), AppError> {
    sqlx::query("UPDATE app_passwords SET last_used_at = now()
         WHERE id = $1 AND (last_used_at IS NULL OR last_used_at < now() - interval '1 minute')")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| AppError::InternalError(format!("touch app password: {e}")))?;
    Ok(())
}
