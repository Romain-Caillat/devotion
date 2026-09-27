//! platform/report-ui-feedback — SQL adapter for `debug_reports`.
//! Insert and read only; what a report holds is decided in
//! `services::debug_report_service`.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct DebugReportRow {
    pub id: Uuid,
    pub created_at: DateTime<Utc>,
    pub user_id: Option<Uuid>,
    pub user_email: Option<String>,
    pub prompt: String,
    pub elements: serde_json::Value,
    pub context: serde_json::Value,
    pub server_version: String,
}

/// Store one report; the sender's email is copied from `users`.
pub async fn insert(
    pool: &PgPool,
    user_id: Uuid,
    prompt: &str,
    elements: &serde_json::Value,
    context: &serde_json::Value,
    server_version: &str,
) -> Result<DebugReportRow, AppError> {
    let row = sqlx::query_as::<_, DebugReportRow>(
        r#"
        INSERT INTO debug_reports (user_id, user_email, prompt, elements, context, server_version)
        VALUES ($1, (SELECT email FROM users WHERE id = $1), $2, $3, $4, $5)
        RETURNING id, created_at, user_id, user_email, prompt, elements, context, server_version
        "#,
    )
    .bind(user_id)
    .bind(prompt)
    .bind(elements)
    .bind(context)
    .bind(server_version)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// Reports created at or after `since` (all when `None`), newest first.
pub async fn list(
    pool: &PgPool,
    since: Option<DateTime<Utc>>,
    limit: i64,
) -> Result<Vec<DebugReportRow>, AppError> {
    let rows = sqlx::query_as::<_, DebugReportRow>(
        r#"
        SELECT id, created_at, user_id, user_email, prompt, elements, context, server_version
        FROM debug_reports
        WHERE $1::timestamptz IS NULL OR created_at >= $1
        ORDER BY created_at DESC, id DESC
        LIMIT $2
        "#,
    )
    .bind(since)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}
