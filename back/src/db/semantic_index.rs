//! global-query/maintain-semantic-index — SQL adapter for the derived
//! `semantic_index` table. The table is maintained by a trigger on
//! `blocks` (migration 016, which documents the extraction rule); this
//! module reads it (global-query/query-across-databases) and drives the
//! rebuild, one batch at a time.

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::error::AppError;

/// One indexed value. `value_number` is the NUMERIC rendered as text so
/// no float ever touches an amount.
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

/// A comparison on an ordered value column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Lte,
    Gt,
    Gte,
}

impl CmpOp {
    fn sql(self) -> &'static str {
        match self {
            CmpOp::Eq => " = ",
            CmpOp::Ne => " <> ",
            CmpOp::Lt => " < ",
            CmpOp::Lte => " <= ",
            CmpOp::Gt => " > ",
            CmpOp::Gte => " >= ",
        }
    }
}

/// A comparison on the text column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextOp {
    Eq,
    Ne,
    /// Case-insensitive substring.
    Contains,
}

/// One condition on the typed value of an index row. A condition on a
/// column only matches rows that hold a value in that column: a date
/// condition never matches an amount. Every condition of a query must
/// hold. The caller has already validated the values.
#[derive(Debug, Clone, PartialEq)]
pub enum Condition {
    Date(CmpOp, DateTime<Utc>),
    /// Decimal string, cast to NUMERIC in SQL.
    Number(CmpOp, String),
    Text(TextOp, String),
}

const ROW_COLUMNS: &str = "block_id, collection_id, property, tag, value_text, \
     value_number::text AS value_number, value_date";

/// Index rows for any of `tags` inside `collections`, matching every
/// condition, in a stable order (date, then number, then text), at
/// most `limit`.
pub async fn query<'e, E>(
    executor: E,
    tags: &[&str],
    collections: &[Uuid],
    conditions: &[Condition],
    limit: i64,
) -> Result<Vec<IndexRow>, AppError>
where
    E: sqlx::PgExecutor<'e>,
{
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(format!(
        "SELECT {ROW_COLUMNS} FROM semantic_index WHERE tag = ANY("
    ));
    qb.push_bind(tags.iter().map(|t| t.to_string()).collect::<Vec<_>>());
    qb.push(") AND collection_id = ANY(");
    qb.push_bind(collections);
    qb.push(")");
    for c in conditions {
        match c {
            Condition::Date(op, v) => {
                qb.push(" AND value_date").push(op.sql()).push_bind(*v);
            }
            Condition::Number(op, v) => {
                qb.push(" AND value_number")
                    .push(op.sql())
                    .push_bind(v.clone())
                    .push("::numeric");
            }
            Condition::Text(TextOp::Eq, v) => {
                // The prefix comparison lets the planner use the text
                // index; the full comparison keeps the match exact.
                qb.push(" AND left(value_text, 200) = left(")
                    .push_bind(v.clone())
                    .push(", 200) AND value_text = ")
                    .push_bind(v.clone());
            }
            Condition::Text(TextOp::Ne, v) => {
                qb.push(" AND value_text <> ").push_bind(v.clone());
            }
            Condition::Text(TextOp::Contains, v) => {
                // Same escaping as `db::blocks::search_pages` (MEMORY,
                // "LIKE escaping must be mirrored exactly"): `100%`
                // matches a literal `%`, it never widens the match.
                let escaped = v
                    .replace('\\', r"\\")
                    .replace('%', r"\%")
                    .replace('_', r"\_");
                qb.push(" AND value_text ILIKE ")
                    .push_bind(format!("%{escaped}%"))
                    .push(" ESCAPE '\\'");
            }
        }
    }
    qb.push(
        " ORDER BY value_date ASC NULLS LAST, value_number ASC NULLS LAST, \
         value_text ASC NULLS LAST, block_id, property, tag LIMIT ",
    );
    qb.push_bind(limit);
    Ok(qb.build_query_as::<IndexRow>().fetch_all(executor).await?)
}

/// `(id, parent id, title)` of the alive blocks among `ids`. No batch
/// cap: an internal lookup for a response its caller filters.
pub async fn alive_titles(
    pool: &PgPool,
    ids: &[Uuid],
) -> Result<Vec<(Uuid, Option<Uuid>, Option<String>)>, AppError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_as(
        "SELECT id, parent_id, properties->>'title' FROM blocks WHERE id = ANY($1) AND alive",
    )
    .bind(ids)
    .fetch_all(pool)
    .await?)
}

/// `(entry id, column)` of the encrypted cells of these entries.
pub async fn protected_cells(pool: &PgPool, ids: &[Uuid]) -> Result<Vec<(Uuid, String)>, AppError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_as(
        "SELECT b.id, cell.key FROM blocks b \
         CROSS JOIN LATERAL jsonb_each(CASE jsonb_typeof(b.properties->'values') \
             WHEN 'object' THEN b.properties->'values' ELSE '{}'::jsonb END) cell \
         WHERE b.id = ANY($1) AND jsonb_typeof(cell.value) = 'object' AND cell.value ? 'ct'",
    )
    .bind(ids)
    .fetch_all(pool)
    .await?)
}

/// `(id, properties)` of these alive collections, in id order.
pub async fn alive_collection_properties(
    pool: &PgPool,
    ids: &[Uuid],
) -> Result<Vec<(Uuid, serde_json::Value)>, AppError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_as(
        "SELECT id, properties FROM blocks \
         WHERE id = ANY($1) AND type = 'collection' AND alive ORDER BY id",
    )
    .bind(ids)
    .fetch_all(pool)
    .await?)
}

/// Every row of the index for these entries, in a canonical order.
#[allow(dead_code)] // tests and diagnostics only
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
/// transaction, and return the ids it had to leave for a later pass.
///
/// Lock order (migration 016, "Concurrency"): the shared advisory lock
/// first, while this transaction holds nothing, so a schema change of
/// the collection never interleaves with the batch. Then each entry's
/// row lock with `SKIP LOCKED`: an entry a writer holds right now is
/// skipped, never waited for, so the rebuild can never close a lock
/// cycle with a writer. Only the entries still under `collection` are
/// taken: one moved elsewhere is its new collection's business.
pub async fn refresh_entries(
    pool: &PgPool,
    collection: Uuid,
    entries: &[Uuid],
) -> Result<Vec<Uuid>, AppError> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock_shared(semantic_index_lock_key($1))")
        .bind(collection)
        .execute(&mut *tx)
        .await?;
    let locked: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM blocks WHERE id = ANY($1) AND parent_id = $2 \
         ORDER BY id FOR NO KEY UPDATE SKIP LOCKED",
    )
    .bind(entries)
    .bind(collection)
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query("SELECT semantic_index_refresh_entries($1)")
        .bind(&locked)
        .execute(&mut *tx)
        .await?;
    // The skipped ones: still under `collection`, held by a writer.
    let skipped: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM blocks WHERE id = ANY($1) AND parent_id = $2 AND NOT (id = ANY($3))",
    )
    .bind(entries)
    .bind(collection)
    .bind(&locked)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(skipped)
}

const NOT_QUALIFYING: &str = "NOT EXISTS ( \
     SELECT 1 FROM blocks e \
     JOIN blocks c ON c.id = e.parent_id \
     WHERE e.id = si.block_id AND e.type = 'page' AND e.alive \
       AND c.id = si.collection_id AND c.type = 'collection' AND c.alive)";

/// Delete every row whose entry no longer qualifies (trashed, moved
/// out of its collection, collection trashed).
///
/// One short transaction per such entry, under that entry's row lock
/// (migration 016, "Concurrency": only the holder of an entry writes
/// its rows), so it waits for a writer of the entry instead of racing
/// it, and holds nothing else while it waits. Rows of an entry that no
/// longer exists have no row lock to take: they are locked in `ctid`
/// order, the same order a concurrent sweep uses.
pub async fn sweep_orphans(pool: &PgPool) -> Result<u64, AppError> {
    let candidates: Vec<Uuid> = sqlx::query_scalar(&format!(
        "SELECT DISTINCT block_id FROM semantic_index si WHERE {NOT_QUALIFYING}"
    ))
    .fetch_all(pool)
    .await?;
    let mut removed = 0;
    for id in candidates {
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT 1 FROM blocks WHERE id = $1 FOR NO KEY UPDATE")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        let done = sqlx::query(&format!(
            "DELETE FROM semantic_index WHERE ctid = ANY(ARRAY( \
                 SELECT si.ctid FROM semantic_index si \
                 WHERE si.block_id = $1 AND {NOT_QUALIFYING} \
                 ORDER BY si.ctid FOR UPDATE OF si))"
        ))
        .bind(id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        removed += done.rows_affected();
    }
    Ok(removed)
}
