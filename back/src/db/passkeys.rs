//! access/sign-in-without-password — `passkeys` SQL adapter.
//!
//! Pure SQL: the WebAuthn ceremonies, the counter check and the
//! last-passkey rule live in `services::passkey_service`.

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::error::AppError;

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct PasskeyRow {
    pub id: Uuid,
    pub passkey: serde_json::Value,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

const COLUMNS: &str = "id, passkey, name, created_at, last_used_at";

fn internal(what: &str, e: sqlx::Error) -> AppError {
    AppError::internal(what, e)
}

/// `Ok(None)` when the credential id is already registered (to anyone).
pub(crate) async fn insert_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    credential_id: &str,
    passkey: &serde_json::Value,
    name: &str,
    sign_count: i64,
) -> Result<Option<PasskeyRow>, AppError> {
    sqlx::query_as::<_, PasskeyRow>(&format!(
        "INSERT INTO passkeys (user_id, credential_id, passkey, name, sign_count)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (credential_id) DO NOTHING
         RETURNING {COLUMNS}"
    ))
    .bind(user_id)
    .bind(credential_id)
    .bind(passkey)
    .bind(name)
    .bind(sign_count)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| internal("insert passkey", e))
}

pub(crate) async fn list_by_user(pool: &PgPool, user_id: Uuid) -> Result<Vec<PasskeyRow>, AppError> {
    sqlx::query_as::<_, PasskeyRow>(&format!(
        "SELECT {COLUMNS} FROM passkeys WHERE user_id = $1 ORDER BY created_at, id"
    ))
    .bind(user_id)
    .fetch_all(pool)
    .await
    .map_err(|e| internal("list passkeys", e))
}

/// Lock one credential's row for the counter check and update.
pub(crate) async fn lock_by_credential_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    credential_id: &str,
) -> Result<Option<PasskeyRow>, AppError> {
    sqlx::query_as::<_, PasskeyRow>(&format!(
        "SELECT {COLUMNS} FROM passkeys WHERE user_id = $1 AND credential_id = $2 FOR UPDATE"
    ))
    .bind(user_id)
    .bind(credential_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| internal("lock passkey", e))
}

pub(crate) async fn record_use_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    passkey: &serde_json::Value,
    sign_count: i64,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE passkeys SET passkey = $2, sign_count = $3, last_used_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(passkey)
    .bind(sign_count)
    .execute(&mut **tx)
    .await
    .map_err(|e| internal("record passkey use", e))?;
    Ok(())
}

pub(crate) async fn rename(
    pool: &PgPool,
    id: Uuid,
    user_id: Uuid,
    name: &str,
) -> Result<Option<PasskeyRow>, AppError> {
    sqlx::query_as::<_, PasskeyRow>(&format!(
        "UPDATE passkeys SET name = $3 WHERE id = $1 AND user_id = $2 RETURNING {COLUMNS}"
    ))
    .bind(id)
    .bind(user_id)
    .bind(name)
    .fetch_optional(pool)
    .await
    .map_err(|e| internal("rename passkey", e))
}

/// Lock the user row, so two removals of one account's passkeys run
/// one after the other (the last-passkey rule counts, then deletes).
/// Returns whether the account has a password.
pub(crate) async fn lock_user_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
) -> Result<Option<bool>, AppError> {
    let row: Option<(bool,)> = sqlx::query_as(
        "SELECT password_hash IS NOT NULL FROM users WHERE id = $1 FOR UPDATE",
    )
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| internal("lock user", e))?;
    Ok(row.map(|r| r.0))
}

pub(crate) async fn count_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
) -> Result<i64, AppError> {
    sqlx::query_scalar("SELECT COUNT(*) FROM passkeys WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| internal("count passkeys", e))
}

pub(crate) async fn delete_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    user_id: Uuid,
) -> Result<Option<String>, AppError> {
    let row: Option<(String,)> =
        sqlx::query_as("DELETE FROM passkeys WHERE id = $1 AND user_id = $2 RETURNING name")
            .bind(id)
            .bind(user_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|e| internal("delete passkey", e))?;
    Ok(row.map(|r| r.0))
}
