//! access/build-audit-log — SQL adapter for `audit_events`. Insert and
//! read only: the table refuses UPDATE / TRUNCATE, and DELETE outside
//! the retention purge (see migration 017). What an event means lives
//! in `services::audit_service`.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AuditRow {
    pub id: i64,
    pub occurred_at: DateTime<Utc>,
    pub event: String,
    pub actor_type: String,
    pub actor_id: Option<Uuid>,
    pub actor_label: Option<String>,
    pub object_id: Option<Uuid>,
    pub details: serde_json::Value,
}

/// Append one event. A user actor without a label gets the user's
/// current email.
pub async fn insert(
    pool: &PgPool,
    event: &str,
    actor_type: &str,
    actor_id: Option<Uuid>,
    actor_label: Option<&str>,
    object_id: Option<Uuid>,
    details: &serde_json::Value,
) -> Result<(), AppError> {
    sqlx::query(
        r#"
        INSERT INTO audit_events (event, actor_type, actor_id, actor_label, object_id, details)
        VALUES (
            $1, $2, $3,
            COALESCE($4, CASE WHEN $2 = 'user' THEN (SELECT email FROM users WHERE id = $3) END),
            $5, $6
        )
        "#,
    )
    .bind(event)
    .bind(actor_type)
    .bind(actor_id)
    .bind(actor_label)
    .bind(object_id)
    .bind(details)
    .execute(pool)
    .await?;
    Ok(())
}

/// Filters for [`list`]. `None` = no constraint.
#[derive(Debug, Default, Clone)]
pub struct AuditFilter {
    pub events: Option<Vec<String>>,
    pub actor_id: Option<Uuid>,
    pub object_id: Option<Uuid>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    /// Only rows with an id strictly below this one (the cursor).
    pub before: Option<i64>,
}

/// Newest first, at most `limit` rows.
pub async fn list(
    pool: &PgPool,
    filter: &AuditFilter,
    limit: i64,
) -> Result<Vec<AuditRow>, AppError> {
    let rows = sqlx::query_as::<_, AuditRow>(
        r#"
        SELECT id, occurred_at, event, actor_type, actor_id, actor_label, object_id, details
        FROM audit_events
        WHERE ($1::text[] IS NULL OR event = ANY($1))
          AND ($2::uuid IS NULL OR actor_id = $2)
          AND ($3::uuid IS NULL OR object_id = $3)
          AND ($4::timestamptz IS NULL OR occurred_at >= $4)
          AND ($5::timestamptz IS NULL OR occurred_at < $5)
          AND ($6::bigint IS NULL OR id < $6)
        ORDER BY id DESC
        LIMIT $7
        "#,
    )
    .bind(filter.events.as_deref())
    .bind(filter.actor_id)
    .bind(filter.object_id)
    .bind(filter.from)
    .bind(filter.to)
    .bind(filter.before)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Delete every event older than `days` days. The table's trigger only
/// lets this through inside a transaction that raised the purge flag,
/// and never for a retention under its 90-day floor.
pub async fn purge_older_than(pool: &PgPool, days: u32) -> Result<u64, AppError> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT set_config('devotion.audit_purge', 'on', true), set_config('devotion.audit_retention_days', $1, true)")
        .bind(days.to_string())
        .execute(&mut *tx)
        .await?;
    let deleted = sqlx::query(
        "DELETE FROM audit_events WHERE occurred_at < now() - make_interval(days => $1)",
    )
    .bind(days as i32)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    Ok(deleted)
}

pub async fn is_admin(pool: &PgPool, user_id: Uuid) -> Result<bool, AppError> {
    let row: Option<(bool,)> = sqlx::query_as("SELECT is_admin FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(pool)
        .await?;
    Ok(row.is_some_and(|(a,)| a))
}

/// When no user is an administrator, promote the oldest one. Covers a
/// first user inserted by hand (psql) instead of by the bootstrap.
pub async fn ensure_an_admin(pool: &PgPool) -> Result<(), AppError> {
    sqlx::query(
        r#"
        UPDATE users SET is_admin = true
        WHERE id = (SELECT id FROM users ORDER BY created_at, id LIMIT 1)
          AND NOT EXISTS (SELECT 1 FROM users WHERE is_admin)
        "#,
    )
    .execute(pool)
    .await?;
    Ok(())
}
