//! global-query/maintain-semantic-index — SQL adapter for the derived
//! `semantic_index` table. The table is maintained by a trigger on
//! `blocks` (migration 016, which documents the extraction rule); this
//! module only reads it and drives the rebuild, one batch at a time.

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::error::AppError;

// Items marked `allow(dead_code)` form the read path. It has no HTTP
// caller until global-query/query-across-databases, so the binary
// target sees them unused; the library and its tests use them.

/// One indexed value. `value_number` is the NUMERIC rendered as text so
/// no float ever touches an amount.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct IndexRow {
    pub block_id: Uuid,
    pub collection_id: Uuid,
    pub property: String,
    pub tag: String,
    pub value_text: Option<String>,
    pub value_number: Option<String>,
    pub value_date: Option<DateTime<Utc>>,
}

/// Bounds on the typed value columns. Every bound is optional; the
/// caller has already validated them.
#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct ValueBounds {
    pub date_from: Option<DateTime<Utc>>,
    pub date_before: Option<DateTime<Utc>>,
    /// Decimal strings, cast to NUMERIC in SQL.
    pub number_min: Option<String>,
    pub number_max: Option<String>,
    pub text_equals: Option<String>,
}

#[allow(dead_code)]
const ROW_COLUMNS: &str = "block_id, collection_id, property, tag, value_text, \
     value_number::text AS value_number, value_date";

/// Index rows for `tag` inside `collections`, matching `bounds`, in a
/// stable order, at most `limit`.
#[allow(dead_code)]
pub async fn query<'e, E>(
    executor: E,
    tag: &str,
    collections: &[Uuid],
    bounds: &ValueBounds,
    limit: i64,
) -> Result<Vec<IndexRow>, AppError>
where
    E: sqlx::PgExecutor<'e>,
{
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(format!(
        "SELECT {ROW_COLUMNS} FROM semantic_index WHERE tag = "
    ));
    qb.push_bind(tag);
    qb.push(" AND collection_id = ANY(");
    qb.push_bind(collections);
    qb.push(")");
    if let Some(from) = bounds.date_from {
        qb.push(" AND value_date >= ").push_bind(from);
    }
    if let Some(before) = bounds.date_before {
        qb.push(" AND value_date < ").push_bind(before);
    }
    if let Some(min) = &bounds.number_min {
        qb.push(" AND value_number >= ").push_bind(min.clone()).push("::numeric");
    }
    if let Some(max) = &bounds.number_max {
        qb.push(" AND value_number <= ").push_bind(max.clone()).push("::numeric");
    }
    if let Some(text) = &bounds.text_equals {
        // The prefix comparison lets the planner use the text index;
        // the full comparison keeps the match exact.
        qb.push(" AND left(value_text, 200) = left(")
            .push_bind(text.clone())
            .push(", 200) AND value_text = ")
            .push_bind(text.clone());
    }
    qb.push(
        " ORDER BY value_date ASC NULLS LAST, value_number ASC NULLS LAST, \
         value_text ASC NULLS LAST, block_id, property LIMIT ",
    );
    qb.push_bind(limit);
    Ok(qb.build_query_as::<IndexRow>().fetch_all(executor).await?)
}

/// Every row of the index for these entries, in a canonical order.
#[allow(dead_code)]
pub async fn rows_for_blocks(pool: &PgPool, block_ids: &[Uuid]) -> Result<Vec<IndexRow>, AppError> {
    Ok(sqlx::query_as::<_, IndexRow>(&format!(
        "SELECT {ROW_COLUMNS} FROM semantic_index WHERE block_id = ANY($1) \
         ORDER BY block_id, property, tag, value_text, value_number, value_date"
    ))
    .bind(block_ids)
    .fetch_all(pool)
    .await?)
}

/// Alive collections, in id order.
pub async fn list_alive_collection_ids(pool: &PgPool) -> Result<Vec<Uuid>, AppError> {
    Ok(sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM blocks WHERE type = 'collection' AND alive ORDER BY id",
    )
    .fetch_all(pool)
    .await?)
}

/// Alive pages directly under `collection`, in id order.
pub async fn list_entry_ids(pool: &PgPool, collection: Uuid) -> Result<Vec<Uuid>, AppError> {
    Ok(sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM blocks WHERE parent_id = $1 AND type = 'page' AND alive ORDER BY id",
    )
    .bind(collection)
    .fetch_all(pool)
    .await?)
}

/// Number of alive pages under alive collections (the rebuild's total).
pub async fn count_entries(pool: &PgPool) -> Result<i64, AppError> {
    Ok(sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM blocks e \
         JOIN blocks c ON c.id = e.parent_id AND c.type = 'collection' AND c.alive \
         WHERE e.type = 'page' AND e.alive",
    )
    .fetch_one(pool)
    .await?)
}

/// Recompute the rows of `entries` of `collection`, in one short
/// transaction holding the collection's exclusive index lock — the
/// same lock a schema change takes, so the two never interleave.
pub async fn refresh_entries(pool: &PgPool, collection: Uuid, entries: &[Uuid]) -> Result<(), AppError> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(semantic_index_lock_key($1))")
        .bind(collection)
        .execute(&mut *tx)
        .await?;
    // Only the entries still under `collection` once the lock is held:
    // one moved elsewhere meanwhile is its new collection's business
    // (its own trigger already indexed it there).
    sqlx::query(
        "SELECT semantic_index_refresh_entries(\
             ARRAY(SELECT id FROM blocks WHERE id = ANY($1) AND parent_id = $2))",
    )
    .bind(entries)
    .bind(collection)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// Delete every row whose entry no longer qualifies (trashed, moved
/// out of its collection, collection trashed). One statement, so it
/// sees each concurrent write either entirely or not at all.
pub async fn sweep_orphans(pool: &PgPool) -> Result<u64, AppError> {
    let done = sqlx::query(
        "DELETE FROM semantic_index si WHERE NOT EXISTS ( \
             SELECT 1 FROM blocks e \
             JOIN blocks c ON c.id = e.parent_id \
             WHERE e.id = si.block_id AND e.type = 'page' AND e.alive \
               AND c.id = si.collection_id AND c.type = 'collection' AND c.alive)",
    )
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}
