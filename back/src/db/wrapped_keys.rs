//! access/enforce-encryption-tiers — `wrapped_keys` SQL adapter.
//!
//! Pure SQL over ciphertext: the rules (which wrapper may carry which
//! level, one key per version, the last copy) live in
//! `services::key_service`.

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::error::AppError;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct WrappedKeyRow {
    pub id: Uuid,
    pub level: String,
    pub key_version: i32,
    pub key_id: String,
    pub wrapper: String,
    pub passkey_id: Option<Uuid>,
    /// The passkey's WebAuthn credential id (base64url), joined in.
    pub credential_id: Option<String>,
    pub passkey_name: Option<String>,
    pub authenticator: Option<String>,
    pub alg: String,
    pub salt: String,
    pub kdf: Option<serde_json::Value>,
    pub iv: String,
    pub ct: String,
    pub created_at: DateTime<Utc>,
}

pub struct NewWrappedKey<'a> {
    pub user_id: Uuid,
    pub level: &'a str,
    pub key_version: i32,
    pub key_id: &'a str,
    pub wrapper: &'a str,
    pub passkey_id: Option<Uuid>,
    pub authenticator: Option<&'a str>,
    pub alg: &'a str,
    pub salt: &'a str,
    pub kdf: Option<&'a serde_json::Value>,
    pub iv: &'a str,
    pub ct: &'a str,
}

const SELECT: &str = "SELECT w.id, w.level, w.key_version, w.key_id, w.wrapper, w.passkey_id,
        p.credential_id, p.name AS passkey_name, w.authenticator, w.alg, w.salt, w.kdf,
        w.iv, w.ct, w.created_at
   FROM wrapped_keys w LEFT JOIN passkeys p ON p.id = w.passkey_id";

fn internal(what: &str, e: sqlx::Error) -> AppError {
    AppError::internal(what, e)
}

pub async fn list_by_user(pool: &PgPool, user_id: Uuid) -> Result<Vec<WrappedKeyRow>, AppError> {
    sqlx::query_as::<_, WrappedKeyRow>(&format!(
        "{SELECT} WHERE w.user_id = $1 ORDER BY w.level, w.key_version, w.created_at, w.id"
    ))
    .bind(user_id)
    .fetch_all(pool)
    .await
    .map_err(|e| internal("list wrapped keys", e))
}

/// Serialise every key change of one user (the users row lock).
pub async fn lock_user_in_tx(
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

pub async fn list_by_user_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
) -> Result<Vec<WrappedKeyRow>, AppError> {
    sqlx::query_as::<_, WrappedKeyRow>(&format!("{SELECT} WHERE w.user_id = $1"))
        .bind(user_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| internal("list wrapped keys", e))
}

/// `Ok(None)` when this passkey already carries this key version.
pub async fn insert_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    k: &NewWrappedKey<'_>,
) -> Result<Option<Uuid>, AppError> {
    let row: Option<(Uuid,)> = sqlx::query_as(
        "INSERT INTO wrapped_keys
           (user_id, level, key_version, key_id, wrapper, passkey_id, authenticator,
            alg, salt, kdf, iv, ct)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
         ON CONFLICT (user_id, level, key_version, passkey_id) WHERE passkey_id IS NOT NULL
         DO NOTHING
         RETURNING id",
    )
    .bind(k.user_id)
    .bind(k.level)
    .bind(k.key_version)
    .bind(k.key_id)
    .bind(k.wrapper)
    .bind(k.passkey_id)
    .bind(k.authenticator)
    .bind(k.alg)
    .bind(k.salt)
    .bind(k.kdf)
    .bind(k.iv)
    .bind(k.ct)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| internal("insert wrapped key", e))?;
    Ok(row.map(|r| r.0))
}

pub async fn delete_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    id: Uuid,
) -> Result<bool, AppError> {
    let done = sqlx::query("DELETE FROM wrapped_keys WHERE id = $1 AND user_id = $2")
        .bind(id)
        .bind(user_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| internal("delete wrapped key", e))?;
    Ok(done.rows_affected() == 1)
}
