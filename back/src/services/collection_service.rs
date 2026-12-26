use crate::db::blocks::{self, BlockRow};
use crate::error::{AppError, Refusal};
use crate::services::history_service;
use crate::services::permission_service::{self, PermissionGraph};
use crate::services::protected_value;
use crate::services::{block_service, compute_service};
use devotion_shared::models::block::BlockType;
use devotion_shared::models::property::{
    Aggregate, BehavioralTag, Decorator, Property, PropertyType, RollupConfig, SelectOption,
    SemanticTag,
};
use sqlx::PgPool;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use uuid::Uuid;

const MAX_PROPERTY_NAME_LEN: usize = 128;
/// Maximum number of properties (columns) allowed in a single collection
/// schema. Loose cap that prevents runaway growth and Postgres TOAST
/// pressure on the `properties` JSONB row. Matches Notion's practical
/// per-database property cap.
const MAX_SCHEMA_COLUMNS: usize = 100;
/// Story 2.5 — Maximum number of options per Select property. A Select
/// that would benefit from more belongs in a Relation table.
const MAX_SELECT_OPTIONS: usize = 50;
/// Story 2.5 — Maximum option-name length in chars.
const MAX_OPTION_NAME_LEN: usize = 60;

/// Create a new top-level `collection` block (aka database).
///
/// The collection's initial schema contains a single `Title` (Text) property
/// defined in `BlockType::Collection::default_properties()`.
///
/// Story 4.2 — when both `created_by` and `permission_graph` are
/// `Some`, the collection's creator is recorded as `owner` in the
/// permission graph (auto-owner-on-create hook). When either is
/// `None`, the collection is created with no tuple — same posture
/// as Stories 1.x-3.x.
///
/// `databases/nest-in-pages` — `parent_id`, when `Some`, nests the new
/// collection under that page: the row is created with the parent
/// already set (not created-then-moved), so permission inheritance is
/// acquired for free by `set_owner_on_create` below (contract point 3).
/// The parent must refer to an alive `page` block; anything else
/// (missing, trashed, or a non-page type) is `NotFound`, which keeps the
/// wire shape uniform with the 404-on-deny posture.
///
/// This is a **type check, not an authorization check**: no `can_access`
/// runs on `parent_id`, so a caller who knows another user's page id can
/// still graft a database under it. That is the REST surface's standing
/// read-authorization gap (#20 in `docs/permission-gaps.md`, `access`
/// epic), not something this function closes — do not read the 404 here
/// as a permission guarantee.
///
/// `None` keeps the pre-ticket behavior: a root-level database.
pub async fn create_database(
    pool: &PgPool,
    created_by: Uuid,
    permission_graph: &PermissionGraph,
    parent_id: Option<Uuid>,
) -> Result<BlockRow, AppError> {
    if let Some(pid) = parent_id {
        let parent = blocks::get_block(pool, pid).await?;
        if parent.block_type != BlockType::Page {
            return Err(AppError::NotFound(format!("Block {pid} not found")));
        }
    }
    let properties = BlockType::Collection.default_properties();
    let block = blocks::create_block(pool, "collection", parent_id, properties).await?;
    if let Err(e) = permission_service::set_owner_on_create(
        pool,
        permission_graph,
        block.id,
        block.parent_id,
        created_by,
    )
    .await
    {
        tracing::error!(
            "permission_service::set_owner_on_create failed for collection {} \
             (collection created without owner tuple — recoverable): {e:?}",
            block.id
        );
    }
    Ok(block)
}

/// intelligence/work-in-my-space — `create_database` under a chosen id,
/// idempotent for the same author and parent (a task resumed after a
/// restart creates its database once). Returns the database and whether
/// this call created it. An id taken by anything else is the same 404
/// as a missing parent. The caller has checked it may write under
/// `parent_id`.
pub async fn create_database_as(
    pool: &PgPool,
    ident: blocks::NewBlockIdentity,
    permission_graph: &PermissionGraph,
    parent_id: Option<Uuid>,
) -> Result<(BlockRow, bool), AppError> {
    let created_by = ident
        .created_by
        .ok_or_else(|| AppError::internal("create_database_as without author", "caller bug"))?;
    let replayed = |existing: BlockRow| {
        let same = existing.alive
            && existing.block_type == BlockType::Collection
            && existing.parent_id == parent_id
            && existing.created_by == Some(created_by);
        if same {
            Ok((existing, false))
        } else {
            Err(block_service::replay_refused())
        }
    };
    if let Some(id) = ident.id
        && let Some(existing) = blocks::block_by_id_any_state(pool, id).await?
    {
        return replayed(existing);
    }
    if let Some(pid) = parent_id {
        let parent = blocks::get_block(pool, pid).await?;
        if parent.block_type != BlockType::Page {
            return Err(AppError::NotFound(format!("Block {pid} not found")));
        }
    }
    let mut tx = pool.begin().await?;
    let inserted = blocks::create_block_as_in_tx(
        &mut tx,
        ident,
        "collection",
        parent_id,
        BlockType::Collection.default_properties(),
    )
    .await?;
    let Some(block) = inserted else {
        drop(tx);
        let id = ident
            .id
            .ok_or_else(|| AppError::internal("insert returned no row", "no id"))?;
        return match blocks::block_by_id_any_state(pool, id).await? {
            Some(existing) => replayed(existing),
            None => Err(block_service::replay_refused()),
        };
    };
    tx.commit().await?;
    if let Err(e) = permission_service::set_owner_on_create(
        pool,
        permission_graph,
        block.id,
        block.parent_id,
        created_by,
    )
    .await
    {
        tracing::error!(
            "permission_service::set_owner_on_create failed for collection {} \
             (collection created without owner tuple — recoverable): {e:?}",
            block.id
        );
    }
    Ok((block, true))
}

/// Append a property to a collection's schema.
///
/// Contract:
/// - `collection_id` must refer to an alive block with `type = "collection"`,
///   otherwise returns `NotFound` (aligned with Gap #13 — no 403 leaks).
/// - `name` is trimmed; empty/whitespace, > 128 chars, or containing NUL
///   bytes / ASCII control characters → `ValidationError`.
/// - `property_type` is parsed through `PropertyType::from_str`; unknown
///   types → `ValidationError`. Disabled types (Formula, Rollup, ApiEmbed)
///   are rejected at this layer even though the schema would accept them.
/// - Duplicate names are rejected case-insensitively (Unicode-aware via
///   `to_lowercase()` to match the frontend's `String.prototype.toLowerCase`).
/// - Schemas are capped at `MAX_SCHEMA_COLUMNS` columns.
/// - Tag arrays (semantic / decorators / behavioral) are already parsed into
///   typed enums at the API boundary (`api::rest::collections::parse_tag_array`);
///   duplicates inside each array are collapsed via `normalize_tags`
///   preserving order-of-first-occurrence.
///
/// Concurrency: the entire read + validate + write sequence runs inside a
/// single Postgres transaction with `SELECT ... FOR UPDATE` on the target
/// row (see `db::blocks::with_schema_locked`). Two concurrent
/// `add_property` calls on the same collection serialize naturally — the
/// second blocks until the first commits, then runs its validation against
/// the post-update schema.
#[allow(clippy::too_many_arguments)]
// 2.2 tags + 2.5 options + 2.10 target_collection_id grew the signature; refactor into AddPropertyInput would be churn
#[allow(dead_code)] // the HTTP route calls `add_property_as`; tests and internal callers use this
pub async fn add_property(
    pool: &PgPool,
    collection_id: Uuid,
    name: &str,
    property_type: &str,
    semantic_tags: Vec<SemanticTag>,
    decorators: Vec<Decorator>,
    behavioral_tags: Vec<BehavioralTag>,
    options: Vec<SelectOption>,
    target_collection_id: Option<Uuid>,
    formula: Option<String>,
    rollup: Option<RollupConfig>,
) -> Result<BlockRow, AppError> {
    add_property_as(
        pool,
        collection_id,
        name,
        property_type,
        semantic_tags,
        decorators,
        behavioral_tags,
        options,
        target_collection_id,
        formula,
        rollup,
        true,
    )
    .await
}

/// `add_property` on behalf of a caller who may not be able to read the
/// Relation target. `target_readable = false` fails exactly where, and
/// exactly how, a non-existent target fails — so a reader cannot use
/// this endpoint to learn that a database they cannot see exists
/// (access/hide-inaccessible-objects).
#[allow(clippy::too_many_arguments)]
pub async fn add_property_as(
    pool: &PgPool,
    collection_id: Uuid,
    name: &str,
    property_type: &str,
    semantic_tags: Vec<SemanticTag>,
    decorators: Vec<Decorator>,
    behavioral_tags: Vec<BehavioralTag>,
    options: Vec<SelectOption>,
    target_collection_id: Option<Uuid>,
    formula: Option<String>,
    rollup: Option<RollupConfig>,
    target_readable: bool,
) -> Result<BlockRow, AppError> {
    // Parse and validate the new property definition BEFORE opening the
    // transaction — invalid input never needs to lock anything. Story 2.10:
    // target-existence verification happens INSIDE the schema lock below,
    // because a concurrent target deletion between this validation and the
    // schema write would otherwise sneak past.
    let new_property = validate_new_property(
        name,
        property_type,
        semantic_tags,
        decorators,
        behavioral_tags,
        options,
        target_collection_id,
        formula,
        rollup,
    )?;

    // compute-columns: a rollup's source must exist and link back here.
    // Lock-free read, same TOCTOU posture as the Relation target below —
    // a later drift renders as an error cell, never a wrong number.
    let mut new_property = new_property;
    // intelligence/answer-questions — an obvious column (a date, an
    // amount, a place) is tagged for cross-database search when its
    // creator set no tag (`semantic_index_service::auto_tags`).
    if new_property.semantic_tags.is_empty() {
        new_property.semantic_tags =
            crate::services::semantic_index_service::auto_tags(&new_property);
    }
    if let Some(cfg) = new_property.rollup.take() {
        new_property.rollup =
            Some(compute_service::validate_rollup(pool, collection_id, cfg).await?);
    }

    // Story 2.10: verify the Relation target exists (and is an alive
    // collection) BEFORE acquiring the schema lock on the parent. This is
    // a separate lock-free read; a concurrent deletion of the target
    // between this read and the schema commit is a tiny TOCTOU but not
    // user-visible — the resulting Relation cells render as "Unresolved"
    // chips (AC4.2). Closing it would require locking the target row too,
    // which serialises every Relation creation against every target write.
    if let Some(target_id) = target_collection_id {
        verify_relation_target(pool, target_id, target_readable).await?;
    }

    blocks::with_schema_locked(pool, collection_id, move |current_schema| {
        let mut schema: Vec<Property> = serde_json::from_value(current_schema)
            .map_err(|e| AppError::internal("Collection schema is malformed", e))?;

        if schema.len() >= MAX_SCHEMA_COLUMNS {
            return Err(AppError::refused(
                "VALIDATION_ERROR_TOO_MANY_COLUMNS",
                format!("Schema is at the maximum of {MAX_SCHEMA_COLUMNS} columns"),
            )
            .with("max", MAX_SCHEMA_COLUMNS));
        }

        // Unicode-aware case-insensitive duplicate check. Aligns with the
        // frontend's `toLowerCase()` so accented names like "Título" /
        // "título" are detected as duplicates on both sides.
        let new_lower = new_property.name.to_lowercase();
        if schema.iter().any(|p| p.name.to_lowercase() == new_lower) {
            return Err(AppError::refused(
                "VALIDATION_ERROR_PROPERTY_NAME_TAKEN",
                "Property name already exists",
            ));
        }

        // compute-columns: references are checked against the schema
        // read under the lock, so a concurrent column change cannot
        // slip a dangling or circular reference in.
        let mut new_property = new_property;
        if let Some(src) = new_property.formula.take() {
            new_property.formula = Some(compute_service::validate_formula(
                &schema,
                &new_property.name,
                &src,
            )?);
        }

        schema.push(new_property);
        serde_json::to_value(&schema)
            .map_err(|e| AppError::internal("Failed to serialize collection schema", e))
    })
    .await
}

/// Replace the tag arrays on an existing property in a collection's schema.
///
/// Contract:
/// - `collection_id` must refer to an alive `collection` block; otherwise
///   returns `NotFound` (handled inside `with_schema_locked`).
/// - `property_name` is resolved case-insensitively (Unicode-aware) against
///   the existing schema. Missing target → `NotFound`.
/// - The tag arrays are already typed enums — the REST layer has already
///   rejected unknown values. Duplicates inside each incoming array are
///   collapsed deterministically (`normalize_tags`, first-occurrence order).
/// - `name` and `property_type` are **never** mutated by this function.
///   Callers that want to rename or retype a property need a different
///   endpoint (scoped out of Story 2.2).
/// - The entire read-validate-write runs inside the same locked transaction
///   as `add_property`, so concurrent updates serialize cleanly.
pub async fn update_property_tags(
    pool: &PgPool,
    collection_id: Uuid,
    property_name: &str,
    semantic_tags: Vec<SemanticTag>,
    decorators: Vec<Decorator>,
    behavioral_tags: Vec<BehavioralTag>,
) -> Result<BlockRow, AppError> {
    let owned_name = property_name.to_string();
    let normalized_semantic = normalize_tags(semantic_tags);
    let normalized_decorators = normalize_tags(decorators);
    let normalized_behavioral = normalize_tags(behavioral_tags);

    blocks::with_schema_locked(pool, collection_id, move |current_schema| {
        let mut schema: Vec<Property> = serde_json::from_value(current_schema)
            .map_err(|e| AppError::internal("Collection schema is malformed", e))?;

        let target_lower = owned_name.to_lowercase();
        let target_index = schema
            .iter()
            .position(|p| p.name.to_lowercase() == target_lower)
            .ok_or_else(|| {
                AppError::NotFound(format!(
                    "Property '{owned_name}' not found in collection {collection_id}"
                ))
            })?;

        // Replace only the tag fields. `name` and `property_type` are
        // preserved verbatim (AC4 hard invariant).
        let entry = &mut schema[target_index];
        entry.semantic_tags = normalized_semantic;
        entry.decorators = normalized_decorators;
        entry.behavioral_tags = normalized_behavioral;

        serde_json::to_value(&schema)
            .map_err(|e| AppError::internal("Failed to serialize collection schema", e))
    })
    .await
}

/// `databases/compute-columns` — change what a column calculates.
///
/// - `formula`: new expression of a Formula column (other types →
///   `ValidationError`). Checked against the locked schema: syntax,
///   references to existing columns, no self or circular reference.
/// - `rollup`: new definition of a Rollup column (other types →
///   `ValidationError`). The caller has checked it may read the source.
/// - `total`: `Some(None)` removes the footer total, `Some(Some(f))`
///   sets it; any column type may carry one.
///
/// Name and type are never touched (rename / retype stay out of scope).
pub async fn update_property_calculation(
    pool: &PgPool,
    collection_id: Uuid,
    property_name: &str,
    formula: Option<String>,
    rollup: Option<RollupConfig>,
    total: Option<Option<Aggregate>>,
) -> Result<BlockRow, AppError> {
    let rollup = match rollup {
        Some(cfg) => Some(compute_service::validate_rollup(pool, collection_id, cfg).await?),
        None => None,
    };
    let owned_name = property_name.to_string();
    blocks::with_schema_locked(pool, collection_id, move |current_schema| {
        let mut schema: Vec<Property> = serde_json::from_value(current_schema)
            .map_err(|e| AppError::internal("Collection schema is malformed", e))?;
        let target_lower = owned_name.to_lowercase();
        let idx = schema
            .iter()
            .position(|p| p.name.to_lowercase() == target_lower)
            .ok_or_else(|| {
                AppError::NotFound(format!(
                    "Property '{owned_name}' not found in collection {collection_id}"
                ))
            })?;
        let property_type = schema[idx].property_type;
        if let Some(src) = formula {
            if property_type != PropertyType::Formula {
                return Err(AppError::ValidationError(
                    "formula is only valid for property type 'formula'".to_string(),
                ));
            }
            let own = schema[idx].name.clone();
            schema[idx].formula = Some(compute_service::validate_formula(&schema, &own, &src)?);
        }
        if let Some(cfg) = rollup {
            if property_type != PropertyType::Rollup {
                return Err(AppError::ValidationError(
                    "rollup is only valid for property type 'rollup'".to_string(),
                ));
            }
            schema[idx].rollup = Some(cfg);
        }
        if let Some(total) = total {
            schema[idx].total = total;
        }
        serde_json::to_value(&schema)
            .map_err(|e| AppError::internal("Failed to serialize collection schema", e))
    })
    .await
}

/// Story 2.5 — Replace the `options` list on a Select property.
///
/// Contract:
/// - Target property must exist and be of type `Select`. Other types →
///   `ValidationError`.
/// - Each option is validated: name trimmed non-empty, ≤
///   `MAX_OPTION_NAME_LEN` chars, unique case-insensitively within the
///   new list, ids unique. Errors accumulate.
/// - Total options capped at `MAX_SELECT_OPTIONS`.
/// - Rename cascade: any option whose `id` stays the same but whose
///   `name` changed triggers a bulk UPDATE on every entry in the
///   collection that still stores the old name as its Select value, and
///   on every stored version of its entries (a rename is a relabel, so
///   history shows the new name too). The cascade runs inside the same
///   transaction as the schema update so schema, values and history
///   stay consistent.
/// - Legacy cells referencing removed options are NOT rewritten — they
///   become orphan (neutral chip + "(orphan: X)" column in Kanban). AC12.
pub async fn update_property_options(
    pool: &PgPool,
    collection_id: Uuid,
    property_name: &str,
    new_options: Vec<SelectOption>,
) -> Result<BlockRow, AppError> {
    let mut tx = pool.begin().await?;

    // Lock the parent collection for the full read-validate-write span.
    // The type-check + lock co-location is the CLAUDE.md §Layering
    // exception; `lock_block_in_tx` (Story 2.4 explicit-tx primitive)
    // encapsulates it so we don't open-code the `SELECT FOR UPDATE`.
    let row = blocks::lock_block_in_tx(&mut tx, collection_id, BlockType::Collection).await?;

    let schema_value = row
        .properties
        .get("schema")
        .cloned()
        .unwrap_or_else(|| serde_json::Value::Array(Vec::new()));
    let mut schema: Vec<Property> = serde_json::from_value(schema_value)
        .map_err(|e| AppError::internal("Collection schema is malformed", e))?;

    // Locate target property (case-insensitive Unicode compare).
    let target_lower = property_name.to_lowercase();
    let target_index = schema
        .iter()
        .position(|p| p.name.to_lowercase() == target_lower)
        .ok_or_else(|| {
            AppError::NotFound(format!(
                "Property '{property_name}' not found in collection {collection_id}"
            ))
        })?;

    if schema[target_index].property_type != PropertyType::Select {
        return Err(AppError::ValidationError(format!(
            "Property '{property_name}' is not of type 'select' (got '{:?}')",
            schema[target_index].property_type
        )));
    }

    // Validate the incoming options list. Accumulate every issue.
    let validated = validate_option_list(&new_options)?;

    // Compute rename cascade: old options whose id still exists in the
    // new list but with a different name. Pre-existing removed options
    // are not rewritten (AC12 orphan path).
    let old_options = schema[target_index].options.clone();
    let canonical_name = schema[target_index].name.clone();
    let mut renames: Vec<(String, String)> = Vec::new();
    for old_opt in &old_options {
        if let Some(new_opt) = validated.iter().find(|o| o.id == old_opt.id)
            && old_opt.name != new_opt.name
        {
            renames.push((old_opt.name.clone(), new_opt.name.clone()));
        }
    }

    // Reject rename targets that collide with another option's name.
    // Without this, renaming option A from "Open" to "Done" when option B
    // already exists with name "Done" would silently merge two distinct
    // option histories — every entry tagged "Open" gets rewritten to
    // "Done" and binds to option B on read, losing the A/B distinction.
    let new_names_lower: HashMap<Uuid, String> = validated
        .iter()
        .map(|o| (o.id, o.name.to_lowercase()))
        .collect();
    for (idx, (old_name, new_name)) in renames.iter().enumerate() {
        // Find the option being renamed (its id is in `validated`).
        let renaming_id = validated
            .iter()
            .find(|o| &o.name == new_name)
            .map(|o| o.id)
            .expect("renamed option present in validated list");
        let new_lower = new_name.to_lowercase();
        // Conflict if any OTHER option's new name lowercases the same.
        let conflicts_with_peer = new_names_lower
            .iter()
            .any(|(id, lower)| *id != renaming_id && lower == &new_lower);
        if conflicts_with_peer {
            return Err(AppError::refused(
                "VALIDATION_ERROR_OPTION_NAME_TAKEN",
                format!(
                    "Option rename collision (#{}): renaming '{old_name}' to '{new_name}' \
                     would conflict with another option of the same name",
                    idx + 1
                ),
            )
            .with("name", new_name.to_string()));
        }
    }

    // Write the new options into the schema.
    schema[target_index].options = validated;

    let new_schema_value = serde_json::to_value(&schema)
        .map_err(|e| AppError::internal("Failed to serialize collection schema", e))?;

    // Persist the schema update inside the same tx.
    sqlx::query(
        r#"
        UPDATE blocks
        SET properties = jsonb_set(properties, '{schema}', $2, true),
            version = version + 1
        WHERE id = $1 AND alive = true
        "#,
    )
    .bind(collection_id)
    .bind(&new_schema_value)
    .execute(&mut *tx)
    .await?;

    // Rename cascade — same tx so atomic with the schema write. One
    // statement over an old → new map: a chained or swapped rename
    // (A→B with B→C, or A↔B) must not rename an entry twice.
    if !renames.is_empty() {
        let map: serde_json::Map<String, serde_json::Value> = renames
            .into_iter()
            .map(|(old_name, new_name)| (old_name, serde_json::Value::String(new_name)))
            .collect();
        let map = serde_json::Value::Object(map);
        sqlx::query(
            r#"
            UPDATE blocks
            SET properties = jsonb_set(properties, ARRAY['values', $2], $3 -> (properties -> 'values' ->> $2), false),
                version = version + 1
            WHERE parent_id = $1
              AND type = 'page'
              AND alive = true
              AND jsonb_typeof(properties -> 'values' -> $2) = 'string'
              AND $3 ? (properties -> 'values' ->> $2)
            "#,
        )
        .bind(collection_id)
        .bind(&canonical_name)
        .bind(&map)
        .execute(&mut *tx)
        .await?;
        // editor/restore-page-history — the entries' past versions follow
        // the rename, or restoring one would send a name that no longer
        // exists and be refused.
        history_service::rename_option_in_tx(&mut tx, collection_id, &canonical_name, &map).await?;
    }

    // Return the updated collection block.
    let updated = sqlx::query_as::<_, BlockRow>(
        r#"
        SELECT * FROM blocks
        WHERE id = $1 AND alive = true
        "#,
    )
    .bind(collection_id)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(updated)
}

/// Delete a column from a collection (polish-columns).
///
/// Contract:
/// - `property_name` resolves case-insensitively; missing → `NotFound`.
/// - The first column (the entry title) cannot be deleted →
///   `ValidationError`.
/// - In one transaction, under the collection's row lock: the column
///   leaves the schema; its values leave every entry (trashed ones too)
///   and every stored version of them, so the values are gone for good
///   and a new column of the same name starts empty; every view and
///   linked view of the database (trashed ones too) forgets it in its
///   filters, sorts, group-by, hidden columns and hidden Kanban columns.
/// - A formula of this database, or a rollup elsewhere, that read the
///   column is left alone: it shows an error cell, like any other
///   reference that drifted (`compute_service` posture). Dashboard
///   widgets and action steps that name it drift the same way.
pub async fn delete_property(
    pool: &PgPool,
    collection_id: Uuid,
    property_name: &str,
) -> Result<BlockRow, AppError> {
    let mut tx = pool.begin().await?;
    let row = blocks::lock_block_in_tx(&mut tx, collection_id, BlockType::Collection).await?;
    let mut schema = parse_schema(&row.properties)?;

    let target_lower = property_name.to_lowercase();
    let idx = schema
        .iter()
        .position(|p| p.name.to_lowercase() == target_lower)
        .ok_or_else(|| {
            AppError::NotFound(format!(
                "Property '{property_name}' not found in collection {collection_id}"
            ))
        })?;
    if idx == 0 {
        return Err(AppError::refused(
            "VALIDATION_ERROR_TITLE_COLUMN_UNDELETABLE",
            "The title column cannot be deleted",
        ));
    }
    let removed = schema.remove(idx);

    let new_schema = serde_json::to_value(&schema)
        .map_err(|e| AppError::internal("Failed to serialize collection schema", e))?;
    // Lock order of the semantic index (migration 016): collection row,
    // then entries. The schema write reindexes the collection first.
    blocks::set_schema_in_tx(&mut tx, collection_id, &new_schema).await?;
    blocks::remove_value_key_of_children_in_tx(&mut tx, collection_id, &removed.name).await?;
    history_service::remove_column_in_tx(&mut tx, collection_id, &removed.name).await?;
    crate::services::view_service::forget_property_in_tx(&mut tx, collection_id, &removed).await?;

    tx.commit().await?;
    blocks::get_block(pool, collection_id).await
}

/// Validate an incoming Select option list. Pure logic; no DB access.
///
/// Checks:
/// - Total count ≤ MAX_SELECT_OPTIONS.
/// - Each name trimmed non-empty, ≤ MAX_OPTION_NAME_LEN chars, no NUL
///   bytes or ASCII control chars (except tab/newline like
///   `validate_new_property`).
/// - Names unique case-insensitively.
/// - Ids unique.
///
/// Returns the trimmed, normalized option list on success; accumulated
/// error string on failure.
fn validate_option_list(new_options: &[SelectOption]) -> Result<Vec<SelectOption>, AppError> {
    if new_options.len() > MAX_SELECT_OPTIONS {
        return Err(AppError::refused(
            "VALIDATION_ERROR_TOO_MANY_OPTIONS",
            format!("Too many options (max {MAX_SELECT_OPTIONS})"),
        )
        .with("max", MAX_SELECT_OPTIONS));
    }

    let mut errors: Vec<String> = Vec::new();
    let mut seen_names: HashSet<String> = HashSet::with_capacity(new_options.len());
    let mut seen_ids: HashSet<Uuid> = HashSet::with_capacity(new_options.len());
    let mut out: Vec<SelectOption> = Vec::with_capacity(new_options.len());

    for (idx, opt) in new_options.iter().enumerate() {
        let trimmed = opt.name.trim();
        if trimmed.is_empty() {
            errors.push(format!("Option #{}: name cannot be empty", idx + 1));
            continue;
        }
        if trimmed.chars().count() > MAX_OPTION_NAME_LEN {
            errors.push(format!(
                "Option #{}: name exceeds {MAX_OPTION_NAME_LEN} characters",
                idx + 1
            ));
            continue;
        }
        if trimmed
            .bytes()
            .any(|b| b == 0 || (b < 0x20 && b != b'\t' && b != b'\n'))
        {
            errors.push(format!(
                "Option #{}: name contains invalid control characters",
                idx + 1
            ));
            continue;
        }
        let lower = trimmed.to_lowercase();
        if !seen_names.insert(lower) {
            errors.push(format!("Option #{}: duplicate name '{trimmed}'", idx + 1));
            continue;
        }
        if !seen_ids.insert(opt.id) {
            errors.push(format!("Option #{}: duplicate id '{}'", idx + 1, opt.id));
            continue;
        }

        out.push(SelectOption {
            id: opt.id,
            name: trimmed.to_string(),
            color: opt.color,
        });
    }

    if errors.is_empty() {
        Ok(out)
    } else {
        Err(AppError::ValidationError(errors.join("; ")))
    }
}

/// Create a database entry (a `page`-typed block whose parent is a
/// collection). Story 2.3.
///
/// Contract:
/// - `collection_id` must refer to an alive `collection` block; otherwise
///   returns `NotFound` (aligned with Gap #13 — no 403 leaks).
/// - `raw_values` keys are matched case-insensitively against the
///   collection's schema; unknown keys → `ValidationError` with the
///   offending name. The literal key `"title"` (any casing) is rejected
///   because the title lives on `properties.title`, never in `values`
///   (see CLAUDE.md §Layering rule and the Story 2.3 §Data Model note on
///   Title-as-first-class). Values are type-checked via
///   `PropertyType::validate_value` — errors across multiple cells are
///   accumulated so the frontend gets one response with every bad field.
/// - `title` is trimmed; `None` / empty / whitespace-only collapses to
///   `""` (matches `BlockType::Page::default_properties()`).
/// - The `values` key is omitted from the persisted JSONB when the
///   canonical map ends up empty — bit-identical to a regular page with
///   no custom values, so downstream consumers that don't know about
///   entries (e.g. `blockTitle`) keep working.
pub async fn create_entry(
    pool: &PgPool,
    collection_id: Uuid,
    title: Option<String>,
    raw_values: serde_json::Map<String, serde_json::Value>,
    permission_graph: &crate::services::permission_service::PermissionGraph,
) -> Result<BlockRow, AppError> {
    create_entry_with(
        pool,
        collection_id,
        title,
        raw_values,
        serde_json::Map::new(),
        permission_graph,
    )
    .await
}

/// `create_entry` from a view (databases/embed-linked-views): the new
/// entry is prefilled with what `filters` impose without ambiguity
/// (`view_service::prefill_from_filters`). What the caller sends wins,
/// key by key; a non-blank title wins over a prefilled one. Validation
/// then runs on the merged values as for any entry.
pub async fn create_entry_in_view(
    pool: &PgPool,
    collection_id: Uuid,
    title: Option<String>,
    raw_values: serde_json::Map<String, serde_json::Value>,
    filters: &[devotion_shared::models::view::Filter],
    ident: blocks::NewBlockIdentity,
    permission_graph: &crate::services::permission_service::PermissionGraph,
) -> Result<(BlockRow, bool), AppError> {
    let collection = blocks::get_block(pool, collection_id).await?;
    if collection.block_type != BlockType::Collection {
        return Err(AppError::NotFound(format!(
            "Collection {collection_id} not found"
        )));
    }
    let schema = parse_schema(&collection.properties)?;
    let (prefilled_title, prefilled) =
        crate::services::view_service::prefill_from_filters(&schema, filters);
    let title = match title {
        Some(t) if !t.trim().is_empty() => Some(t),
        other => prefilled_title.or(other),
    };
    let explicit: HashSet<String> = raw_values.keys().map(|k| k.to_lowercase()).collect();
    let mut merged: serde_json::Map<String, serde_json::Value> = prefilled
        .into_iter()
        .filter(|(k, _)| !explicit.contains(&k.to_lowercase()))
        .collect();
    merged.extend(raw_values);
    create_entry_as(
        pool,
        collection_id,
        title,
        merged,
        serde_json::Map::new(),
        ident,
        permission_graph,
    )
    .await
}

/// `create_entry` plus service-owned top-level properties written in the
/// same insert (calendar-server/serve-carddav: the `dav` object holding
/// the resource name a contacts app chose). Written atomically so a
/// crash cannot leave an entry the app will never find again. `extra`
/// may not carry `title` or `values`: those go through the checks above.
pub async fn create_entry_with(
    pool: &PgPool,
    collection_id: Uuid,
    title: Option<String>,
    raw_values: serde_json::Map<String, serde_json::Value>,
    extra: serde_json::Map<String, serde_json::Value>,
    permission_graph: &crate::services::permission_service::PermissionGraph,
) -> Result<BlockRow, AppError> {
    let ident = blocks::NewBlockIdentity::default();
    create_entry_as(
        pool,
        collection_id,
        title,
        raw_values,
        extra,
        ident,
        permission_graph,
    )
    .await
    .map(|(row, _)| row)
}

/// platform/work-offline — when `ident.id` is already taken: the entry
/// of that replayed create, or the 404 of `resolve_replayed_create`.
/// `None` when the id is free (or none was given). Callers run it before
/// anything a replay no longer needs (the view it was created from may
/// be gone since).
pub async fn find_replayed_entry(
    pool: &PgPool,
    collection_id: Uuid,
    ident: blocks::NewBlockIdentity,
) -> Result<Option<BlockRow>, AppError> {
    let Some(id) = ident.id else { return Ok(None) };
    match blocks::block_by_id_any_state(pool, id).await? {
        Some(existing) => {
            block_service::resolve_replayed_create(existing, Some(collection_id), ident).map(Some)
        }
        None => Ok(None),
    }
}

/// `create_entry_with` under a given identity (platform/work-offline):
/// `ident.created_by` is recorded as the entry's author, and a
/// client-chosen `ident.id` makes the create idempotent. Returns the
/// entry and whether this call created it (`false`: the same author
/// already created this id under this collection, and that entry is
/// returned untouched). An id taken by anything else is the same 404 as
/// an unreadable collection (`block_service::resolve_replayed_create`).
pub async fn create_entry_as(
    pool: &PgPool,
    collection_id: Uuid,
    title: Option<String>,
    raw_values: serde_json::Map<String, serde_json::Value>,
    extra: serde_json::Map<String, serde_json::Value>,
    ident: blocks::NewBlockIdentity,
    permission_graph: &crate::services::permission_service::PermissionGraph,
) -> Result<(BlockRow, bool), AppError> {
    // A replay answers before validation: the values it carried may no
    // longer validate (a column deleted since), the entry exists anyway.
    if let Some(existing) = find_replayed_entry(pool, collection_id, ident).await? {
        return Ok((existing, false));
    }
    if extra.contains_key("title") || extra.contains_key("values") {
        return Err(AppError::internal(
            "create_entry_with: extra properties overlap title/values",
            "caller bug",
        ));
    }
    let collection = blocks::get_block(pool, collection_id).await?;
    if collection.block_type != BlockType::Collection {
        return Err(AppError::NotFound(format!(
            "Collection {collection_id} not found"
        )));
    }
    let schema: Vec<Property> = parse_schema(&collection.properties)?;

    let canonical = validate_and_canonicalize_values(&schema, raw_values)?;
    // Create path: drop Null values — they mean "don't persist" here.
    // The update path (below) interprets them as delete-in-merge.
    let canonical: serde_json::Map<String, serde_json::Value> = canonical
        .into_iter()
        .filter(|(_, v)| !v.is_null())
        .collect();

    let title_canonical = normalize_title(title);

    let mut properties = extra;
    properties.insert(
        "title".to_string(),
        serde_json::Value::String(title_canonical),
    );
    if !canonical.is_empty() {
        properties.insert("values".to_string(), serde_json::Value::Object(canonical));
    }

    // access/enforce-encryption-tiers — a column raised to protected
    // since the validation above must not receive a clear value: re-read
    // the schema under a share lock (the raise locks the collection row
    // for update), in the insert's own transaction.
    let mut tx = pool.begin().await?;
    let locked_schema =
        parse_schema(&blocks::properties_for_share_in_tx(&mut tx, collection_id).await?)?;
    if let Some(values) = properties.get("values").and_then(|v| v.as_object()) {
        ensure_no_clear_value_in_protected(&locked_schema, values)?;
    }
    let inserted = blocks::create_block_as_in_tx(
        &mut tx,
        ident,
        "page",
        Some(collection_id),
        serde_json::Value::Object(properties),
    )
    .await?;
    let Some(entry) = inserted else {
        // A concurrent replay of the same create won the insert.
        drop(tx);
        return block_service::resolve_lost_insert_race(pool, Some(collection_id), ident)
            .await
            .map(|row| (row, false));
    };
    tx.commit().await?;
    // Story 4.3 — register the entry in the in-memory permission
    // graph so `can_access(user, entry, _)` walks find the parent
    // collection's tuples. No explicit owner tuple needed — entries
    // inherit from the collection by design.
    permission_graph
        .add_block(entry.id, Some(collection_id))
        .await;
    Ok((entry, true))
}

/// Partial update of a database entry's `values` map. Story 2.3.
///
/// Contract:
/// - `entry_id` must refer to an alive `page`-typed block whose parent
///   is an alive `collection`; otherwise `NotFound`. Both directions of
///   the footgun (PATCH-on-collection-id, PATCH-on-regular-page) produce
///   the same 404 so callers cannot infer the distinction.
/// - Keys present in `raw_values` are validated against the parent
///   schema, canonicalized, and merged into the stored `values`.
/// - Keys with a `Null` value are **deleted** from the stored map (the
///   client-side "clear this cell" signal).
/// - After the merge, if the resulting map is empty, the `values` key is
///   removed from JSONB entirely so a freshly-emptied entry serializes
///   identically to a bare `{title}` page — matches Story 2.2's wire
///   discipline.
/// - `title` is NOT touched by this function. The page-level
///   `PATCH /api/blocks/{id}` still handles title edits via the existing
///   `block_service::update_block_properties` path.
pub async fn update_entry_values(
    pool: &PgPool,
    entry_id: Uuid,
    raw_values: serde_json::Map<String, serde_json::Value>,
    author: Uuid,
) -> Result<BlockRow, AppError> {
    update_entry_values_from(pool, entry_id, raw_values, None, false, author)
        .await
        .map(|(row, _)| row)
}

/// platform/work-offline — a server value a write overwrote although
/// it was not the one the writer's edit was made on (another device
/// passed in between). Last writer wins; this is the loser, returned to
/// the writer and kept in the page history.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Superseded {
    pub cell: String,
    pub server_value: serde_json::Value,
}

/// platform/work-offline — two stored values are the same cell value:
/// JSON equality with numbers compared by value (`1` and `1.0` are one
/// number: the client serialises `2.0` as `2`). Object key order never
/// matters.
pub fn same_value(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    use serde_json::Value;
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x == y || x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same_value(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|w| same_value(v, w)))
        }
        _ => a == b,
    }
}

/// Whether the writer's `base` is the server's `current` value. A keyless
/// reader only ever saw an envelope's redacted form, so that form is what
/// its base is compared with.
fn base_matches(base: &serde_json::Value, current: &serde_json::Value) -> bool {
    if protected_value::is_envelope(current)
        && base.get("redacted") == Some(&serde_json::Value::Bool(true))
    {
        return same_value(base, &protected_value::redact(current));
    }
    same_value(base, current)
}

/// The strings of a multi-select value (`null` / absent: none). `None`
/// when the value is not a plain list (an envelope, a stray shape).
fn string_set(v: Option<&serde_json::Value>) -> Option<Vec<String>> {
    match v {
        None | Some(serde_json::Value::Null) => Some(Vec::new()),
        Some(serde_json::Value::Array(items)) => items
            .iter()
            .map(|i| i.as_str().map(str::to_string))
            .collect(),
        _ => None,
    }
}

/// platform/work-offline — a multi-select edited on `base` applies its
/// diff to the server's `current` set: what the writer added is added,
/// what it removed is removed, what someone else added meanwhile stays.
/// `None` when a side is not a plain list (then the cell is a scalar).
fn merge_set_edit(
    base: &serde_json::Value,
    current: Option<&serde_json::Value>,
    new: &serde_json::Value,
) -> Option<serde_json::Value> {
    let base = string_set(Some(base))?;
    let current = string_set(current)?;
    let new = string_set(Some(new))?;
    let removed: HashSet<&String> = base.iter().filter(|b| !new.contains(b)).collect();
    let mut out: Vec<String> = current
        .into_iter()
        .filter(|c| !removed.contains(c))
        .collect();
    for n in new {
        if !base.contains(&n) && !out.contains(&n) {
            out.push(n);
        }
    }
    Some(if out.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::Value::Array(out.into_iter().map(serde_json::Value::String).collect())
    })
}

/// Canonicalise a `base` map's keys like the values' keys, and require
/// each to be a cell the write sets: a base for a cell not written means
/// nothing and is refused rather than ignored.
fn canonical_base(
    schema: &[Property],
    base: serde_json::Map<String, serde_json::Value>,
    written: &serde_json::Map<String, serde_json::Value>,
) -> Result<HashMap<String, serde_json::Value>, AppError> {
    let mut out = HashMap::with_capacity(base.len());
    for (key, value) in base {
        let lower = key.to_lowercase();
        let Some(prop) = schema.iter().find(|p| p.name.to_lowercase() == lower) else {
            return Err(AppError::ValidationError(format!(
                "Unknown property '{key}'"
            )));
        };
        if !written.contains_key(&prop.name) {
            return Err(AppError::ValidationError(format!(
                "base names '{key}', which this write does not set"
            )));
        }
        out.insert(prop.name.clone(), value);
    }
    Ok(out)
}

/// `update_entry_values` with an optional per-cell `base`
/// (platform/work-offline). For a cell with a base, under the entry's
/// row lock:
/// - multi-select: the edit's diff against the base is applied to the
///   server's current set (nothing to supersede);
/// - any other cell: the write applies (last writer wins); when the
///   server value differs from both the base and the new value, it is
///   returned in `superseded` and the page history keeps it as its own
///   version, so other devices can bring it back.
pub async fn update_entry_values_from(
    pool: &PgPool,
    entry_id: Uuid,
    raw_values: serde_json::Map<String, serde_json::Value>,
    base: Option<serde_json::Map<String, serde_json::Value>>,
    make_ordinary: bool,
    author: Uuid,
) -> Result<(BlockRow, Vec<Superseded>), AppError> {
    // Validation reads happen before the transaction: no pool
    // connection may be taken while the row lock is held, or concurrent
    // saves starve the pool waiting for each other.
    let unlocked = blocks::get_block(pool, entry_id).await?;
    if unlocked.block_type != BlockType::Page {
        // A collection id lands here; return the same 404 shape so the
        // caller cannot distinguish "wrong id" from "wrong type".
        return Err(AppError::NotFound(format!("Entry {entry_id} not found")));
    }
    let parent_id = unlocked.parent_id.ok_or_else(|| {
        AppError::NotFound(format!(
            "Entry {entry_id} not found (page has no parent collection)"
        ))
    })?;
    let parent = blocks::get_block(pool, parent_id).await?;
    if parent.block_type != BlockType::Collection {
        return Err(AppError::NotFound(format!("Entry {entry_id} not found")));
    }
    let schema: Vec<Property> = parse_schema(&parent.properties)?;

    let canonical = validate_and_canonicalize_values(&schema, raw_values)?;
    let base = match base {
        Some(b) => canonical_base(&schema, b, &canonical)?,
        None => HashMap::new(),
    };
    let multi_select: HashSet<&str> = schema
        .iter()
        .filter(|p| p.property_type == PropertyType::MultiSelect)
        .map(|p| p.name.as_str())
        .collect();
    // access/enforce-encryption-tiers — cells now written encrypted: any
    // clear value they held is erased from the page's history below.
    let now_protected: Vec<String> = canonical
        .iter()
        .filter(|(_, v)| protected_value::is_envelope(v))
        .map(|(k, _)| k.clone())
        .collect();

    // Locked so the merge below reads the values it overwrites (two
    // cells edited at once must both survive), and so the page-history
    // version commits with the write.
    let mut tx = pool.begin().await?;
    let entry = blocks::lock_block_in_tx(&mut tx, entry_id, BlockType::Page).await?;
    if entry.parent_id != Some(parent_id) {
        // Moved out of this database since it was validated.
        return Err(AppError::NotFound(format!("Entry {entry_id} not found")));
    }
    // access/enforce-encryption-tiers — a column raised to protected
    // after the validation above (the raise holds this row's lock while
    // it checks the values): re-read its protection now that we hold it.
    let locked_schema = parse_schema(&blocks::properties_in_tx(&mut tx, parent_id).await?)?;
    ensure_no_clear_value_in_protected(&locked_schema, &canonical)?;

    // Start from the existing values map (or empty) and apply the merge:
    // - Null → delete the key
    // - non-Null → overwrite
    // - absent → preserve
    let mut merged: serde_json::Map<String, serde_json::Value> = entry
        .properties
        .get("values")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    if !make_ordinary {
        ensure_no_clear_over_envelope(&merged, &canonical)?;
    }
    let mut superseded: Vec<Superseded> = Vec::new();
    for (key, mut value) in canonical {
        if let Some(b) = base.get(&key) {
            let current = merged.get(&key);
            let set_merge = if multi_select.contains(key.as_str()) {
                merge_set_edit(b, current, &value)
            } else {
                None
            };
            match set_merge {
                Some(v) => value = v,
                None => {
                    let current = current.cloned().unwrap_or(serde_json::Value::Null);
                    if !base_matches(b, &current) && !same_value(&value, &current) {
                        superseded.push(Superseded {
                            cell: key.clone(),
                            server_value: current,
                        });
                    }
                }
            }
        }
        if value.is_null() {
            merged.remove(&key);
        } else {
            merged.insert(key, value);
        }
    }

    let new_values = if merged.is_empty() {
        None
    } else {
        Some(serde_json::Value::Object(merged))
    };

    let updated = blocks::set_entry_values_in_tx(&mut tx, entry_id, new_values).await?;
    if superseded.is_empty() {
        history_service::record_in_tx(&mut tx, &entry, &updated.properties, author).await?;
    } else {
        history_service::record_superseding_in_tx(&mut tx, &entry, &updated.properties, author)
            .await?;
    }
    // After the history write: that write may itself have kept the prior
    // (clear) state as the first version.
    for key in &now_protected {
        crate::db::revisions::erase_clear_values_in_tx(&mut tx, &[entry_id], key).await?;
    }
    tx.commit().await?;
    Ok((updated, superseded))
}

/// platform/work-offline — set what a database lets devices keep
/// (`properties.offline`). Strip-then-merge of that one key: every other
/// key of the collection is preserved. Same rule as the generic PATCH
/// (`block_service::validate_field_values`), through the one shared
/// parser. Anything but an alive collection is 404.
pub async fn set_offline_policy(
    pool: &PgPool,
    collection_id: Uuid,
    policy: &serde_json::Value,
) -> Result<BlockRow, AppError> {
    use devotion_shared::models::offline::OfflinePolicy;
    let collection = blocks::get_block(pool, collection_id).await?;
    if collection.block_type != BlockType::Collection {
        return Err(AppError::NotFound(format!(
            "Collection {collection_id} not found"
        )));
    }
    let policy = OfflinePolicy::from_json(policy).ok_or_else(|| {
        AppError::ValidationError("offline must be one of 'always', 'visited', 'never'".into())
    })?;
    blocks::set_top_level_property(
        pool,
        collection_id,
        "offline",
        serde_json::Value::String(policy.as_wire_str().into()),
    )
    .await
}

/// capture/photograph-documents — whether a document read for this
/// database may become an entry without confirmation when every field
/// is sure (`properties.documentAutoCreate`, default off). Strip-then-
/// merge of that one key; same rule as the generic PATCH
/// (`block_service::validate_field_values`). Anything but an alive
/// collection is 404.
pub async fn set_document_auto_create(
    pool: &PgPool,
    collection_id: Uuid,
    enabled: bool,
) -> Result<BlockRow, AppError> {
    let collection = blocks::get_block(pool, collection_id).await?;
    if collection.block_type != BlockType::Collection {
        return Err(AppError::NotFound(format!(
            "Collection {collection_id} not found"
        )));
    }
    blocks::set_top_level_property(
        pool,
        collection_id,
        "documentAutoCreate",
        serde_json::Value::Bool(enabled),
    )
    .await
}

/// compute-columns — every alive collection holding a Relation column
/// that points at `collection_id` (itself included). These are the
/// sources a Rollup of `collection_id` can aggregate. No permission
/// filter here: the caller drops what the reader cannot see.
pub async fn list_collections_linking_to(
    pool: &PgPool,
    collection_id: Uuid,
) -> Result<Vec<BlockRow>, AppError> {
    let pattern = serde_json::json!({
        "schema": [{ "type": "relation", "targetCollectionId": collection_id }]
    });
    blocks::list_blocks_with_properties_containing(pool, "collection", pattern).await
}

/// Parse the `schema` key of a collection's `properties` JSONB as a
/// typed `Vec<Property>`. Private helper reused by the entry service
/// functions (both create and update paths need the schema before
/// delegating to `validate_and_canonicalize_values`).
pub(crate) fn parse_schema(properties: &serde_json::Value) -> Result<Vec<Property>, AppError> {
    let schema_value = properties
        .get("schema")
        .cloned()
        .unwrap_or_else(|| serde_json::Value::Array(Vec::new()));
    serde_json::from_value(schema_value)
        .map_err(|e| AppError::internal("Collection schema is malformed", e))
}

/// Normalize an entry title. `None` / empty / whitespace-only collapses
/// to `""`, matching `BlockType::Page::default_properties()`: each
/// reader's interface shows its own "Untitled".
fn normalize_title(title: Option<String>) -> String {
    match title {
        Some(s) if !s.trim().is_empty() => s.trim().to_string(),
        _ => String::new(),
    }
}

/// Cap on the number of keys accepted in a single entry-values payload.
/// Loose safety net — a realistic collection caps at `MAX_SCHEMA_COLUMNS`
/// (100) properties, so a request carrying more keys than that is a sign
/// of abuse.
const MAX_VALUES_KEYS: usize = 128;

/// Cap on the name length accepted when matching against the schema.
/// Property names are themselves capped at 128 chars in
/// `validate_new_property`, so this catches oversized client input
/// before the `HashMap` lookup wastes cycles.
const MAX_INCOMING_KEY_LEN: usize = 256;

/// Validate an incoming `values` map against a collection schema.
///
/// Returns a canonical map keyed by the schema-canonical property name
/// (preserving the exact casing the user typed when creating the
/// property) with every value canonicalized through
/// `PropertyType::validate_value`.
///
/// Semantics:
/// - Keys matching `"title"` (case-insensitive) are rejected — the title
///   lives on `properties.title`, never in `values`.
/// - Unknown property names are rejected individually, but **all** errors
///   are accumulated into a single `ValidationError` joined with `; `
///   so the frontend can surface every bad cell at once (Story 2.3 AC6).
/// - `Null` values pass through the validator (the caller decides whether
///   to drop them (create path) or interpret them as delete (update path)).
pub(crate) fn validate_and_canonicalize_values(
    schema: &[Property],
    raw: serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Map<String, serde_json::Value>, AppError> {
    if raw.len() > MAX_VALUES_KEYS {
        return Err(AppError::refused(
            "VALIDATION_ERROR_TOO_MANY_VALUES",
            format!("Values payload exceeds maximum of {MAX_VALUES_KEYS} keys"),
        )
        .with("max", MAX_VALUES_KEYS));
    }

    // Build a case-insensitive lookup once per call.
    // Map: lowercased-name → index into the schema slice. Storing the
    // index instead of a clone lets the Select-canonicalization branch
    // access the property's `options` list without duplicating it.
    let mut lookup: HashMap<String, usize> = HashMap::with_capacity(schema.len());
    for (idx, prop) in schema.iter().enumerate() {
        lookup.insert(prop.name.to_lowercase(), idx);
    }

    let mut out = serde_json::Map::with_capacity(raw.len());
    let mut errors: Vec<String> = Vec::new();

    for (incoming_key, incoming_value) in raw {
        if incoming_key.chars().count() > MAX_INCOMING_KEY_LEN {
            errors.push(format!(
                "Property name too long (max {MAX_INCOMING_KEY_LEN} chars)"
            ));
            continue;
        }
        let lower = incoming_key.to_lowercase();

        // Title is a first-class page field, never a values entry.
        if lower == "title" {
            errors.push("Title is edited via the page title, not the values map".to_string());
            continue;
        }

        let Some(&idx) = lookup.get(&lower) else {
            errors.push(format!("Unknown property '{incoming_key}'"));
            continue;
        };
        let prop = &schema[idx];
        let canonical_name = &prop.name;
        let property_type = prop.property_type;

        // Null passes through untouched — caller's semantic.
        if incoming_value.is_null() {
            out.insert(canonical_name.clone(), serde_json::Value::Null);
            continue;
        }

        // access/enforce-encryption-tiers — an envelope encrypted on the
        // client is stored as is, never read. A protected column takes
        // nothing else, and only its own level: a clear value there
        // would put the full value on the server.
        if protected_value::is_envelope(&incoming_value) {
            match protected_value::validate(&incoming_value, property_type) {
                Ok(envelope) => match prop.protection {
                    Some(level) if protected_value::level_of(&envelope) != Some(level) => {
                        errors.push(format!(
                            "Invalid value for '{canonical_name}': this column is protected at the '{}' level",
                            level.as_wire_str()
                        ));
                    }
                    _ => {
                        out.insert(canonical_name.clone(), envelope);
                    }
                },
                Err(msg) => errors.push(format!("Invalid value for '{canonical_name}': {msg}")),
            }
            continue;
        }
        if prop.protection.is_some() {
            errors.push(format!(
                "Invalid value for '{canonical_name}': this column is protected, send an encrypted value"
            ));
            continue;
        }

        match property_type.validate_value(&incoming_value) {
            Ok(canonical_value) => {
                // Story 2.5: Select option canonicalization. When the
                // property declares an option list, resolve the incoming
                // string to the option's canonical casing (case-
                // insensitive Unicode match). An unknown value with
                // options declared is rejected — unlike the legacy
                // free-form path which accepts any non-empty string.
                if property_type == PropertyType::Select && !prop.options.is_empty() {
                    let Some(s) = canonical_value.as_str() else {
                        errors.push(format!(
                            "Invalid value for '{canonical_name}': expected a string"
                        ));
                        continue;
                    };
                    match prop.options.iter().find(|o| o.canonical_name_equals(s)) {
                        Some(matching) => {
                            out.insert(
                                canonical_name.clone(),
                                serde_json::Value::String(matching.name.clone()),
                            );
                        }
                        None => {
                            let valid: Vec<String> =
                                prop.options.iter().map(|o| o.name.clone()).collect();
                            errors.push(format!(
                                "Invalid value for '{canonical_name}': '{s}' is not a valid \
                                 option; expected one of: {}",
                                valid.join(", ")
                            ));
                        }
                    }
                } else {
                    out.insert(canonical_name.clone(), canonical_value);
                }
            }
            Err(msg) => {
                errors.push(format!("Invalid value for '{canonical_name}': {msg}"));
            }
        }
    }

    if errors.is_empty() {
        Ok(out)
    } else {
        Err(AppError::ValidationError(errors.join("; ")))
    }
}

/// Deduplicate a tag Vec while preserving the insertion order of the
/// **first** occurrence of each element. Story 2.2 AC6: duplicate tags in
/// an incoming request are silently collapsed in a deterministic order
/// rather than rejected.
///
/// Kept private to this module because the only legitimate callers are
/// the two service functions above — the REST layer deals in untyped
/// strings and the `shared/` crate should stay free of business logic.
fn normalize_tags<T: Eq + Hash + Clone>(tags: Vec<T>) -> Vec<T> {
    let mut seen = HashSet::with_capacity(tags.len());
    let mut out = Vec::with_capacity(tags.len());
    for tag in tags {
        if seen.insert(tag.clone()) {
            out.push(tag);
        }
    }
    out
}

/// Validate a property name + type string and return a typed `Property`.
/// Private to this module — the only call sites that should ever invoke
/// this are `add_property` (above) and the in-module unit tests. Keeping
/// it private prevents a future handler from accidentally bypassing the
/// `with_schema_locked` SELECT FOR UPDATE wrapper that closes the lost-
/// update race.
#[allow(clippy::too_many_arguments)] // mirror of `add_property` shape
fn validate_new_property(
    name: &str,
    property_type: &str,
    semantic_tags: Vec<SemanticTag>,
    decorators: Vec<Decorator>,
    behavioral_tags: Vec<BehavioralTag>,
    options: Vec<SelectOption>,
    target_collection_id: Option<Uuid>,
    formula: Option<String>,
    rollup: Option<RollupConfig>,
) -> Result<Property, AppError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(AppError::refused(
            "VALIDATION_ERROR_NAME_EMPTY",
            "Property name cannot be empty",
        ));
    }
    if trimmed.chars().count() > MAX_PROPERTY_NAME_LEN {
        return Err(AppError::refused(
            "VALIDATION_ERROR_NAME_TOO_LONG",
            format!("Property name exceeds {MAX_PROPERTY_NAME_LEN} characters"),
        )
        .with("max", MAX_PROPERTY_NAME_LEN));
    }
    // Reject NUL bytes and ASCII control characters (except tab/newline,
    // which a user might paste accidentally — strip them at a higher layer
    // if needed). Unprintables in property names break CSV export, search
    // indexing, and any downstream that assumes well-formed text.
    if trimmed
        .bytes()
        .any(|b| b == 0 || (b < 0x20 && b != b'\t' && b != b'\n'))
    {
        return Err(AppError::refused(
            "VALIDATION_ERROR_NAME_CONTROL_CHARS",
            "Property name contains invalid control characters",
        ));
    }

    let parsed: PropertyType = property_type
        .parse()
        .map_err(|e: String| AppError::ValidationError(e))?;
    if !parsed.is_enabled() {
        return Err(AppError::ValidationError(format!(
            "Property type '{property_type}' is not yet supported"
        )));
    }

    // Story 2.5: options are only valid for Select properties. Reject
    // loudly rather than silently dropping — a typo where the client
    // sent options under the wrong type would otherwise be invisible.
    let validated_options = if options.is_empty() {
        vec![]
    } else if parsed != PropertyType::Select {
        return Err(AppError::ValidationError(
            "options are only valid for property type 'select'".to_string(),
        ));
    } else {
        validate_option_list(&options)?
    };

    // Story 2.10: targetCollectionId is REQUIRED on Relation properties
    // and FORBIDDEN on every other type. Existence + type-check of the
    // target id happens in `verify_relation_target` (lock-free read).
    // Re-targeting after creation is rejected at the PATCH /properties
    // boundary (see `UpdatePropertyTagsBody` deny_unknown_fields).
    match (parsed, target_collection_id) {
        (PropertyType::Relation, None) => {
            return Err(AppError::refused(
                "VALIDATION_ERROR_RELATION_TARGET_REQUIRED",
                "Relation properties require a targetCollectionId",
            ));
        }
        (t, Some(_)) if t != PropertyType::Relation => {
            return Err(AppError::ValidationError(
                "targetCollectionId is only valid for property type 'relation'".to_string(),
            ));
        }
        _ => {}
    }

    // compute-columns: a formula expression is REQUIRED on Formula and
    // FORBIDDEN elsewhere; same for a rollup definition. References are
    // checked later, against the locked schema (`add_property`).
    match (parsed, &formula) {
        (PropertyType::Formula, None) => {
            return Err(AppError::refused(
                "VALIDATION_ERROR_FORMULA_EMPTY",
                "Formula properties require a formula",
            ));
        }
        (t, Some(_)) if t != PropertyType::Formula => {
            return Err(AppError::ValidationError(
                "formula is only valid for property type 'formula'".to_string(),
            ));
        }
        _ => {}
    }
    match (parsed, &rollup) {
        (PropertyType::Rollup, None) => {
            return Err(AppError::refused(
                "VALIDATION_ERROR_ROLLUP_REQUIRED",
                "Rollup properties require a rollup definition",
            ));
        }
        (t, Some(_)) if t != PropertyType::Rollup => {
            return Err(AppError::ValidationError(
                "rollup is only valid for property type 'rollup'".to_string(),
            ));
        }
        _ => {}
    }

    Ok(Property {
        name: trimmed.to_string(),
        property_type: parsed,
        semantic_tags: normalize_tags(semantic_tags),
        decorators: normalize_tags(decorators),
        behavioral_tags: normalize_tags(behavioral_tags),
        options: validated_options,
        target_collection_id,
        formula,
        rollup,
        total: None,
        protection: None,
    })
}

/// Story 2.10 — verify a Relation property's target id refers to an
/// alive `collection` block. Returns `VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND`
/// on miss; the message text uses a unique needle so `error::classify_validation`
/// can surface the structured code without leaking the difference between
/// "wrong type" and "doesn't exist" (Gap #13 — never tell the client a
/// non-existent id from a private collection apart).
async fn verify_relation_target(
    pool: &PgPool,
    target_id: Uuid,
    readable: bool,
) -> Result<(), AppError> {
    use devotion_shared::models::block::BlockType;
    let not_found =
        || AppError::ValidationError(format!("Relation target collection {target_id} not found"));
    if !readable {
        return Err(not_found());
    }
    match blocks::get_block(pool, target_id).await {
        Ok(row) if row.block_type == BlockType::Collection => Ok(()),
        Ok(_) | Err(AppError::NotFound(_)) => Err(not_found()),
        Err(e) => Err(e),
    }
}

/// access/enforce-encryption-tiers — the check of
/// `validate_and_canonicalize_values`, repeated against a schema read
/// inside the write's transaction.
fn ensure_no_clear_value_in_protected(
    schema: &[Property],
    values: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), AppError> {
    for (key, value) in values {
        if value.is_null() || protected_value::is_envelope(value) {
            continue;
        }
        if schema
            .iter()
            .any(|p| &p.name == key && p.protection.is_some())
        {
            return Err(AppError::ValidationError(format!(
                "Invalid value for '{key}': this column is protected, send an encrypted value"
            )));
        }
    }
    Ok(())
}

/// access/refuse-clear-over-protected — a single value may be protected
/// in an ordinary column. A readable value written over it (a drag, an
/// import, a stale screen) would put on the server what the person hid:
/// only "make ordinary" may do it, and it says so. Emptying the cell
/// reveals nothing and stays allowed.
fn ensure_no_clear_over_envelope(
    current: &serde_json::Map<String, serde_json::Value>,
    values: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), AppError> {
    for (key, value) in values {
        if value.is_null() || protected_value::is_envelope(value) {
            continue;
        }
        if current.get(key).is_some_and(protected_value::is_envelope) {
            return Err(AppError::Refused(
                Refusal::new(
                    "VALIDATION_ERROR_VALUE_PROTECTED",
                    format!("'{key}' holds a protected value: a readable one cannot replace it"),
                )
                .with("column", key.as_str()),
            ));
        }
    }
    Ok(())
}

/// How a lowering was confirmed: a fresh passkey gesture by an owner of
/// the database (checked by the route), and whether the passkey that
/// answered is, as far as its registration reported, a YubiKey.
#[derive(Debug, Clone, Copy)]
pub struct LoweringProof {
    pub signer_is_security_key: bool,
}

/// A column's protection before the change, and the database after.
pub struct ProtectionChange {
    pub before: Option<devotion_shared::models::property::ProtectionLevel>,
    pub collection: BlockRow,
}

/// `to` protects less than `from`: ordinary, then Secret, then YubiKey.
pub fn lowers(
    from: Option<devotion_shared::models::property::ProtectionLevel>,
    to: Option<devotion_shared::models::property::ProtectionLevel>,
) -> bool {
    use devotion_shared::models::property::ProtectionLevel as L;
    let rank = |l: Option<L>| match l {
        None => 0,
        Some(L::Secret) => 1,
        Some(L::Yubikey) => 2,
    };
    rank(to) < rank(from)
}

/// access/enforce-encryption-tiers — set a column's protection level
/// (`None` = ordinary).
///
/// Raising a column to `secret` / `yubikey` is the last step of
/// protecting it, after the client has re-written every value as an
/// envelope of that level:
/// - an alive entry still holding a clear value (or an envelope of the
///   other level) refuses the raise, `CLEAR_VALUES_REMAIN`: the server
///   cannot encrypt it, and must not keep it;
/// - a trashed entry cannot be written by the client, so its clear value
///   is erased (the cell reads empty if restored);
/// - every clear value of that column is erased from the history of
///   every entry.
///
/// Backups taken before keep the clear values until they expire.
///
/// Lowering to ordinary changes nothing stored: the envelopes stay
/// (readable by the client, opaque to the server) until re-written.
/// Lowering (to ordinary, or YubiKey to Secret) takes `lowering`, a fresh
/// passkey gesture by an owner of the database (the route checks both);
/// without it, 403 `STEP_UP_REQUIRED`. A YubiKey column is lowered only
/// with a gesture of a passkey not reported as anything but a YubiKey
/// (403 `PROTECTION_LOWER_NEEDS_YUBIKEY`): what the browser reported at registration,
/// not a proof. Raising takes write access only.
pub async fn set_property_protection(
    pool: &PgPool,
    collection_id: Uuid,
    property_name: &str,
    level: Option<devotion_shared::models::property::ProtectionLevel>,
    lowering: Option<LoweringProof>,
) -> Result<ProtectionChange, AppError> {
    let mut tx = pool.begin().await?;
    let collection =
        blocks::lock_block_in_tx(&mut tx, collection_id, BlockType::Collection).await?;
    let mut schema = parse_schema(&collection.properties)?;
    let lower = property_name.to_lowercase();
    let idx = schema
        .iter()
        .position(|p| p.name.to_lowercase() == lower)
        .ok_or_else(|| AppError::NotFound(format!("Property '{property_name}' not found")))?;
    if level.is_some() && !schema[idx].property_type.is_protectable() {
        return Err(AppError::refused(
            "VALIDATION_ERROR_PROTECT_TYPE",
            "Only text, number and date columns can be protected",
        ));
    }
    let before = schema[idx].protection;
    if before == level {
        return Ok(ProtectionChange { before, collection });
    }
    // Decided here, under the lock: a column raised meanwhile is not
    // lowered by a request that looked like a raise.
    if lowers(before, level) {
        let Some(proof) = lowering else {
            return Err(AppError::Forbidden("STEP_UP_REQUIRED".into()));
        };
        if before == Some(devotion_shared::models::property::ProtectionLevel::Yubikey)
            && !proof.signer_is_security_key
        {
            return Err(AppError::Forbidden("PROTECTION_LOWER_NEEDS_YUBIKEY".into()));
        }
    }
    let name = schema[idx].name.clone();
    if let Some(level) = level {
        let children = blocks::lock_child_pages_in_tx(&mut tx, collection_id).await?;
        let mut trashed_clear = Vec::new();
        for child in &children {
            let Some(v) = child.properties.get("values").and_then(|v| v.get(&name)) else {
                continue;
            };
            if v.is_null() || protected_value::level_of(v) == Some(level) {
                continue;
            }
            if child.alive {
                return Err(AppError::Forbidden("CLEAR_VALUES_REMAIN".into()));
            }
            trashed_clear.push(child.id);
        }
        if !trashed_clear.is_empty() {
            blocks::remove_value_key_in_tx(&mut tx, &trashed_clear, &name).await?;
        }
        let ids: Vec<Uuid> = children.iter().map(|c| c.id).collect();
        crate::db::revisions::erase_clear_values_in_tx(&mut tx, &ids, &name).await?;
    }
    schema[idx].protection = level;
    let schema_json = serde_json::to_value(&schema)
        .map_err(|e| AppError::internal("Failed to serialize collection schema", e))?;
    let updated = blocks::merge_block_properties_in_tx(
        &mut tx,
        collection_id,
        serde_json::json!({ "schema": schema_json }),
    )
    .await?;
    tx.commit().await?;
    Ok(ProtectionChange {
        before,
        collection: updated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn validate(name: &str, property_type: &str) -> Result<Property, AppError> {
        validate_new_property(
            name,
            property_type,
            vec![],
            vec![],
            vec![],
            vec![],
            None,
            None,
            None,
        )
    }

    fn validate_with_target(
        name: &str,
        property_type: &str,
        target: Option<Uuid>,
    ) -> Result<Property, AppError> {
        validate_new_property(
            name,
            property_type,
            vec![],
            vec![],
            vec![],
            vec![],
            target,
            None,
            None,
        )
    }

    #[test]
    fn validate_rejects_empty_name() {
        let err = validate("", "text").unwrap_err();
        assert!(matches!(err, AppError::Refused(r) if r.code == "VALIDATION_ERROR_NAME_EMPTY"));
    }

    #[test]
    fn validate_rejects_whitespace_only_name() {
        let err = validate("   ", "text").unwrap_err();
        assert!(matches!(err, AppError::Refused(r) if r.code == "VALIDATION_ERROR_NAME_EMPTY"));
    }

    #[test]
    fn validate_rejects_too_long_name() {
        let long = "x".repeat(129);
        let err = validate(&long, "text").unwrap_err();
        assert!(matches!(
            err,
            AppError::Refused(r) if r.code == "VALIDATION_ERROR_NAME_TOO_LONG" && r.params["max"] == 128
        ));
    }

    #[test]
    fn validate_rejects_unknown_type() {
        let err = validate("Amount", "unknown").unwrap_err();
        assert!(matches!(err, AppError::ValidationError(_)));
    }

    #[test]
    fn validate_rejects_nul_bytes() {
        let err = validate("Foo\0Bar", "text").unwrap_err();
        assert!(
            matches!(err, AppError::Refused(r) if r.code == "VALIDATION_ERROR_NAME_CONTROL_CHARS")
        );
    }

    #[test]
    fn validate_rejects_ascii_control_chars() {
        // Carriage return should be rejected.
        let err = validate("Foo\rBar", "text").unwrap_err();
        assert!(
            matches!(err, AppError::Refused(r) if r.code == "VALIDATION_ERROR_NAME_CONTROL_CHARS")
        );
        // Bell character.
        let err = validate("Foo\x07Bar", "text").unwrap_err();
        assert!(
            matches!(err, AppError::Refused(r) if r.code == "VALIDATION_ERROR_NAME_CONTROL_CHARS")
        );
    }

    #[test]
    fn validate_allows_tab_and_newline() {
        // Tab and newline are technically control chars but a user might
        // paste them accidentally; accepted (callers can strip if needed).
        assert!(validate("Foo\tBar", "text").is_ok());
        assert!(validate("Foo\nBar", "text").is_ok());
    }

    #[test]
    fn validate_rejects_disabled_types() {
        let err = validate("Foo", "api-embed").unwrap_err();
        assert!(
            matches!(&err, AppError::ValidationError(msg) if msg.contains("not yet supported")),
            "expected 'not yet supported' error, got {err:?}"
        );
    }

    #[test]
    fn computed_types_require_their_definition_and_nothing_else_takes_one() {
        assert!(validate("F", "formula").is_err());
        assert!(validate("R", "rollup").is_err());
        let with_formula = |t: &str| {
            validate_new_property(
                "X",
                t,
                vec![],
                vec![],
                vec![],
                vec![],
                None,
                Some("1 + 1".into()),
                None,
            )
        };
        assert!(with_formula("formula").is_ok());
        assert!(with_formula("number").is_err());
    }

    #[test]
    fn validate_accepts_enabled_types() {
        // Story 2.10: `relation` is no longer an enabled type that the
        // tag-less helper `validate(...)` can accept — it now requires a
        // target_collection_id. Tested separately in
        // `validate_new_property_accepts_self_relation`. This test still
        // gates the every-other-type happy path against accidental
        // breakage of the validator.
        for t in [
            "text",
            "number",
            "date",
            "boolean",
            "select",
            "multi-select",
            "file",
        ] {
            let prop = validate("Foo", t).unwrap();
            assert_eq!(prop.name, "Foo");
        }
    }

    #[test]
    fn validate_trims_name() {
        let prop = validate("  Amount  ", "number").unwrap();
        assert_eq!(prop.name, "Amount");
    }

    #[test]
    fn validate_default_tags_are_empty() {
        // Backward-compat: validating a property without providing any
        // tags yields empty Vecs, which then serialize out of the wire
        // format via `skip_serializing_if`.
        let prop = validate("Amount", "number").unwrap();
        assert!(prop.semantic_tags.is_empty());
        assert!(prop.decorators.is_empty());
        assert!(prop.behavioral_tags.is_empty());
    }

    #[test]
    fn validate_preserves_provided_tags() {
        let prop = validate_new_property(
            "Due Date",
            "date",
            vec![SemanticTag::IsDeadline],
            vec![Decorator::EncryptedRest],
            vec![BehavioralTag::Indexed],
            vec![],
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(prop.semantic_tags, vec![SemanticTag::IsDeadline]);
        assert_eq!(prop.decorators, vec![Decorator::EncryptedRest]);
        assert_eq!(prop.behavioral_tags, vec![BehavioralTag::Indexed]);
    }

    #[test]
    fn validate_select_with_initial_options_persists_them() {
        let prop = validate_new_property(
            "Status",
            "select",
            vec![],
            vec![],
            vec![],
            vec![
                SelectOption::new("To do", None),
                SelectOption::new("Done", None),
            ],
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(prop.options.len(), 2);
        assert_eq!(prop.options[0].name, "To do");
        assert_eq!(prop.options[1].name, "Done");
    }

    #[test]
    fn validate_rejects_options_on_non_select_type() {
        let err = validate_new_property(
            "Amount",
            "number",
            vec![],
            vec![],
            vec![],
            vec![SelectOption::new("X", None)],
            None,
            None,
            None,
        )
        .unwrap_err();
        let AppError::ValidationError(msg) = err else {
            panic!("expected ValidationError");
        };
        assert!(msg.contains("'select'"), "msg = {msg}");
    }

    #[test]
    fn validate_deduplicates_provided_tags() {
        // Duplicates inside each tag array must be collapsed preserving
        // first-occurrence order (AC6).
        let prop = validate_new_property(
            "Amount",
            "number",
            vec![
                SemanticTag::IsAmount,
                SemanticTag::IsAmount,
                SemanticTag::IsStatus,
            ],
            vec![
                Decorator::Workflow,
                Decorator::AutoCaptured,
                Decorator::Workflow,
            ],
            vec![BehavioralTag::Required, BehavioralTag::Required],
            vec![],
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            prop.semantic_tags,
            vec![SemanticTag::IsAmount, SemanticTag::IsStatus]
        );
        assert_eq!(
            prop.decorators,
            vec![Decorator::Workflow, Decorator::AutoCaptured]
        );
        assert_eq!(prop.behavioral_tags, vec![BehavioralTag::Required]);
    }

    // ============================================================
    // Story 2.10 — Relation property validation (AC1.1, AC13)
    // ============================================================

    #[test]
    fn validate_new_property_rejects_relation_without_target() {
        let err = validate_with_target("Owner", "relation", None).unwrap_err();
        let refusal = err.as_refusal().expect("a refusal");
        assert_eq!(refusal.code, "VALIDATION_ERROR_RELATION_TARGET_REQUIRED");
    }

    #[test]
    fn validate_new_property_rejects_target_on_non_relation() {
        let target = Uuid::new_v4();
        for t in [
            "text",
            "number",
            "date",
            "boolean",
            "select",
            "multi-select",
            "file",
        ] {
            let err = validate_with_target("X", t, Some(target)).unwrap_err();
            let AppError::ValidationError(msg) = err else {
                panic!("expected ValidationError for type {t}");
            };
            assert!(msg.contains("'relation'"), "msg for type {t} = {msg}");
        }
    }

    #[test]
    fn validate_new_property_accepts_self_relation() {
        // Self-relations are valid — the "wrong" check is "target collection
        // doesn't exist" (verify_relation_target, async, tested via the
        // integration test in tests/collections_test.rs). At this layer we
        // only assert the (type=relation, target=Some) tuple is accepted.
        let target = Uuid::new_v4();
        let prop = validate_with_target("Parent task", "relation", Some(target)).unwrap();
        assert_eq!(prop.property_type, PropertyType::Relation);
        assert_eq!(prop.target_collection_id, Some(target));
    }

    #[test]
    fn validate_new_property_relation_normalises_tags_too() {
        // Sanity: tag / decorator / behavioralTag arrays still flow through
        // normalize_tags when paired with a Relation type.
        let target = Uuid::new_v4();
        let prop = validate_new_property(
            "Owner",
            "relation",
            vec![SemanticTag::IsPerson, SemanticTag::IsPerson],
            vec![],
            vec![],
            vec![],
            Some(target),
            None,
            None,
        )
        .unwrap();
        assert_eq!(prop.semantic_tags, vec![SemanticTag::IsPerson]);
        assert_eq!(prop.target_collection_id, Some(target));
    }

    #[test]
    fn validate_new_property_relation_rejects_options_field() {
        // Story 2.5 § options-only-on-Select must still bite for Relation.
        let err = validate_new_property(
            "Owner",
            "relation",
            vec![],
            vec![],
            vec![],
            vec![SelectOption::new("Bogus", None)],
            Some(Uuid::new_v4()),
            None,
            None,
        )
        .unwrap_err();
        let AppError::ValidationError(msg) = err else {
            panic!("expected ValidationError");
        };
        assert!(msg.contains("'select'"), "msg = {msg}");
    }

    #[test]
    fn normalize_tags_empty_vec_stays_empty() {
        let input: Vec<SemanticTag> = vec![];
        assert_eq!(normalize_tags(input), Vec::<SemanticTag>::new());
    }

    #[test]
    fn normalize_tags_preserves_unique_order() {
        let input = vec![SemanticTag::IsDeadline, SemanticTag::IsEvent];
        assert_eq!(
            normalize_tags(input),
            vec![SemanticTag::IsDeadline, SemanticTag::IsEvent]
        );
    }

    #[test]
    fn normalize_tags_drops_adjacent_duplicates() {
        let input = vec![
            SemanticTag::IsDeadline,
            SemanticTag::IsDeadline,
            SemanticTag::IsEvent,
        ];
        assert_eq!(
            normalize_tags(input),
            vec![SemanticTag::IsDeadline, SemanticTag::IsEvent]
        );
    }

    #[test]
    fn normalize_tags_preserves_first_occurrence_order() {
        // [IsEvent, IsDeadline, IsEvent] → [IsEvent, IsDeadline]
        // IsEvent wins the first slot because it appears first.
        let input = vec![
            SemanticTag::IsEvent,
            SemanticTag::IsDeadline,
            SemanticTag::IsEvent,
        ];
        assert_eq!(
            normalize_tags(input),
            vec![SemanticTag::IsEvent, SemanticTag::IsDeadline]
        );
    }

    #[test]
    fn normalize_tags_is_generic_over_decorators() {
        let input = vec![
            Decorator::EncryptedRest,
            Decorator::Workflow,
            Decorator::EncryptedRest,
        ];
        assert_eq!(
            normalize_tags(input),
            vec![Decorator::EncryptedRest, Decorator::Workflow]
        );
    }

    /// Simulates the in-memory mutation `add_property` performs between
    /// the locked SELECT and the UPDATE inside `with_schema_locked`, without
    /// touching the DB. Verifies order preservation and Unicode case-folding.
    #[test]
    fn schema_mutation_preserves_order_and_rejects_unicode_duplicates() {
        let props = BlockType::Collection.default_properties();
        let mut schema: Vec<Property> = serde_json::from_value(props["schema"].clone()).unwrap();
        assert_eq!(schema.len(), 1);

        let amount = validate("Amount", "number").unwrap();
        let amount_lower = amount.name.to_lowercase();
        assert!(!schema.iter().any(|p| p.name.to_lowercase() == amount_lower));
        schema.push(amount);

        let due = validate("Due Date", "date").unwrap();
        schema.push(due);

        assert_eq!(schema.len(), 3);
        assert_eq!(schema[0].name, "Title");
        assert_eq!(schema[1].name, "Amount");
        assert_eq!(schema[2].name, "Due Date");

        // Unicode-aware duplicate check on "title".
        let dup = validate("title", "text").unwrap();
        let dup_lower = dup.name.to_lowercase();
        assert!(schema.iter().any(|p| p.name.to_lowercase() == dup_lower));

        // And on accented chars: "Título" / "título" must collide.
        let upper = validate("Título", "text").unwrap();
        schema.push(upper);
        let lower = validate("título", "text").unwrap();
        let lower_lower = lower.name.to_lowercase();
        assert!(schema.iter().any(|p| p.name.to_lowercase() == lower_lower));
    }

    /// Drives `update_property_tags`-like logic in-memory: given a schema,
    /// find a property by case-insensitive name, replace its tag fields,
    /// preserve name/type and the order of other entries. (The actual
    /// service function wraps this logic in `with_schema_locked`; this
    /// test covers the business rules without a database round-trip.)
    #[test]
    fn update_property_tags_logic_preserves_name_type_and_order() {
        let mut schema: Vec<Property> = vec![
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
                name: "Due Date".to_string(),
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
        ];

        // Case-insensitive lookup for "due date".
        let target_lower = "due date".to_lowercase();
        let index = schema
            .iter()
            .position(|p| p.name.to_lowercase() == target_lower)
            .expect("Due Date should be found");
        assert_eq!(index, 1);

        schema[index].semantic_tags = normalize_tags(vec![SemanticTag::IsDeadline]);
        schema[index].behavioral_tags = normalize_tags(vec![BehavioralTag::Indexed]);

        // Name + type preserved.
        assert_eq!(schema[1].name, "Due Date");
        assert_eq!(schema[1].property_type, PropertyType::Date);
        assert_eq!(schema[1].semantic_tags, vec![SemanticTag::IsDeadline]);
        assert_eq!(schema[1].behavioral_tags, vec![BehavioralTag::Indexed]);

        // Order of other entries unchanged.
        assert_eq!(schema[0].name, "Title");
        assert_eq!(schema[2].name, "Amount");

        // Untouched properties still have empty tag arrays.
        assert!(schema[0].semantic_tags.is_empty());
        assert!(schema[2].semantic_tags.is_empty());
    }

    // ==========================================================
    // Story 2.5 — Select option list validator
    // ==========================================================

    #[test]
    fn validate_option_list_accepts_empty() {
        let out = validate_option_list(&[]).unwrap();
        assert!(out.is_empty());
    }

    #[test]
    fn validate_option_list_trims_names() {
        let opts = vec![SelectOption {
            id: Uuid::new_v4(),
            name: "  Open  ".to_string(),
            color: None,
        }];
        let out = validate_option_list(&opts).unwrap();
        assert_eq!(out[0].name, "Open");
    }

    #[test]
    fn validate_option_list_rejects_empty_name() {
        let opts = vec![SelectOption {
            id: Uuid::new_v4(),
            name: "   ".to_string(),
            color: None,
        }];
        let err = validate_option_list(&opts).unwrap_err();
        let msg = format!("{err:?}");
        assert!(msg.contains("empty"), "unexpected: {msg}");
    }

    #[test]
    fn validate_option_list_rejects_duplicate_names_case_insensitive() {
        let opts = vec![
            SelectOption {
                id: Uuid::new_v4(),
                name: "Open".to_string(),
                color: None,
            },
            SelectOption {
                id: Uuid::new_v4(),
                name: "OPEN".to_string(),
                color: None,
            },
        ];
        let err = validate_option_list(&opts).unwrap_err();
        let msg = format!("{err:?}");
        assert!(msg.contains("duplicate"), "unexpected: {msg}");
    }

    #[test]
    fn validate_option_list_rejects_duplicate_ids() {
        let same_id = Uuid::new_v4();
        let opts = vec![
            SelectOption {
                id: same_id,
                name: "Open".to_string(),
                color: None,
            },
            SelectOption {
                id: same_id,
                name: "Done".to_string(),
                color: None,
            },
        ];
        let err = validate_option_list(&opts).unwrap_err();
        assert!(format!("{err:?}").contains("duplicate id"));
    }

    #[test]
    fn validate_option_list_rejects_overlong_name() {
        let long = "x".repeat(MAX_OPTION_NAME_LEN + 1);
        let opts = vec![SelectOption {
            id: Uuid::new_v4(),
            name: long,
            color: None,
        }];
        let err = validate_option_list(&opts).unwrap_err();
        assert!(format!("{err:?}").contains("exceeds"));
    }

    #[test]
    fn validate_option_list_rejects_control_chars() {
        let opts = vec![SelectOption {
            id: Uuid::new_v4(),
            name: "Bad\0Name".to_string(),
            color: None,
        }];
        let err = validate_option_list(&opts).unwrap_err();
        assert!(format!("{err:?}").contains("control"));
    }

    #[test]
    fn validate_option_list_rejects_oversized_list() {
        let mut opts = Vec::with_capacity(MAX_SELECT_OPTIONS + 1);
        for i in 0..=MAX_SELECT_OPTIONS {
            opts.push(SelectOption {
                id: Uuid::new_v4(),
                name: format!("Opt {i}"),
                color: None,
            });
        }
        let err = validate_option_list(&opts).unwrap_err();
        assert!(format!("{err:?}").contains("Too many"));
    }

    #[test]
    fn validate_option_list_accumulates_multiple_errors() {
        let opts = vec![
            SelectOption {
                id: Uuid::new_v4(),
                name: "".to_string(),
                color: None,
            },
            SelectOption {
                id: Uuid::new_v4(),
                name: "Open".to_string(),
                color: None,
            },
            SelectOption {
                id: Uuid::new_v4(),
                name: "open".to_string(),
                color: None,
            },
        ];
        let err = validate_option_list(&opts).unwrap_err();
        let msg = format!("{err:?}");
        assert!(msg.contains("empty"), "msg = {msg}");
        assert!(msg.contains("duplicate"), "msg = {msg}");
    }

    // ==========================================================
    // Story 2.5 — Select value canonicalization
    // ==========================================================

    fn select_schema(options: Vec<SelectOption>) -> Vec<Property> {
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
                name: "Status".to_string(),
                property_type: PropertyType::Select,
                semantic_tags: vec![],
                decorators: vec![],
                behavioral_tags: vec![],
                options,
                target_collection_id: None,
                formula: None,
                rollup: None,
                total: None,
                protection: None,
            },
        ]
    }

    #[test]
    fn validate_select_without_options_accepts_any_string() {
        // Story 2.3 legacy behaviour — a Select column with no declared
        // options accepts any non-empty trimmed string.
        let schema = select_schema(vec![]);
        let mut input = serde_json::Map::new();
        input.insert("Status".to_string(), serde_json::json!("Pending"));
        let out = validate_and_canonicalize_values(&schema, input).unwrap();
        assert_eq!(out.get("Status").unwrap(), &serde_json::json!("Pending"));
    }

    #[test]
    fn validate_select_with_options_canonicalizes_casing() {
        let schema = select_schema(vec![
            SelectOption::new("Open", None),
            SelectOption::new("In progress", None),
        ]);
        let mut input = serde_json::Map::new();
        input.insert("Status".to_string(), serde_json::json!("open"));
        let out = validate_and_canonicalize_values(&schema, input).unwrap();
        assert_eq!(
            out.get("Status").unwrap(),
            &serde_json::json!("Open"),
            "should canonicalize to the option's declared casing"
        );
    }

    #[test]
    fn validate_select_with_options_rejects_unknown_and_lists_valid() {
        let schema = select_schema(vec![
            SelectOption::new("Open", None),
            SelectOption::new("Done", None),
        ]);
        let mut input = serde_json::Map::new();
        input.insert("Status".to_string(), serde_json::json!("Pending"));
        let err = validate_and_canonicalize_values(&schema, input).unwrap_err();
        let msg = format!("{err:?}");
        assert!(msg.contains("not a valid option"), "msg = {msg}");
        assert!(msg.contains("Open"), "msg = {msg}");
        assert!(msg.contains("Done"), "msg = {msg}");
    }

    #[test]
    fn validate_multiple_invalid_select_cells_accumulates_errors() {
        let mut schema = select_schema(vec![SelectOption::new("Open", None)]);
        schema.push(Property {
            name: "Priority".to_string(),
            property_type: PropertyType::Select,
            semantic_tags: vec![],
            decorators: vec![],
            behavioral_tags: vec![],
            options: vec![SelectOption::new("Low", None)],
            target_collection_id: None,
            formula: None,
            rollup: None,
            total: None,
            protection: None,
        });
        let mut input = serde_json::Map::new();
        input.insert("Status".to_string(), serde_json::json!("Ghost"));
        input.insert("Priority".to_string(), serde_json::json!("High"));
        let err = validate_and_canonicalize_values(&schema, input).unwrap_err();
        let msg = format!("{err:?}");
        assert!(msg.contains("Ghost"), "msg = {msg}");
        assert!(msg.contains("High"), "msg = {msg}");
        // Accumulator joins with `; `
        assert!(msg.matches(';').count() >= 1, "msg = {msg}");
    }

    #[test]
    fn update_property_tags_logic_missing_name_is_error() {
        let schema: Vec<Property> = vec![Property {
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
        }];

        let target_lower = "nonexistent".to_lowercase();
        let result = schema
            .iter()
            .position(|p| p.name.to_lowercase() == target_lower);
        assert!(result.is_none());
    }

    // ==========================================================
    // Story 2.3: validate_and_canonicalize_values + merge logic
    // ==========================================================

    fn sample_schema() -> Vec<Property> {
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
                name: "Due Date".to_string(),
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
        ]
    }

    fn raw(pairs: &[(&str, serde_json::Value)]) -> serde_json::Map<String, serde_json::Value> {
        let mut m = serde_json::Map::new();
        for (k, v) in pairs {
            m.insert((*k).to_string(), v.clone());
        }
        m
    }

    #[test]
    fn validate_values_happy_path_canonicalizes_keys_and_values() {
        let schema = sample_schema();
        let input = raw(&[
            ("Amount", serde_json::json!(1200)),
            ("Due Date", serde_json::json!("2026-05-01T00:00:00Z")),
            ("Paid", serde_json::json!(true)),
        ]);
        let out = validate_and_canonicalize_values(&schema, input).unwrap();
        assert_eq!(out["Amount"], serde_json::json!(1200));
        assert_eq!(out["Due Date"], serde_json::json!("2026-05-01T00:00:00Z"));
        assert_eq!(out["Paid"], serde_json::json!(true));
    }

    #[test]
    fn validate_values_case_insensitive_keys_canonicalized() {
        let schema = sample_schema();
        let input = raw(&[
            ("amount", serde_json::json!(42)),
            ("due date", serde_json::json!("2026-05-01T00:00:00Z")),
        ]);
        let out = validate_and_canonicalize_values(&schema, input).unwrap();
        // Keys are written under the canonical casing from the schema.
        assert!(out.contains_key("Amount"));
        assert!(out.contains_key("Due Date"));
        assert!(!out.contains_key("amount"));
        assert!(!out.contains_key("due date"));
    }

    #[test]
    fn validate_values_rejects_title_key_any_casing() {
        let schema = sample_schema();
        for variant in ["Title", "title", "TITLE", "tItLe"] {
            let input = raw(&[(variant, serde_json::json!("Rent"))]);
            let err = validate_and_canonicalize_values(&schema, input).unwrap_err();
            match err {
                AppError::ValidationError(msg) => {
                    assert!(
                        msg.contains("Title is edited via the page title"),
                        "variant {variant} produced: {msg}"
                    );
                }
                _ => panic!("expected ValidationError for variant {variant}"),
            }
        }
    }

    #[test]
    fn validate_values_rejects_unknown_property() {
        let schema = sample_schema();
        let input = raw(&[("Ghost", serde_json::json!(1))]);
        let err = validate_and_canonicalize_values(&schema, input).unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(msg.contains("Ghost")),
            _ => panic!("expected ValidationError"),
        }
    }

    #[test]
    fn validate_values_accumulates_errors_across_cells() {
        let schema = sample_schema();
        let input = raw(&[
            ("Amount", serde_json::json!("not a number")),
            ("Due Date", serde_json::json!("tomorrow")),
            ("Ghost", serde_json::json!(1)),
        ]);
        let err = validate_and_canonicalize_values(&schema, input).unwrap_err();
        let AppError::ValidationError(msg) = err else {
            panic!("expected ValidationError");
        };
        // All three errors present in one joined message.
        assert!(msg.contains("Amount"), "missing Amount: {msg}");
        assert!(msg.contains("Due Date"), "missing Due Date: {msg}");
        assert!(msg.contains("Ghost"), "missing Ghost: {msg}");
    }

    #[test]
    fn validate_values_passes_through_null_values() {
        let schema = sample_schema();
        let input = raw(&[("Amount", serde_json::json!(null))]);
        let out = validate_and_canonicalize_values(&schema, input).unwrap();
        assert_eq!(out["Amount"], serde_json::Value::Null);
    }

    #[test]
    fn validate_values_rejects_too_many_keys() {
        let schema = sample_schema();
        let mut m = serde_json::Map::new();
        for i in 0..MAX_VALUES_KEYS + 1 {
            m.insert(format!("k{i}"), serde_json::json!(1));
        }
        let err = validate_and_canonicalize_values(&schema, m).unwrap_err();
        let refusal = err.as_refusal().expect("a refusal");
        assert_eq!(refusal.code, "VALIDATION_ERROR_TOO_MANY_VALUES");
        assert_eq!(refusal.params["max"], MAX_VALUES_KEYS);
    }

    #[test]
    fn validate_values_rejects_overlong_incoming_key() {
        let schema = sample_schema();
        let long = "x".repeat(MAX_INCOMING_KEY_LEN + 1);
        let input = raw(&[(long.as_str(), serde_json::json!(1))]);
        let err = validate_and_canonicalize_values(&schema, input).unwrap_err();
        let AppError::ValidationError(msg) = err else {
            panic!("expected ValidationError");
        };
        assert!(msg.contains("too long"));
    }

    /// Simulate the merge step of `update_entry_values` without touching
    /// the DB. Null in the patch → delete key; non-Null → overwrite; keys
    /// absent from the patch are preserved.
    #[test]
    fn update_entry_values_merge_logic() {
        let mut stored = serde_json::Map::new();
        stored.insert("Amount".to_string(), serde_json::json!(10));
        stored.insert("Status".to_string(), serde_json::json!("pending"));

        // Incoming patch: overwrite Amount, clear Status, leave the rest.
        let mut patch = serde_json::Map::new();
        patch.insert("Amount".to_string(), serde_json::json!(20));
        patch.insert("Status".to_string(), serde_json::Value::Null);

        for (key, value) in patch {
            if value.is_null() {
                stored.remove(&key);
            } else {
                stored.insert(key, value);
            }
        }

        assert_eq!(stored["Amount"], serde_json::json!(20));
        assert!(!stored.contains_key("Status"));
    }

    /// Normalization contract for entry titles — `None` / whitespace-only
    /// → "", matches BlockType::Page::default_properties().
    #[test]
    fn normalize_title_collapses_blank_to_empty() {
        assert_eq!(normalize_title(None), "");
        assert_eq!(normalize_title(Some(String::new())), "");
        assert_eq!(normalize_title(Some("   ".to_string())), "");
        assert_eq!(normalize_title(Some("Rent".to_string())), "Rent");
        assert_eq!(normalize_title(Some("  Rent  ".to_string())), "Rent");
    }
}
