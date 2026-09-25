//! Story 2.4: Collection view service — single-default-view per
//! collection with lazy-create, update-config, and filtered list.
//!
//! Layer ordering (architecture.md §Architectural Boundaries):
//! ```text
//! api (rest/collections.rs + graphql/mod.rs)
//!    ▼
//! services/view_service (validate + orchestrate)
//!    ▼
//! db/blocks::{find_first_collection_view, set_view_config,
//!             lock_block_in_tx, create_block_in_tx,
//!             find_first_collection_view_in_tx,
//!             list_filtered_children_pages, get_block}
//!    ▼
//! PostgreSQL
//! ```

use crate::db::blocks::{self, BlockRow};
use crate::error::AppError;
use crate::services::collection_service;
use crate::services::compute_service::{self, Viewer};
use devotion_shared::DEFAULT_ENCRYPTION_TIER;
use devotion_shared::models::block::BlockType;
use devotion_shared::models::property::{Property, PropertyType};
use devotion_shared::models::view::{Filter, Sort, ViewConfig, ViewType, property_type_label};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

/// Default properties for a freshly-created `collection-view` block —
/// mirrors `BlockType::CollectionView::default_properties()` but
/// inlined here so future additions (e.g. `visibleProperties`)
/// stay in the service that owns them.
fn default_view_properties() -> serde_json::Value {
    serde_json::json!({ "viewType": "table" })
}

/// Get the collection's default view, lazy-creating one if absent.
///
/// Idempotent under concurrency: the parent collection's row is
/// locked (`SELECT ... FOR UPDATE`) before the existence check, so
/// two concurrent first-loads serialize and only one INSERT occurs.
pub async fn get_or_create_default_view(
    pool: &PgPool,
    collection_id: Uuid,
) -> Result<BlockRow, AppError> {
    // Fast path — a view already exists, no lock needed.
    if let Some(existing) = blocks::find_first_collection_view(pool, collection_id).await? {
        return Ok(existing);
    }

    // Slow path — lock the parent and check again (another caller
    // may have created the view between our check and the lock).
    let mut tx = pool.begin().await?;
    // Verify the parent is an alive collection — reject with
    // NotFound (Gap #13) otherwise.
    let parent = blocks::lock_block_in_tx(&mut tx, collection_id, BlockType::Collection).await?;

    if let Some(existing) = blocks::find_first_collection_view_in_tx(&mut tx, collection_id).await?
    {
        tx.commit().await?;
        return Ok(existing);
    }

    // Inherit the parent collection's tier so a view block on a
    // high-tier collection isn't accidentally created at the weaker
    // default tier.
    let tier = if parent.encryption_tier > 0 {
        parent.encryption_tier
    } else {
        DEFAULT_ENCRYPTION_TIER
    };
    let created = blocks::create_block_in_tx(
        &mut tx,
        "collection-view",
        Some(collection_id),
        default_view_properties(),
        tier,
    )
    .await?;
    tx.commit().await?;
    Ok(created)
}

/// Replace the filter / sort / group-by configuration on a view.
///
/// Validation (accumulated into a single `VALIDATION_ERROR`):
/// - Filter `property` must resolve to a schema entry (case-
///   insensitive); operator must be compatible with the property's
///   type; value must pass `Filter::validate_value_against`.
/// - Sort `property` must resolve.
/// - GroupBy, when set, must resolve AND be of type `Select`.
pub async fn update_view_config(
    pool: &PgPool,
    view_id: Uuid,
    new_config: ViewConfig,
) -> Result<BlockRow, AppError> {
    let view = blocks::get_block(pool, view_id).await?;
    if view.block_type != BlockType::CollectionView {
        return Err(AppError::NotFound(format!("Block {view_id} not found")));
    }
    let parent_id = view.parent_id.ok_or_else(|| {
        AppError::NotFound(format!("Block {view_id} not found"))
    })?;
    let parent = blocks::get_block(pool, parent_id).await?;
    if parent.block_type != BlockType::Collection {
        return Err(AppError::NotFound(format!("Block {view_id} not found")));
    }
    let schema = collection_service::parse_schema(&parent.properties)?;

    validate_view_config(&schema, &new_config)?;

    // Serialize the new config — `skip_serializing_if` on the struct
    // ensures empty Vecs / None group-by are absent from the output.
    let mut partial = serde_json::to_value(&new_config)
        .map_err(|e| AppError::internal("Failed to serialize view config", e))?;

    // Story 2.5: `viewType` is serialized OUT when it's the default
    // (Table) to keep `ViewConfig::default()` round-trip to `{}`, but
    // the service-layer write MUST always include it — otherwise the
    // `set_view_config` strip list wipes it from the stored JSONB.
    // Re-inject the canonical wire string here (snake_case via the
    // serde rename_all on the enum).
    if let Some(obj) = partial.as_object_mut() {
        obj.insert(
            "viewType".to_string(),
            serde_json::Value::String(view_type_wire_str(new_config.view_type).to_string()),
        );
    }

    blocks::set_view_config(pool, view_id, partial).await
}

/// Map a `ViewType` enum to its canonical snake_case wire string.
///
/// Single source of truth shared by `update_view_config` (which re-injects
/// `viewType` into the persisted JSONB after the strip-then-merge) and
/// `get_or_create_collection_view_by_view_type` (which seeds a new view
/// block's `properties` with this string).
pub(crate) fn view_type_wire_str(t: ViewType) -> &'static str {
    match t {
        ViewType::Table => "table",
        ViewType::Kanban => "kanban",
        ViewType::Calendar => "calendar",
        ViewType::Gallery => "gallery",
        ViewType::Timeline => "timeline",
    }
}

/// Story 2.9 — get or lazy-create the `collection-view` block for a
/// given (collection, view_type) pair. Mirrors `get_or_create_default_view`'s
/// fast-path-then-locked-slow-path pattern (see `back/src/db/blocks.rs`
/// §locked-tx exception in CLAUDE.md).
///
/// Idempotent under concurrency: two parallel callers requesting the
/// same (collection, view_type) converge on a single INSERT — the
/// `lock_block_in_tx` row-level lock on the parent collection serializes
/// the conditional insert.
///
/// The lazy-created view block carries `properties = { "viewType": "{wire}" }`
/// (no filters / sorts / groupBy) so an empty config round-trips to `{}`
/// per `ViewConfig::default()` (Story 2.4 §wire discipline).
///
/// **Uniqueness invariant**: at most one alive `collection-view` per
/// `(parent_id, viewType)`. Enforced HERE (service-layer locked check),
/// NOT via a partial unique index on the JSONB column — adding a
/// functional index `(parent_id, (properties->>'viewType')) WHERE alive
/// AND type = 'collection-view'` is feasible but adds a migration and a
/// per-row JSONB extraction on every block write. The cost isn't
/// justified when the locked check already closes the race.
pub async fn get_or_create_collection_view_by_view_type(
    pool: &PgPool,
    collection_id: Uuid,
    view_type: ViewType,
) -> Result<BlockRow, AppError> {
    let wire = view_type_wire_str(view_type);

    // Fast path — a matching view already exists, no lock needed.
    if let Some(existing) =
        blocks::find_collection_view_by_view_type(pool, collection_id, wire).await?
    {
        return Ok(existing);
    }

    // Slow path — lock the parent and check again (a concurrent caller
    // may have inserted the matching view between our check and the lock).
    let mut tx = pool.begin().await?;
    let parent = blocks::lock_block_in_tx(&mut tx, collection_id, BlockType::Collection).await?;

    if let Some(existing) =
        blocks::find_collection_view_by_view_type_in_tx(&mut tx, collection_id, wire).await?
    {
        tx.commit().await?;
        return Ok(existing);
    }

    // Inherit the parent's encryption tier (matches `get_or_create_default_view`).
    let tier = if parent.encryption_tier > 0 {
        parent.encryption_tier
    } else {
        DEFAULT_ENCRYPTION_TIER
    };
    let properties = serde_json::json!({ "viewType": wire });
    let created = blocks::create_block_in_tx(
        &mut tx,
        "collection-view",
        Some(collection_id),
        properties,
        tier,
    )
    .await?;
    tx.commit().await?;
    Ok(created)
}

/// Story 2.9 — atomically update the collection's `properties.activeViewType`,
/// preserving every other key. Mirrors `set_view_config`'s strip-then-merge
/// idiom so a concurrent schema mutation isn't clobbered by this PATCH.
///
/// Returns `NotFound` (Gap #13 — same shape as a missing block, no 403
/// leak) when the target id is absent OR not an alive `collection`.
pub async fn set_collection_active_view_type(
    pool: &PgPool,
    collection_id: Uuid,
    view_type: ViewType,
) -> Result<BlockRow, AppError> {
    // Type-check first — keeps the error shape consistent with Gap #13.
    let collection = blocks::get_block(pool, collection_id).await?;
    if collection.block_type != BlockType::Collection {
        return Err(AppError::NotFound(format!(
            "Block {collection_id} not found"
        )));
    }

    let wire = view_type_wire_str(view_type);
    let partial = serde_json::json!({ "activeViewType": wire });

    blocks::set_collection_active_view_type_raw(pool, collection_id, partial).await
}

/// List the filtered entries of a collection for the given view
/// config. The service layer re-validates the config against the
/// current schema — a stale subscription-driven refetch can carry a
/// config whose properties have since been renamed/removed.
///
/// Empty-config fast-path (AC3): when `filters`, `sorts`, and
/// `group_by` are all unset, delegate to Story 2.3's
/// `collection_service::list_entries` directly — reproduces Story 2.3's
/// codepath (including its type-check) bit-identically, independent of
/// the new SQL builder. Every non-resolver caller (tests, future REST
/// endpoints) traverses the same fast-path this way.
///
/// compute-columns: Formula / Rollup values are computed for `viewer`
/// and written into each row's `values`. Filters on computed columns
/// run in memory after the SQL pass; a sort on a computed column moves
/// the whole ordering in memory (`compute_service::sort_entries`, same
/// empties-last rule as the SQL builder).
pub async fn list_filtered_entries(
    pool: &PgPool,
    viewer: &Viewer,
    collection_id: Uuid,
    config: &ViewConfig,
) -> Result<Vec<BlockRow>, AppError> {
    let collection = blocks::get_block(pool, collection_id).await?;
    if collection.block_type != BlockType::Collection {
        return Err(AppError::NotFound(format!(
            "Collection {collection_id} not found"
        )));
    }
    let schema = collection_service::parse_schema(&collection.properties)?;
    if !config.is_default() {
        validate_view_config(&schema, config)?;
    }

    let resolve = |name: &str| -> Option<&Property> {
        let lower = name.to_lowercase();
        schema.iter().find(|p| p.name.to_lowercase() == lower)
    };
    let is_computed =
        |name: &str| resolve(name).is_some_and(|p| p.property_type.is_computed());
    let (computed_filters, stored_filters): (Vec<Filter>, Vec<Filter>) = config
        .filters
        .iter()
        .cloned()
        .partition(|f| is_computed(&f.property));
    let sort_in_memory = config.sorts.iter().any(|s| is_computed(&s.property));
    let stored_config = ViewConfig {
        view_type: config.view_type,
        filters: stored_filters,
        sorts: if sort_in_memory { vec![] } else { config.sorts.clone() },
        group_by: config.group_by.clone(),
    };

    let mut rows = if stored_config.is_default() {
        blocks::list_children_pages(pool, collection_id).await?
    } else {
        blocks::list_filtered_children_pages(pool, collection_id, &schema, &stored_config).await?
    };
    compute_service::compute_entries(pool, viewer, &schema, &mut rows).await?;

    if !computed_filters.is_empty() {
        let resolved: Vec<(String, &Filter)> = computed_filters
            .iter()
            .filter_map(|f| resolve(&f.property).map(|p| (p.name.clone(), f)))
            .collect();
        rows.retain(|row| {
            resolved.iter().all(|(name, f)| {
                compute_service::matches_filter(
                    compute_service::cell(row, name),
                    f.operator,
                    f.value.as_ref(),
                )
            })
        });
    }
    if sort_in_memory {
        compute_service::sort_entries(&schema, &mut rows, config.group_by.as_deref(), &config.sorts);
    }
    Ok(rows)
}

/// compute-columns — footer totals of a collection: for every column
/// that declares a `total`, the aggregate over the rows the given
/// filters keep (the rows the Table view shows). Keyed by canonical
/// column name.
pub async fn collection_totals(
    pool: &PgPool,
    viewer: &Viewer,
    collection_id: Uuid,
    filters: Vec<Filter>,
) -> Result<serde_json::Map<String, Value>, AppError> {
    let collection = blocks::get_block(pool, collection_id).await?;
    if collection.block_type != BlockType::Collection {
        return Err(AppError::NotFound(format!(
            "Collection {collection_id} not found"
        )));
    }
    let schema = collection_service::parse_schema(&collection.properties)?;
    let mut out = serde_json::Map::new();
    if !schema.iter().any(|p| p.total.is_some()) {
        return Ok(out);
    }
    let config = ViewConfig {
        filters,
        ..ViewConfig::default()
    };
    let rows = list_filtered_entries(pool, viewer, collection_id, &config).await?;
    for p in &schema {
        if let Some(f) = p.total {
            let v = compute_service::aggregate(
                rows.iter().map(|r| compute_service::cell(r, &p.name)),
                f,
            );
            out.insert(p.name.clone(), v);
        }
    }
    Ok(out)
}

/// Validate a view config against a schema; accumulate all errors
/// into a single `VALIDATION_ERROR` joined with `; ` so a UI can
/// surface every bad row at once.
pub(crate) fn validate_view_config(
    schema: &[Property],
    config: &ViewConfig,
) -> Result<(), AppError> {
    let mut errors: Vec<String> = Vec::new();

    for (idx, filter) in config.filters.iter().enumerate() {
        validate_filter(schema, filter, idx, &mut errors);
    }
    for (idx, sort) in config.sorts.iter().enumerate() {
        validate_sort(schema, sort, idx, &mut errors);
    }
    if let Some(group_by) = &config.group_by {
        validate_group_by(schema, group_by, config.view_type, &mut errors);
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(AppError::ValidationError(errors.join("; ")))
    }
}

fn validate_filter(schema: &[Property], filter: &Filter, idx: usize, errors: &mut Vec<String>) {
    let lower = filter.property.to_lowercase();
    let Some(property) = schema.iter().find(|p| p.name.to_lowercase() == lower) else {
        errors.push(format!(
            "Unknown property '{}' in filter #{}",
            filter.property,
            idx + 1
        ));
        return;
    };
    if let Err(msg) = filter.validate_value_against(property.property_type) {
        errors.push(format!("Filter on '{}': {}", property.name, msg));
    }
}

fn validate_sort(schema: &[Property], sort: &Sort, idx: usize, errors: &mut Vec<String>) {
    let lower = sort.property.to_lowercase();
    if !schema.iter().any(|p| p.name.to_lowercase() == lower) {
        errors.push(format!(
            "Unknown property '{}' in sort #{}",
            sort.property,
            idx + 1
        ));
    }
}

fn validate_group_by(
    schema: &[Property],
    group_by: &str,
    view_type: ViewType,
    errors: &mut Vec<String>,
) {
    let lower = group_by.to_lowercase();
    let Some(property) = schema.iter().find(|p| p.name.to_lowercase() == lower) else {
        errors.push(format!("Unknown property '{}' in groupBy", group_by));
        return;
    };
    // Story 2.6 — `groupBy` doubles as the date-axis selector for
    // Calendar. Calendar requires a Date property; every other view
    // (Table, Kanban) keeps the Story 2.4/2.5 rule of requiring a
    // Select property.
    //
    // Story 2.7 — Gallery (Story 2.7) supports optional Select-typed
    // grouping (cards split into sections per option). It intentionally
    // inherits the catch-all `_` arm below; setting groupBy to a
    // non-Select property still 400s, matching Table/Kanban semantics.
    //
    // Story 2.8 — Timeline reuses `groupBy` as the Date axis selector,
    // identical to Calendar. Explicit arm so a future reader doesn't
    // mistake Timeline's Date semantics for Gallery's catch-all Select.
    let (expected, expected_label) = match view_type {
        ViewType::Calendar => (PropertyType::Date, "date"),
        ViewType::Timeline => (PropertyType::Date, "date"),
        _ => (PropertyType::Select, "select"),
    };
    if property.property_type != expected {
        errors.push(format!(
            "groupBy: property '{}' must be of type '{}' (got '{}')",
            property.name,
            expected_label,
            property_type_label(property.property_type)
        ));
    }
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
            },
        ]
    }

    #[test]
    fn validate_view_config_accepts_minimal() {
        let schema = schema_fixture();
        let config = ViewConfig::default();
        validate_view_config(&schema, &config).unwrap();
    }

    #[test]
    fn validate_view_config_accepts_all_good() {
        let schema = schema_fixture();
        let config = ViewConfig {
            view_type: devotion_shared::models::view::ViewType::Table,
            filters: vec![Filter {
                property: "Amount".to_string(),
                operator: FilterOperator::Gt,
                value: Some(serde_json::json!(100)),
            }],
            sorts: vec![Sort {
                property: "Due".to_string(),
                direction: SortDirection::Asc,
            }],
            group_by: Some("Status".to_string()),
        };
        validate_view_config(&schema, &config).unwrap();
    }

    #[test]
    fn validate_view_config_case_insensitive_match() {
        let schema = schema_fixture();
        let config = ViewConfig {
            view_type: devotion_shared::models::view::ViewType::Table,
            filters: vec![Filter {
                property: "amount".to_string(),
                operator: FilterOperator::Gt,
                value: Some(serde_json::json!(100)),
            }],
            sorts: vec![Sort {
                property: "DUE".to_string(),
                direction: SortDirection::Asc,
            }],
            group_by: Some("status".to_string()),
        };
        validate_view_config(&schema, &config).unwrap();
    }

    #[test]
    fn validate_view_config_rejects_orphan_filter_property() {
        let schema = schema_fixture();
        let config = ViewConfig {
            view_type: devotion_shared::models::view::ViewType::Table,
            filters: vec![Filter {
                property: "Ghost".to_string(),
                operator: FilterOperator::Equals,
                value: Some(serde_json::json!("x")),
            }],
            sorts: vec![],
            group_by: None,
        };
        let err = validate_view_config(&schema, &config).unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(msg.contains("Ghost")),
            _ => panic!("expected ValidationError"),
        }
    }

    #[test]
    fn validate_view_config_rejects_orphan_sort_property() {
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
        let err = validate_view_config(&schema, &config).unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(msg.contains("Ghost")),
            _ => panic!("expected ValidationError"),
        }
    }

    #[test]
    fn validate_view_config_rejects_orphan_groupby() {
        let schema = schema_fixture();
        let config = ViewConfig {
            view_type: devotion_shared::models::view::ViewType::Table,
            filters: vec![],
            sorts: vec![],
            group_by: Some("Ghost".to_string()),
        };
        let err = validate_view_config(&schema, &config).unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(msg.contains("Ghost")),
            _ => panic!("expected ValidationError"),
        }
    }

    #[test]
    fn validate_view_config_rejects_groupby_on_non_select() {
        let schema = schema_fixture();
        let config = ViewConfig {
            view_type: devotion_shared::models::view::ViewType::Table,
            filters: vec![],
            sorts: vec![],
            group_by: Some("Amount".to_string()), // Number, not Select
        };
        let err = validate_view_config(&schema, &config).unwrap_err();
        match err {
            AppError::ValidationError(msg) => {
                assert!(msg.contains("select"), "message: {msg}");
                assert!(msg.contains("Amount"), "message: {msg}");
            }
            _ => panic!("expected ValidationError"),
        }
    }

    #[test]
    fn validate_view_config_rejects_incompatible_operator() {
        let schema = schema_fixture();
        let config = ViewConfig {
            view_type: devotion_shared::models::view::ViewType::Table,
            filters: vec![Filter {
                property: "Title".to_string(), // Text
                operator: FilterOperator::Gt,
                value: Some(serde_json::json!("x")),
            }],
            sorts: vec![],
            group_by: None,
        };
        let err = validate_view_config(&schema, &config).unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(msg.contains("not compatible")),
            _ => panic!("expected ValidationError"),
        }
    }

    #[test]
    fn validate_view_config_accumulates_multiple_errors() {
        let schema = schema_fixture();
        let config = ViewConfig {
            view_type: devotion_shared::models::view::ViewType::Table,
            filters: vec![
                Filter {
                    property: "Ghost1".to_string(),
                    operator: FilterOperator::Equals,
                    value: Some(serde_json::json!("x")),
                },
                Filter {
                    property: "Title".to_string(),
                    operator: FilterOperator::Gt, // incompatible with Text
                    value: Some(serde_json::json!("x")),
                },
            ],
            sorts: vec![Sort {
                property: "Ghost2".to_string(),
                direction: SortDirection::Asc,
            }],
            group_by: Some("Amount".to_string()), // non-Select
        };
        let err = validate_view_config(&schema, &config).unwrap_err();
        match err {
            AppError::ValidationError(msg) => {
                // All four issues mentioned, joined by ";"
                assert!(msg.contains("Ghost1"), "message: {msg}");
                assert!(msg.contains("Title") || msg.contains("not compatible"));
                assert!(msg.contains("Ghost2"));
                assert!(msg.contains("Amount"));
                assert!(msg.contains(';'));
            }
            _ => panic!("expected ValidationError"),
        }
    }

    #[test]
    fn default_view_properties_omits_empty_collections() {
        let props = default_view_properties();
        // Bit-identical to the BlockType::CollectionView default.
        assert_eq!(props, serde_json::json!({ "viewType": "table" }));
    }

    #[test]
    fn validate_view_config_accepts_is_empty_without_value() {
        let schema = schema_fixture();
        let config = ViewConfig {
            view_type: devotion_shared::models::view::ViewType::Table,
            filters: vec![Filter {
                property: "Status".to_string(),
                operator: FilterOperator::IsEmpty,
                value: None,
            }],
            sorts: vec![],
            group_by: None,
        };
        validate_view_config(&schema, &config).unwrap();
    }

    #[test]
    fn validate_view_config_rejects_value_on_is_empty() {
        let schema = schema_fixture();
        let config = ViewConfig {
            view_type: devotion_shared::models::view::ViewType::Table,
            filters: vec![Filter {
                property: "Status".to_string(),
                operator: FilterOperator::IsEmpty,
                value: Some(serde_json::json!("x")),
            }],
            sorts: vec![],
            group_by: None,
        };
        let err = validate_view_config(&schema, &config).unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(msg.contains("takes no value")),
            _ => panic!("expected ValidationError"),
        }
    }

    // ============================================================
    // Story 2.6 — Calendar viewType groupBy validation
    // ============================================================

    fn schema_with_date() -> Vec<Property> {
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
            },
        ]
    }

    #[test]
    fn validate_view_config_calendar_accepts_date_group_by() {
        let schema = schema_with_date();
        let config = ViewConfig {
            view_type: devotion_shared::models::view::ViewType::Calendar,
            filters: vec![],
            sorts: vec![],
            group_by: Some("Due".to_string()),
        };
        validate_view_config(&schema, &config).unwrap();
    }

    #[test]
    fn validate_view_config_calendar_rejects_select_group_by() {
        let schema = schema_with_date();
        let config = ViewConfig {
            view_type: devotion_shared::models::view::ViewType::Calendar,
            filters: vec![],
            sorts: vec![],
            // Status is Select; Calendar wants Date.
            group_by: Some("Status".to_string()),
        };
        let err = validate_view_config(&schema, &config).unwrap_err();
        match err {
            AppError::ValidationError(msg) => {
                assert!(msg.contains("date"), "msg: {msg}");
                assert!(msg.contains("Status"), "msg: {msg}");
            }
            _ => panic!("expected ValidationError"),
        }
    }

    #[test]
    fn validate_view_config_table_still_rejects_date_group_by() {
        // Regression gate — Table/Kanban must continue to reject
        // non-Select groupBy even after the Calendar carve-out.
        let schema = schema_with_date();
        let config = ViewConfig {
            view_type: devotion_shared::models::view::ViewType::Table,
            filters: vec![],
            sorts: vec![],
            group_by: Some("Due".to_string()),
        };
        let err = validate_view_config(&schema, &config).unwrap_err();
        match err {
            AppError::ValidationError(msg) => {
                // Both halves of the message must be correct: the
                // expected type ("select") AND the actual offending
                // type ("date") — otherwise a regression in the
                // expected-arm could pass with a generic "select"
                // hit anywhere in the string.
                assert!(msg.contains("select"), "msg: {msg}");
                assert!(msg.contains("date"), "msg: {msg}");
                assert!(msg.contains("Due"), "msg: {msg}");
            }
            _ => panic!("expected ValidationError"),
        }
    }

    // ============================================================
    // Story 2.7 — Gallery viewType groupBy validation
    // ============================================================

    #[test]
    fn validate_view_config_gallery_accepts_select_group_by() {
        // Gallery inherits the catch-all `_ => Select` arm. groupBy
        // pointing at a Select property is valid.
        let schema = schema_with_date();
        let config = ViewConfig {
            view_type: devotion_shared::models::view::ViewType::Gallery,
            filters: vec![],
            sorts: vec![],
            group_by: Some("Status".to_string()),
        };
        validate_view_config(&schema, &config).unwrap();
    }

    #[test]
    fn validate_view_config_gallery_rejects_date_group_by() {
        // Gallery rejects Date-typed groupBy (the Calendar carve-out
        // is the only Date-typed exception).
        let schema = schema_with_date();
        let config = ViewConfig {
            view_type: devotion_shared::models::view::ViewType::Gallery,
            filters: vec![],
            sorts: vec![],
            group_by: Some("Due".to_string()),
        };
        let err = validate_view_config(&schema, &config).unwrap_err();
        match err {
            AppError::ValidationError(msg) => {
                assert!(msg.contains("select"), "msg: {msg}");
                assert!(msg.contains("date"), "msg: {msg}");
                assert!(msg.contains("Due"), "msg: {msg}");
            }
            _ => panic!("expected ValidationError"),
        }
    }

    #[test]
    fn validate_view_config_gallery_with_no_group_by_passes() {
        // Gallery has no required axis property — the ungrouped
        // case is the common one and must pass validation.
        let schema = schema_with_date();
        let config = ViewConfig {
            view_type: devotion_shared::models::view::ViewType::Gallery,
            filters: vec![],
            sorts: vec![],
            group_by: None,
        };
        validate_view_config(&schema, &config).unwrap();
    }

    // ============================================================
    // Story 2.8 — Timeline viewType groupBy validation
    // ============================================================

    #[test]
    fn validate_view_config_timeline_accepts_date_group_by() {
        // Timeline mirrors Calendar: groupBy doubles as the Date
        // axis selector. Date-typed groupBy is the canonical case.
        let schema = schema_with_date();
        let config = ViewConfig {
            view_type: devotion_shared::models::view::ViewType::Timeline,
            filters: vec![],
            sorts: vec![],
            group_by: Some("Due".to_string()),
        };
        validate_view_config(&schema, &config).unwrap();
    }

    #[test]
    fn validate_view_config_timeline_rejects_select_group_by() {
        // Pointing Timeline's groupBy at a Select property must 400 —
        // Timeline requires a Date property.
        let schema = schema_with_date();
        let config = ViewConfig {
            view_type: devotion_shared::models::view::ViewType::Timeline,
            filters: vec![],
            sorts: vec![],
            group_by: Some("Status".to_string()),
        };
        let err = validate_view_config(&schema, &config).unwrap_err();
        match err {
            AppError::ValidationError(msg) => {
                assert!(msg.contains("date"), "msg: {msg}");
                assert!(msg.contains("select"), "msg: {msg}");
                assert!(msg.contains("Status"), "msg: {msg}");
            }
            _ => panic!("expected ValidationError"),
        }
    }

    #[test]
    fn validate_view_config_timeline_with_no_group_by_passes() {
        // Validation does not reject the missing-axis case — the
        // frontend surfaces the empty-state UI when no Date property
        // exists or none is selected.
        let schema = schema_with_date();
        let config = ViewConfig {
            view_type: devotion_shared::models::view::ViewType::Timeline,
            filters: vec![],
            sorts: vec![],
            group_by: None,
        };
        validate_view_config(&schema, &config).unwrap();
    }
}
