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

/// How the passkey is reached, as reported at registration (migration
/// 044); `None` = not reported.
pub(crate) struct NewConnection<'a> {
    pub attachment: Option<&'a str>,
    pub transports: Option<&'a [String]>,
    pub aaguid: Option<Uuid>,
    pub backup_eligible: Option<bool>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct ConnectionRow {
    pub attachment: Option<String>,
    pub transports: Option<Vec<String>>,
    pub aaguid: Option<Uuid>,
    pub backup_eligible: Option<bool>,
}

/// `Ok(None)` when the credential id is already registered (to anyone).
pub(crate) async fn insert_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    credential_id: &str,
    passkey: &serde_json::Value,
    name: &str,
    sign_count: i64,
    connection: &NewConnection<'_>,
) -> Result<Option<PasskeyRow>, AppError> {
    sqlx::query_as::<_, PasskeyRow>(&format!(
        "INSERT INTO passkeys
           (user_id, credential_id, passkey, name, sign_count,
            attachment, transports, aaguid, backup_eligible)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         ON CONFLICT (credential_id) DO NOTHING
         RETURNING {COLUMNS}"
    ))
    .bind(user_id)
    .bind(credential_id)
    .bind(passkey)
    .bind(name)
    .bind(sign_count)
    .bind(connection.attachment)
    .bind(connection.transports)
    .bind(connection.aaguid)
    .bind(connection.backup_eligible)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| internal("insert passkey", e))
}

/// The recorded connection of one of `user_id`'s passkeys.
pub(crate) async fn connection_of(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<ConnectionRow>, AppError> {
    sqlx::query_as::<_, ConnectionRow>(
        "SELECT attachment, transports, aaguid, backup_eligible
           FROM passkeys WHERE id = $1 AND user_id = $2",
    )
    .bind(id)
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| internal("passkey connection", e))
}

pub(crate) async fn list_by_user(
    pool: &PgPool,
    user_id: Uuid,
) -> Result<Vec<PasskeyRow>, AppError> {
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
/// Returns whether the account exists.
pub(crate) async fn lock_user_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
) -> Result<bool, AppError> {
    let row: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM users WHERE id = $1 FOR UPDATE")
        .bind(user_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|e| internal("lock user", e))?;
    Ok(row.is_some())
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
