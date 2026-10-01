//! capture/photograph-documents — SQL adapter for `document_captures`
//! and `document_examples`. Primitives in, rows out; who may read or
//! confirm what is decided in `services::document_service`.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct CaptureRow {
    pub id: Uuid,
    #[allow(dead_code)] // the lookup filters on it
    pub user_id: Uuid,
    pub file_id: Uuid,
    pub mime_type: String,
    pub summary: String,
    pub entry_id: Option<Uuid>,
    #[allow(dead_code)] // read by diagnostics
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ExampleRow {
    pub collection_id: Uuid,
    pub summary: String,
    pub title: String,
    pub values: Value,
}

pub async fn create_capture(
    pool: &PgPool,
    user_id: Uuid,
    file_id: Uuid,
    mime_type: &str,
) -> Result<CaptureRow, AppError> {
    Ok(sqlx::query_as::<_, CaptureRow>(
        "INSERT INTO document_captures (user_id, file_id, mime_type) VALUES ($1, $2, $3) RETURNING *",
    )
    .bind(user_id)
    .bind(file_id)
    .bind(mime_type)
    .fetch_one(pool)
    .await?)
}

/// The capture `id` if it belongs to `user_id`.
pub async fn get_capture_of(
    pool: &PgPool,
    id: Uuid,
    user_id: Uuid,
) -> Result<Option<CaptureRow>, AppError> {
    Ok(sqlx::query_as::<_, CaptureRow>(
        "SELECT * FROM document_captures WHERE id = $1 AND user_id = $2",
    )
    .bind(id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?)
}

pub async fn set_capture_summary(pool: &PgPool, id: Uuid, summary: &str) -> Result<(), AppError> {
    sqlx::query("UPDATE document_captures SET summary = $2 WHERE id = $1")
        .bind(id)
        .bind(summary)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn set_capture_entry(pool: &PgPool, id: Uuid, entry_id: Uuid) -> Result<(), AppError> {
    sqlx::query("UPDATE document_captures SET entry_id = $2 WHERE id = $1")
        .bind(id)
        .bind(entry_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Add an example made from the capture `capture_id` and keep only the
/// newest `keep` for that person and database, in one transaction.
#[allow(clippy::too_many_arguments)]
pub async fn push_example(
    pool: &PgPool,
    user_id: Uuid,
    collection_id: Uuid,
    capture_id: Uuid,
    summary: &str,
    title: &str,
    values: &Value,
    keep: i64,
) -> Result<(), AppError> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO document_examples (user_id, collection_id, capture_id, summary, title, \"values\") \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(user_id)
    .bind(collection_id)
    .bind(capture_id)
    .bind(summary)
    .bind(title)
    .bind(values)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "DELETE FROM document_examples WHERE user_id = $1 AND collection_id = $2 AND id NOT IN \
         (SELECT id FROM document_examples WHERE user_id = $1 AND collection_id = $2 \
          ORDER BY created_at DESC, id DESC LIMIT $3)",
    )
    .bind(user_id)
    .bind(collection_id)
    .bind(keep)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// The person's examples for these databases, newest first.
pub async fn list_examples(
    pool: &PgPool,
    user_id: Uuid,
    collection_ids: &[Uuid],
) -> Result<Vec<ExampleRow>, AppError> {
    Ok(sqlx::query_as::<_, ExampleRow>(
        "SELECT collection_id, summary, title, \"values\" FROM document_examples \
         WHERE user_id = $1 AND collection_id = ANY($2) ORDER BY created_at DESC, id DESC",
    )
    .bind(user_id)
    .bind(collection_ids)
    .fetch_all(pool)
    .await?)
}

/// access/enforce-encryption-tiers — `(user_id, entry_id)` of every
/// capture whose original is `file_id`.
pub async fn captures_of_file(
    pool: &PgPool,
    file_id: Uuid,
) -> Result<Vec<(Uuid, Option<Uuid>)>, AppError> {
    Ok(sqlx::query_as(
        "SELECT user_id, entry_id FROM document_captures WHERE file_id = $1 ORDER BY id",
    )
    .bind(file_id)
    .fetch_all(pool)
    .await?)
}

/// `captures_of_file`, locked for the rest of the transaction.
pub async fn captures_of_file_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    file_id: Uuid,
) -> Result<Vec<(Uuid, Option<Uuid>)>, AppError> {
    Ok(sqlx::query_as(
        "SELECT user_id, entry_id FROM document_captures WHERE file_id = $1 ORDER BY id FOR UPDATE",
    )
    .bind(file_id)
    .fetch_all(&mut **tx)
    .await?)
}

/// access/enforce-encryption-tiers — delete the captures whose original
/// is `file_id`, with the examples made from them: by capture id, and
/// for an example written before migration 046 (no capture id) by the
/// same person and summary. Returns how many captures went.
pub async fn forget_captures_of_file_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    file_id: Uuid,
) -> Result<u64, AppError> {
    let gone: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        "DELETE FROM document_captures WHERE file_id = $1 RETURNING id, user_id, summary",
    )
    .bind(file_id)
    .fetch_all(&mut **tx)
    .await?;
    for (capture_id, user_id, summary) in &gone {
        sqlx::query(
            "DELETE FROM document_examples WHERE capture_id = $1 \
             OR (capture_id IS NULL AND $3 <> '' AND user_id = $2 AND summary = $3)",
        )
        .bind(capture_id)
        .bind(user_id)
        .bind(summary)
        .execute(&mut **tx)
        .await?;
    }
    Ok(gone.len() as u64)
}
