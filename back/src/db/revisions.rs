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
    pub authors: Vec<Uuid>,
    pub properties: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A revision as listed: no content, only who, when, and the title.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct RevisionSummaryRow {
    pub id: Uuid,
    /// `[{id, email}]` in order of first save; `email` is null for an
    /// author that is not a user (a device) or no longer exists.
    pub authors: serde_json::Value,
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
    author: Option<Uuid>,
    properties: &serde_json::Value,
    at: Option<DateTime<Utc>>,
) -> Result<(), AppError> {
    sqlx::query(
        r#"
        INSERT INTO block_revisions (block_id, authors, properties, created_at, updated_at)
        VALUES ($1, $2, $3, COALESCE($4, now()), COALESCE($4, now()))
        "#,
    )
    .bind(block_id)
    .bind(author.into_iter().collect::<Vec<Uuid>>())
    .bind(properties)
    .bind(at)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Replace a revision's state, mark it current as of now, and add
/// `author` to its authors if not already there.
pub async fn update_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    properties: &serde_json::Value,
    author: Option<Uuid>,
) -> Result<(), AppError> {
    sqlx::query(
        r#"
        UPDATE block_revisions
        SET properties = $2,
            updated_at = now(),
            authors = CASE
                WHEN $3::uuid IS NULL OR $3::uuid = ANY(authors) THEN authors
                ELSE array_append(authors, $3::uuid)
            END
        WHERE id = $1
        "#,
    )
    .bind(id)
    .bind(properties)
    .bind(author)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Rewrite, in every revision of every child of `parent_id`, the value
/// stored at `values.<key>` through `renames` (a JSON object old → new).
/// One statement, so chained renames (A→B with B→C) never compound.
/// Timestamps are left alone: a relabel is not an edit, and must not
/// shift grouping or retention.
pub async fn rename_values_of_children_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    parent_id: Uuid,
    key: &str,
    renames: &serde_json::Value,
) -> Result<u64, AppError> {
    let result = sqlx::query(
        r#"
        UPDATE block_revisions
        SET properties = jsonb_set(properties, ARRAY['values', $2], $3 -> (properties -> 'values' ->> $2), false)
        WHERE block_id IN (SELECT id FROM blocks WHERE parent_id = $1)
          AND jsonb_typeof(properties -> 'values' -> $2) = 'string'
          AND $3 ? (properties -> 'values' ->> $2)
        "#,
    )
    .bind(parent_id)
    .bind(key)
    .bind(renames)
    .execute(&mut **tx)
    .await?;
    Ok(result.rows_affected())
}

/// Remove `values.<key>` from every revision of every child of
/// `parent_id`. Timestamps are left alone, like a rename.
pub async fn remove_value_key_of_children_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    parent_id: Uuid,
    key: &str,
) -> Result<u64, AppError> {
    let result = sqlx::query(
        r#"
        UPDATE block_revisions
        SET properties = properties #- ARRAY['values', $2]
        WHERE block_id IN (SELECT id FROM blocks WHERE parent_id = $1)
          AND jsonb_typeof(properties -> 'values') = 'object'
          AND (properties -> 'values') ? $2
        "#,
    )
    .bind(parent_id)
    .bind(key)
    .execute(&mut **tx)
    .await?;
    Ok(result.rows_affected())
}

/// access/enforce-encryption-tiers — remove from every revision of
/// `block_ids` the value at `values.<key>` unless it is an encrypted
/// envelope (an object with a `ct`). Used when a cell turns protected: the
/// clear value it had must not survive in the history. The revision then
/// reads as if that cell was empty. Timestamps are left alone.
pub async fn erase_clear_values_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    block_ids: &[Uuid],
    key: &str,
) -> Result<u64, AppError> {
    let result = sqlx::query(
        r#"
        UPDATE block_revisions
        SET properties = properties #- ARRAY['values', $2]
        WHERE block_id = ANY($1)
          AND jsonb_typeof(properties -> 'values') = 'object'
          AND (properties -> 'values') ? $2
          AND NOT (jsonb_typeof(properties -> 'values' -> $2) = 'object'
                   AND (properties -> 'values' -> $2) ? 'ct')
        "#,
    )
    .bind(block_ids)
    .bind(key)
    .execute(&mut **tx)
    .await?;
    Ok(result.rows_affected())
}

/// Every revision of a block, newest first, without its content.
///
/// Paged on `(created_at DESC, id DESC)`, resuming strictly after `after`.
pub async fn list(
    pool: &PgPool,
    block_id: Uuid,
    after: Option<(chrono::DateTime<chrono::Utc>, Uuid)>,
    limit: i64,
) -> Result<Vec<RevisionSummaryRow>, AppError> {
    let (at, id) = match after {
        Some((a, i)) => (Some(a), Some(i)),
        None => (None, None),
    };
    let rows = sqlx::query_as::<_, RevisionSummaryRow>(
        r#"
        SELECT r.id,
               COALESCE(
                   (SELECT jsonb_agg(jsonb_build_object('id', a.id, 'email', u.email) ORDER BY a.ord)
                    FROM unnest(r.authors) WITH ORDINALITY AS a(id, ord)
                    LEFT JOIN users u ON u.id = a.id),
                   '[]'::jsonb
               ) AS authors,
               r.properties->>'title' AS title, r.created_at, r.updated_at
        FROM block_revisions r
        WHERE r.block_id = $1
          AND ($2::timestamptz IS NULL OR (r.created_at, r.id) < ($2, $3::uuid))
        ORDER BY r.created_at DESC, r.id DESC
        LIMIT $4
        "#,
    )
    .bind(block_id)
    .bind(at)
    .bind(id)
    .bind(limit)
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

/// access/enforce-encryption-tiers — `(id, block_id, properties)` of
/// every revision, of any block, whose state holds `needle` somewhere in
/// its text. A coarse pre-filter: callers re-check the JSON itself.
pub async fn mentioning(
    pool: &PgPool,
    needle: &str,
) -> Result<Vec<(Uuid, Uuid, serde_json::Value)>, AppError> {
    Ok(sqlx::query_as(
        "SELECT id, block_id, properties FROM block_revisions \
         WHERE strpos(properties::text, $1) > 0 ORDER BY id",
    )
    .bind(needle)
    .fetch_all(pool)
    .await?)
}

/// `mentioning`, locked for the rest of the transaction.
pub async fn mentioning_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    needle: &str,
) -> Result<Vec<(Uuid, Uuid, serde_json::Value)>, AppError> {
    Ok(sqlx::query_as(
        "SELECT id, block_id, properties FROM block_revisions \
         WHERE strpos(properties::text, $1) > 0 ORDER BY id FOR UPDATE",
    )
    .bind(needle)
    .fetch_all(&mut **tx)
    .await?)
}

/// Rewrite a revision's state in place, keeping its authors and dates:
/// the version stays the one it was, minus what is erased from it.
pub async fn rewrite_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    properties: &serde_json::Value,
) -> Result<(), AppError> {
    sqlx::query("UPDATE block_revisions SET properties = $2 WHERE id = $1")
        .bind(id)
        .bind(properties)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
