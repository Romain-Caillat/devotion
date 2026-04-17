use crate::error::AppError;
use devotion_shared::models::block::BlockType;
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockRow {
    pub id: Uuid,
    // Decoded from the Postgres `text` column via `TryFrom<String>` so
    // downstream code (block_service, graphql) matches on the enum
    // instead of doing `== "page"` string comparisons. The JSON wire
    // format is unchanged — BlockType's serde implementation emits the
    // same kebab-case strings as before.
    #[serde(rename = "type")]
    #[sqlx(rename = "type", try_from = "String")]
    pub block_type: BlockType,
    pub parent_id: Option<Uuid>,
    pub sort_order: f64,
    pub version: i64,
    pub properties: serde_json::Value,
    pub encryption_tier: i16,
    pub alive: bool,
    pub created_by: Option<Uuid>,
    pub updated_by: Option<Uuid>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

pub async fn create_block(
    pool: &PgPool,
    block_type: &str,
    parent_id: Option<Uuid>,
    properties: serde_json::Value,
    encryption_tier: i16,
) -> Result<BlockRow, AppError> {
    let row = sqlx::query_as::<_, BlockRow>(
        r#"
        INSERT INTO blocks (type, parent_id, properties, encryption_tier)
        VALUES ($1, $2, $3, $4)
        RETURNING *
        "#,
    )
    .bind(block_type)
    .bind(parent_id)
    .bind(properties)
    .bind(encryption_tier)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn get_block(pool: &PgPool, id: Uuid) -> Result<BlockRow, AppError> {
    let row = sqlx::query_as::<_, BlockRow>("SELECT * FROM blocks WHERE id = $1 AND alive = true")
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("Block {id} not found")))?;
    Ok(row)
}

pub async fn merge_block_properties(
    pool: &PgPool,
    id: Uuid,
    patch: serde_json::Value,
) -> Result<BlockRow, AppError> {
    let row = sqlx::query_as::<_, BlockRow>(
        r#"
        UPDATE blocks
        SET properties = properties || $2, version = version + 1
        WHERE id = $1 AND alive = true
        RETURNING *
        "#,
    )
    .bind(id)
    .bind(patch)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Block {id} not found")))?;
    Ok(row)
}

pub async fn soft_delete_block(pool: &PgPool, id: Uuid) -> Result<(), AppError> {
    let result = sqlx::query(
        "UPDATE blocks SET alive = false, version = version + 1 WHERE id = $1 AND alive = true",
    )
    .bind(id)
    .execute(pool)
    .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound(format!("Block {id} not found")));
    }
    Ok(())
}

// PAGINATION TODO (Epic 2): lazy-expand the sidebar instead of loading every
// top-level navigable block up-front.
//
// Despite the name "list_page_tree", this returns ALL top-level navigable
// blocks the sidebar needs to render — pages AND collections (databases).
// Collections appear in the sidebar alongside pages so users can navigate
// to them after a refresh. The name is historical; renaming would touch
// the REST handler, the GraphQL resolver, the frontend client, and a
// handful of tests, which is out of scope for Story 2.1.
pub async fn list_page_tree(pool: &PgPool) -> Result<Vec<BlockRow>, AppError> {
    let rows = sqlx::query_as::<_, BlockRow>(
        "SELECT * FROM blocks WHERE type IN ('page', 'collection') AND alive = true ORDER BY parent_id NULLS FIRST, sort_order ASC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Check whether `descendant_id` is reachable from `ancestor_id` by walking
/// the `parent_id` chain downwards. Runs in a single query via `WITH
/// RECURSIVE` instead of issuing one `SELECT` per depth level.
///
/// Used by `move_page` to detect circular references before a reparent:
/// a page cannot be moved under one of its own descendants.
pub async fn is_descendant(
    pool: &PgPool,
    ancestor_id: Uuid,
    descendant_id: Uuid,
) -> Result<bool, AppError> {
    let row: (bool,) = sqlx::query_as(
        r#"
        WITH RECURSIVE descendants AS (
            SELECT id, parent_id FROM blocks
            WHERE parent_id = $1 AND alive = true

            UNION ALL

            SELECT b.id, b.parent_id FROM blocks b
            INNER JOIN descendants d ON b.parent_id = d.id
            WHERE b.alive = true
        )
        SELECT EXISTS (SELECT 1 FROM descendants WHERE id = $2)
        "#,
    )
    .bind(ancestor_id)
    .bind(descendant_id)
    .fetch_one(pool)
    .await?;
    Ok(row.0)
}

// PAGINATION TODO (Epic 2): unbounded trash list. Acceptable for MVP
// because trash accumulates slowly in single-user usage. Epic 2's
// generic paginated list component will replace this.
pub async fn list_trashed_pages(pool: &PgPool) -> Result<Vec<BlockRow>, AppError> {
    let rows = sqlx::query_as::<_, BlockRow>(
        "SELECT * FROM blocks WHERE type = 'page' AND alive = false ORDER BY updated_at DESC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn restore_block(pool: &PgPool, id: Uuid) -> Result<BlockRow, AppError> {
    let row = sqlx::query_as::<_, BlockRow>(
        r#"
        UPDATE blocks
        SET alive = true, version = version + 1
        WHERE id = $1 AND alive = false
        RETURNING *
        "#,
    )
    .bind(id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Block {id} not found in trash")))?;
    Ok(row)
}

pub async fn permanent_delete_block(pool: &PgPool, id: Uuid) -> Result<(), AppError> {
    let result = sqlx::query("DELETE FROM blocks WHERE id = $1 AND alive = false")
        .bind(id)
        .execute(pool)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound(format!("Block {id} not found in trash")));
    }
    Ok(())
}

pub async fn search_pages(pool: &PgPool, query: &str) -> Result<Vec<BlockRow>, AppError> {
    // LIKE metacharacters in the user-supplied `query` are escaped before
    // being wrapped in `%...%` so a caller typing `100%` or `foo_bar`
    // matches literal `%` / `_` instead of turning into a wildcard that
    // widens the result set. The `\\` escape char is declared via
    // `ESCAPE '\'` in the SQL so Postgres knows to unescape our pairs.
    let escaped = query
        .replace('\\', r"\\")
        .replace('%', r"\%")
        .replace('_', r"\_");
    let pattern = format!("%{escaped}%");
    let prefix_pattern = format!("{escaped}%");
    let rows = sqlx::query_as::<_, BlockRow>(
        r#"
        SELECT * FROM blocks
        WHERE type = 'page'
          AND alive = true
          AND (properties->>'title') ILIKE $1 ESCAPE '\'
        ORDER BY
          CASE WHEN (properties->>'title') ILIKE $2 ESCAPE '\' THEN 0 ELSE 1 END,
          updated_at DESC
        LIMIT 50
        "#,
    )
    .bind(&pattern)
    .bind(&prefix_pattern)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Atomically read a collection block, run `mutate` on its current schema,
/// and persist the result — all inside a single transaction that holds a
/// row-level lock on the target block via `SELECT … FOR UPDATE`.
///
/// This closes the lost-update race that a plain read-modify-write would
/// expose: without `FOR UPDATE`, two concurrent `add_property` calls each
/// read schema `[A]`, each append independently to `[A,B]` and `[A,C]`,
/// and the second `jsonb_set` silently overwrites the first. With this
/// helper, the second transaction blocks until the first commits, then
/// reads the updated schema and validates against the post-update state.
///
/// `mutate` receives the current schema as a `serde_json::Value` (so it
/// can be parsed by the caller's typed deserializer) and must return the
/// new schema as a `serde_json::Value`. Validation errors raised inside
/// the closure propagate out and abort the transaction (rollback).
///
/// Returns `NotFound` if the block doesn't exist, is soft-deleted, or is
/// not of type `"collection"`. Type-checking lives here (not in the
/// caller) because the lock must be held when we read the type — checking
/// before opening the transaction would be a TOCTOU.
pub async fn with_schema_locked<F>(
    pool: &PgPool,
    id: Uuid,
    mutate: F,
) -> Result<BlockRow, AppError>
where
    F: FnOnce(serde_json::Value) -> Result<serde_json::Value, AppError>,
{
    let mut tx = pool.begin().await?;

    // Lock the row and read its current state. `FOR UPDATE` blocks any
    // concurrent transaction trying to do the same, so we serialize the
    // entire read-validate-write region per-row.
    let row = sqlx::query_as::<_, BlockRow>(
        r#"
        SELECT * FROM blocks
        WHERE id = $1 AND alive = true
        FOR UPDATE
        "#,
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Collection {id} not found")))?;

    if row.block_type != BlockType::Collection {
        return Err(AppError::NotFound(format!("Collection {id} not found")));
    }

    // Extract the current schema, hand it to the caller for mutation, and
    // get the new one back. Any validation error aborts the transaction.
    let current_schema = row
        .properties
        .get("schema")
        .cloned()
        .unwrap_or_else(|| serde_json::Value::Array(Vec::new()));
    let new_schema = mutate(current_schema)?;

    // Persist the new schema in the SAME transaction.
    let updated = sqlx::query_as::<_, BlockRow>(
        r#"
        UPDATE blocks
        SET properties = jsonb_set(properties, '{schema}', $2, true),
            version = version + 1
        WHERE id = $1 AND alive = true
        RETURNING *
        "#,
    )
    .bind(id)
    .bind(new_schema)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(updated)
}

/// Replace (or delete) the `values` key of a block's `properties` JSONB.
///
/// Story 2.3's entry-value write path. `new_values = Some(map)` replaces
/// the entire `values` key via `jsonb_set`; `new_values = None` removes
/// the `values` key entirely (used when a merge empties the map so the
/// entry re-serializes bit-identically to a just-created entry with no
/// values — matches the Story 2.2 `skip_serializing_if = "Vec::is_empty"`
/// discipline at the JSONB layer).
///
/// Does NOT gate on `block_type = 'page'` inside the SQL — the service
/// layer already checks and surfaces a clearer error. Keeping this helper
/// kind-agnostic matches the existing `merge_block_properties` /
/// `update_schema` style in this file.
///
/// Concurrency: each call is a single `UPDATE ... RETURNING` statement
/// which Postgres executes atomically per row — no transaction or
/// `FOR UPDATE` wrapper is needed. See CLAUDE.md §Layering rule for why
/// the `with_schema_locked` pattern is reserved for schema mutations
/// (read-modify-write on the collection's `schema` array), not per-row
/// value updates.
pub async fn set_entry_values(
    pool: &PgPool,
    id: Uuid,
    new_values: Option<serde_json::Value>,
) -> Result<BlockRow, AppError> {
    let row = match new_values {
        Some(map) => sqlx::query_as::<_, BlockRow>(
            r#"
            UPDATE blocks
            SET properties = jsonb_set(properties, '{values}', $2, true),
                version = version + 1
            WHERE id = $1 AND alive = true
            RETURNING *
            "#,
        )
        .bind(id)
        .bind(map)
        .fetch_optional(pool)
        .await?,
        None => sqlx::query_as::<_, BlockRow>(
            r#"
            UPDATE blocks
            SET properties = properties - 'values',
                version = version + 1
            WHERE id = $1 AND alive = true
            RETURNING *
            "#,
        )
        .bind(id)
        .fetch_optional(pool)
        .await?,
    };
    row.ok_or_else(|| AppError::NotFound(format!("Block {id} not found")))
}

/// List all alive `page`-typed blocks whose `parent_id` matches. Used by
/// Story 2.3's `list_entries` to surface the rows of a database. Ordered
/// by `sort_order ASC, created_at ASC` so the Table view renders rows in
/// insertion order by default (sort_order ties are broken by creation
/// time, which is stable for sequential inserts).
///
/// Enforces `type = 'page'` so any future block types nested under a
/// collection (e.g. embedded view blocks) don't leak into the entry list.
pub async fn list_children_pages(
    pool: &PgPool,
    parent_id: Uuid,
) -> Result<Vec<BlockRow>, AppError> {
    let rows = sqlx::query_as::<_, BlockRow>(
        r#"
        SELECT * FROM blocks
        WHERE parent_id = $1
          AND type = 'page'
          AND alive = true
        ORDER BY sort_order ASC, created_at ASC
        "#,
    )
    .bind(parent_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn move_block(
    pool: &PgPool,
    id: Uuid,
    new_parent_id: Option<Uuid>,
    new_sort_order: f64,
) -> Result<BlockRow, AppError> {
    let row = sqlx::query_as::<_, BlockRow>(
        r#"
        UPDATE blocks
        SET parent_id = $2, sort_order = $3, version = version + 1
        WHERE id = $1 AND alive = true
        RETURNING *
        "#,
    )
    .bind(id)
    .bind(new_parent_id)
    .bind(new_sort_order)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Block {id} not found")))?;
    Ok(row)
}
