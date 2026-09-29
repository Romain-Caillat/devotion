//! Collection views — named, ordered, freely-created presentations of
//! one database (`databases/manage-named-views`).
//!
//! A view is a `collection-view` block under its collection. It carries
//! a `name`, a presentation (`viewType`), its own filters / sorts /
//! group-by, the columns it hides (`hiddenProperties`) and the Kanban
//! columns it hides (`hiddenOptions`, Select option ids). Tab order is
//! the block's `sort_order`. The collection remembers the open view as
//! `activeViewId`.
//!
//! Every mutation that depends on the set of views (create, duplicate,
//! reorder, delete, the lazy default) runs under a `FOR UPDATE` lock on
//! the parent collection, so two concurrent callers cannot both see
//! "no view yet", both append at the same position, or both delete the
//! second-to-last view.
//!
//! Layer ordering:
//! ```text
//! api (rest/collections.rs + graphql/mod.rs)
//!    ▼
//! services/view_service (validate + orchestrate)
//!    ▼
//! db/blocks (thin SQL primitives, kind-agnostic)
//! ```

use std::collections::HashSet;

use crate::db::blocks::{self, BlockRow};
use crate::error::AppError;
use crate::services::collection_service;
use crate::services::compute_service::{self, Viewer};
use crate::services::permission_service::PermissionGraph;
use crate::services::visibility_service;
use crate::services::wording;
use devotion_shared::DEFAULT_ENCRYPTION_TIER;
use devotion_shared::models::block::BlockType;
use devotion_shared::models::property::{Property, PropertyType};
use devotion_shared::models::view::{Filter, Sort, ViewConfig, ViewType, property_type_label};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

/// Safety belt on the number of views one database can hold. Real use
/// is a handful; the cap only bounds the reorder payload and the tab
/// strip.
pub const MAX_VIEWS_PER_COLLECTION: usize = 100;

/// Longest accepted view name, in characters.
pub const MAX_VIEW_NAME_CHARS: usize = 100;

/// Bound on the `hiddenProperties` list a client may send. Above the
/// schema's own cap, so a legitimate list never hits it.
const MAX_HIDDEN_PROPERTIES: usize = 256;

/// Bound on the `hiddenOptions` list (hidden Kanban columns). Above
/// what a schema can hold in practice.
const MAX_HIDDEN_OPTIONS: usize = 1024;

/// Map a `ViewType` enum to its canonical snake_case wire string.
pub(crate) fn view_type_wire_str(t: ViewType) -> &'static str {
    match t {
        ViewType::Table => "table",
        ViewType::Kanban => "kanban",
        ViewType::Calendar => "calendar",
        ViewType::Gallery => "gallery",
        ViewType::Timeline => "timeline",
    }
}

/// Default name of a new view: its presentation, as the old fixed tabs
/// labelled it (migration 013 names pre-existing views the same way).
pub(crate) fn view_type_label(t: ViewType) -> &'static str {
    match t {
        ViewType::Table => "Table",
        ViewType::Kanban => "Kanban",
        ViewType::Calendar => "Calendar",
        ViewType::Gallery => "Gallery",
        ViewType::Timeline => "Timeline",
    }
}

/// Trim and validate a user-supplied view name.
fn normalize_view_name(raw: &str) -> Result<String, AppError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(AppError::refused(
            "VALIDATION_ERROR_NAME_EMPTY",
            "View name cannot be empty",
        ));
    }
    if name.chars().any(char::is_control) {
        return Err(AppError::refused(
            "VALIDATION_ERROR_NAME_CONTROL_CHARS",
            "View name cannot contain control characters",
        ));
    }
    if name.chars().count() > MAX_VIEW_NAME_CHARS {
        return Err(AppError::refused(
            "VALIDATION_ERROR_NAME_TOO_LONG",
            format!("View name exceeds {MAX_VIEW_NAME_CHARS} characters"),
        )
        .with("max", MAX_VIEW_NAME_CHARS));
    }
    Ok(name.to_string())
}

/// Name given to a duplicate: "<name> (copy)", clipped so it still fits.
fn copy_name(original: &str, suffix: &str) -> String {
    let keep = MAX_VIEW_NAME_CHARS - suffix.chars().count();
    let base: String = original.chars().take(keep).collect();
    format!("{}{suffix}", base.trim_end())
}

/// A view block inherits its collection's tier so a view on a high-tier
/// database is never created at the weaker default.
fn inherited_tier(parent: &BlockRow) -> i16 {
    if parent.encryption_tier > 0 {
        parent.encryption_tier
    } else {
        DEFAULT_ENCRYPTION_TIER
    }
}

fn check_room(existing: usize) -> Result<(), AppError> {
    if existing >= MAX_VIEWS_PER_COLLECTION {
        return Err(AppError::refused(
            "VALIDATION_ERROR_TOO_MANY_VIEWS",
            format!("A database holds at most {MAX_VIEWS_PER_COLLECTION} views"),
        )
        .with("max", MAX_VIEWS_PER_COLLECTION));
    }
    Ok(())
}

/// Insert a view block at `sort_order` inside the caller's locked tx.
async fn insert_view_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    parent: &BlockRow,
    properties: serde_json::Value,
    sort_order: f64,
) -> Result<BlockRow, AppError> {
    let created = blocks::create_block_in_tx(
        tx,
        "collection-view",
        Some(parent.id),
        properties,
        inherited_tier(parent),
    )
    .await?;
    if sort_order == created.sort_order {
        return Ok(created);
    }
    blocks::set_block_sort_order_in_tx(tx, created.id, sort_order).await
}

/// Load a view and its collection id. Anything that is not an alive
/// `collection-view` with a parent is the same `NotFound` as a missing
/// block (no existence leak).
async fn load_view(pool: &PgPool, view_id: Uuid) -> Result<(BlockRow, Uuid), AppError> {
    let view = blocks::get_block(pool, view_id).await?;
    if view.block_type != BlockType::CollectionView {
        return Err(AppError::NotFound(format!("Block {view_id} not found")));
    }
    let parent_id = view
        .parent_id
        .ok_or_else(|| AppError::NotFound(format!("Block {view_id} not found")))?;
    Ok((view, parent_id))
}

async fn ensure_collection(pool: &PgPool, collection_id: Uuid) -> Result<BlockRow, AppError> {
    let collection = blocks::get_block(pool, collection_id).await?;
    if collection.block_type != BlockType::Collection {
        return Err(AppError::NotFound(format!(
            "Block {collection_id} not found"
        )));
    }
    Ok(collection)
}

/// Every view of a collection, in tab order. A collection with no view
/// at all (never opened, or created before views existed) gets a
/// default "Table" view on first read, so the caller always has one to
/// open.
///
/// New view blocks are registered in the permission graph after the
/// commit (single write source: SQL first, graph second); without it the
/// view would be invisible to the access gate until the next boot.
pub async fn list_views(
    pool: &PgPool,
    graph: &PermissionGraph,
    collection_id: Uuid,
) -> Result<Vec<BlockRow>, AppError> {
    ensure_collection(pool, collection_id).await?;
    let views = blocks::list_collection_views(pool, collection_id).await?;
    if !views.is_empty() {
        return Ok(views);
    }

    let mut tx = pool.begin().await?;
    let parent = blocks::lock_block_in_tx(&mut tx, collection_id, BlockType::Collection).await?;
    let views = blocks::list_collection_views_in_tx(&mut tx, collection_id).await?;
    if !views.is_empty() {
        tx.commit().await?;
        return Ok(views);
    }
    let properties = serde_json::json!({
        "viewType": view_type_wire_str(ViewType::Table),
        "name": view_type_label(ViewType::Table),
    });
    let created = insert_view_in_tx(&mut tx, &parent, properties, 0.0).await?;
    tx.commit().await?;
    graph.add_block(created.id, Some(collection_id)).await;
    Ok(vec![created])
}

/// Append a new, unconfigured view at the end of the tab strip. `name`
/// defaults to the presentation's label.
pub async fn create_view(
    pool: &PgPool,
    graph: &PermissionGraph,
    collection_id: Uuid,
    view_type: ViewType,
    name: Option<&str>,
) -> Result<BlockRow, AppError> {
    let name = match name {
        Some(raw) => normalize_view_name(raw)?,
        None => view_type_label(view_type).to_string(),
    };

    let mut tx = pool.begin().await?;
    let parent = blocks::lock_block_in_tx(&mut tx, collection_id, BlockType::Collection).await?;
    let views = blocks::list_collection_views_in_tx(&mut tx, collection_id).await?;
    check_room(views.len())?;
    let sort_order = views.last().map(|v| v.sort_order + 1.0).unwrap_or(0.0);
    let properties = serde_json::json!({
        "viewType": view_type_wire_str(view_type),
        "name": name,
    });
    let created = insert_view_in_tx(&mut tx, &parent, properties, sort_order).await?;
    tx.commit().await?;
    graph.add_block(created.id, Some(collection_id)).await;
    Ok(created)
}

/// Rename a view. Only the `name` key is written; configuration keys
/// are left alone.
pub async fn rename_view(pool: &PgPool, view_id: Uuid, name: &str) -> Result<BlockRow, AppError> {
    let name = normalize_view_name(name)?;
    load_view(pool, view_id).await?;
    blocks::merge_block_properties(pool, view_id, serde_json::json!({ "name": name })).await
}

/// Copy a view — presentation, filters, sorts, group-by, hidden
/// columns — into a new view placed right after it.
pub async fn duplicate_view(
    pool: &PgPool,
    graph: &PermissionGraph,
    view_id: Uuid,
    language: wording::Language,
) -> Result<BlockRow, AppError> {
    let (_, collection_id) = load_view(pool, view_id).await?;

    let mut tx = pool.begin().await?;
    let parent = blocks::lock_block_in_tx(&mut tx, collection_id, BlockType::Collection).await?;
    let views = blocks::list_collection_views_in_tx(&mut tx, collection_id).await?;
    // Re-read under the lock: the source may have been deleted since.
    let source_pos = views
        .iter()
        .position(|v| v.id == view_id)
        .ok_or_else(|| AppError::NotFound(format!("Block {view_id} not found")))?;
    check_room(views.len())?;

    let source = &views[source_pos];
    let mut properties = source.properties.clone();
    // A source still under its default name (stored in English, shown
    // in each reader's language) is copied under the copier's words.
    let view_type = stored_view_config(&source.properties).view_type;
    let source_name = match source.properties.get("name").and_then(|n| n.as_str()) {
        Some(name) if !name.trim().is_empty() && name != view_type_label(view_type) => {
            name.to_string()
        }
        _ => wording::view_type_label(language, view_type).to_string(),
    };
    if let Some(obj) = properties.as_object_mut() {
        obj.insert(
            "name".into(),
            serde_json::Value::String(copy_name(&source_name, wording::view_copy_suffix(language))),
        );
    }
    let created = blocks::create_block_in_tx(
        &mut tx,
        "collection-view",
        Some(collection_id),
        properties,
        inherited_tier(&parent),
    )
    .await?;

    let mut order: Vec<Uuid> = views.iter().map(|v| v.id).collect();
    order.insert(source_pos + 1, created.id);
    blocks::set_sort_orders_in_tx(&mut tx, &order).await?;
    tx.commit().await?;
    graph.add_block(created.id, Some(collection_id)).await;
    blocks::get_block(pool, created.id).await
}

/// Put a collection's views in the given order. `ordered` must name
/// every alive view of this collection exactly once — a partial list, a
/// duplicate, or a view from another database is refused, so a stale
/// client can never silently drop or steal a view.
pub async fn reorder_views(
    pool: &PgPool,
    collection_id: Uuid,
    ordered: &[Uuid],
) -> Result<Vec<BlockRow>, AppError> {
    if ordered.len() > MAX_VIEWS_PER_COLLECTION {
        return Err(AppError::refused(
            "VALIDATION_ERROR_TOO_MANY_VIEWS",
            format!("A database holds at most {MAX_VIEWS_PER_COLLECTION} views"),
        )
        .with("max", MAX_VIEWS_PER_COLLECTION));
    }
    let mut tx = pool.begin().await?;
    blocks::lock_block_in_tx(&mut tx, collection_id, BlockType::Collection).await?;
    let views = blocks::list_collection_views_in_tx(&mut tx, collection_id).await?;
    let current: HashSet<Uuid> = views.iter().map(|v| v.id).collect();
    let requested: HashSet<Uuid> = ordered.iter().copied().collect();
    if requested.len() != ordered.len() || requested != current {
        return Err(AppError::ValidationError(
            "viewIds must list every view of this database exactly once".into(),
        ));
    }
    blocks::set_sort_orders_in_tx(&mut tx, ordered).await?;
    tx.commit().await?;
    blocks::list_collection_views(pool, collection_id).await
}

/// Move a view to the trash. The last view of a database cannot be
/// deleted (there must always be something to open). If the deleted
/// view was the remembered one, the memory is cleared in the same
/// transaction and the database reopens on its first view.
pub async fn delete_view(pool: &PgPool, view_id: Uuid) -> Result<(), AppError> {
    let (_, collection_id) = load_view(pool, view_id).await?;

    let mut tx = pool.begin().await?;
    blocks::lock_block_in_tx(&mut tx, collection_id, BlockType::Collection).await?;
    let views = blocks::list_collection_views_in_tx(&mut tx, collection_id).await?;
    if !views.iter().any(|v| v.id == view_id) {
        return Err(AppError::NotFound(format!("Block {view_id} not found")));
    }
    if views.len() <= 1 {
        return Err(AppError::refused(
            "VALIDATION_ERROR_LAST_VIEW",
            "A database must keep at least one view",
        ));
    }
    blocks::soft_delete_leaf_in_tx(&mut tx, view_id).await?;
    blocks::remove_property_key_if_equals_in_tx(
        &mut tx,
        collection_id,
        "activeViewId",
        &view_id.to_string(),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Remember `view_id` as the open view of `collection_id`. The view must
/// be an alive view of THIS collection; anything else is `NotFound`.
pub async fn set_active_view(
    pool: &PgPool,
    collection_id: Uuid,
    view_id: Uuid,
) -> Result<BlockRow, AppError> {
    ensure_collection(pool, collection_id).await?;
    let belongs = match load_view(pool, view_id).await {
        Ok((_, parent)) => parent == collection_id,
        Err(AppError::NotFound(_)) => false,
        Err(e) => return Err(e),
    };
    if !belongs {
        return Err(AppError::NotFound(format!("Block {view_id} not found")));
    }
    let partial = serde_json::json!({ "activeViewId": view_id.to_string() });
    blocks::set_collection_active_view_raw(pool, collection_id, partial).await
}

/// Replace the filter / sort / group-by configuration and the hidden
/// columns of a view.
///
/// Validation (accumulated into a single `VALIDATION_ERROR`):
/// - Filter `property` must resolve to a schema entry (case-
///   insensitive); operator must be compatible with the property's
///   type; value must pass `Filter::validate_value_against`.
/// - Sort `property` must resolve.
/// - GroupBy, when set, must resolve AND be of the type the
///   presentation groups by.
///
/// Hidden columns are display-only and deliberately lenient: names that
/// no longer resolve are dropped instead of refused, so a column deleted
/// since cannot make every later filter edit fail. The title column is
/// never hidden. Hidden Kanban columns (`hidden.options`) are just as
/// lenient: ids that are no option of a Select column are dropped.
pub async fn update_view_config(
    pool: &PgPool,
    view_id: Uuid,
    new_config: ViewConfig,
    hidden: Hidden,
) -> Result<BlockRow, AppError> {
    let (_, parent_id) = load_view(pool, view_id).await?;
    let parent = blocks::get_block(pool, parent_id).await?;
    if parent.block_type != BlockType::Collection {
        return Err(AppError::NotFound(format!("Block {view_id} not found")));
    }
    let schema = collection_service::parse_schema(&parent.properties)?;
    let partial = config_partial(&schema, &new_config, &hidden)?;
    blocks::set_view_config(pool, view_id, partial).await
}

/// What a view hides: columns (property names) and, on a Kanban, board
/// columns (Select option ids).
#[derive(Debug, Default, Clone)]
pub struct Hidden {
    pub properties: Vec<String>,
    pub options: Vec<Uuid>,
}

/// Validate a view configuration against `schema` and build the partial
/// written by `blocks::set_view_config` (strip-then-merge on the config
/// keys). Shared by native views and linked views
/// (databases/embed-linked-views), whose settings have the same shape.
pub(crate) fn config_partial(
    schema: &[Property],
    new_config: &ViewConfig,
    hidden: &Hidden,
) -> Result<Value, AppError> {
    validate_view_config(schema, new_config)?;
    if hidden.properties.len() > MAX_HIDDEN_PROPERTIES {
        return Err(AppError::refused(
            "VALIDATION_ERROR_TOO_MANY_HIDDEN_COLUMNS",
            format!("hiddenProperties exceeds {MAX_HIDDEN_PROPERTIES} entries"),
        )
        .with("max", MAX_HIDDEN_PROPERTIES));
    }
    if hidden.options.len() > MAX_HIDDEN_OPTIONS {
        return Err(AppError::refused(
            "VALIDATION_ERROR_TOO_MANY_HIDDEN_OPTIONS",
            format!("hiddenOptions exceeds {MAX_HIDDEN_OPTIONS} entries"),
        )
        .with("max", MAX_HIDDEN_OPTIONS));
    }
    let hidden_options = canonical_hidden_options(schema, &hidden.options);
    let hidden = canonical_hidden_properties(schema, &hidden.properties);

    // Serialize the new config — `skip_serializing_if` on the struct
    // ensures empty Vecs / None group-by are absent from the output.
    let mut partial = serde_json::to_value(new_config)
        .map_err(|e| AppError::internal("Failed to serialize view config", e))?;

    // `viewType` is serialized OUT when it's the default (Table) to keep
    // `ViewConfig::default()` round-trip to `{}`, but the write MUST
    // always include it — otherwise the `set_view_config` strip list
    // wipes it from the stored JSONB.
    if let Some(obj) = partial.as_object_mut() {
        obj.insert(
            "viewType".to_string(),
            Value::String(view_type_wire_str(new_config.view_type).to_string()),
        );
        if !hidden.is_empty() {
            obj.insert("hiddenProperties".to_string(), serde_json::json!(hidden));
        }
        if !hidden_options.is_empty() {
            obj.insert(
                "hiddenOptions".to_string(),
                serde_json::json!(hidden_options),
            );
        }
    }
    Ok(partial)
}

/// The configuration keys of a stored view (`collection-view` or
/// `linked-view`): presentation, filters, sorts, group-by and hidden
/// columns, and nothing else (no `name`, no source id).
pub(crate) const CONFIG_KEYS: &[&str] = &[
    "viewType",
    "filters",
    "sorts",
    "groupBy",
    "hiddenProperties",
    "hiddenOptions",
];

/// Copy only the configuration keys of a stored view's properties.
pub(crate) fn config_keys_of(properties: &Value) -> serde_json::Map<String, Value> {
    let mut out = serde_json::Map::new();
    if let Some(obj) = properties.as_object() {
        for key in CONFIG_KEYS {
            if let Some(v) = obj.get(*key)
                && !v.is_null()
            {
                out.insert((*key).to_string(), v.clone());
            }
        }
    }
    out
}

/// Read the filter / sort / group-by configuration stored on a view.
/// Lenient: a key that no longer parses reads as absent, so a stale
/// stored config can never block creating an entry.
pub(crate) fn stored_view_config(properties: &Value) -> ViewConfig {
    let get = |key: &str| properties.get(key).cloned().unwrap_or(Value::Null);
    ViewConfig {
        view_type: serde_json::from_value(get("viewType")).unwrap_or_default(),
        filters: serde_json::from_value(get("filters")).unwrap_or_default(),
        sorts: serde_json::from_value(get("sorts")).unwrap_or_default(),
        group_by: serde_json::from_value(get("groupBy")).unwrap_or_default(),
    }
}

/// What a view's filters impose on a new entry without ambiguity
/// (databases/embed-linked-views, "Créer une fiche depuis une vue"):
/// `equals` on a text, number, date, checkbox, select or relation
/// column; `contains_all` on a multi-select (every value); `contains_any`
/// on a multi-select with exactly one value. Nothing else is guessed:
/// other operators, computed columns, and a column targeted by more than
/// one such filter (two `equals` cannot both hold) prefill nothing.
///
/// Returns the title (the first column lives in `properties.title`, not
/// in `values`) and the values keyed by canonical column name.
pub(crate) fn prefill_from_filters(
    schema: &[Property],
    filters: &[Filter],
) -> (Option<String>, serde_json::Map<String, Value>) {
    use devotion_shared::models::view::FilterOperator as Op;
    let mut found: Vec<(usize, Value)> = Vec::new();
    let mut count: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    for filter in filters {
        let lower = filter.property.to_lowercase();
        let Some(idx) = schema.iter().position(|p| p.name.to_lowercase() == lower) else {
            continue;
        };
        let ty = schema[idx].property_type;
        if ty.is_computed() {
            continue;
        }
        let Some(value) = filter.value.clone() else {
            continue;
        };
        let prefill = match (filter.operator, ty) {
            (
                Op::Equals,
                PropertyType::Text
                | PropertyType::Number
                | PropertyType::Date
                | PropertyType::Boolean
                | PropertyType::Select
                | PropertyType::Relation,
            ) => Some(value),
            (Op::ContainsAll, PropertyType::MultiSelect) => value
                .as_array()
                .filter(|a| !a.is_empty())
                .map(|_| value.clone()),
            (Op::ContainsAny, PropertyType::MultiSelect) => value
                .as_array()
                .filter(|a| a.len() == 1)
                .map(|_| value.clone()),
            _ => None,
        };
        if let Some(v) = prefill {
            *count.entry(idx).or_default() += 1;
            found.push((idx, v));
        }
    }
    let mut title = None;
    let mut values = serde_json::Map::new();
    for (idx, value) in found {
        if count.get(&idx) != Some(&1) {
            continue;
        }
        if idx == 0 {
            title = value.as_str().map(str::to_string);
        } else {
            values.insert(schema[idx].name.clone(), value);
        }
    }
    (title, values)
}

/// Resolve hidden column names against the schema: canonical casing,
/// no duplicates, unknown names and the title column (first property)
/// dropped, schema order.
fn canonical_hidden_properties(schema: &[Property], requested: &[String]) -> Vec<String> {
    let wanted: HashSet<String> = requested.iter().map(|n| n.to_lowercase()).collect();
    schema
        .iter()
        .skip(1)
        .filter(|p| wanted.contains(&p.name.to_lowercase()))
        .map(|p| p.name.clone())
        .collect()
}

/// Resolve hidden Kanban columns: ids that are an option of a Select
/// column of `schema` (any of them, so switching the grouped column and
/// back keeps the choice), no duplicates, request order.
fn canonical_hidden_options(schema: &[Property], requested: &[Uuid]) -> Vec<Uuid> {
    let known: HashSet<Uuid> = schema
        .iter()
        .filter(|p| p.property_type == PropertyType::Select)
        .flat_map(|p| p.options.iter().map(|o| o.id))
        .collect();
    let mut seen = HashSet::new();
    requested
        .iter()
        .copied()
        .filter(|id| known.contains(id) && seen.insert(*id))
        .collect()
}

/// The configuration keys of a stored view once `property` (deleted
/// from its database) is forgotten: filters and sorts on it dropped,
/// group-by cleared when it named it, the column no longer hidden, its
/// options no longer hidden Kanban columns. `None` when nothing named
/// it. Lenient on purpose: whatever else is stale in the view stays as
/// it is, so an unrelated old filter never blocks deleting a column.
pub(crate) fn config_forgetting_property(properties: &Value, property: &Property) -> Option<Value> {
    let mut config = config_keys_of(properties);
    let lower = property.name.to_lowercase();
    let names_it = |v: &Value| {
        v.get("property")
            .and_then(Value::as_str)
            .is_some_and(|n| n.to_lowercase() == lower)
    };
    let option_ids: HashSet<String> = property.options.iter().map(|o| o.id.to_string()).collect();
    let mut changed = false;
    for key in ["filters", "sorts"] {
        if let Some(Value::Array(list)) = config.get_mut(key) {
            let before = list.len();
            list.retain(|v| !names_it(v));
            changed |= list.len() != before;
        }
    }
    if config
        .get("groupBy")
        .and_then(Value::as_str)
        .is_some_and(|g| g.to_lowercase() == lower)
    {
        config.remove("groupBy");
        changed = true;
    }
    if let Some(Value::Array(list)) = config.get_mut("hiddenProperties") {
        let before = list.len();
        list.retain(|v| v.as_str().is_none_or(|n| n.to_lowercase() != lower));
        changed |= list.len() != before;
    }
    if let Some(Value::Array(list)) = config.get_mut("hiddenOptions") {
        let before = list.len();
        list.retain(|v| v.as_str().is_none_or(|id| !option_ids.contains(id)));
        changed |= list.len() != before;
    }
    changed.then_some(Value::Object(config))
}

/// Forget a deleted column in every view of `collection_id` and every
/// linked view of it, trashed ones included, inside the caller's
/// transaction. Only the views that named it are written.
pub(crate) async fn forget_property_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    collection_id: Uuid,
    property: &Property,
) -> Result<(), AppError> {
    let views = blocks::list_children_or_referrers_any_state_in_tx(
        tx,
        collection_id,
        "collection-view",
        crate::services::linked_view_service::WIRE,
        crate::services::linked_view_service::SOURCE_KEY,
    )
    .await?;
    for view in views {
        if let Some(partial) = config_forgetting_property(&view.properties, property) {
            blocks::set_view_config_any_state_in_tx(tx, view.id, partial).await?;
        }
    }
    Ok(())
}

/// List the filtered entries of a collection for the given view
/// config. The service layer re-validates the config against the
/// current schema — a stale subscription-driven refetch can carry a
/// config whose properties have since been renamed/removed.
///
/// Rows come back as `viewer` may see them: Relation links to entries
/// they cannot read are stripped (and read as empty by filters and
/// sorts) before any computed value is evaluated.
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
    let is_computed = |name: &str| resolve(name).is_some_and(|p| p.property_type.is_computed());
    let (computed_filters, stored_filters): (Vec<Filter>, Vec<Filter>) = config
        .filters
        .iter()
        .cloned()
        .partition(|f| is_computed(&f.property));
    let sort_in_memory = config.sorts.iter().any(|s| is_computed(&s.property));
    let stored_config = ViewConfig {
        view_type: config.view_type,
        filters: stored_filters,
        sorts: if sort_in_memory {
            vec![]
        } else {
            config.sorts.clone()
        },
        group_by: config.group_by.clone(),
    };

    // access/hide-inaccessible-objects: the SQL filters and sorts read a
    // link to an entry the viewer cannot see as an empty cell, and the
    // rows lose such links before anything is computed from them — so a
    // formula, a rollup, an in-memory filter or a total never counts or
    // reveals what the viewer cannot read.
    let rows = if stored_config.is_default() {
        blocks::list_children_pages(pool, collection_id).await?
    } else {
        let masked = visibility_service::hidden_relation_targets(
            pool,
            &viewer.graph,
            &viewer.caller,
            collection_id,
            &stored_config,
        )
        .await?;
        blocks::list_filtered_children_pages_masked(
            pool,
            collection_id,
            &schema,
            &stored_config,
            &masked,
        )
        .await?
    };
    let mut rows =
        visibility_service::hide_unreadable_relations(pool, &viewer.graph, &viewer.caller, rows)
            .await?;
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
        compute_service::sort_entries(
            &schema,
            &mut rows,
            config.group_by.as_deref(),
            &config.sorts,
        );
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
    fn hiding_too_many_columns_is_refused_with_its_limit() {
        let hidden = Hidden {
            properties: (0..=MAX_HIDDEN_PROPERTIES)
                .map(|i| format!("c{i}"))
                .collect(),
            options: vec![],
        };
        let err = config_partial(&schema_fixture(), &ViewConfig::default(), &hidden).unwrap_err();
        let refusal = err.as_refusal().expect("a refusal");
        assert_eq!(refusal.code, "VALIDATION_ERROR_TOO_MANY_HIDDEN_COLUMNS");
        assert_eq!(refusal.params["max"], MAX_HIDDEN_PROPERTIES);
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
