use crate::error::AppError;
use devotion_shared::models::block::BlockType;
use devotion_shared::models::property::{Property, PropertyType};
use devotion_shared::models::view::{Filter, FilterOperator, ViewConfig};
use sqlx::{PgPool, Postgres, Transaction};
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
) -> Result<BlockRow, AppError> {
    let row = sqlx::query_as::<_, BlockRow>(
        r#"
        INSERT INTO blocks (type, parent_id, properties)
        VALUES ($1, $2, $3)
        RETURNING *
        "#,
    )
    .bind(block_type)
    .bind(parent_id)
    .bind(properties)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// `create_block` with an id chosen by the caller (page duplication
/// mints its linked views' ids first, to write the copied body once).
pub async fn create_block_with_id(
    pool: &PgPool,
    id: Uuid,
    block_type: &str,
    parent_id: Option<Uuid>,
    properties: serde_json::Value,
) -> Result<BlockRow, AppError> {
    let row = sqlx::query_as::<_, BlockRow>(
        r#"
        INSERT INTO blocks (id, type, parent_id, properties)
        VALUES ($1, $2, $3, $4)
        RETURNING *
        "#,
    )
    .bind(id)
    .bind(block_type)
    .bind(parent_id)
    .bind(properties)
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

/// Story 3.2 — in-tx variant of `merge_block_properties`. Borrows an
/// open transaction so the UPDATE runs inside the caller's tx scope.
/// The `FOR UPDATE` lock itself is acquired upstream by
/// `lock_block_in_tx`; THIS helper's SQL is lock-free on its own and
/// relies on the caller having already locked the row before calling.
/// Same SQL body as `merge_block_properties` (JSONB `||` merge,
/// version bump, `RETURNING *`) — only the connection target differs.
/// Used by the page write path, which records a page-history version
/// in the same transaction.
pub async fn merge_block_properties_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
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
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Block {id} not found")))?;
    Ok(row)
}

/// Soft-delete `id` and cascade to every living descendant (`databases/
/// nest-in-pages` — a nested database, or a nested sub-page, must follow
/// its ancestor to the trash instead of being orphaned-but-alive under a
/// dead parent).
///
/// The recursive CTE is the same shape as `is_descendant`'s (walking
/// `parent_id` down through alive rows only, so a descendant that is
/// already trashed — independently, by an earlier action — is left
/// alone: it neither gets re-marked nor has its `cascade_root_id`
/// touched). Every descendant swept in this way is stamped with
/// `cascade_root_id = id` so `restore_block` can later tell "came back
/// because of this restore" from "was already in the trash for its own
/// reason". `id` itself is the direct target of this call, not a
/// cascade victim, so its own `cascade_root_id` is left untouched (it is
/// NULL, unless `id` is itself mid-cascade under some other ancestor —
/// see the restore-then-recascade note on `restore_block`).
pub async fn soft_delete_block(pool: &PgPool, id: Uuid) -> Result<(), AppError> {
    let mut tx = pool.begin().await?;
    let result = sqlx::query(
        "UPDATE blocks SET alive = false, version = version + 1 WHERE id = $1 AND alive = true",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound(format!("Block {id} not found")));
    }
    sqlx::query(
        r#"
        -- `UNION`, not `UNION ALL`: dedup on the recursive term is the
        -- safety belt that makes a future parent-cycle bug terminate
        -- instead of spinning forever while this write transaction holds
        -- locks on the subtree (see
        -- docs/platform/server/safety-caps.md). `id` is the primary key,
        -- so dedup can never drop a row we still need.
        WITH RECURSIVE descendants AS (
            SELECT id FROM blocks WHERE parent_id = $1 AND alive = true

            UNION

            SELECT b.id FROM blocks b
            INNER JOIN descendants d ON b.parent_id = d.id
            WHERE b.alive = true
        )
        UPDATE blocks
        SET alive = false, version = version + 1, cascade_root_id = $1
        WHERE id IN (SELECT id FROM descendants)
        "#,
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

// PAGINATION TODO (Epic 2): lazy-expand the sidebar instead of loading every
// top-level navigable block up-front.
//
// Despite the name "list_page_tree", this returns ALL top-level navigable
// blocks the sidebar needs to render — pages, collections (databases),
// AND dashboards (Story 3.1). Collections and dashboards appear in the
// sidebar alongside pages so users can navigate to them after a refresh.
// The name is historical; renaming would touch the REST handler, the
// GraphQL resolver, the frontend client, and a handful of tests, which
// is out of scope for Story 2.1.
pub async fn list_page_tree(pool: &PgPool) -> Result<Vec<BlockRow>, AppError> {
    let rows = sqlx::query_as::<_, BlockRow>(
        "SELECT * FROM blocks WHERE type IN ('page', 'collection', 'dashboard', 'global-view') AND alive = true ORDER BY parent_id NULLS FIRST, sort_order ASC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// One batch of the sidebar tree, roots first: ordered by
/// `(parent_id IS NOT NULL, sort_order, id)` — a unique total order —
/// and resuming strictly after `after` in that order.
pub async fn list_page_tree_after(
    pool: &PgPool,
    after: Option<(bool, f64, Uuid)>,
    limit: i64,
) -> Result<Vec<BlockRow>, AppError> {
    let (nested, sort, id) = match after {
        Some((n, s, i)) => (Some(n), Some(s), Some(i)),
        None => (None, None, None),
    };
    let rows = sqlx::query_as::<_, BlockRow>(
        "SELECT * FROM blocks WHERE type IN ('page', 'collection', 'dashboard', 'global-view') AND alive = true \
         AND ($1::bool IS NULL OR (parent_id IS NOT NULL, sort_order, id) > ($1, $2::float8, $3::uuid)) \
         ORDER BY parent_id IS NOT NULL, sort_order ASC, id ASC LIMIT $4",
    )
    .bind(nested)
    .bind(sort)
    .bind(id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Alive blocks of wire type `block_type` whose `properties` JSONB
/// contains `pattern` (Postgres `@>`). Kind-agnostic: the caller builds
/// the pattern.
pub async fn list_blocks_with_properties_containing(
    pool: &PgPool,
    block_type: &str,
    pattern: serde_json::Value,
) -> Result<Vec<BlockRow>, AppError> {
    let rows = sqlx::query_as::<_, BlockRow>(
        "SELECT * FROM blocks WHERE type = $1 AND alive = true AND properties @> $2 \
         ORDER BY created_at ASC",
    )
    .bind(block_type)
    .bind(pattern)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Story 4.2 — read every block's `(id, parent_id)` for the
/// `PermissionGraph::build_from_db` boot-time graph builder. Trashed
/// blocks are included: a running server keeps them in the graph after
/// a soft delete, so a restart must too — otherwise a trashed page that
/// inherits its access (no tuple of its own) becomes unreadable, and
/// the trash can neither list nor restore it. The result set is small
/// in v1 (~hundreds of blocks); a streaming variant is deferred until
/// block counts justify it.
pub async fn list_block_parent_pairs(pool: &PgPool) -> Result<Vec<(Uuid, Option<Uuid>)>, AppError> {
    let rows: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as("SELECT id, parent_id FROM blocks")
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
    db: impl sqlx::PgExecutor<'_>,
    ancestor_id: Uuid,
    descendant_id: Uuid,
) -> Result<bool, AppError> {
    let row: (bool,) = sqlx::query_as(
        r#"
        WITH RECURSIVE descendants AS (
            SELECT id, parent_id FROM blocks
            WHERE parent_id = $1 AND alive = true

            -- `UNION` for the same anti-cycle reason as
            -- `soft_delete_block`; `id` is the PK so the dedup is free.
            UNION

            SELECT b.id, b.parent_id FROM blocks b
            INNER JOIN descendants d ON b.parent_id = d.id
            WHERE b.alive = true
        )
        SELECT EXISTS (SELECT 1 FROM descendants WHERE id = $2)
        "#,
    )
    .bind(ancestor_id)
    .bind(descendant_id)
    .fetch_one(db)
    .await?;
    Ok(row.0)
}

// PAGINATION TODO (Epic 2): unbounded trash list. Acceptable for MVP
// because trash accumulates slowly in single-user usage. Epic 2's
// generic paginated list component will replace this.
/// `databases/nest-in-pages` — `cascade_root_id IS NULL` keeps this a
/// list of trash ROOTS: a sub-page swept into the trash along with an
/// ancestor (`cascade_root_id` set) is reachable by restoring that
/// ancestor, not listed here as its own trash entry.
///
/// The `type IN (...)` list mirrors `list_page_tree` **exactly**, and
/// that is load-bearing: every kind the sidebar can show must be a kind
/// the trash can show, or deleting it from the sidebar drops it into a
/// hole. It used to read `type = 'page'`, so a database (a `collection`
/// block) deleted from the sidebar was gone from both surfaces — merely
/// invisible while its entries stayed alive before the trash cascade
/// landed, irrecoverable data loss after it, since the cascade takes the
/// entries down too. Widening the filter is the fix
/// docs/platform/server/block-storage.md prescribes ("never add
/// parallel storage for a new kind, widen the `type IN (...)` filter instead"), and it satisfies contract point 1:
/// `parent_id` is the single source of truth read by the sidebar *and*
/// the trash.
/// One batch of the trash, most recently trashed first, ordered by
/// `(updated_at DESC, id DESC)` and resuming strictly after `after`.
pub async fn list_trashed_pages(
    pool: &PgPool,
    after: Option<(chrono::DateTime<chrono::Utc>, Uuid)>,
    limit: i64,
) -> Result<Vec<BlockRow>, AppError> {
    let (at, id) = match after {
        Some((a, i)) => (Some(a), Some(i)),
        None => (None, None),
    };
    let rows = sqlx::query_as::<_, BlockRow>(
        "SELECT * FROM blocks WHERE type IN ('page', 'collection', 'dashboard', 'global-view') \
         AND alive = false AND cascade_root_id IS NULL \
         AND ($1::timestamptz IS NULL OR (updated_at, id) < ($1, $2::uuid)) \
         ORDER BY updated_at DESC, id DESC LIMIT $3",
    )
    .bind(at)
    .bind(id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Restore `id` from the trash and cascade to every descendant that was
/// swept in by the matching `soft_delete_block(id)` call — i.e. every
/// block currently tagged `cascade_root_id = id` (see `soft_delete_block`
/// for why the tag, not a fresh recursive walk, is the right filter: a
/// descendant trashed independently, before or after `id`'s trash, never
/// carries `id`'s tag and so is correctly left alone in the trash).
/// `cascade_root_id` is cleared on every row this restores, root
/// included, so a later re-trash of `id` starts from a clean slate.
///
/// Returns the restored root row **and** the `(id, parent_id)` pair of
/// every descendant the cascade brought back. The caller needs that list:
/// `PermissionGraph::build_from_db` only populates `parents` from `alive`
/// rows, so after a restart taken while the subtree sat in the trash,
/// every restored descendant is missing from the in-memory graph. Re-adding
/// only the root leaves a database's entries unresolvable — they hold no
/// tuple of their own (they inherit from the collection), so the walk dies
/// on them. Symmetric to `permanent_delete_block` returning every id it
/// removed.
pub async fn restore_block(
    pool: &PgPool,
    id: Uuid,
) -> Result<(BlockRow, Vec<(Uuid, Option<Uuid>)>), AppError> {
    let mut tx = pool.begin().await?;
    let row = sqlx::query_as::<_, BlockRow>(
        r#"
        UPDATE blocks
        SET alive = true, version = version + 1, cascade_root_id = NULL
        WHERE id = $1 AND alive = false
        RETURNING *
        "#,
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Block {id} not found in trash")))?;
    let cascaded: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(
        r#"
        UPDATE blocks
        SET alive = true, version = version + 1, cascade_root_id = NULL
        WHERE cascade_root_id = $1 AND alive = false
        RETURNING id, parent_id
        "#,
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok((row, cascaded))
}

/// Hard-delete `id` **and the trashed part of its subtree**, returning
/// every id that was actually removed (root first) so the caller can drop
/// the matching permission tuples, share tokens and in-memory graph edges
/// — there is no FK from `permissions` / `share_tokens` to `blocks`, so
/// nothing cascades for free (see
/// docs/platform/access/permission-upkeep.md).
///
/// The subtree sweep exists because of the trash cascade: a descendant
/// swept in by `soft_delete_block(id)` is `alive = false` with
/// `cascade_root_id = id`, so hard-deleting only the root would leave it
/// invisible in the sidebar, absent from the trash list, and impossible
/// to restore. Unreachable garbage is worse than a stale row, so the
/// trashed subtree goes with the root.
///
/// 🔴 The walk visits **`alive = false` rows only**, in both terms of the
/// CTE. An alive descendant — a sub-page the user restored on its own
/// while its ancestor stayed in the trash — is not the caller's to
/// destroy, and neither is anything below it: pre-cascade,
/// `parent_id ON DELETE SET NULL` left exactly that block alive as a
/// sidebar root, and "empty the trash" must not silently reach out and
/// delete a living block that the confirm dialog never named. Excluding
/// it from the recursion (not just from the delete) spares its whole
/// subtree, which stays reachable through it.
///
/// The returned list must contain **only rows actually deleted**: it
/// drives tuple and share-token cleanup, so naming a spared block there
/// would strip the ownership off a block that still exists.
///
/// Rows spared under an alive survivor can still carry a
/// `cascade_root_id` pointing at an id this call just destroyed. That
/// pointer is cleared so they surface as trash roots of their own
/// instead of hiding behind a vanished ancestor.
pub async fn permanent_delete_block(pool: &PgPool, id: Uuid) -> Result<Vec<Uuid>, AppError> {
    let mut tx = pool.begin().await?;
    // Collect first, delete second: `ON DELETE SET NULL` would sever the
    // `parent_id` chain mid-walk if we deleted as we went.
    let descendants: Vec<(Uuid,)> = sqlx::query_as(
        r#"
        WITH RECURSIVE descendants AS (
            SELECT id FROM blocks WHERE parent_id = $1 AND alive = false

            UNION

            SELECT b.id FROM blocks b
            INNER JOIN descendants d ON b.parent_id = d.id
            WHERE b.alive = false
        )
        SELECT id FROM descendants
        "#,
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    let root = sqlx::query("DELETE FROM blocks WHERE id = $1 AND alive = false")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if root.rows_affected() == 0 {
        return Err(AppError::NotFound(format!("Block {id} not found in trash")));
    }
    let descendant_ids: Vec<Uuid> = descendants.into_iter().map(|(d,)| d).collect();
    if !descendant_ids.is_empty() {
        sqlx::query("DELETE FROM blocks WHERE id = ANY($1)")
            .bind(&descendant_ids)
            .execute(&mut *tx)
            .await?;
    }
    let mut deleted = Vec::with_capacity(descendant_ids.len() + 1);
    deleted.push(id);
    deleted.extend(descendant_ids);
    // Any survivor still pointing at a destroyed cascade root becomes its
    // own trash root, so `list_trashed_pages` lists it and a restore can
    // reach it.
    sqlx::query("UPDATE blocks SET cascade_root_id = NULL WHERE cascade_root_id = ANY($1)")
        .bind(&deleted)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(deleted)
}

/// No `LIMIT` here: the caller drops what the reader cannot see and
/// only then truncates, so hidden matches never crowd visible ones out
/// of the result page (access/hide-inaccessible-objects).
pub async fn search_titles(
    pool: &PgPool,
    query: &str,
    types: &[&str],
) -> Result<Vec<BlockRow>, AppError> {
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
        WHERE type = ANY($3)
          AND alive = true
          AND (properties->>'title') ILIKE $1 ESCAPE '\'
        ORDER BY
          CASE WHEN (properties->>'title') ILIKE $2 ESCAPE '\' THEN 0 ELSE 1 END,
          updated_at DESC
        "#,
    )
    .bind(&pattern)
    .bind(&prefix_pattern)
    .bind(types)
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
pub async fn with_schema_locked<F>(pool: &PgPool, id: Uuid, mutate: F) -> Result<BlockRow, AppError>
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

/// access/enforce-encryption-tiers — lock every child page of `parent_id`
/// (alive or trashed), in id order (the semantic index lock order:
/// collection row first, then entry rows by id).
pub async fn lock_child_pages_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    parent_id: Uuid,
) -> Result<Vec<BlockRow>, AppError> {
    let rows = sqlx::query_as::<_, BlockRow>(
        "SELECT * FROM blocks WHERE parent_id = $1 AND type = 'page' ORDER BY id FOR UPDATE",
    )
    .bind(parent_id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows)
}

/// Remove `values.<key>` from the given blocks, alive or trashed (a
/// trashed entry's clear value must go when its column turns protected).
pub async fn remove_value_key_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ids: &[Uuid],
    key: &str,
) -> Result<u64, AppError> {
    let done = sqlx::query(
        "UPDATE blocks SET properties = properties #- ARRAY['values', $2], version = version + 1
          WHERE id = ANY($1) AND (properties -> 'values') ? $2",
    )
    .bind(ids)
    .bind(key)
    .execute(&mut **tx)
    .await?;
    Ok(done.rows_affected())
}

/// A block's `properties` under a share lock: a concurrent `FOR UPDATE`
/// on it (a schema change) waits for `tx`, and `tx` sees it committed.
pub async fn properties_for_share_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: Uuid,
) -> Result<serde_json::Value, AppError> {
    let row: Option<(serde_json::Value,)> =
        sqlx::query_as("SELECT properties FROM blocks WHERE id = $1 AND alive = true FOR SHARE")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?;
    row.map(|r| r.0)
        .ok_or_else(|| AppError::NotFound(format!("Block {id} not found")))
}

/// A block's `properties` as seen inside `tx` (no lock).
pub async fn properties_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: Uuid,
) -> Result<serde_json::Value, AppError> {
    let row: Option<(serde_json::Value,)> =
        sqlx::query_as("SELECT properties FROM blocks WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?;
    row.map(|r| r.0)
        .ok_or_else(|| AppError::NotFound(format!("Block {id} not found")))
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
/// Runs inside the caller's transaction: the service locks the entry
/// (`lock_block_in_tx`) before reading the values it merges into, and
/// records the page-history version in the same transaction.
pub async fn set_entry_values_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: Uuid,
    new_values: Option<serde_json::Value>,
) -> Result<BlockRow, AppError> {
    let row = match new_values {
        Some(map) => {
            sqlx::query_as::<_, BlockRow>(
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
            .fetch_optional(&mut **tx)
            .await?
        }
        None => {
            sqlx::query_as::<_, BlockRow>(
                r#"
            UPDATE blocks
            SET properties = properties - 'values',
                version = version + 1
            WHERE id = $1 AND alive = true
            RETURNING *
            "#,
            )
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?
        }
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

/// `databases/compute-columns` — the alive `page` children of
/// `parent_id` whose `properties.values[value_key]` equals one of
/// `targets` (as text, compared lowercased — pass lowercase targets).
/// Backs Rollup columns: "the tasks of this
/// database whose Project cell points at one of these entries". The key
/// is bound, never interpolated, so any property name is safe.
pub async fn list_children_pages_with_value_in(
    pool: &PgPool,
    parent_id: Uuid,
    value_key: &str,
    targets: &[String],
) -> Result<Vec<BlockRow>, AppError> {
    if targets.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query_as::<_, BlockRow>(
        r#"
        SELECT * FROM blocks
        WHERE parent_id = $1
          AND type = 'page'
          AND alive = true
          AND lower(properties->'values'->>$2) = ANY($3)
        ORDER BY sort_order ASC, created_at ASC
        "#,
    )
    .bind(parent_id)
    .bind(value_key)
    .bind(targets)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Whether `parent_id` has at least one alive direct child of the given
/// wire type. Takes the type as a canonical wire string so this stays
/// kind-agnostic (docs/platform/server/block-storage.md); the caller owns the
/// enum ↔ wire mapping and the meaning of the answer.
pub async fn has_alive_child_of_type(
    pool: &PgPool,
    parent_id: Uuid,
    block_type: &str,
) -> Result<bool, AppError> {
    let exists: (bool,) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM blocks WHERE parent_id = $1 AND type = $2 AND alive = true)",
    )
    .bind(parent_id)
    .bind(block_type)
    .fetch_one(pool)
    .await?;
    Ok(exists.0)
}

// ============================================================
// Story 2.4: Collection view config persistence + filtered entry list
// ============================================================

/// List every alive `collection-view` child of a collection in tab
/// order (`sort_order`, then `created_at` as a deterministic tie-break).
/// Returns an empty `Vec` when no views exist.
pub async fn list_collection_views(
    pool: &PgPool,
    parent_id: Uuid,
) -> Result<Vec<BlockRow>, AppError> {
    let rows = sqlx::query_as::<_, BlockRow>(
        r#"
        SELECT * FROM blocks
        WHERE parent_id = $1
          AND type = 'collection-view'
          AND alive = true
        ORDER BY sort_order ASC, created_at ASC, id ASC
        "#,
    )
    .bind(parent_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// `list_collection_views` read through an open transaction, so the
/// result is consistent with a `FOR UPDATE` lock the caller holds on
/// the parent collection.
pub async fn list_collection_views_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    parent_id: Uuid,
) -> Result<Vec<BlockRow>, AppError> {
    let rows = sqlx::query_as::<_, BlockRow>(
        r#"
        SELECT * FROM blocks
        WHERE parent_id = $1
          AND type = 'collection-view'
          AND alive = true
        ORDER BY sort_order ASC, created_at ASC, id ASC
        "#,
    )
    .bind(parent_id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows)
}

/// Rewrite `sort_order` so the given ids take positions `0..n` in the
/// given order. Runs inside the caller's transaction; the caller is
/// responsible for having locked the parent and validated the id set.
pub async fn set_sort_orders_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ordered_ids: &[Uuid],
) -> Result<(), AppError> {
    for (pos, id) in ordered_ids.iter().enumerate() {
        sqlx::query(
            "UPDATE blocks SET sort_order = $2, version = version + 1 \
             WHERE id = $1 AND alive = true AND sort_order <> $2",
        )
        .bind(id)
        .bind(pos as f64)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// Place one block at an explicit `sort_order` inside the caller's
/// transaction and return the updated row.
pub async fn set_block_sort_order_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: Uuid,
    sort_order: f64,
) -> Result<BlockRow, AppError> {
    let row = sqlx::query_as::<_, BlockRow>(
        "UPDATE blocks SET sort_order = $2, version = version + 1 \
         WHERE id = $1 AND alive = true RETURNING *",
    )
    .bind(id)
    .bind(sort_order)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Block {id} not found")))?;
    Ok(row)
}

/// Soft-delete ONE block inside the caller's transaction, without the
/// descendant cascade of `soft_delete_block`. Only for blocks that
/// cannot have children (a collection view).
pub async fn soft_delete_leaf_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: Uuid,
) -> Result<(), AppError> {
    let result = sqlx::query(
        "UPDATE blocks SET alive = false, version = version + 1 WHERE id = $1 AND alive = true",
    )
    .bind(id)
    .execute(&mut **tx)
    .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound(format!("Block {id} not found")));
    }
    Ok(())
}

/// Remove `key` from a block's `properties` only while it still holds
/// `expected` (a string). Leaves every other key alone; a no-op when the
/// key has since moved on.
pub async fn remove_property_key_if_equals_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: Uuid,
    key: &str,
    expected: &str,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE blocks SET properties = properties - $2::text, version = version + 1 \
         WHERE id = $1 AND alive = true AND properties->>$2 = $3",
    )
    .bind(id)
    .bind(key)
    .bind(expected)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Story 2.10 — title-prefix search over the alive page-typed children
/// of a collection. Powers the Relation cell's popover picker.
///
/// LIKE-escape rules mirror `search_pages` (line 188) verbatim: replace
/// `\\`, `%`, `_` BEFORE wrapping in `%...%` so a user typing `100%`
/// against a financial DB hits literal `%` rows instead of widening
/// the match. The `\` escape char is declared via `ESCAPE '\'` in SQL.
///
/// `limit` is hard-capped at 50 INSIDE this helper (defence-in-depth —
/// the resolver caps too). `exclude_id` is the optional self-relation
/// guard: when the source entry sits in the same target collection, we
/// drop its own id so a user can't pick "self" as a relation target.
///
/// Sort: prefix matches first (`title ILIKE '<query>%'`), then full
/// matches by `updated_at DESC`. Same shape as `search_pages` — gives a
/// consistent feel across the picker UI.
pub async fn search_collection_entries(
    pool: &PgPool,
    parent_id: Uuid,
    query: &str,
    limit: i64,
    exclude_id: Option<Uuid>,
) -> Result<Vec<BlockRow>, AppError> {
    let capped_limit = limit.clamp(1, 50);
    // Code-review fix: branch on the RAW `query`, not the wrapped
    // `pattern`. The empty-query branch returns the most-recently-
    // updated 50 entries regardless of whether their title is NULL
    // (untitled entries are named by blockTitle on the client, but
    // the raw `properties->>'title'` can be NULL for freshly-created
    // entries, and `ILIKE '%%'` would silently drop them).
    let is_empty_query = query.is_empty();
    let escaped = query
        .replace('\\', r"\\")
        .replace('%', r"\%")
        .replace('_', r"\_");
    let pattern = format!("%{escaped}%");
    let prefix_pattern = format!("{escaped}%");
    let rows = sqlx::query_as::<_, BlockRow>(
        r#"
        SELECT * FROM blocks
        WHERE parent_id = $1
          AND type = 'page'
          AND alive = true
          AND ($5::uuid IS NULL OR id <> $5)
          AND ($6 OR COALESCE(properties->>'title', '') ILIKE $2 ESCAPE '\')
        ORDER BY
          CASE WHEN COALESCE(properties->>'title', '') ILIKE $3 ESCAPE '\' THEN 0 ELSE 1 END,
          updated_at DESC
        LIMIT $4
        "#,
    )
    .bind(parent_id)
    .bind(&pattern)
    .bind(&prefix_pattern)
    .bind(capped_limit)
    .bind(exclude_id)
    .bind(is_empty_query)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Story 2.10 — batched id-resolver for Relation chip titles.
///
/// `SELECT * FROM blocks WHERE id = ANY($1) AND alive = true`. Soft-
/// deleted ids are dropped silently; the caller (TableView's batched
/// useEffect) renders an "Unresolved" chip for missing ids.
///
/// Cap on `ids.len()`: 200. Defence-in-depth — the GraphQL resolver
/// validates too. A `VALIDATION_ERROR` rather than a Postgres-level
/// timeout keeps the failure mode predictable.
///
/// No `ORDER BY`: caller resolves the response into a `Map<Uuid, BlockRow>`
/// so DB order is irrelevant. Saves a `case ... when` in SQL.
pub async fn list_blocks_by_ids(pool: &PgPool, ids: &[Uuid]) -> Result<Vec<BlockRow>, AppError> {
    const MAX_BATCH: usize = 200;
    if ids.len() > MAX_BATCH {
        return Err(AppError::ValidationError(format!(
            "blocksByIds: max {MAX_BATCH} ids per request (got {})",
            ids.len()
        )));
    }
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows =
        sqlx::query_as::<_, BlockRow>("SELECT * FROM blocks WHERE id = ANY($1) AND alive = true")
            .bind(ids)
            .fetch_all(pool)
            .await?;
    Ok(rows)
}

/// `(id, type, properties)` for every id, alive or trashed, with no
/// batch cap. Internal lookups only (e.g. reading the schema of the
/// collections a set of rows lives in) — never hand this to a client.
pub async fn list_block_properties_by_ids(
    pool: &PgPool,
    ids: &[Uuid],
) -> Result<Vec<(Uuid, String, serde_json::Value)>, AppError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<(Uuid, String, serde_json::Value)> =
        sqlx::query_as("SELECT id, type, properties FROM blocks WHERE id = ANY($1)")
            .bind(ids)
            .fetch_all(pool)
            .await?;
    Ok(rows)
}

/// Distinct non-null text values stored under `properties.values.<key>`
/// for the alive page children of `parent_id`, across every key in
/// `keys`.
pub async fn list_distinct_child_values(
    pool: &PgPool,
    parent_id: Uuid,
    keys: &[String],
) -> Result<Vec<String>, AppError> {
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<(String,)> = sqlx::query_as(
        r#"
        SELECT DISTINCT b.properties->'values'->>k.key
        FROM blocks b CROSS JOIN unnest($2::text[]) AS k(key)
        WHERE b.parent_id = $1 AND b.type = 'page' AND b.alive = true
          AND b.properties->'values'->>k.key IS NOT NULL
        "#,
    )
    .bind(parent_id)
    .bind(keys)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|(v,)| v).collect())
}

/// Replace the configuration keys (`filters` / `sorts` / `groupBy` /
/// `viewType` / `hiddenProperties`) on a view block's `properties`
/// JSONB atomically. The view's `name` is not a configuration key and
/// is preserved.
///
/// The keys are stripped first (`- 'k1' - 'k2' - 'k3'`) then
/// merged with the new partial (`|| $2`). This is the correct pattern
/// for "replace these keys, leave others alone" — a plain
/// `properties || $2` would preserve stale keys when the user empties
/// a list (JSON merge adds or overwrites, never deletes); three
/// separate `jsonb_set` calls would break atomicity and bump `version`
/// thrice for one logical edit.
///
/// Does NOT gate on `block_type = 'collection-view'` inside the SQL —
/// the service layer already checks and surfaces a clearer error.
/// Kind-agnostic policy matches `set_entry_values_in_tx` (Story 2.3).
pub async fn set_view_config(
    pool: &PgPool,
    view_id: Uuid,
    partial: serde_json::Value,
) -> Result<BlockRow, AppError> {
    let row = sqlx::query_as::<_, BlockRow>(
        r#"
        UPDATE blocks
        SET properties = (properties - 'filters' - 'sorts' - 'groupBy' - 'viewType'
                          - 'hiddenProperties' - 'hiddenOptions') || $2,
            version = version + 1
        WHERE id = $1 AND alive = true
        RETURNING *
        "#,
    )
    .bind(view_id)
    .bind(partial)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Block {view_id} not found")))?;
    Ok(row)
}

/// `set_view_config` inside the caller's transaction, alive or trashed
/// (a view in the trash is cleaned too, so restoring it brings back a
/// configuration that still validates). Same strip list: every
/// configuration key a view can hold must be in it.
pub async fn set_view_config_any_state_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    view_id: Uuid,
    partial: serde_json::Value,
) -> Result<(), AppError> {
    sqlx::query(
        r#"
        UPDATE blocks
        SET properties = (properties - 'filters' - 'sorts' - 'groupBy' - 'viewType'
                          - 'hiddenProperties' - 'hiddenOptions') || $2,
            version = version + 1
        WHERE id = $1
        "#,
    )
    .bind(view_id)
    .bind(partial)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Every block, alive or trashed, that is either a child of `parent_id`
/// of type `child_type`, or of type `ref_type` whose text property
/// `ref_key` names `parent_id`. The caller owns the wire types and the
/// key (the views of a database and the linked views of it).
pub async fn list_children_or_referrers_any_state_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    parent_id: Uuid,
    child_type: &str,
    ref_type: &str,
    ref_key: &str,
) -> Result<Vec<BlockRow>, AppError> {
    let rows = sqlx::query_as::<_, BlockRow>(
        r#"
        SELECT * FROM blocks
        WHERE (parent_id = $1 AND type = $2)
           OR (type = $3 AND properties->>$4 = $1::text)
        ORDER BY id
        "#,
    )
    .bind(parent_id)
    .bind(child_type)
    .bind(ref_type)
    .bind(ref_key)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows)
}

/// Replace `properties.schema` of block `id` inside the caller's
/// transaction (the caller has locked the row and checked its type).
pub async fn set_schema_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: Uuid,
    schema: &serde_json::Value,
) -> Result<(), AppError> {
    sqlx::query(
        r#"
        UPDATE blocks
        SET properties = jsonb_set(properties, '{schema}', $2, true),
            version = version + 1
        WHERE id = $1
        "#,
    )
    .bind(id)
    .bind(schema)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Remove `properties.values[key]` from every child of `parent_id`,
/// alive or trashed. Returns the number of blocks changed.
pub async fn remove_value_key_of_children_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    parent_id: Uuid,
    key: &str,
) -> Result<u64, AppError> {
    let result = sqlx::query(
        r#"
        UPDATE blocks
        SET properties = properties #- ARRAY['values', $2],
            version = version + 1
        WHERE parent_id = $1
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

/// Lock a block's row inside an open transaction and verify its type.
/// Pair with `pool.begin()` in the caller; the transaction MUST be
/// committed (or rolled back) by the caller once all mutations inside
/// the lock are issued.
///
/// Unlike `with_schema_locked`, this helper does NOT persist a schema
/// mutation — it simply lets the caller observe the target block
/// under a row-level lock so subsequent inserts/updates on related
/// blocks serialize against concurrent callers. Primary use case:
/// `view_service::list_views`' lazy default view, where two concurrent
/// first-loads must not both INSERT a default view — locking the
/// parent collection before the conditional insert closes that race.
///
/// **Contract:** the CLAUDE.md `with_schema_locked` exception
/// explains why the type check lives inside the locked transaction.
/// This helper preserves that rationale — `expected_type` is
/// verified AFTER the `FOR UPDATE` lock is taken, not before.
/// `NotFound` is returned with the same shape as
/// `with_schema_locked` when the target is missing, soft-deleted,
/// or the wrong type (no 403 leaks — Gap #13).
pub async fn lock_block_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: Uuid,
    expected_type: BlockType,
) -> Result<BlockRow, AppError> {
    let row = sqlx::query_as::<_, BlockRow>(
        r#"
        SELECT * FROM blocks
        WHERE id = $1 AND alive = true
        FOR UPDATE
        "#,
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Block {id} not found")))?;

    if row.block_type != expected_type {
        return Err(AppError::NotFound(format!("Block {id} not found")));
    }
    Ok(row)
}

/// Insert a new block inside an existing transaction. Mirrors
/// `create_block` but uses the caller-supplied transaction so the
/// insert participates in the same lock scope. Used by the view
/// lazy-create path.
pub async fn create_block_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    block_type: &str,
    parent_id: Option<Uuid>,
    properties: serde_json::Value,
) -> Result<BlockRow, AppError> {
    let row = sqlx::query_as::<_, BlockRow>(
        r#"
        INSERT INTO blocks (type, parent_id, properties)
        VALUES ($1, $2, $3)
        RETURNING *
        "#,
    )
    .bind(block_type)
    .bind(parent_id)
    .bind(properties)
    .fetch_one(&mut **tx)
    .await?;
    Ok(row)
}

/// A new block's identity when the client may choose it
/// (platform/work-offline): the id, and who creates it.
#[derive(Debug, Clone, Copy, Default)]
pub struct NewBlockIdentity {
    pub id: Option<Uuid>,
    pub created_by: Option<Uuid>,
}

/// platform/work-offline — `create_block_in_tx` with an optional
/// client-chosen id and a recorded author. `None` when the id is already
/// taken (`ON CONFLICT DO NOTHING`): a plain insert would surface a
/// unique violation, i.e. an existence oracle. The caller decides what
/// an existing row means (`block_by_id_any_state`).
pub async fn create_block_as_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ident: NewBlockIdentity,
    block_type: &str,
    parent_id: Option<Uuid>,
    properties: serde_json::Value,
) -> Result<Option<BlockRow>, AppError> {
    let row = sqlx::query_as::<_, BlockRow>(
        r#"
        INSERT INTO blocks (id, type, parent_id, properties, created_by)
        VALUES (COALESCE($1, gen_random_uuid()), $2, $3, $4, $5)
        ON CONFLICT (id) DO NOTHING
        RETURNING *
        "#,
    )
    .bind(ident.id)
    .bind(block_type)
    .bind(parent_id)
    .bind(properties)
    .bind(ident.created_by)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row)
}

/// A block by id whatever its state (alive or in the trash), or `None`.
pub async fn block_by_id_any_state(pool: &PgPool, id: Uuid) -> Result<Option<BlockRow>, AppError> {
    let row = sqlx::query_as::<_, BlockRow>("SELECT * FROM blocks WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    Ok(row)
}

/// platform/work-offline — the direct children of `parent_id` of the
/// given types changed after `(updated_at, id)`, alive or trashed,
/// oldest change first. Keyed on a unique total order so pages neither
/// repeat nor skip a row.
pub async fn list_children_changed_after(
    pool: &PgPool,
    parent_id: Uuid,
    types: &[&str],
    after: Option<(chrono::DateTime<chrono::Utc>, Uuid)>,
    limit: i64,
) -> Result<Vec<BlockRow>, AppError> {
    let (at, id) = match after {
        Some((a, i)) => (Some(a), Some(i)),
        None => (None, None),
    };
    let types: Vec<String> = types.iter().map(|t| t.to_string()).collect();
    let rows = sqlx::query_as::<_, BlockRow>(
        "SELECT * FROM blocks WHERE parent_id = $1 AND type = ANY($2) \
         AND ($3::timestamptz IS NULL OR (updated_at, id) > ($3, $4::uuid)) \
         ORDER BY updated_at ASC, id ASC LIMIT $5",
    )
    .bind(parent_id)
    .bind(&types)
    .bind(at)
    .bind(id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// platform/work-offline — ids of the alive direct children of
/// `parent_id` of one type.
pub async fn list_alive_child_ids(
    pool: &PgPool,
    parent_id: Uuid,
    block_type: &str,
) -> Result<Vec<Uuid>, AppError> {
    let ids = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM blocks WHERE parent_id = $1 AND type = $2 AND alive = true ORDER BY id",
    )
    .bind(parent_id)
    .bind(block_type)
    .fetch_all(pool)
    .await?;
    Ok(ids)
}

/// platform/work-offline — strip-then-merge of one top-level key
/// (`properties - key || {key: value}`) on an alive block. Kind-agnostic:
/// the caller checks the block type.
pub async fn set_top_level_property(
    pool: &PgPool,
    id: Uuid,
    key: &str,
    value: serde_json::Value,
) -> Result<BlockRow, AppError> {
    let row = sqlx::query_as::<_, BlockRow>(
        r#"
        UPDATE blocks
        SET properties = (properties - $2) || jsonb_build_object($2, $3::jsonb),
            version = version + 1
        WHERE id = $1 AND alive = true
        RETURNING *
        "#,
    )
    .bind(id)
    .bind(key)
    .bind(value)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Block {id} not found")))?;
    Ok(row)
}

/// Atomic strip-then-merge of the open-view marker on a collection's
/// `properties`. Strips both `activeViewId` and the pre-named-views
/// `activeViewType` (so a stale legacy key can never outlive the new
/// one), then merges `partial`. Every other key is preserved.
///
/// Kind-agnostic at this layer: the caller
/// (`view_service::set_active_view`) performs the type checks.
pub async fn set_collection_active_view_raw(
    pool: &PgPool,
    collection_id: Uuid,
    partial: serde_json::Value,
) -> Result<BlockRow, AppError> {
    let row = sqlx::query_as::<_, BlockRow>(
        r#"
        UPDATE blocks
        SET properties = (properties - 'activeViewType' - 'activeViewId') || $2,
            version = version + 1
        WHERE id = $1 AND alive = true
        RETURNING *
        "#,
    )
    .bind(collection_id)
    .bind(partial)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Block {collection_id} not found")))?;
    Ok(row)
}

/// List the direct `page`-typed children of a collection with filter,
/// sort, and group-by applied server-side.
///
/// Empty-config path produces SQL identical to `list_children_pages`
/// (modulo the literal `WHERE` + `ORDER BY` text — the effective
/// result set and order match bit-identically). This is the AC3
/// "empty sort list reproduces Story 2.3 behaviour bit-identically"
/// regression target.
///
/// Every Relation cell
/// whose stored value is in `masked_values` is treated as empty by the
/// filters and the sort — exactly as if the cell held nothing. The
/// caller passes the relation targets its reader may not see, so a
/// filter or a sort can never reveal a link the reader will not be
/// shown (access/hide-inaccessible-objects).
pub async fn list_filtered_children_pages_masked(
    pool: &PgPool,
    collection_id: Uuid,
    schema: &[Property],
    config: &ViewConfig,
    masked_values: &[String],
) -> Result<Vec<BlockRow>, AppError> {
    let mut sql = String::from(
        "SELECT * FROM blocks \
         WHERE parent_id = $1 AND type = 'page' AND alive = true",
    );
    let mut binds: Vec<FilterBind> = Vec::new();
    // $1 is collection_id; $2 is the mask when there is one.
    let mask = if masked_values.is_empty() {
        None
    } else {
        Some("$2")
    };
    let mut next_param = if mask.is_some() { 3i32 } else { 2i32 };

    for filter in &config.filters {
        let (clause, new_binds) =
            build_filter_clause_masked(schema, filter, &mut next_param, mask)?;
        sql.push_str(" AND ");
        sql.push_str(&clause);
        binds.extend(new_binds);
    }

    sql.push(' ');
    sql.push_str(&build_order_clause_masked(schema, config, mask));

    let mut query = sqlx::query_as::<_, BlockRow>(&sql).bind(collection_id);
    if mask.is_some() {
        query = query.bind(masked_values);
    }
    for bind in binds {
        query = match bind {
            FilterBind::Text(s) => query.bind(s),
            FilterBind::Number(n) => query.bind(n),
            FilterBind::Bool(b) => query.bind(b),
            FilterBind::Date(d) => query.bind(d),
            FilterBind::StringArray(arr) => query.bind(arr),
        };
    }
    let rows = query.fetch_all(pool).await?;
    Ok(rows)
}

// ============================================================
// Filter SQL builder — Task 3
// ============================================================

/// Strongly-typed bind values surfaced by the filter SQL builder. The
/// concrete variant determines how the value rides across sqlx's
/// `Bind` trait (numerics need `f64`, dates need `DateTime<Utc>`,
/// arrays need `Vec<String>`, etc. — a single `serde_json::Value`
/// bind doesn't satisfy Postgres' strict type checking on `::numeric`
/// and `::timestamptz` casts).
#[derive(Debug)]
enum FilterBind {
    Text(String),
    Number(f64),
    Bool(bool),
    Date(chrono::DateTime<chrono::Utc>),
    StringArray(Vec<String>),
}

/// Canonical-name lookup helper — returns the canonical name + type
/// for an incoming (case-insensitive) property reference. Used by the
/// SQL builder to resolve filter / sort / group-by property names
/// against the schema. Unknown names surface as `VALIDATION_ERROR`
/// at the service layer (re-validation in the db/ layer would be
/// defense-in-depth; skip it here since the service layer guarantees
/// resolved names).
fn find_property<'a>(schema: &'a [Property], name: &str) -> Option<&'a Property> {
    let lower = name.to_lowercase();
    schema.iter().find(|p| p.name.to_lowercase() == lower)
}

/// Defense-in-depth: only accept canonical property names that look
/// like typical user-typed identifiers. The service layer's
/// `validate_new_property` already rejects control characters and
/// caps the length at 128 chars, so this should never fail in
/// practice — but an explicit assertion guards the SQL-construction
/// path against a schema corruption producing an injection vector.
fn is_safe_jsonb_key(name: &str) -> bool {
    if name.is_empty() || name.len() > 128 {
        return false;
    }
    // Allow-list: Unicode alphanumerics plus ` `, `_`, `-`, `.`, `/`.
    // Anything else (including `'`, `\`, `;`, `%`, `"`, `>`, controls,
    // unicode separators) is rejected regardless of what upstream
    // validation did or did not do.
    name.chars()
        .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.' | '/'))
}

/// Compute the JSONB paths to read a property's value from a block's
/// `properties`. The Title column is stored at the top level
/// (`properties.title`), not inside `values` — Story 2.3 enforces
/// that divergence. Every other property lives under
/// `properties.values.<name>`.
///
/// With a `mask` (the placeholder of a bound `text[]`), a Relation cell
/// whose text value is in that array reads as absent: NULL for both
/// extracts and `false` for the existence check.
fn property_paths(property: &Property, mask: Option<&str>) -> (String, String, String) {
    if let Some(m) = mask
        && property.property_type == PropertyType::Relation
        && property.name.to_lowercase() != "title"
    {
        let text = format!("properties->'values'->>'{}'", property.name);
        let json = format!("properties->'values'->'{}'", property.name);
        let key = format!("properties->'values' ? '{}'", property.name);
        let hidden = format!("(({text}) = ANY({m}::text[]))");
        return (
            format!("(CASE WHEN {hidden} THEN NULL ELSE {text} END)"),
            format!("(CASE WHEN {hidden} THEN NULL ELSE {json} END)"),
            format!("(({key}) AND {hidden} IS NOT TRUE)"),
        );
    }
    if property.name.to_lowercase() == "title" {
        // text extract, json extract, existence check
        (
            "properties->>'title'".to_string(),
            "properties->'title'".to_string(),
            "properties ? 'title'".to_string(),
        )
    } else if property.property_type.is_protectable() {
        // access/enforce-encryption-tiers — a protected value (an object:
        // no clear value of these types is one) filters, sorts and
        // groups by its clear preview, never by its ciphertext.
        let cell = format!("properties->'values'->'{}'", property.name);
        let is_envelope = format!("jsonb_typeof({cell}) = 'object'");
        (
            format!(
                "(CASE WHEN {is_envelope} THEN {cell}->>'preview' ELSE properties->'values'->>'{}' END)",
                property.name
            ),
            format!("(CASE WHEN {is_envelope} THEN {cell}->'preview' ELSE {cell} END)"),
            format!("properties->'values' ? '{}'", property.name),
        )
    } else {
        (
            format!("properties->'values'->>'{}'", property.name),
            format!("properties->'values'->'{}'", property.name),
            format!("properties->'values' ? '{}'", property.name),
        )
    }
}

/// Build the SQL `WHERE` clause for a single filter, returning the
/// clause string and the binds to append.
#[cfg(test)]
fn build_filter_clause(
    schema: &[Property],
    filter: &Filter,
    next_param: &mut i32,
) -> Result<(String, Vec<FilterBind>), AppError> {
    build_filter_clause_masked(schema, filter, next_param, None)
}

fn build_filter_clause_masked(
    schema: &[Property],
    filter: &Filter,
    next_param: &mut i32,
    mask: Option<&str>,
) -> Result<(String, Vec<FilterBind>), AppError> {
    let property = find_property(schema, &filter.property).ok_or_else(|| {
        AppError::ValidationError(format!("Unknown property '{}'", filter.property))
    })?;

    if !is_safe_jsonb_key(&property.name) {
        return Err(AppError::InternalError(format!(
            "Schema contains unsafe property name: {}",
            property.name
        )));
    }

    let (values_path, values_json_path, has_key) = property_paths(property, mask);

    let op = filter.operator;

    // Universal is_empty / is_not_empty — work on any type.
    // For MultiSelect, "empty" must also cover a stored `[]` (empty
    // array) since the scalar text extract (`->>`) never returns an
    // empty string on an array value.
    if matches!(op, FilterOperator::IsEmpty | FilterOperator::IsNotEmpty) {
        let empty_clause = match property.property_type {
            PropertyType::MultiSelect => format!(
                "(NOT ({has_key}) OR ({values_json_path}) IS NULL \
                 OR jsonb_typeof({values_json_path}) = 'null' \
                 OR (jsonb_typeof({values_json_path}) = 'array' \
                     AND jsonb_array_length({values_json_path}) = 0))"
            ),
            _ => format!("(NOT ({has_key}) OR ({values_path}) IS NULL OR ({values_path}) = '')"),
        };
        return Ok(match op {
            FilterOperator::IsEmpty => (empty_clause, Vec::new()),
            FilterOperator::IsNotEmpty => (format!("NOT {empty_clause}"), Vec::new()),
            _ => unreachable!(),
        });
    }

    // Value-taking operators — value must be present at this point
    // (service layer validated via `Filter::validate_value_against`).
    let value = filter.value.as_ref().ok_or_else(|| {
        AppError::ValidationError(format!("Operator '{}' requires a value", op.as_str()))
    })?;

    match property.property_type {
        PropertyType::Text | PropertyType::Select | PropertyType::Relation | PropertyType::File => {
            let s = value.as_str().ok_or_else(|| {
                AppError::ValidationError(format!(
                    "Filter value for '{}' must be a string",
                    property.name
                ))
            })?;
            build_text_clause(op, &values_path, s, next_param)
        }
        PropertyType::Number => {
            let n = value.as_f64().ok_or_else(|| {
                AppError::ValidationError(format!(
                    "Filter value for '{}' must be a number",
                    property.name
                ))
            })?;
            build_number_clause(op, &values_json_path, &values_path, n, next_param)
        }
        PropertyType::Date => {
            let s = value.as_str().ok_or_else(|| {
                AppError::ValidationError(format!(
                    "Filter value for '{}' must be a date string",
                    property.name
                ))
            })?;
            // Accept RFC 3339 (`2026-05-01T00:00:00Z`) and plain date
            // (`2026-05-01`) — the latter is what native HTML date
            // pickers emit. A date-only value is interpreted as
            // midnight UTC.
            let utc = chrono::DateTime::parse_from_rfc3339(s)
                .map(|dt| dt.with_timezone(&chrono::Utc))
                .or_else(|_| {
                    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
                        .map(|d| d.and_hms_opt(0, 0, 0).unwrap().and_utc())
                })
                .map_err(|e| AppError::ValidationError(format!("Invalid date: {e}")))?;
            build_date_clause(op, &values_json_path, &values_path, utc, next_param)
        }
        PropertyType::Boolean => {
            let b = value.as_bool().ok_or_else(|| {
                AppError::ValidationError(format!(
                    "Filter value for '{}' must be a boolean",
                    property.name
                ))
            })?;
            build_boolean_clause(op, &values_json_path, b, next_param)
        }
        PropertyType::MultiSelect => {
            let arr = value.as_array().ok_or_else(|| {
                AppError::ValidationError(format!(
                    "Filter value for '{}' must be an array of strings",
                    property.name
                ))
            })?;
            let strings: Vec<String> = arr
                .iter()
                .map(|v| {
                    v.as_str().map(String::from).ok_or_else(|| {
                        AppError::ValidationError(format!(
                            "Filter value for '{}' must be an array of strings",
                            property.name
                        ))
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            build_multi_select_clause(op, &values_json_path, strings, next_param)
        }
        PropertyType::Formula | PropertyType::Rollup | PropertyType::ApiEmbed => {
            Err(AppError::ValidationError(format!(
                "Property type '{:?}' cannot be filtered",
                property.property_type
            )))
        }
    }
}

fn escape_like(s: &str) -> String {
    s.replace('\\', r"\\")
        .replace('%', r"\%")
        .replace('_', r"\_")
}

fn build_text_clause(
    op: FilterOperator,
    values_path: &str,
    value: &str,
    next_param: &mut i32,
) -> Result<(String, Vec<FilterBind>), AppError> {
    let p = format!("${}", *next_param);
    *next_param += 1;
    let (clause, bound) = match op {
        FilterOperator::Equals => (format!("({values_path}) = {p}"), value.to_string()),
        FilterOperator::NotEquals => (
            format!("({values_path}) IS DISTINCT FROM {p}"),
            value.to_string(),
        ),
        FilterOperator::Contains => (
            format!("({values_path}) ILIKE {p} ESCAPE '\\'"),
            format!("%{}%", escape_like(value)),
        ),
        FilterOperator::NotContains => (
            format!("({values_path}) NOT ILIKE {p} ESCAPE '\\'"),
            format!("%{}%", escape_like(value)),
        ),
        FilterOperator::StartsWith => (
            format!("({values_path}) ILIKE {p} ESCAPE '\\'"),
            format!("{}%", escape_like(value)),
        ),
        FilterOperator::EndsWith => (
            format!("({values_path}) ILIKE {p} ESCAPE '\\'"),
            format!("%{}", escape_like(value)),
        ),
        _ => {
            return Err(AppError::ValidationError(format!(
                "Operator '{}' not supported for text-family types",
                op.as_str()
            )));
        }
    };
    Ok((clause, vec![FilterBind::Text(bound)]))
}

fn build_number_clause(
    op: FilterOperator,
    json_path: &str,
    text_path: &str,
    value: f64,
    next_param: &mut i32,
) -> Result<(String, Vec<FilterBind>), AppError> {
    let p = format!("${}", *next_param);
    *next_param += 1;
    // Guard against non-numeric JSONB values slipping past (a
    // malformed cell shouldn't crash the query).
    let sql_op = match op {
        FilterOperator::Equals => "=",
        FilterOperator::NotEquals => "IS DISTINCT FROM",
        FilterOperator::Gt => ">",
        FilterOperator::Gte => ">=",
        FilterOperator::Lt => "<",
        FilterOperator::Lte => "<=",
        _ => {
            return Err(AppError::ValidationError(format!(
                "Operator '{}' not supported for number",
                op.as_str()
            )));
        }
    };
    // NotEquals on number: if the cell is NULL, `IS DISTINCT FROM`
    // semantics return true, which is the intuitive "is not 100"
    // behaviour. For the other ops, a NULL cell returns NULL → the
    // row is excluded.
    let clause = format!(
        "(CASE WHEN jsonb_typeof({json_path}) = 'number' \
         THEN (({text_path})::numeric) {sql_op} {p}::numeric \
         ELSE NULL END)"
    );
    // NotEquals should also match rows where the cell is missing
    // entirely (Notion's "is not" UX). The CASE above returns NULL
    // for missing cells; wrap with COALESCE for the NotEquals path.
    let clause = if matches!(op, FilterOperator::NotEquals) {
        format!("COALESCE({clause}, true)")
    } else {
        clause
    };
    Ok((clause, vec![FilterBind::Number(value)]))
}

fn build_date_clause(
    op: FilterOperator,
    json_path: &str,
    text_path: &str,
    value: chrono::DateTime<chrono::Utc>,
    next_param: &mut i32,
) -> Result<(String, Vec<FilterBind>), AppError> {
    let p = format!("${}", *next_param);
    *next_param += 1;
    let sql_op = match op {
        FilterOperator::Equals => "=",
        FilterOperator::NotEquals => "IS DISTINCT FROM",
        FilterOperator::Before => "<",
        FilterOperator::After => ">",
        FilterOperator::OnOrBefore => "<=",
        FilterOperator::OnOrAfter => ">=",
        _ => {
            return Err(AppError::ValidationError(format!(
                "Operator '{}' not supported for date",
                op.as_str()
            )));
        }
    };
    let clause = format!(
        "(CASE WHEN jsonb_typeof({json_path}) = 'string' \
         THEN (({text_path})::timestamptz) {sql_op} {p}::timestamptz \
         ELSE NULL END)"
    );
    let clause = if matches!(op, FilterOperator::NotEquals) {
        format!("COALESCE({clause}, true)")
    } else {
        clause
    };
    Ok((clause, vec![FilterBind::Date(value)]))
}

fn build_boolean_clause(
    op: FilterOperator,
    json_path: &str,
    value: bool,
    next_param: &mut i32,
) -> Result<(String, Vec<FilterBind>), AppError> {
    let p = format!("${}", *next_param);
    *next_param += 1;
    let sql_op = match op {
        FilterOperator::Equals => "=",
        FilterOperator::NotEquals => "IS DISTINCT FROM",
        _ => {
            return Err(AppError::ValidationError(format!(
                "Operator '{}' not supported for boolean",
                op.as_str()
            )));
        }
    };
    let clause = format!(
        "(CASE WHEN jsonb_typeof({json_path}) = 'boolean' \
         THEN (({json_path})::boolean) {sql_op} {p}::boolean \
         ELSE NULL END)"
    );
    let clause = if matches!(op, FilterOperator::NotEquals) {
        format!("COALESCE({clause}, true)")
    } else {
        clause
    };
    Ok((clause, vec![FilterBind::Bool(value)]))
}

fn build_multi_select_clause(
    op: FilterOperator,
    json_path: &str,
    strings: Vec<String>,
    next_param: &mut i32,
) -> Result<(String, Vec<FilterBind>), AppError> {
    // An empty array would silently match zero rows (Postgres `?|` /
    // `?&` against `ARRAY[]::text[]` is false for every row), which is
    // indistinguishable from a valid empty result and impossible for
    // the user to diagnose. Reject at the boundary.
    if strings.is_empty() {
        return Err(AppError::ValidationError(format!(
            "Operator '{}' requires at least one value",
            op.as_str()
        )));
    }
    let p = format!("${}", *next_param);
    *next_param += 1;
    // `?|` = "any of these elements" (array-of-strings containment)
    // `?&` = "all of these elements"
    let sql_op = match op {
        FilterOperator::ContainsAny => "?|",
        FilterOperator::ContainsAll => "?&",
        _ => {
            return Err(AppError::ValidationError(format!(
                "Operator '{}' not supported for multi-select",
                op.as_str()
            )));
        }
    };
    let clause = format!("({json_path}) {sql_op} {p}");
    Ok((clause, vec![FilterBind::StringArray(strings)]))
}

/// Build the `ORDER BY` clause: (group-by if set, NULLS LAST) +
/// user sorts (type-aware cast, NULLS LAST) + stable tie-breakers
/// `sort_order ASC, created_at ASC`.
#[cfg(test)]
fn build_order_clause(schema: &[Property], config: &ViewConfig) -> String {
    build_order_clause_masked(schema, config, None)
}

fn build_order_clause_masked(
    schema: &[Property],
    config: &ViewConfig,
    mask: Option<&str>,
) -> String {
    let mut parts: Vec<String> = Vec::new();

    if let Some(name) = &config.group_by
        && let Some(prop) = find_property(schema, name)
        && is_safe_jsonb_key(&prop.name)
    {
        let (path_text, _, _) = property_paths(prop, mask);
        parts.push(format!("({path_text}) ASC NULLS LAST"));
    }

    for sort in &config.sorts {
        let Some(prop) = find_property(schema, &sort.property) else {
            continue;
        };
        if !is_safe_jsonb_key(&prop.name) {
            continue;
        }
        let dir = sort.direction.as_sql();
        let (path_text, json_path, _) = property_paths(prop, mask);
        // jsonb_typeof guard: without this a single malformed cell
        // (e.g. a string in a Number column after a schema drift)
        // would abort the entire list query with a cast error.
        let cast = match prop.property_type {
            PropertyType::Number => format!(
                "CASE WHEN jsonb_typeof({json_path}) = 'number' THEN ({path_text})::numeric END"
            ),
            PropertyType::Date => format!(
                "CASE WHEN jsonb_typeof({json_path}) = 'string' THEN ({path_text})::timestamptz END"
            ),
            PropertyType::Boolean => format!(
                "CASE WHEN jsonb_typeof({json_path}) = 'boolean' THEN ({path_text})::boolean END"
            ),
            _ => path_text,
        };
        parts.push(format!("{cast} {dir} NULLS LAST"));
    }

    // Stable tie-breakers — always appended.
    parts.push("sort_order ASC".to_string());
    parts.push("created_at ASC".to_string());

    format!("ORDER BY {}", parts.join(", "))
}

// ============================================================

/// One move at a time until the transaction ends: two crossed moves (A
/// under B, B under A) must not both pass the cycle check.
pub async fn lock_moves_in_tx(tx: &mut Transaction<'_, Postgres>) -> Result<(), AppError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('blocks.move', 0))")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub async fn move_block(
    db: impl sqlx::PgExecutor<'_>,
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
    .fetch_optional(db)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Block {id} not found")))?;
    Ok(row)
}

// ============================================================
// databases/embed-linked-views — kind-agnostic lookups by a text
// property. The caller owns the wire type and the key names.
// ============================================================

/// The text value of `key` on block `id` when that block is of
/// `block_type`, alive or not. `None` when the block does not exist,
/// is of another type, or has no such key. One primary-key lookup: it
/// lets a gate learn "is this a linked view, and of what" without
/// loading the row.
pub async fn text_property_if_type(
    pool: &PgPool,
    id: Uuid,
    block_type: &str,
    key: &str,
) -> Result<Option<String>, AppError> {
    let row: Option<(Option<String>,)> =
        sqlx::query_as("SELECT properties->>$3 FROM blocks WHERE id = $1 AND type = $2")
            .bind(id)
            .bind(block_type)
            .bind(key)
            .fetch_optional(pool)
            .await?;
    Ok(row.and_then(|(v,)| v))
}

/// Alive direct children of `parent_id` of the given wire type, in
/// `sort_order`.
pub async fn list_alive_children_of_type(
    pool: &PgPool,
    parent_id: Uuid,
    block_type: &str,
) -> Result<Vec<BlockRow>, AppError> {
    let rows = sqlx::query_as::<_, BlockRow>(
        r#"
        SELECT * FROM blocks
        WHERE parent_id = $1 AND type = $2 AND alive = true
        ORDER BY sort_order ASC, created_at ASC, id ASC
        "#,
    )
    .bind(parent_id)
    .bind(block_type)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Alive blocks of `block_type` whose parent is one of `parent_ids`.
pub async fn list_alive_of_type_under(
    pool: &PgPool,
    parent_ids: &[Uuid],
    block_type: &str,
) -> Result<Vec<BlockRow>, AppError> {
    if parent_ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query_as::<_, BlockRow>(
        "SELECT * FROM blocks WHERE parent_id = ANY($1) AND type = $2 AND alive = true",
    )
    .bind(parent_ids)
    .bind(block_type)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Hard-delete every block of `block_type` (alive or in the trash)
/// whose text property `key` is one of `values`, returning the deleted
/// ids so the caller can drop their tuples, share tokens and graph
/// edges (no FK on `object_id`).
pub async fn delete_of_type_with_property_in(
    pool: &PgPool,
    block_type: &str,
    key: &str,
    values: &[String],
) -> Result<Vec<Uuid>, AppError> {
    if values.is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<(Uuid,)> = sqlx::query_as(
        "DELETE FROM blocks WHERE type = $1 AND properties->>$2 = ANY($3) RETURNING id",
    )
    .bind(block_type)
    .bind(key)
    .bind(values)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}

/// access/enforce-encryption-tiers — every block, alive or trashed,
/// whose properties hold `needle` somewhere in their text. A coarse
/// pre-filter: callers re-check what they find in the JSON itself.
pub async fn mentioning(pool: &PgPool, needle: &str) -> Result<Vec<BlockRow>, AppError> {
    Ok(sqlx::query_as::<_, BlockRow>(
        "SELECT * FROM blocks WHERE strpos(properties::text, $1) > 0 ORDER BY id",
    )
    .bind(needle)
    .fetch_all(pool)
    .await?)
}

/// `mentioning`, locking the rows found (in id order) for the rest of
/// the transaction.
pub async fn mentioning_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    needle: &str,
) -> Result<Vec<BlockRow>, AppError> {
    Ok(sqlx::query_as::<_, BlockRow>(
        "SELECT * FROM blocks WHERE strpos(properties::text, $1) > 0 ORDER BY id FOR UPDATE",
    )
    .bind(needle)
    .fetch_all(&mut **tx)
    .await?)
}

/// Replace a locked block's whole properties, whatever its liveness.
/// Only for a read-modify-write of the row read under that lock (every
/// key not rewritten is carried over by the caller).
pub async fn replace_properties_any_state_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: Uuid,
    properties: &serde_json::Value,
) -> Result<(), AppError> {
    sqlx::query("UPDATE blocks SET properties = $2, version = version + 1 WHERE id = $1")
        .bind(id)
        .bind(properties)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use devotion_shared::models::property::{Property, PropertyType};
    use devotion_shared::models::view::{Filter, FilterOperator, Sort, SortDirection, ViewConfig};

    fn schema_fixture() -> Vec<Property> {
        vec![
            Property {
                name: "Title".to_string(),
                property_type: PropertyType::Text,
                semantic_tags: vec![],
                decorators: vec![],
                behavioral_tags: vec![],
                options: vec![],
                target_collection_id: None,
                formula: None,
                rollup: None,
                total: None,
                protection: None,
            },
            Property {
                name: "Name".to_string(),
                property_type: PropertyType::Text,
                semantic_tags: vec![],
                decorators: vec![],
                behavioral_tags: vec![],
                options: vec![],
                target_collection_id: None,
                formula: None,
                rollup: None,
                total: None,
                protection: None,
            },
            Property {
                name: "Amount".to_string(),
                property_type: PropertyType::Number,
                semantic_tags: vec![],
                decorators: vec![],
                behavioral_tags: vec![],
                options: vec![],
                target_collection_id: None,
                formula: None,
                rollup: None,
                total: None,
                protection: None,
            },
            Property {
                name: "Due".to_string(),
                property_type: PropertyType::Date,
                semantic_tags: vec![],
                decorators: vec![],
                behavioral_tags: vec![],
                options: vec![],
                target_collection_id: None,
                formula: None,
                rollup: None,
                total: None,
                protection: None,
            },
            Property {
                name: "Paid".to_string(),
                property_type: PropertyType::Boolean,
                semantic_tags: vec![],
                decorators: vec![],
                behavioral_tags: vec![],
                options: vec![],
                target_collection_id: None,
                formula: None,
                rollup: None,
                total: None,
                protection: None,
            },
            Property {
                name: "Status".to_string(),
                property_type: PropertyType::Select,
                semantic_tags: vec![],
                decorators: vec![],
                behavioral_tags: vec![],
                options: vec![],
                target_collection_id: None,
                formula: None,
                rollup: None,
                total: None,
                protection: None,
            },
            Property {
                name: "Tags".to_string(),
                property_type: PropertyType::MultiSelect,
                semantic_tags: vec![],
                decorators: vec![],
                behavioral_tags: vec![],
                options: vec![],
                target_collection_id: None,
                formula: None,
                rollup: None,
                total: None,
                protection: None,
            },
        ]
    }

    #[test]
    fn builder_title_uses_top_level_path() {
        // Regression gate: Title lives at `properties.title`, NOT
        // inside `values` (Story 2.3 divergence). The SQL builder
        // must special-case this so filter/sort on Title actually
        // reads from the right place.
        let schema = schema_fixture();
        let filter = Filter {
            property: "Title".to_string(),
            operator: FilterOperator::Equals,
            value: Some(serde_json::json!("Rent")),
        };
        let mut idx = 2;
        let (clause, _) = build_filter_clause(&schema, &filter, &mut idx).unwrap();
        assert!(
            clause.contains("properties->>'title'"),
            "Title must use top-level path, got: {clause}"
        );
        assert!(!clause.contains("values"));
    }

    #[test]
    fn is_safe_jsonb_key_accepts_typical_names() {
        assert!(is_safe_jsonb_key("Amount"));
        assert!(is_safe_jsonb_key("Due Date"));
        assert!(is_safe_jsonb_key("Tâche"));
        assert!(is_safe_jsonb_key("A_b-c.d/e"));
    }

    #[test]
    fn is_safe_jsonb_key_rejects_injection_attempts() {
        assert!(!is_safe_jsonb_key(""));
        assert!(!is_safe_jsonb_key("foo'"));
        assert!(!is_safe_jsonb_key("foo\\"));
        assert!(!is_safe_jsonb_key("foo\nbar"));
        assert!(!is_safe_jsonb_key("foo\0bar"));
        assert!(!is_safe_jsonb_key(&"x".repeat(129)));
        // Defense-in-depth: the allow-list rejects SQL / JSONB metacharacters
        // even though the service layer would also reject them.
        assert!(!is_safe_jsonb_key("foo;"));
        assert!(!is_safe_jsonb_key("foo%"));
        assert!(!is_safe_jsonb_key("foo\""));
        assert!(!is_safe_jsonb_key("foo>bar"));
        assert!(!is_safe_jsonb_key("foo(bar)"));
        // Unicode separator (U+2028 LINE SEPARATOR).
        assert!(!is_safe_jsonb_key("foo\u{2028}bar"));
    }

    #[test]
    fn builder_empty_config_produces_only_tie_breakers() {
        let schema = schema_fixture();
        let config = ViewConfig::default();
        let order = build_order_clause(&schema, &config);
        assert_eq!(order, "ORDER BY sort_order ASC, created_at ASC");
    }

    #[test]
    fn builder_text_equals_clause() {
        let schema = schema_fixture();
        let filter = Filter {
            property: "Name".to_string(),
            operator: FilterOperator::Equals,
            value: Some(serde_json::json!("Rent")),
        };
        let mut idx = 2;
        let (clause, binds) = build_filter_clause(&schema, &filter, &mut idx).unwrap();
        assert!(clause.contains("properties->'values'->>'Name'"));
        assert!(clause.contains("$2"));
        assert_eq!(binds.len(), 1);
        assert_eq!(idx, 3);
    }

    #[test]
    fn builder_text_contains_uses_ilike_with_wildcards() {
        let schema = schema_fixture();
        let filter = Filter {
            property: "Name".to_string(),
            operator: FilterOperator::Contains,
            value: Some(serde_json::json!("re")),
        };
        let mut idx = 2;
        let (clause, binds) = build_filter_clause(&schema, &filter, &mut idx).unwrap();
        assert!(clause.contains("ILIKE"));
        assert!(clause.contains("ESCAPE"));
        match &binds[0] {
            FilterBind::Text(s) => assert_eq!(s, "%re%"),
            _ => panic!("expected text bind"),
        }
    }

    #[test]
    fn builder_number_gt_casts_to_numeric_with_typeof_guard() {
        let schema = schema_fixture();
        let filter = Filter {
            property: "Amount".to_string(),
            operator: FilterOperator::Gt,
            value: Some(serde_json::json!(100)),
        };
        let mut idx = 2;
        let (clause, binds) = build_filter_clause(&schema, &filter, &mut idx).unwrap();
        assert!(clause.contains("jsonb_typeof"));
        assert!(clause.contains("::numeric"));
        assert!(clause.contains(">"));
        assert_eq!(binds.len(), 1);
    }

    #[test]
    fn builder_number_not_equals_coalesces_null_to_true() {
        let schema = schema_fixture();
        let filter = Filter {
            property: "Amount".to_string(),
            operator: FilterOperator::NotEquals,
            value: Some(serde_json::json!(100)),
        };
        let mut idx = 2;
        let (clause, _) = build_filter_clause(&schema, &filter, &mut idx).unwrap();
        assert!(clause.contains("COALESCE"));
        assert!(clause.contains("IS DISTINCT FROM"));
    }

    #[test]
    fn builder_date_uses_timestamptz_cast() {
        let schema = schema_fixture();
        let filter = Filter {
            property: "Due".to_string(),
            operator: FilterOperator::After,
            value: Some(serde_json::json!("2026-05-01T00:00:00Z")),
        };
        let mut idx = 2;
        let (clause, binds) = build_filter_clause(&schema, &filter, &mut idx).unwrap();
        assert!(clause.contains("::timestamptz"));
        assert!(matches!(binds[0], FilterBind::Date(_)));
    }

    #[test]
    fn builder_boolean_equals() {
        let schema = schema_fixture();
        let filter = Filter {
            property: "Paid".to_string(),
            operator: FilterOperator::Equals,
            value: Some(serde_json::json!(true)),
        };
        let mut idx = 2;
        let (clause, binds) = build_filter_clause(&schema, &filter, &mut idx).unwrap();
        assert!(clause.contains("::boolean"));
        assert!(matches!(binds[0], FilterBind::Bool(true)));
    }

    #[test]
    fn builder_multi_select_contains_any_uses_array_operator() {
        let schema = schema_fixture();
        let filter = Filter {
            property: "Tags".to_string(),
            operator: FilterOperator::ContainsAny,
            value: Some(serde_json::json!(["red", "blue"])),
        };
        let mut idx = 2;
        let (clause, binds) = build_filter_clause(&schema, &filter, &mut idx).unwrap();
        assert!(clause.contains("?|"));
        match &binds[0] {
            FilterBind::StringArray(v) => {
                assert_eq!(v, &vec!["red".to_string(), "blue".to_string()]);
            }
            _ => panic!("expected string-array bind"),
        }
    }

    #[test]
    fn builder_multi_select_contains_all_uses_ampersand() {
        let schema = schema_fixture();
        let filter = Filter {
            property: "Tags".to_string(),
            operator: FilterOperator::ContainsAll,
            value: Some(serde_json::json!(["red"])),
        };
        let mut idx = 2;
        let (clause, _) = build_filter_clause(&schema, &filter, &mut idx).unwrap();
        assert!(clause.contains("?&"));
    }

    #[test]
    fn builder_is_empty_works_on_any_type() {
        let schema = schema_fixture();
        for property_name in ["Title", "Amount", "Paid", "Tags"] {
            let filter = Filter {
                property: property_name.to_string(),
                operator: FilterOperator::IsEmpty,
                value: None,
            };
            let mut idx = 2;
            let (clause, binds) = build_filter_clause(&schema, &filter, &mut idx).unwrap();
            assert!(binds.is_empty());
            assert!(clause.contains("IS NULL"));
        }
    }

    #[test]
    fn builder_is_not_empty_is_negation_of_is_empty() {
        let schema = schema_fixture();
        let filter = Filter {
            property: "Title".to_string(),
            operator: FilterOperator::IsNotEmpty,
            value: None,
        };
        let mut idx = 2;
        let (clause, _) = build_filter_clause(&schema, &filter, &mut idx).unwrap();
        assert!(clause.starts_with("NOT "));
    }

    #[test]
    fn builder_rejects_unknown_property() {
        let schema = schema_fixture();
        let filter = Filter {
            property: "Ghost".to_string(),
            operator: FilterOperator::Equals,
            value: Some(serde_json::json!("x")),
        };
        let mut idx = 2;
        let err = build_filter_clause(&schema, &filter, &mut idx).unwrap_err();
        assert!(matches!(err, AppError::ValidationError(_)));
    }

    #[test]
    fn builder_sort_casts_per_property_type() {
        let schema = schema_fixture();
        let config = ViewConfig {
            view_type: devotion_shared::models::view::ViewType::Table,
            filters: vec![],
            sorts: vec![
                Sort {
                    property: "Amount".to_string(),
                    direction: SortDirection::Desc,
                },
                Sort {
                    property: "Due".to_string(),
                    direction: SortDirection::Asc,
                },
            ],
            group_by: None,
        };
        let order = build_order_clause(&schema, &config);
        assert!(order.contains("::numeric END DESC"));
        assert!(order.contains("::timestamptz END ASC"));
        // Typeof guard wrapping is present.
        assert!(order.contains("jsonb_typeof("));
        // Tie-breakers always appended
        assert!(order.ends_with("sort_order ASC, created_at ASC"));
    }

    #[test]
    fn builder_groupby_prepends_asc_nulls_last() {
        let schema = schema_fixture();
        let config = ViewConfig {
            view_type: devotion_shared::models::view::ViewType::Table,
            filters: vec![],
            sorts: vec![],
            group_by: Some("Status".to_string()),
        };
        let order = build_order_clause(&schema, &config);
        // Group-by is the FIRST key
        assert!(order.starts_with("ORDER BY (properties->'values'->>'Status') ASC NULLS LAST"));
    }

    #[test]
    fn builder_unknown_sort_property_silently_skipped() {
        // Service layer catches this, but defense-in-depth: the
        // builder shouldn't panic if a stale filter slips through.
        let schema = schema_fixture();
        let config = ViewConfig {
            view_type: devotion_shared::models::view::ViewType::Table,
            filters: vec![],
            sorts: vec![Sort {
                property: "Ghost".to_string(),
                direction: SortDirection::Asc,
            }],
            group_by: None,
        };
        let order = build_order_clause(&schema, &config);
        // Only tie-breakers remain.
        assert_eq!(order, "ORDER BY sort_order ASC, created_at ASC");
    }
}
