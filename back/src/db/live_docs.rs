//! editor/anchor-live-editing-server-side — SQL adapter for
//! `page_live_doc_updates`. Stores opaque Yjs update bytes; what they
//! mean, when they are merged and what is derived from them lives in
//! `services::live_doc_service`.
//!
//! Every writer here takes a transaction that already holds the page's
//! row lock (see migration 033 for why).

use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::db::blocks::BlockRow;
use crate::error::AppError;

/// Lock a block row whatever its liveness (a page trashed while someone
/// edits it still keeps what they typed). `None` when it does not exist.
pub async fn lock_row_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
) -> Result<Option<BlockRow>, AppError> {
    let row = sqlx::query_as::<_, BlockRow>("SELECT * FROM blocks WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?;
    Ok(row)
}

/// All stored updates of a page, oldest first.
pub async fn list_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    page_id: Uuid,
) -> Result<Vec<Vec<u8>>, AppError> {
    let rows: Vec<(Vec<u8>,)> =
        sqlx::query_as("SELECT data FROM page_live_doc_updates WHERE page_id = $1 ORDER BY seq")
            .bind(page_id)
            .fetch_all(&mut **tx)
            .await?;
    Ok(rows.into_iter().map(|(d,)| d).collect())
}

pub async fn has_any_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    page_id: Uuid,
) -> Result<bool, AppError> {
    let (exists,): (bool,) =
        sqlx::query_as("SELECT EXISTS (SELECT 1 FROM page_live_doc_updates WHERE page_id = $1)")
            .bind(page_id)
            .fetch_one(&mut **tx)
            .await?;
    Ok(exists)
}

pub async fn append_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    page_id: Uuid,
    data: &[u8],
) -> Result<(), AppError> {
    sqlx::query("INSERT INTO page_live_doc_updates (page_id, data) VALUES ($1, $2)")
        .bind(page_id)
        .bind(data)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Replace every stored update of a page with one (compaction).
pub async fn replace_all_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    page_id: Uuid,
    data: &[u8],
) -> Result<(), AppError> {
    sqlx::query("DELETE FROM page_live_doc_updates WHERE page_id = $1")
        .bind(page_id)
        .execute(&mut **tx)
        .await?;
    append_in_tx(tx, page_id, data).await
}

pub async fn count_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    page_id: Uuid,
) -> Result<i64, AppError> {
    let (n,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM page_live_doc_updates WHERE page_id = $1")
            .bind(page_id)
            .fetch_one(&mut **tx)
            .await?;
    Ok(n)
}

/// Write the derived body (`properties.content`) of a locked page,
/// keeping every other key. Unlike `blocks::merge_block_properties_in_tx`
/// it also writes a trashed page: what is typed into a page someone
/// else just trashed is kept, and is there again when it is restored.
pub async fn set_content_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    page_id: Uuid,
    content: &serde_json::Value,
) -> Result<BlockRow, AppError> {
    let row = sqlx::query_as::<_, BlockRow>(
        r#"
        UPDATE blocks
        SET properties = properties || jsonb_build_object('content', $2::jsonb),
            version = version + 1
        WHERE id = $1
        RETURNING *
        "#,
    )
    .bind(page_id)
    .bind(content)
    .fetch_one(&mut **tx)
    .await?;
    Ok(row)
}

/// access/enforce-encryption-tiers — the pages whose stored updates
/// hold `needle` as raw bytes (Yjs stores strings as UTF-8).
pub async fn pages_mentioning(pool: &sqlx::PgPool, needle: &[u8]) -> Result<Vec<Uuid>, AppError> {
    let rows: Vec<(Uuid,)> = sqlx::query_as(
        "SELECT DISTINCT page_id FROM page_live_doc_updates WHERE position($1::bytea in data) > 0",
    )
    .bind(needle)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}
