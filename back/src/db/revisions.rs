//! editor/restore-page-history — SQL adapter for `block_revisions`.
//! Knows nothing about what a revision holds; the grouping and
//! retention rules live in `services::history_service`.

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::error::AppError;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct RevisionRow {
    pub id: Uuid,
    pub author_id: Option<Uuid>,
    pub properties: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A revision as listed: no content, only who, when, and the title.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct RevisionSummaryRow {
    pub id: Uuid,
    pub author_id: Option<Uuid>,
    pub author_email: Option<String>,
    pub title: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Newest revision of a block. The caller holds the block's row lock,
/// which serialises concurrent writers to the same history.
pub async fn latest_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    block_id: Uuid,
) -> Result<Option<RevisionRow>, AppError> {
    let row = sqlx::query_as::<_, RevisionRow>(
        r#"
        SELECT * FROM block_revisions
        WHERE block_id = $1
        ORDER BY created_at DESC, id DESC
        LIMIT 1
        "#,
    )
    .bind(block_id)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row)
}

/// Insert a revision. `at` backdates it (both timestamps); `None` = now.
pub async fn insert_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    block_id: Uuid,
    author_id: Option<Uuid>,
    properties: &serde_json::Value,
    at: Option<DateTime<Utc>>,
) -> Result<(), AppError> {
    sqlx::query(
        r#"
        INSERT INTO block_revisions (block_id, author_id, properties, created_at, updated_at)
        VALUES ($1, $2, $3, COALESCE($4, now()), COALESCE($4, now()))
        "#,
    )
    .bind(block_id)
    .bind(author_id)
    .bind(properties)
    .bind(at)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Replace a revision's state and mark it current as of now.
pub async fn update_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    properties: &serde_json::Value,
) -> Result<(), AppError> {
    sqlx::query("UPDATE block_revisions SET properties = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(properties)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Every revision of a block, newest first, without its content.
pub async fn list(pool: &PgPool, block_id: Uuid) -> Result<Vec<RevisionSummaryRow>, AppError> {
    let rows = sqlx::query_as::<_, RevisionSummaryRow>(
        r#"
        SELECT r.id, r.author_id, u.email AS author_email,
               r.properties->>'title' AS title, r.created_at, r.updated_at
        FROM block_revisions r
        LEFT JOIN users u ON u.id = r.author_id
        WHERE r.block_id = $1
        ORDER BY r.created_at DESC, r.id DESC
        "#,
    )
    .bind(block_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// One revision, only if it belongs to `block_id`: a revision id taken
/// from another page must not open through this one.
pub async fn get(
    pool: &PgPool,
    block_id: Uuid,
    revision_id: Uuid,
) -> Result<RevisionRow, AppError> {
    sqlx::query_as::<_, RevisionRow>(
        "SELECT * FROM block_revisions WHERE block_id = $1 AND id = $2",
    )
    .bind(block_id)
    .bind(revision_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Revision {revision_id} not found")))
}

/// The revision just before `revision_id` on the same block, if any.
pub async fn previous(
    pool: &PgPool,
    block_id: Uuid,
    revision: &RevisionRow,
) -> Result<Option<RevisionRow>, AppError> {
    let row = sqlx::query_as::<_, RevisionRow>(
        r#"
        SELECT * FROM block_revisions
        WHERE block_id = $1 AND (created_at, id) < ($2, $3)
        ORDER BY created_at DESC, id DESC
        LIMIT 1
        "#,
    )
    .bind(block_id)
    .bind(revision.created_at)
    .bind(revision.id)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

/// Delete every revision that was superseded before `cutoff`, i.e.
/// whose successor was created before it. A page's newest revision is
/// its current state and is never deleted, however old: an edit made
/// today to a page untouched for a year must still be undoable.
pub async fn delete_superseded_before(
    pool: &PgPool,
    cutoff: DateTime<Utc>,
) -> Result<u64, AppError> {
    let result = sqlx::query(
        r#"
        DELETE FROM block_revisions r
        WHERE EXISTS (
            SELECT 1 FROM block_revisions n
            WHERE n.block_id = r.block_id
              AND (n.created_at, n.id) > (r.created_at, r.id)
              AND n.created_at < $1
        )
        "#,
    )
    .bind(cutoff)
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}
