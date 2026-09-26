//! access/sign-in-without-password — `device_requests` SQL adapter.
//!
//! Pure SQL: who may decide, the throttle and the credential hand-over
//! live in `services::device_request_service`.

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::error::AppError;

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct DeviceRequestRow {
    pub id: Uuid,
    pub user_id: Option<Uuid>,
    pub match_number: i16,
    pub description: String,
    pub status: String,
    pub device_level: Option<String>,
    pub device_name: Option<String>,
    pub allowed_databases: Vec<Uuid>,
    pub allowed_dashboards: Vec<Uuid>,
    pub allowed_actions: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

const COLUMNS: &str = "id, user_id, match_number, description, status, device_level, \
     device_name, allowed_databases, allowed_dashboards, allowed_actions, created_at, expires_at";

fn internal(what: &str, e: sqlx::Error) -> AppError {
    AppError::internal(what, e)
}

pub(crate) async fn insert(
    pool: &PgPool,
    secret_hash: &str,
    user_id: Option<Uuid>,
    match_number: i16,
    description: &str,
    expires_at: DateTime<Utc>,
) -> Result<DeviceRequestRow, AppError> {
    sqlx::query_as::<_, DeviceRequestRow>(&format!(
        "INSERT INTO device_requests (secret_hash, user_id, match_number, description, expires_at)
         VALUES ($1, $2, $3, $4, $5)
         RETURNING {COLUMNS}"
    ))
    .bind(secret_hash)
    .bind(user_id)
    .bind(match_number)
    .bind(description)
    .bind(expires_at)
    .fetch_one(pool)
    .await
    .map_err(|e| internal("insert device request", e))
}

/// Pending, unexpired requests naming this account, oldest first.
pub(crate) async fn list_pending_for_user(
    pool: &PgPool,
    user_id: Uuid,
) -> Result<Vec<DeviceRequestRow>, AppError> {
    sqlx::query_as::<_, DeviceRequestRow>(&format!(
        "SELECT {COLUMNS} FROM device_requests
         WHERE user_id = $1 AND status = 'pending' AND expires_at > now()
         ORDER BY created_at, id"
    ))
    .bind(user_id)
    .fetch_all(pool)
    .await
    .map_err(|e| internal("list device requests", e))
}

/// Lock a request that names this account, whatever its state.
pub(crate) async fn lock_for_user_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    user_id: Uuid,
) -> Result<Option<DeviceRequestRow>, AppError> {
    sqlx::query_as::<_, DeviceRequestRow>(&format!(
        "SELECT {COLUMNS} FROM device_requests WHERE id = $1 AND user_id = $2 FOR UPDATE"
    ))
    .bind(id)
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| internal("lock device request", e))
}

/// Lock a request by the secret its device polls with.
pub(crate) async fn lock_by_secret_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    secret_hash: &str,
) -> Result<Option<DeviceRequestRow>, AppError> {
    sqlx::query_as::<_, DeviceRequestRow>(&format!(
        "SELECT {COLUMNS} FROM device_requests WHERE secret_hash = $1 FOR UPDATE"
    ))
    .bind(secret_hash)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| internal("lock device request", e))
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn approve_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    device_level: &str,
    device_name: &str,
    allowed_databases: &[Uuid],
    allowed_dashboards: &[Uuid],
    allowed_actions: &[String],
    collect_until: DateTime<Utc>,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE device_requests
         SET status = 'approved', device_level = $2, device_name = $3,
             allowed_databases = $4, allowed_dashboards = $5, allowed_actions = $6,
             decided_at = now(), expires_at = GREATEST(expires_at, $7)
         WHERE id = $1",
    )
    .bind(id)
    .bind(device_level)
    .bind(device_name)
    .bind(allowed_databases)
    .bind(allowed_dashboards)
    .bind(allowed_actions)
    .bind(collect_until)
    .execute(&mut **tx)
    .await
    .map_err(|e| internal("approve device request", e))?;
    Ok(())
}

pub(crate) async fn deny_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
) -> Result<(), AppError> {
    sqlx::query("UPDATE device_requests SET status = 'denied', decided_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(|e| internal("deny device request", e))?;
    Ok(())
}

/// One more wrong number typed for this request; returns the new count.
pub(crate) async fn record_number_miss_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
) -> Result<i16, AppError> {
    sqlx::query_scalar(
        "UPDATE device_requests SET number_misses = number_misses + 1 WHERE id = $1
         RETURNING number_misses",
    )
    .bind(id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| internal("count device request miss", e))
}

/// Close a request for good with the given status.
pub(crate) async fn close_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    status: &str,
) -> Result<(), AppError> {
    sqlx::query("UPDATE device_requests SET status = $2, decided_at = now() WHERE id = $1")
        .bind(id)
        .bind(status)
        .execute(&mut **tx)
        .await
        .map_err(|e| internal("close device request", e))?;
    Ok(())
}

pub(crate) async fn mark_collected_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    device_id: Uuid,
) -> Result<(), AppError> {
    sqlx::query("UPDATE device_requests SET status = 'collected', device_id = $2 WHERE id = $1")
        .bind(id)
        .bind(device_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| internal("collect device request", e))?;
    Ok(())
}
