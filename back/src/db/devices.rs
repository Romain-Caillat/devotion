//! access/register-devices — `devices` SQL adapter.
//!
//! Pure SQL (no kind-aware or role logic): the pairing rules, the
//! HMAC hashing and the scope checks live in `services::device_service`.

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::error::AppError;

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct DeviceRow {
    pub id: Uuid,
    pub owner_id: Uuid,
    pub name: String,
    pub device_level: String,
    pub allowed_databases: Vec<Uuid>,
    pub allowed_dashboards: Vec<Uuid>,
    pub allowed_actions: Vec<String>,
    pub pairing_expires_at: Option<DateTime<Utc>>,
    pub paired_at: Option<DateTime<Utc>>,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

const COLUMNS: &str = "id, owner_id, name, device_level, allowed_databases, allowed_dashboards, \
     allowed_actions, pairing_expires_at, paired_at, last_seen_at, created_at";

fn internal(what: &str, e: sqlx::Error) -> AppError {
    AppError::InternalError(format!("{what}: {e}"))
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn insert_device(
    pool: &PgPool,
    owner_id: Uuid,
    name: &str,
    device_level: &str,
    allowed_databases: &[Uuid],
    allowed_dashboards: &[Uuid],
    allowed_actions: &[String],
    pairing_code_hash: &str,
    pairing_expires_at: DateTime<Utc>,
) -> Result<DeviceRow, AppError> {
    sqlx::query_as::<_, DeviceRow>(&format!(
        "INSERT INTO devices
           (owner_id, name, device_level, allowed_databases, allowed_dashboards,
            allowed_actions, pairing_code_hash, pairing_expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         RETURNING {COLUMNS}"
    ))
    .bind(owner_id)
    .bind(name)
    .bind(device_level)
    .bind(allowed_databases)
    .bind(allowed_dashboards)
    .bind(allowed_actions)
    .bind(pairing_code_hash)
    .bind(pairing_expires_at)
    .fetch_one(pool)
    .await
    .map_err(|e| internal("insert_device", e))
}

/// access/sign-in-without-password — a device created already paired
/// (approved from a trusted device): no pairing code ever exists.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn insert_paired_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: Uuid,
    name: &str,
    device_level: &str,
    allowed_databases: &[Uuid],
    allowed_dashboards: &[Uuid],
    allowed_actions: &[String],
) -> Result<DeviceRow, AppError> {
    sqlx::query_as::<_, DeviceRow>(&format!(
        "INSERT INTO devices
           (owner_id, name, device_level, allowed_databases, allowed_dashboards,
            allowed_actions, paired_at, last_seen_at)
         VALUES ($1, $2, $3, $4, $5, $6, now(), now())
         RETURNING {COLUMNS}"
    ))
    .bind(owner_id)
    .bind(name)
    .bind(device_level)
    .bind(allowed_databases)
    .bind(allowed_dashboards)
    .bind(allowed_actions)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| internal("insert_paired_in_tx", e))
}

/// Live (non-revoked) devices of one owner, newest first.
pub(crate) async fn list_active_by_owner(
    pool: &PgPool,
    owner_id: Uuid,
) -> Result<Vec<DeviceRow>, AppError> {
    sqlx::query_as::<_, DeviceRow>(&format!(
        "SELECT {COLUMNS} FROM devices
         WHERE owner_id = $1 AND revoked_at IS NULL
         ORDER BY created_at DESC"
    ))
    .bind(owner_id)
    .fetch_all(pool)
    .await
    .map_err(|e| internal("list_active_by_owner", e))
}

/// A live device, only if `owner_id` owns it.
pub(crate) async fn find_active_owned(
    pool: &PgPool,
    id: Uuid,
    owner_id: Uuid,
) -> Result<Option<DeviceRow>, AppError> {
    sqlx::query_as::<_, DeviceRow>(&format!(
        "SELECT {COLUMNS} FROM devices
         WHERE id = $1 AND owner_id = $2 AND revoked_at IS NULL"
    ))
    .bind(id)
    .bind(owner_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| internal("find_active_owned", e))
}

/// A live device by id (whoever owns it).
pub(crate) async fn find_active(pool: &PgPool, id: Uuid) -> Result<Option<DeviceRow>, AppError> {
    sqlx::query_as::<_, DeviceRow>(&format!(
        "SELECT {COLUMNS} FROM devices WHERE id = $1 AND revoked_at IS NULL"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|e| internal("find_active", e))
}

/// The live device behind a permanent token hash.
pub(crate) async fn find_active_by_token_hash(
    pool: &PgPool,
    token_hash: &str,
) -> Result<Option<DeviceRow>, AppError> {
    sqlx::query_as::<_, DeviceRow>(&format!(
        "SELECT {COLUMNS} FROM devices WHERE token_hash = $1 AND revoked_at IS NULL"
    ))
    .bind(token_hash)
    .fetch_optional(pool)
    .await
    .map_err(|e| internal("find_active_by_token_hash", e))
}

/// Consume a pairing code: lock the matching live, unexpired, unpaired
/// row and clear the code so it cannot be used twice. The caller then
/// finishes the pairing inside the same transaction.
pub(crate) async fn take_pairing_code_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    pairing_code_hash: &str,
) -> Result<Option<DeviceRow>, AppError> {
    sqlx::query_as::<_, DeviceRow>(&format!(
        "UPDATE devices
         SET pairing_code_hash = NULL, pairing_expires_at = NULL, paired_at = now(),
             last_seen_at = now()
         WHERE pairing_code_hash = $1
           AND revoked_at IS NULL
           AND paired_at IS NULL
           AND pairing_expires_at > now()
         RETURNING {COLUMNS}"
    ))
    .bind(pairing_code_hash)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| internal("take_pairing_code_in_tx", e))
}

pub(crate) async fn set_token_hash_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    token_hash: &str,
) -> Result<(), AppError> {
    sqlx::query("UPDATE devices SET token_hash = $2 WHERE id = $1")
        .bind(id)
        .bind(token_hash)
        .execute(&mut **tx)
        .await
        .map_err(|e| internal("set_token_hash_in_tx", e))?;
    Ok(())
}

/// Replace the pairing code of a live, not-yet-paired device. Returns
/// false when there is no such device of that owner.
pub(crate) async fn reset_pairing_code(
    pool: &PgPool,
    id: Uuid,
    owner_id: Uuid,
    pairing_code_hash: &str,
    pairing_expires_at: DateTime<Utc>,
) -> Result<bool, AppError> {
    let res = sqlx::query(
        "UPDATE devices SET pairing_code_hash = $3, pairing_expires_at = $4
         WHERE id = $1 AND owner_id = $2 AND revoked_at IS NULL AND paired_at IS NULL",
    )
    .bind(id)
    .bind(owner_id)
    .bind(pairing_code_hash)
    .bind(pairing_expires_at)
    .execute(pool)
    .await
    .map_err(|e| internal("reset_pairing_code", e))?;
    Ok(res.rows_affected() > 0)
}

pub(crate) async fn rename(
    pool: &PgPool,
    id: Uuid,
    owner_id: Uuid,
    name: &str,
) -> Result<Option<DeviceRow>, AppError> {
    sqlx::query_as::<_, DeviceRow>(&format!(
        "UPDATE devices SET name = $3
         WHERE id = $1 AND owner_id = $2 AND revoked_at IS NULL
         RETURNING {COLUMNS}"
    ))
    .bind(id)
    .bind(owner_id)
    .bind(name)
    .fetch_optional(pool)
    .await
    .map_err(|e| internal("rename", e))
}

/// Revoke a device and every session it holds, in one transaction.
/// Returns false when there is no live device of that owner.
pub(crate) async fn revoke(pool: &PgPool, id: Uuid, owner_id: Uuid) -> Result<bool, AppError> {
    let mut tx = pool.begin().await.map_err(|e| internal("begin", e))?;
    let res = sqlx::query(
        "UPDATE devices
         SET revoked_at = now(), token_hash = NULL, pairing_code_hash = NULL
         WHERE id = $1 AND owner_id = $2 AND revoked_at IS NULL",
    )
    .bind(id)
    .bind(owner_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| internal("revoke device", e))?;
    if res.rows_affected() == 0 {
        return Ok(false);
    }
    sqlx::query("UPDATE sessions SET revoked_at = now() WHERE device_id = $1 AND revoked_at IS NULL")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| internal("revoke device sessions", e))?;
    tx.commit().await.map_err(|e| internal("commit", e))?;
    Ok(true)
}

/// Record activity, at most once a minute per device.
pub(crate) async fn touch_last_seen(pool: &PgPool, id: Uuid) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE devices SET last_seen_at = now()
         WHERE id = $1 AND (last_seen_at IS NULL OR last_seen_at < now() - interval '1 minute')",
    )
    .bind(id)
    .execute(pool)
    .await
    .map_err(|e| internal("touch_last_seen", e))?;
    Ok(())
}

pub(crate) async fn is_active(pool: &PgPool, id: Uuid) -> Result<bool, AppError> {
    let row: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM devices WHERE id = $1 AND revoked_at IS NULL")
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(|e| internal("is_active", e))?;
    Ok(row.is_some())
}
