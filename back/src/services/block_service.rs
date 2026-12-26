use crate::db::blocks::{self, BlockRow};
use crate::error::AppError;
use crate::services::collection_service::Superseded;
use crate::services::permission_service::{self, PermissionGraph};
use crate::services::{
    history_service, linked_view_service, live_doc_service, view_service, wording,
};
use devotion_shared::models::block::BlockType;
use sqlx::PgPool;
use uuid::Uuid;

/// Story 4.2 hook — mirror the freshly-created block as an `owner`
/// tuple for its creator in the durable `permissions` table AND in the
/// in-memory graph. Tuple-insert failure is logged but does NOT roll
/// back the block insert (the block exists with no owner — recoverable
/// via Story 4.3's retroactive backfill or a future "claim orphaned"
/// admin flow).
async fn set_owner(
    pool: &PgPool,
    permission_graph: &PermissionGraph,
    block: &BlockRow,
    created_by: Uuid,
) {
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
            "permission_service::set_owner_on_create failed for block {} \
             (block created without owner tuple — recoverable): {e:?}",
            block.id
        );
    }
}

pub async fn create_page(
    pool: &PgPool,
    created_by: Uuid,
    permission_graph: &PermissionGraph,
) -> Result<BlockRow, AppError> {
    let properties = BlockType::Page.default_properties();
    let block = blocks::create_block(pool, "page", None, properties).await?;
    set_owner(pool, permission_graph, &block, created_by).await;
    Ok(block)
}

/// platform/work-offline — the one answer for an id that is not this
/// caller's replay. Byte-identical to `ensure_can_read`'s denial, so a
/// client-chosen id can never probe whether a block exists (404 on
/// deny, never a distinct 409).
pub fn replay_refused() -> AppError {
    AppError::NotFound("Block not found".into())
}

/// platform/work-offline — a create whose client-chosen id already
/// exists. The same author creating that page under the same parent,
/// still alive, is a replay (a lost response): the existing block is
/// the answer. Anything else (another author, another parent, another
/// kind, in the trash) is `replay_refused`.
pub fn resolve_replayed_create(
    existing: BlockRow,
    parent_id: Option<Uuid>,
    ident: blocks::NewBlockIdentity,
) -> Result<BlockRow, AppError> {
    let same = existing.alive
        && existing.block_type == BlockType::Page
        && existing.parent_id == parent_id
        && ident.created_by.is_some()
        && existing.created_by == ident.created_by;
    if same {
        Ok(existing)
    } else {
        Err(replay_refused())
    }
}

/// The insert found the id taken (`ON CONFLICT DO NOTHING`): a
/// concurrent replay committed first. Read what won and resolve it.
pub async fn resolve_lost_insert_race(
    pool: &PgPool,
    parent_id: Option<Uuid>,
    ident: blocks::NewBlockIdentity,
) -> Result<BlockRow, AppError> {
    let Some(id) = ident.id else {
        return Err(AppError::internal("insert returned no row", "no client id"));
    };
    match blocks::block_by_id_any_state(pool, id).await? {
        Some(row) => resolve_replayed_create(row, parent_id, ident),
        None => Err(replay_refused()),
    }
}

/// platform/work-offline — `create_page` / `create_child_page` with an
/// optional client-chosen id, idempotent for the same author and parent
/// (see `resolve_replayed_create`). Returns the page and whether this
/// call created it. The caller has already checked it may write under
/// `parent_id`; the parent must be an alive page (else 404).
pub async fn create_page_as(
    pool: &PgPool,
    id: Option<Uuid>,
    parent_id: Option<Uuid>,
    created_by: Uuid,
    permission_graph: &PermissionGraph,
) -> Result<(BlockRow, bool), AppError> {
    let ident = blocks::NewBlockIdentity {
        id,
        created_by: Some(created_by),
    };
    if let Some(id) = id
        && let Some(existing) = blocks::block_by_id_any_state(pool, id).await?
    {
        return resolve_replayed_create(existing, parent_id, ident).map(|row| (row, false));
    }
    if let Some(parent_id) = parent_id {
        let parent = blocks::get_block(pool, parent_id).await?;
        if parent.block_type != BlockType::Page {
            return Err(AppError::NotFound(format!("Block {parent_id} not found")));
        }
    }
    let mut tx = pool.begin().await?;
    let inserted = blocks::create_block_as_in_tx(
        &mut tx,
        ident,
        "page",
        parent_id,
        BlockType::Page.default_properties(),
    )
    .await?;
    let Some(block) = inserted else {
        drop(tx);
        return resolve_lost_insert_race(pool, parent_id, ident)
            .await
            .map(|row| (row, false));
    };
    tx.commit().await?;
    set_owner(pool, permission_graph, &block, created_by).await;
    Ok((block, true))
}

/// platform/import-existing-data — a page created directly under
/// `parent_id` (a page, or a database entry, which is a page too), owned
/// by its creator like any page. The parent must be an alive page;
/// anything else is `NotFound`. Type check only: the caller has already
/// checked it may write under the parent.
pub async fn create_child_page(
    pool: &PgPool,
    parent_id: Uuid,
    created_by: Uuid,
    permission_graph: &PermissionGraph,
) -> Result<BlockRow, AppError> {
    let parent = blocks::get_block(pool, parent_id).await?;
    if parent.block_type != BlockType::Page {
        return Err(AppError::NotFound(format!("Block {parent_id} not found")));
    }
    let properties = BlockType::Page.default_properties();
    let block = blocks::create_block(pool, "page", Some(parent_id), properties).await?;
    set_owner(pool, permission_graph, &block, created_by).await;
    Ok(block)
}

/// Story 3.1 — create a top-level dashboard block. Mirrors `create_page`
/// (single-line wrapper around `blocks::create_block` with the type
/// string and default properties seed). Dashboards live in the unified
/// `blocks` table alongside pages and collections; no separate storage,
/// no parallel realtime channel — the LISTEN/NOTIFY fan-out and the
/// `list_page_tree` aggregator already cover the new kind.
///
/// Story 4.2 — the dashboard is owned by its creator via an `owner`
/// tuple.
pub async fn create_dashboard(
    pool: &PgPool,
    created_by: Uuid,
    permission_graph: &PermissionGraph,
) -> Result<BlockRow, AppError> {
    let properties = BlockType::Dashboard.default_properties();
    let block = blocks::create_block(pool, "dashboard", None, properties).await?;
    set_owner(pool, permission_graph, &block, created_by).await;
    Ok(block)
}

/// dashboards/dashboards-from-agents — a dashboard made whole (title and
/// widgets, already checked) under an id its caller derives, so a replay
/// answers with the one made before.
pub async fn create_dashboard_as(
    pool: &PgPool,
    id: Uuid,
    state: serde_json::Value,
    created_by: Uuid,
    permission_graph: &PermissionGraph,
) -> Result<BlockRow, AppError> {
    let ident = blocks::NewBlockIdentity {
        id: Some(id),
        created_by: Some(created_by),
    };
    let mut tx = pool.begin().await?;
    let inserted = blocks::create_block_as_in_tx(&mut tx, ident, "dashboard", None, state).await?;
    tx.commit().await?;
    let block = match inserted {
        Some(block) => block,
        None => match blocks::block_by_id_any_state(pool, id).await? {
            Some(b)
                if b.alive
                    && b.block_type == BlockType::Dashboard
                    && b.created_by == Some(created_by) =>
            {
                b
            }
            _ => return Err(replay_refused()),
        },
    };
    set_owner(pool, permission_graph, &block, created_by).await;
    Ok(block)
}

/// Fetch any alive block by ID, regardless of its type.
///
/// Used by the generic `GET /api/blocks/{id}` REST handler so the same
/// endpoint can serve pages, collections, and any other top-level block
/// type. Type-specific endpoints (e.g. `get_page`) still apply their own
/// type check on top of this for the cases where the caller insists on a
/// particular block kind.
pub async fn get_block(pool: &PgPool, id: Uuid) -> Result<BlockRow, AppError> {
    blocks::get_block(pool, id).await
}

pub async fn delete_block(pool: &PgPool, id: Uuid) -> Result<(), AppError> {
    // Soft-delete works for both pages (move to trash) and content blocks
    let _block = blocks::get_block(pool, id).await?;
    blocks::soft_delete_block(pool, id).await
}

/// `author` is who makes the edit; it is credited in the page history.
pub async fn update_block_properties(
    pool: &PgPool,
    id: Uuid,
    properties: serde_json::Value,
    author: Uuid,
) -> Result<BlockRow, AppError> {
    update_block_properties_from(pool, id, properties, None, author).await
}

/// `update_block_properties` from a writer that says which page body
/// its `content` was edited from (`base_content`): on a page edited
/// live, only its own changes are merged in
/// (editor/anchor-live-editing-server-side).
pub async fn update_block_properties_from(
    pool: &PgPool,
    id: Uuid,
    properties: serde_json::Value,
    base_content: Option<Vec<serde_json::Value>>,
    author: Uuid,
) -> Result<BlockRow, AppError> {
    let base = WriteBase {
        content: base_content,
        title: None,
    };
    update_block_properties_on(pool, id, properties, base, author)
        .await
        .map(|(row, _)| row)
}

/// What a generic PATCH was edited on (`base` next to `properties`).
#[derive(Debug, Default)]
pub struct WriteBase {
    /// The body the writer edited (live pages merge only its changes).
    pub content: Option<Vec<serde_json::Value>>,
    /// platform/work-offline — the title the writer edited. A page title
    /// changed since is still overwritten (last writer wins); the
    /// overwritten title comes back as `superseded` and stays in history.
    pub title: Option<String>,
}

/// `update_block_properties_from` with a full `WriteBase`; returns the
/// block and what it overwrote that was not the writer's base
/// (`cell: "title"`).
pub async fn update_block_properties_on(
    pool: &PgPool,
    id: Uuid,
    properties: serde_json::Value,
    base: WriteBase,
    author: Uuid,
) -> Result<(BlockRow, Vec<Superseded>), AppError> {
    let block = blocks::get_block(pool, id).await?;
    if let Some(obj) = properties.as_object() {
        validate_property_keys(obj)?;
        validate_type_constraints(obj, &block)?;
        validate_field_values(obj)?;
    }
    let base_title = base.title.as_deref();
    // editor/anchor-live-editing-server-side — a page body has one
    // write source: its live document once it has one
    // (`live_doc_service::LiveDocs::write_body`). The other keys take
    // the ordinary path first.
    if block.block_type == BlockType::Page
        && let Some(content) = properties.get("content").cloned()
    {
        let mut others = properties;
        if let Some(obj) = others.as_object_mut() {
            obj.remove("content");
        }
        let mut superseded = Vec::new();
        if others.as_object().is_some_and(|o| !o.is_empty()) {
            superseded = write_page_properties(pool, id, others, base_title, author)
                .await?
                .1;
        }
        let nodes = content.as_array().cloned().unwrap_or_default();
        let row = live_doc_service::LiveDocs::global()
            .write_body(pool, id, base.content.as_deref(), &nodes, author)
            .await?;
        return Ok((row, superseded));
    }
    if block.block_type != BlockType::Page {
        return Ok((
            blocks::merge_block_properties(pool, id, properties).await?,
            Vec::new(),
        ));
    }
    write_page_properties(pool, id, properties, base_title, author).await
}

/// A page's properties other than its body. With `base_title`, a title
/// that moved since the writer read it is reported as superseded.
async fn write_page_properties(
    pool: &PgPool,
    id: Uuid,
    properties: serde_json::Value,
    base_title: Option<&str>,
    author: Uuid,
) -> Result<(BlockRow, Vec<Superseded>), AppError> {
    if !history_service::touches_history(&properties) {
        return Ok((
            blocks::merge_block_properties(pool, id, properties).await?,
            Vec::new(),
        ));
    }
    // editor/restore-page-history — the write and its version commit
    // together, under the page's row lock so concurrent saves cannot
    // both open a version.
    let mut tx = pool.begin().await?;
    let before = blocks::lock_block_in_tx(&mut tx, id, BlockType::Page).await?;
    let mut superseded = Vec::new();
    let new_title = properties.get("title").and_then(|t| t.as_str());
    if let (Some(base), Some(new)) = (base_title, new_title) {
        let current = before
            .properties
            .get("title")
            .and_then(|t| t.as_str())
            .unwrap_or("");
        if current != base && current != new {
            superseded.push(Superseded {
                cell: "title".into(),
                server_value: serde_json::Value::String(current.to_string()),
            });
        }
    }
    let updated = blocks::merge_block_properties_in_tx(&mut tx, id, properties).await?;
    if superseded.is_empty() {
        history_service::record_in_tx(&mut tx, &before, &updated.properties, author).await?;
    } else {
        history_service::record_superseding_in_tx(&mut tx, &before, &updated.properties, author)
            .await?;
    }
    tx.commit().await?;
    Ok((updated, superseded))
}

type PropMap = serde_json::Map<String, serde_json::Value>;

/// Reject unknown keys and block any attempt to PATCH `schema` through
/// the generic properties endpoint. `schema` is restricted to
/// `collection_service::add_property`, which wraps read + validate +
/// write in a `SELECT FOR UPDATE` transaction; a generic PATCH would
/// bypass that lock and re-expose the lost-update race.
fn validate_property_keys(obj: &PropMap) -> Result<(), AppError> {
    for key in obj.keys() {
        match key.as_str() {
            "title" | "rich_text" | "level" | "language" | "icon" | "content" | "favoritedAt"
            | "cover" | "layout" | "pageWidth" | "offline" | "documentAutoCreate"
            | "calendarEvent" => {}
            "schema" => {
                return Err(AppError::ValidationError(
                    "Schema cannot be updated through PATCH /api/blocks/{id}; use POST /api/blocks/{id}/properties".into(),
                ));
            }
            // global-query/save-global-views — a saved view's query has
            // one validated write path; a generic PATCH would store an
            // unchecked one.
            "query" => {
                return Err(AppError::ValidationError(
                    "A view's query cannot be updated through PATCH /api/blocks/{id}; use PUT /api/global-views/{id}/query".into(),
                ));
            }
            // databases/embed-linked-views — the database a linked view
            // shows never changes (remove the view, insert a new one).
            "sourceCollectionId" => {
                return Err(AppError::ValidationError(
                    "A linked view's source database cannot be changed".into(),
                ));
            }
            _ => {
                return Err(AppError::ValidationError(format!(
                    "Unknown property: {key}"
                )));
            }
        }
    }
    Ok(())
}

/// Cross-validate that type-scoped keys only appear on the right block
/// type (e.g. `level` on headings, `language` on code, `content` on
/// pages). Keeps the per-key logic flat instead of nesting inside the
/// top-level validator.
fn validate_type_constraints(obj: &PropMap, block: &BlockRow) -> Result<(), AppError> {
    // databases/embed-linked-views — a linked view has no title, icon or
    // body of its own, and its settings have one validated write path
    // (`linked_view_service::update_config`). Defence in depth with the
    // dedicated body, which refuses unknown fields.
    if block.block_type == BlockType::LinkedView && !obj.is_empty() {
        return Err(AppError::ValidationError(
            "A linked view cannot be updated through PATCH /api/blocks/{id}; use PATCH /api/blocks/{id}/linked-view-config".into(),
        ));
    }
    let check = |key: &str, expected: BlockType| -> Result<(), AppError> {
        if obj.contains_key(key) && block.block_type != expected {
            return Err(AppError::ValidationError(format!(
                "Property '{key}' is not valid for block type '{}'",
                block.block_type
            )));
        }
        Ok(())
    };
    check("level", BlockType::Heading)?;
    check("language", BlockType::Code)?;
    check("content", BlockType::Page)?;
    // Story 3.1: `layout` is the dashboard widget-layout array.
    // Reject attempts to set it on any other block kind so a stray
    // PATCH cannot smuggle dashboard semantics onto a page or
    // collection.
    check("layout", BlockType::Dashboard)?;
    check("pageWidth", BlockType::Page)?;
    // platform/work-offline — a database's replication policy.
    check("offline", BlockType::Collection)?;
    // capture/photograph-documents — "create alone when everything is sure".
    check("documentAutoCreate", BlockType::Collection)?;
    // calendar-server/enrich-calendar-events — what its events carry.
    check("calendarEvent", BlockType::Collection)?;
    Ok(())
}

/// Longest title a block may carry.
pub const MAX_TITLE_CHARS: usize = 512;

/// Shape/length checks for individual field values. The title length
/// cap is our only "hard" rule here; array shape checks guard against
/// accidentally persisting a scalar where the renderer expects a list.
fn validate_field_values(obj: &PropMap) -> Result<(), AppError> {
    // platform/work-offline — same rule as the dedicated route
    // (`collection_service::set_offline_policy`), through the one shared
    // parser: only the three policies, never `null`.
    if let Some(policy) = obj.get("offline")
        && devotion_shared::models::offline::OfflinePolicy::from_json(policy).is_none()
    {
        return Err(AppError::ValidationError(
            "offline must be one of 'always', 'visited', 'never'".into(),
        ));
    }
    // capture/photograph-documents — same rule as the dedicated route
    // (`collection_service::set_document_auto_create`): a boolean only.
    if let Some(v) = obj.get("documentAutoCreate")
        && !v.is_boolean()
    {
        return Err(AppError::ValidationError(
            "documentAutoCreate must be a boolean".into(),
        ));
    }
    if let Some(v) = obj.get("calendarEvent")
        && !v.is_null()
        && crate::services::caldav_service::EventDetails::from_json(v).is_none()
    {
        return Err(AppError::ValidationError(
            "calendarEvent is {location?, description?, alarmMinutes? (0 to 10080)}".into(),
        ));
    }
    if let Some(title) = obj.get("title") {
        let title_str = title
            .as_str()
            .ok_or_else(|| AppError::ValidationError("title must be a string".into()))?;
        if title_str.chars().count() > MAX_TITLE_CHARS {
            return Err(AppError::refused(
                "VALIDATION_ERROR_TITLE_TOO_LONG",
                format!("Title exceeds {MAX_TITLE_CHARS} characters"),
            )
            .with("max", MAX_TITLE_CHARS));
        }
    }
    if let Some(rt) = obj.get("rich_text")
        && !rt.is_array()
    {
        return Err(AppError::ValidationError(
            "rich_text must be an array".into(),
        ));
    }
    if let Some(content) = obj.get("content")
        && !content.is_array()
    {
        return Err(AppError::ValidationError("content must be an array".into()));
    }
    // Story 3.2: `layout` MUST be a Vec<WidgetLayoutEntry>. Defence-in-
    // depth on top of the canonical write path
    // (`widget_service::{add,patch,remove}_widget`) — those routes
    // already validate the per-(widget_type, data_source_id) tuple
    // against the DB. The check here exists so a hand-crafted
    // `PATCH /api/blocks/{id}` cannot smuggle a malformed layout
    // through the generic endpoint.
    //
    // Per-entry rules (each emits a distinct error needle so
    // `error::classify_validation` dispatches a specific code):
    //   - shape: must deserialise as `WidgetLayoutEntry`
    //   - geometry: x/y/w/h ≤ 11 (12-col grid); w·h ≥ 1 (no zero-sized)
    //   - tuple: Text → dataSourceId == None; others → Some
    //   - id-uniqueness: no two entries share an id
    //
    // Empty array passes vacuously — Story 3.1's `layout: []` seed
    // round-trips unchanged.
    if let Some(layout) = obj.get("layout") {
        validate_layout_value(layout)?;
    }
    // Page body width. Absent means full width (the default).
    if let Some(width) = obj.get("pageWidth")
        && !matches!(width.as_str(), Some("normal" | "full"))
    {
        return Err(AppError::ValidationError(
            "pageWidth must be \"normal\" or \"full\"".into(),
        ));
    }
    Ok(())
}

/// Story 3.2 + 3.3 — the per-entry validator extracted as a free
/// function so the unit tests can target it directly without going
/// through the full `update_block_properties` pipeline.
///
/// Story 3.3 extends the validator with shape-only per-type config
/// rules (Text/Metrics/Calendar/List). The deeper "column exists +
/// has the right type" checks stay in `widget_service` (they need a DB
/// lookup); the rules here are the malicious / hand-crafted-PATCH
/// gate. Same defence-in-depth posture as Story 3.2.
pub(crate) fn validate_layout_value(layout: &serde_json::Value) -> Result<(), AppError> {
    use devotion_shared::models::widget::{WidgetLayoutEntry, WidgetType};

    const MAX_TEXT_MARKDOWN_CHARS: usize = 10_000;
    const MAX_TEXT_MARKDOWN_BYTES: usize = MAX_TEXT_MARKDOWN_CHARS * 4;
    const MAX_PROPERTY_NAME_CHARS: usize = 128;

    let arr = layout.as_array().ok_or_else(|| {
        AppError::ValidationError("Layout entry has invalid shape: layout must be an array".into())
    })?;
    let mut seen_ids = std::collections::HashSet::with_capacity(arr.len());
    for (i, raw) in arr.iter().enumerate() {
        // Shape: deserialise into the typed struct. Review patch (P17)
        // — DON'T leak the raw serde message (it embeds internal struct
        // field names like `expected a UUID at line 1 column N`). The
        // log captures details for ops; the wire stays terse.
        let entry: WidgetLayoutEntry = serde_json::from_value(raw.clone()).map_err(|e| {
            tracing::debug!(index = i, error = %e, "Layout entry shape mismatch");
            AppError::ValidationError(format!("Layout entry has invalid shape at index {i}"))
        })?;
        validate_geometry_fields(entry.x, entry.y, entry.w, entry.h, i)?;
        // Tuple validation: Text → no source, others → required source.
        match (entry.widget_type, entry.data_source_id) {
            (WidgetType::Question | WidgetType::Live | WidgetType::Plugin, Some(_)) => {
                return Err(AppError::refused(
                    "VALIDATION_ERROR_WIDGET_DATA_SOURCE_FORBIDDEN",
                    format!("Layout entry {i}: this widget has no dataSourceId"),
                ));
            }
            (WidgetType::Question | WidgetType::Live | WidgetType::Plugin, None) => {}
            (WidgetType::Text, Some(_)) => {
                return Err(AppError::ValidationError(format!(
                    "Layout entry has invalid type at index {i}: Text widget must not have a dataSourceId"
                )));
            }
            (WidgetType::Text, None) => {}
            (_, None) => {
                return Err(AppError::ValidationError(format!(
                    "Layout entry has invalid type at index {i}: non-text widget must have a dataSourceId"
                )));
            }
            (_, Some(_)) => {}
        }
        // Id-uniqueness.
        if !seen_ids.insert(entry.id) {
            return Err(AppError::ValidationError(format!(
                "Layout has duplicate widget id {}",
                entry.id
            )));
        }
        // Story 3.3 — per-type config shape (no DB lookup; the deeper
        // "column exists + has the right type" check lives in
        // widget_service::validate_new_widget). The needles match the
        // widget_service ones so error::classify_validation routes the
        // SAME code (`WIDGET_CONFIG_*`).
        //
        // `config: null` is treated as `{}` here, matching the shared
        // crate's `#[serde(default = "empty_object")]` posture. Without
        // this, a generic-PATCH payload that explicitly passes null
        // would fail with "must be an object" while the same payload
        // routed through `WidgetLayoutEntry` deserialise (the typed
        // widget endpoints) would accept it as the empty object.
        let empty_obj = serde_json::Map::new();
        let cfg = if entry.config.is_null() {
            &empty_obj
        } else {
            entry.config.as_object().ok_or_else(|| {
                AppError::ValidationError(format!(
                    "Widget config {kind} shape: must be an object (entry index {i})",
                    kind = match entry.widget_type {
                        WidgetType::Text => "text",
                        WidgetType::List => "list",
                        WidgetType::Metrics => "metrics",
                        WidgetType::Calendar => "calendar",
                        WidgetType::Question => "question",
                        WidgetType::Live => "live",
                        WidgetType::Plugin => "plugin",
                    }
                ))
            })?
        };
        match entry.widget_type {
            WidgetType::Question => crate::services::widget_service::check_question_config(cfg)?,
            WidgetType::Live => crate::services::widget_service::check_live_config(cfg)?,
            WidgetType::Plugin => crate::services::widget_service::check_plugin_config(cfg)?,
            WidgetType::Text => {
                // Exact key set: { markdown }.
                if cfg.len() != 1 || !cfg.contains_key("markdown") {
                    return Err(AppError::ValidationError(format!(
                        "Widget config text shape: keys must be exactly {{markdown}} (entry index {i})"
                    )));
                }
                let md = cfg.get("markdown").and_then(|v| v.as_str()).ok_or_else(|| {
                    AppError::ValidationError(format!(
                        "Widget config text shape: 'markdown' must be a string (entry index {i})"
                    ))
                })?;
                if md.chars().count() > MAX_TEXT_MARKDOWN_CHARS {
                    return Err(AppError::ValidationError(format!(
                        "Widget config text shape: 'markdown' exceeds {MAX_TEXT_MARKDOWN_CHARS} characters (entry index {i})"
                    )));
                }
                if md.len() > MAX_TEXT_MARKDOWN_BYTES {
                    return Err(AppError::ValidationError(format!(
                        "Widget config text shape: 'markdown' exceeds {MAX_TEXT_MARKDOWN_BYTES} bytes (entry index {i})"
                    )));
                }
            }
            WidgetType::List => {
                if !cfg.is_empty() {
                    return Err(AppError::ValidationError(format!(
                        "Widget config list shape: must be the empty object (entry index {i})"
                    )));
                }
            }
            WidgetType::Metrics => {
                if cfg.len() != 2 || !cfg.contains_key("aggregate") || !cfg.contains_key("property")
                {
                    return Err(AppError::ValidationError(format!(
                        "Widget config metrics shape: keys must be exactly {{aggregate, property}} (entry index {i})"
                    )));
                }
                let aggregate = cfg.get("aggregate").and_then(|v| v.as_str()).ok_or_else(|| {
                    AppError::ValidationError(format!(
                        "Widget config metrics shape: 'aggregate' must be a string (entry index {i})"
                    ))
                })?;
                if !matches!(aggregate, "count" | "sum" | "avg" | "min" | "max") {
                    return Err(AppError::ValidationError(format!(
                        "Widget config metrics shape: 'aggregate' must be one of count|sum|avg|min|max (entry index {i})"
                    )));
                }
                match (aggregate, cfg.get("property")) {
                    ("count", Some(serde_json::Value::Null)) => {}
                    ("count", _) => {
                        return Err(AppError::ValidationError(format!(
                            "Widget config metrics shape: 'property' must be null when aggregate=count (entry index {i})"
                        )));
                    }
                    (_, Some(serde_json::Value::String(name))) => {
                        if name.is_empty() || name.chars().count() > MAX_PROPERTY_NAME_CHARS {
                            return Err(AppError::ValidationError(format!(
                                "Widget config metrics shape: 'property' must be 1..={MAX_PROPERTY_NAME_CHARS} chars (entry index {i})"
                            )));
                        }
                    }
                    (_, Some(serde_json::Value::Null)) => {
                        return Err(AppError::ValidationError(format!(
                            "Widget config metrics shape: 'property' is required when aggregate={aggregate} (entry index {i})"
                        )));
                    }
                    _ => {
                        return Err(AppError::ValidationError(format!(
                            "Widget config metrics shape: 'property' must be a string or null (entry index {i})"
                        )));
                    }
                }
            }
            WidgetType::Calendar => {
                if cfg.len() != 1 || !cfg.contains_key("dateProperty") {
                    return Err(AppError::ValidationError(format!(
                        "Widget config calendar shape: keys must be exactly {{dateProperty}} (entry index {i})"
                    )));
                }
                match cfg.get("dateProperty") {
                    Some(serde_json::Value::Null) => {}
                    Some(serde_json::Value::String(name)) => {
                        if name.is_empty() || name.chars().count() > MAX_PROPERTY_NAME_CHARS {
                            return Err(AppError::ValidationError(format!(
                                "Widget config calendar shape: 'dateProperty' must be 1..={MAX_PROPERTY_NAME_CHARS} chars (entry index {i})"
                            )));
                        }
                    }
                    _ => {
                        return Err(AppError::ValidationError(format!(
                            "Widget config calendar shape: 'dateProperty' must be a string or null (entry index {i})"
                        )));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Story 3.4 — shared geometry validator used by `validate_layout_value`
/// (defence-in-depth on the generic PATCH side door) AND by
/// `widget_service::patch_layout` (the canonical bulk-geometry endpoint).
/// Any future tightening lands here once.
///
/// Rules (per-axis caps + 12-col grid boundary):
///   - `x ≤ 11` (0-indexed column origin within the 12-col grid)
///   - `y ≤ 11` (0-indexed row origin)
///   - `w ≥ 1 && w ≤ 4` (resize cap from epic AC: "1×1 to 4×4")
///   - `h ≥ 1 && h ≤ 4`
///   - `x + w*3 ≤ 12` — at render time `w` maps to 3 columns per unit
///     (Story 3.3 rendering rule); the boundary check uses the same
///     unit conversion so a `(x=5, w=4)` widget cannot persist (would
///     render at columns 6..18, off-grid by 6). This REPLACES the
///     historical `x + w ≤ 12` rule from Story 3.2 which never received
///     the matching update when 3.3 introduced the 3-col-unit rendering.
///   - `y + h ≤ 12` — `h` is 1:1 with rows; rule unchanged from Story 3.2.
///
/// Uses `u16` arithmetic for the boundary check so an adversarial `u8`
/// payload (`255 + 1`) does not wrap silently.
pub(crate) fn validate_geometry_fields(
    x: u8,
    y: u8,
    w: u8,
    h: u8,
    index: usize,
) -> Result<(), AppError> {
    if x > 11 || y > 11 {
        return Err(AppError::ValidationError(format!(
            "Layout entry has out-of-range geometry at index {index}: x and y must each be ≤ 11"
        )));
    }
    if w == 0 || h == 0 {
        return Err(AppError::ValidationError(format!(
            "Layout entry has out-of-range geometry at index {index}: w and h must be ≥ 1"
        )));
    }
    if w > 4 || h > 4 {
        return Err(AppError::ValidationError(format!(
            "Layout entry has out-of-range geometry at index {index}: w and h must each be ≤ 4 (1×1 to 4×4)"
        )));
    }
    if x as u16 + (w as u16) * 3 > 12 {
        return Err(AppError::ValidationError(format!(
            "Layout entry has out-of-range geometry at index {index}: x + w*3 must be ≤ 12 (12-col grid)"
        )));
    }
    if y as u16 + h as u16 > 12 {
        return Err(AppError::ValidationError(format!(
            "Layout entry has out-of-range geometry at index {index}: y + h must be ≤ 12"
        )));
    }
    Ok(())
}

/// Sort key of the tree's paging order (roots first); see
/// `db::blocks::list_page_tree_after`. `sort_order` travels as its bit
/// pattern: a float printed then parsed back may land one step away
/// (reorder midpoints are exactly such floats), which would skip or
/// repeat a row at a page boundary, and a non-finite one would not
/// survive JSON at all.
pub type TreeKey = (bool, u64, Uuid);

pub fn tree_key(row: &BlockRow) -> TreeKey {
    (row.parent_id.is_some(), row.sort_order.to_bits(), row.id)
}

pub async fn list_page_tree_after(
    pool: &PgPool,
    after: Option<TreeKey>,
    limit: i64,
) -> Result<Vec<BlockRow>, AppError> {
    let after = after.map(|(nested, bits, id)| (nested, f64::from_bits(bits), id));
    blocks::list_page_tree_after(pool, after, limit).await
}

/// Sort key of the trash's paging order (most recent first).
pub type TrashKey = (chrono::DateTime<chrono::Utc>, Uuid);

pub fn trash_key(row: &BlockRow) -> TrashKey {
    (row.updated_at, row.id)
}

pub async fn list_trashed_pages(
    pool: &PgPool,
    after: Option<TrashKey>,
    limit: i64,
) -> Result<Vec<BlockRow>, AppError> {
    blocks::list_trashed_pages(pool, after, limit).await
}

pub async fn restore_page(
    pool: &PgPool,
    id: Uuid,
    graph: &PermissionGraph,
) -> Result<BlockRow, AppError> {
    let (restored, cascaded) = blocks::restore_block(pool, id).await?;
    // Story 4.3 — re-add the block to the in-memory parents map.
    // The block's existing owner tuple is preserved (soft-delete
    // doesn't drop tuples; only `permanent_delete_block` does), so
    // no new tuple insert is needed.
    //
    // `databases/nest-in-pages` — and re-add every descendant the
    // trash cascade brought back with it. `build_from_db` populates
    // `parents` from alive rows only, so a restart taken while the
    // subtree was in the trash leaves those descendants unknown to
    // the graph. A database's entries hold no tuple of their own
    // (they inherit from the collection), so an unknown entry is an
    // entry `can_access` refuses — which today silences realtime on
    // it, and 404s it the day the read guard lands.
    graph.add_block(restored.id, restored.parent_id).await;
    for &(child_id, child_parent) in &cascaded {
        graph.add_block(child_id, child_parent).await;
    }
    Ok(restored)
}

/// `databases/nest-in-pages` — the hard delete now removes the whole
/// subtree (a page's nested databases, their entries, sub-pages), so the
/// permission-tuple / share-token / in-memory-graph cleanup below runs
/// over **every** deleted id, not just the root. Without an FK from
/// `permissions` to `blocks` nothing cascades on its own (see
/// docs/platform/access/permission-upkeep.md), and a leftover tuple
/// on a recycled id would be a live grant nobody can see.
///
/// Ordering follows the single-write-source rule: the SQL delete has
/// already committed inside `blocks::permanent_delete_block`, then the
/// tuple/token rows go, then the in-memory graph edges.
pub async fn permanent_delete_block(
    pool: &PgPool,
    id: Uuid,
    graph: &PermissionGraph,
) -> Result<Vec<Uuid>, AppError> {
    let mut deleted = blocks::permanent_delete_block(pool, id).await?;
    // databases/embed-linked-views — a purged database takes its linked
    // views with it, wherever they are (alive pages included): a linked
    // view can never come back pointing at nothing.
    match crate::services::linked_view_service::sweep_for_purged(pool, &deleted).await {
        Ok(views) => deleted.extend(views),
        Err(e) => {
            tracing::error!("linked views of purged blocks {deleted:?} were not removed: {e:?}")
        }
    }
    for &gone in &deleted {
        if let Err(e) = crate::db::permissions::delete_tuples_by_object(pool, gone).await {
            tracing::error!(
                "permission_service: failed to drop tuples for permanently-deleted block {gone}: {e:?}"
            );
        }
        graph.remove_block(gone).await;
        // Story 4.4 — drop any guest share token anchored at or scoped to
        // this block so a hard-deleted block leaves no dangling live link.
        // Best-effort sequential cleanup (mirror of the permissions drop
        // above); NOT a transaction.
        if let Err(e) = crate::db::share_tokens::delete_by_object_or_scope(pool, gone).await {
            tracing::error!(
                "share_token_service: failed to drop share tokens for permanently-deleted block {gone}: {e:?}"
            );
        }
    }
    Ok(deleted)
}

/// How many results a page search returns, counted after the caller's
/// read filter (the SQL query itself is uncapped for that reason).
pub const SEARCH_RESULT_LIMIT: usize = 50;

pub async fn search_pages(pool: &PgPool, query: &str) -> Result<Vec<BlockRow>, AppError> {
    search_titles(pool, query, &["page"]).await
}

/// `search_pages` over the given block types.
pub async fn search_titles(
    pool: &PgPool,
    query: &str,
    types: &[&str],
) -> Result<Vec<BlockRow>, AppError> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    if trimmed.len() > 256 {
        return Err(AppError::refused(
            "VALIDATION_ERROR_SEARCH_TOO_LONG",
            "Search query too long (max 256 chars)",
        )
        .with("max", 256));
    }
    blocks::search_titles(pool, trimmed, types).await
}

pub async fn duplicate_page(
    pool: &PgPool,
    id: Uuid,
    created_by: Uuid,
    permission_graph: &PermissionGraph,
) -> Result<BlockRow, AppError> {
    // The copy takes the body as stored: store what is still being typed.
    live_doc_service::LiveDocs::global()
        .save_if_open(id)
        .await?;
    let original = blocks::get_block(pool, id).await?;
    let language = wording::account_language(pool, created_by).await;
    if original.block_type != BlockType::Page {
        return Err(AppError::refused(
            "VALIDATION_ERROR_DUPLICATE_NOT_A_PAGE",
            "Can only duplicate page blocks",
        ));
    }
    // `databases/nest-in-pages` — refuse, loudly, to duplicate a page
    // that owns a nested database.
    //
    // This duplicate is shallow: it clones `properties` wholesale and
    // copies no children. Since a nested database is a `collection`
    // child of the page and its in-body marker carries only that
    // collection's id, a shallow copy would hand two pages the same
    // database. That aliasing corrupts across pages in both directions —
    // adding a row "in the copy" writes into the original's database, and
    // trashing the original cascades the collection away, so the copy
    // silently degrades to "Database deleted".
    //
    // The two cheap alternatives are both silent: aliasing (above), or
    // stripping the marker out of the copied body, which loses the
    // database from the copy without saying so. Notion's behaviour — a
    // real deep copy of schema, views and entries, with the marker
    // rewritten to the clone's id — is a ticket of its own. Until it
    // lands, failing where the user can see it beats corrupting data
    // where they cannot (core value: reliability over automation).
    //
    // The check reads `parent_id` on the blocks table, the contract's
    // single source of truth for nesting — not the Plate body — so
    // `services/` needs no knowledge of the editor's node types.
    if blocks::has_alive_child_of_type(pool, id, "collection").await? {
        return Err(AppError::refused(
            "VALIDATION_ERROR_DUPLICATE_HAS_DATABASE",
            "Cannot duplicate a page that contains a database yet: the copy would share \
             the original's database instead of getting its own",
        ));
    }
    let mut new_props = original.properties.clone();
    if let Some(obj) = new_props.as_object_mut() {
        // calendar-server/serve-carddav — the contacts app's resource
        // name belongs to the original: two entries sharing it would
        // make one of them unreachable over CardDAV.
        obj.remove("dav");
        // The copy says it is one, in the language of the person
        // copying it ("Sans titre (copie)" for an untitled page).
        let new_title = wording::page_copy_title(
            language,
            obj.get("title").and_then(|t| t.as_str()),
            MAX_TITLE_CHARS,
        );
        obj.insert("title".to_string(), serde_json::Value::String(new_title));
    }
    // databases/embed-linked-views — the page's linked views are copied
    // too, each an independent view of the same database, and the copy's
    // body points at the copies. The ids are minted first so the body is
    // written once, already rewritten.
    let hosted = linked_view_service::list_hosted(pool, id).await?;
    let copies: std::collections::HashMap<Uuid, Uuid> =
        hosted.iter().map(|v| (v.id, Uuid::new_v4())).collect();
    if !copies.is_empty()
        && let Some(content) = new_props.get_mut("content")
    {
        linked_view_service::rewrite_marker_ids(content, &copies);
    }
    let duplicated = blocks::create_block(pool, "page", original.parent_id, new_props).await?;
    // Story 4.3 — the duplicator becomes the new block's owner
    // (mirrors macOS Finder "Duplicate" semantics: you own the copy
    // regardless of whether you owned the source).
    set_owner(pool, permission_graph, &duplicated, created_by).await;
    for view in &hosted {
        let new_id = copies[&view.id];
        let mut properties =
            serde_json::Value::Object(view_service::config_keys_of(&view.properties));
        if let (Some(obj), Some(source)) = (
            properties.as_object_mut(),
            view.properties.get(linked_view_service::SOURCE_KEY),
        ) {
            obj.insert(linked_view_service::SOURCE_KEY.to_string(), source.clone());
        }
        blocks::create_block_with_id(
            pool,
            new_id,
            linked_view_service::WIRE,
            Some(duplicated.id),
            properties,
        )
        .await?;
        permission_graph
            .add_block(new_id, Some(duplicated.id))
            .await;
    }
    Ok(duplicated)
}

pub async fn move_page(
    pool: &PgPool,
    page_id: Uuid,
    new_parent_id: Option<Uuid>,
    new_sort_order: f64,
    graph: &PermissionGraph,
) -> Result<BlockRow, AppError> {
    let page = blocks::get_block(pool, page_id).await?;
    // `databases/nest-in-pages` — a nested collection is moved the same
    // way a page is: only the moved block's own type is relaxed here.
    // The target parent below is still required to be a page (or root),
    // so a database can never become a parent itself.
    if page.block_type != BlockType::Page && page.block_type != BlockType::Collection {
        return Err(AppError::ValidationError(
            "Can only move page or collection blocks".into(),
        ));
    }
    if let Some(parent_id) = new_parent_id {
        if parent_id == page_id {
            return Err(AppError::refused(
                "VALIDATION_ERROR_MOVE_CYCLE",
                "Cannot move a page under itself",
            ));
        }
        let parent = blocks::get_block(pool, parent_id).await?;
        if parent.block_type != BlockType::Page {
            return Err(AppError::refused(
                "VALIDATION_ERROR_MOVE_TARGET",
                "Target parent must be a page",
            ));
        }
    }
    // Nothing below takes a second connection: moves waiting for the lock
    // may hold all the others.
    let mut tx = pool.begin().await?;
    blocks::lock_moves_in_tx(&mut tx).await?;
    if let Some(parent_id) = new_parent_id {
        // Detect circular reference in a single recursive CTE query instead
        // of walking the parent chain with N get_block() round-trips. If
        // `parent_id` is a descendant of `page_id`, moving `page_id` under
        // `parent_id` would create a cycle.
        if blocks::is_descendant(&mut *tx, page_id, parent_id).await? {
            return Err(AppError::refused(
                "VALIDATION_ERROR_MOVE_CYCLE",
                "Cannot create circular page hierarchy",
            ));
        }
    }
    let moved = blocks::move_block(&mut *tx, page_id, new_parent_id, new_sort_order).await?;
    tx.commit().await?;
    // Story 4.2 — mirror the new parent edge into the permission
    // graph so subsequent `can_access` walks resolve against the
    // post-move tuples. SQL is the durability anchor; the in-memory
    // mutation is the perf cache that stays consistent on success.
    graph.set_block_parent(page_id, new_parent_id).await;
    Ok(moved)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_question_widget_holds_a_question_and_nothing_else() {
        let entry = |extra: serde_json::Value| {
            let mut e = serde_json::json!({
                "id": uuid::Uuid::new_v4(), "type": "question", "x": 0, "y": 0, "w": 2, "h": 3,
                "config": { "question": "Quelles factures sont en retard ?" }
            });
            for (k, v) in extra.as_object().unwrap() {
                e[k] = v.clone();
            }
            serde_json::json!([e])
        };
        assert!(super::validate_layout_value(&entry(serde_json::json!({}))).is_ok());
        let code = |extra| {
            super::validate_layout_value(&entry(extra))
                .unwrap_err()
                .as_refusal()
                .unwrap()
                .code
        };
        assert_eq!(
            code(serde_json::json!({ "dataSourceId": uuid::Uuid::new_v4() })),
            "VALIDATION_ERROR_WIDGET_DATA_SOURCE_FORBIDDEN"
        );
        for config in [
            serde_json::json!({ "question": "  " }),
            serde_json::json!({ "question": "x".repeat(2001) }),
            serde_json::json!({ "question": "Q ?", "answer": "stored answers are refused" }),
            serde_json::json!({}),
        ] {
            assert_eq!(
                code(serde_json::json!({ "config": config })),
                "VALIDATION_ERROR_WIDGET_CONFIG_QUESTION"
            );
        }
    }

    use super::*;
    use chrono::Utc;
    use uuid::Uuid;

    fn fake_block(block_type: BlockType) -> BlockRow {
        BlockRow {
            id: Uuid::nil(),
            block_type,
            parent_id: None,
            sort_order: 0.0,
            version: 1,
            properties: serde_json::json!({}),
            alive: true,
            created_by: None,
            updated_by: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn page_width_is_page_only_and_enumerated() {
        let mut props = serde_json::Map::new();
        props.insert("pageWidth".into(), serde_json::json!("normal"));
        assert!(validate_property_keys(&props).is_ok());
        assert!(validate_type_constraints(&props, &fake_block(BlockType::Page)).is_ok());
        assert!(validate_type_constraints(&props, &fake_block(BlockType::Dashboard)).is_err());
        assert!(validate_field_values(&props).is_ok());

        props.insert("pageWidth".into(), serde_json::json!("wide"));
        assert!(validate_field_values(&props).is_err());
    }

    /// Story 3.1 — `layout` is dashboard-only. Setting it on any other
    /// kind via PATCH /blocks/{id} is a hard reject so a stray write
    /// cannot smuggle dashboard semantics onto a page or collection.
    #[test]
    fn update_block_properties_rejects_layout_on_non_dashboard() {
        let page = fake_block(BlockType::Page);
        let mut props = serde_json::Map::new();
        props.insert("layout".into(), serde_json::json!([]));

        let err = validate_type_constraints(&props, &page).unwrap_err();
        match err {
            AppError::ValidationError(msg) => {
                assert!(
                    msg.contains("layout") && msg.contains("page"),
                    "expected 'layout' / 'page' in error, got {msg:?}"
                );
            }
            other => panic!("expected ValidationError, got {other:?}"),
        }

        // Sanity: the same payload on a Dashboard block passes.
        let dashboard = fake_block(BlockType::Dashboard);
        assert!(validate_type_constraints(&props, &dashboard).is_ok());

        // Review patch (P19) — confirm the per-entry validator
        // (`validate_layout_value`) is NOT bypassed when `layout` lands
        // on a Dashboard. A bad-shape entry MUST still be rejected via
        // the field-values pass.
        let bad_layout = serde_json::json!([
            { "type": "list", "x": 0, "y": 0, "w": 2, "h": 2 } // missing id + dataSourceId
        ]);
        let mut bad_props = serde_json::Map::new();
        bad_props.insert("layout".into(), bad_layout);
        let err = validate_field_values(&bad_props).unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.starts_with("Layout entry has invalid shape"),
                "expected SHAPE error, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
    }

    /// Story 3.2 — Story 3.1 seed shape (`layout: []`) round-trips
    /// unchanged through the tighter per-entry validator.
    #[test]
    fn validate_layout_empty_array_accepted() {
        assert!(validate_layout_value(&serde_json::json!([])).is_ok());
    }

    /// Story 3.2 AC5 — entries with extra/missing keys are rejected as
    /// SHAPE errors (serde-driven via `WidgetLayoutEntry`).
    #[test]
    fn validate_layout_rejects_unknown_keys() {
        // Missing `id` field — serde fails the deserialisation.
        let bad = serde_json::json!([
            {
                "type": "list",
                "dataSourceId": "00000000-0000-0000-0000-000000000000",
                "x": 0, "y": 0, "w": 2, "h": 2
            }
        ]);
        let err = validate_layout_value(&bad).unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.starts_with("Layout entry has invalid shape"),
                "expected SHAPE error, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
    }

    /// Story 3.2 AC5 — geometry components must each be ≤ 11 (12-col
    /// grid) and w/h must be ≥ 1.
    #[test]
    fn validate_layout_rejects_out_of_range_geometry() {
        let id = Uuid::new_v4();
        let bad = serde_json::json!([
            { "id": id, "type": "text", "dataSourceId": null,
              "x": 12, "y": 0, "w": 2, "h": 2 }
        ]);
        let err = validate_layout_value(&bad).unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.contains("out-of-range geometry"),
                "expected GEOMETRY error, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
        // Zero-sized widget — also rejected.
        let bad_zero = serde_json::json!([
            { "id": id, "type": "text", "dataSourceId": null,
              "x": 0, "y": 0, "w": 0, "h": 2 }
        ]);
        let err = validate_layout_value(&bad_zero).unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.contains("out-of-range geometry"),
                "expected GEOMETRY error for zero-sized, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
    }

    /// Story 3.2 AC5 — same id appearing twice in the layout is a hard
    /// reject (per-dashboard id-uniqueness invariant). Story 3.3 — the
    /// per-type config shape is checked AFTER the id-uniqueness pass,
    /// so the test fixtures need a valid Text config to reach the
    /// duplicate-id branch.
    #[test]
    fn validate_layout_rejects_duplicate_id() {
        let id = Uuid::new_v4();
        let bad = serde_json::json!([
            { "id": id, "type": "text", "dataSourceId": null,
              "x": 0, "y": 0, "w": 2, "h": 2,
              "config": { "markdown": "" } },
            { "id": id, "type": "text", "dataSourceId": null,
              "x": 0, "y": 0, "w": 2, "h": 2,
              "config": { "markdown": "" } }
        ]);
        let err = validate_layout_value(&bad).unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.starts_with("Layout has duplicate widget id "),
                "expected DUPLICATE_ID error, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
    }

    /// Story 3.2 + 3.3 — sanity that a well-formed list round-trips
    /// through the validator. Non-text widgets must have a
    /// `dataSourceId`; every entry carries a per-type `config` matching
    /// the AC1 seeds.
    #[test]
    fn validate_layout_accepts_well_formed_entries() {
        let id1 = Uuid::new_v4();
        let id2 = Uuid::new_v4();
        let target = Uuid::new_v4();
        let good = serde_json::json!([
            { "id": id1, "type": "text", "dataSourceId": null,
              "x": 0, "y": 0, "w": 2, "h": 2,
              "config": { "markdown": "" } },
            { "id": id2, "type": "list", "dataSourceId": target,
              "x": 2, "y": 0, "w": 2, "h": 2,
              "config": {} }
        ]);
        assert!(validate_layout_value(&good).is_ok());
    }

    // ----------------------------------------------------------------
    // Story 3.3 tests — per-type config shape (defence-in-depth)
    // ----------------------------------------------------------------

    #[test]
    fn validate_layout_rejects_metrics_with_count_and_property() {
        let id = Uuid::new_v4();
        let target = Uuid::new_v4();
        let bad = serde_json::json!([
            { "id": id, "type": "metrics", "dataSourceId": target,
              "x": 0, "y": 0, "w": 1, "h": 2,
              "config": { "aggregate": "count", "property": "Foo" } }
        ]);
        let err = validate_layout_value(&bad).unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.starts_with("Widget config metrics shape:"),
                "expected metrics SHAPE error, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
    }

    #[test]
    fn validate_layout_rejects_text_oversize_markdown() {
        let id = Uuid::new_v4();
        let big = "x".repeat(10_001);
        let bad = serde_json::json!([
            { "id": id, "type": "text", "dataSourceId": null,
              "x": 0, "y": 0, "w": 2, "h": 2,
              "config": { "markdown": big } }
        ]);
        let err = validate_layout_value(&bad).unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.starts_with("Widget config text shape:") && msg.contains("exceeds"),
                "expected text oversize error, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
    }

    #[test]
    fn validate_layout_rejects_calendar_extra_keys() {
        let id = Uuid::new_v4();
        let target = Uuid::new_v4();
        let bad = serde_json::json!([
            { "id": id, "type": "calendar", "dataSourceId": target,
              "x": 0, "y": 0, "w": 4, "h": 4,
              "config": { "dateProperty": "Due", "extra": 1 } }
        ]);
        let err = validate_layout_value(&bad).unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.starts_with("Widget config calendar shape:"),
                "expected calendar shape error, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
    }

    #[test]
    fn validate_layout_accepts_seed_configs() {
        // Each kind's `default_for(...)` config round-trips through the
        // generic-PATCH validator. Sanity gate against drift between
        // shared::default_config_for and block_service::validate_layout_value.
        use devotion_shared::models::widget::{WidgetType, default_config_for, default_geometry};
        let target = Uuid::new_v4();
        for kind in [
            WidgetType::Text,
            WidgetType::List,
            WidgetType::Metrics,
            WidgetType::Calendar,
        ] {
            let (w, h) = default_geometry(kind);
            let id = Uuid::new_v4();
            let cfg = default_config_for(kind);
            let wire_kind = match kind {
                WidgetType::Text => "text",
                WidgetType::List => "list",
                WidgetType::Metrics => "metrics",
                WidgetType::Calendar => "calendar",
                // Not in the list: a question widget has no usable
                // default (the question is required).
                WidgetType::Question => "question",
                WidgetType::Live => "live",
                WidgetType::Plugin => "plugin",
            };
            let layout = serde_json::json!([{
                "id": id,
                "type": wire_kind,
                "dataSourceId": match kind {
                    WidgetType::Text => serde_json::Value::Null,
                    _ => serde_json::Value::String(target.to_string()),
                },
                "x": 0, "y": 0, "w": w, "h": h,
                "config": cfg
            }]);
            assert!(
                validate_layout_value(&layout).is_ok(),
                "{kind:?} seed config should validate"
            );
        }
    }

    // ----------------------------------------------------------------
    // Story 3.4 tests — geometry caps tightened to 4×4 and the
    // x + w*3 ≤ 12 boundary fix.
    // ----------------------------------------------------------------

    #[test]
    fn validate_layout_rejects_w_greater_than_4() {
        let id = Uuid::new_v4();
        let target = Uuid::new_v4();
        let bad = serde_json::json!([
            { "id": id, "type": "list", "dataSourceId": target,
              "x": 0, "y": 0, "w": 5, "h": 2,
              "config": {} }
        ]);
        let err = validate_layout_value(&bad).unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.contains("out-of-range geometry") && msg.contains("w and h must each be ≤ 4"),
                "expected w-cap error, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
    }

    #[test]
    fn validate_layout_rejects_h_greater_than_4() {
        let id = Uuid::new_v4();
        let target = Uuid::new_v4();
        let bad = serde_json::json!([
            { "id": id, "type": "list", "dataSourceId": target,
              "x": 0, "y": 0, "w": 2, "h": 5,
              "config": {} }
        ]);
        let err = validate_layout_value(&bad).unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.contains("out-of-range geometry") && msg.contains("w and h must each be ≤ 4"),
                "expected h-cap error, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
    }

    #[test]
    fn validate_layout_accepts_4x4_widget() {
        // Calendar's default geometry must keep validating after the
        // 4×4 tightening.
        let id = Uuid::new_v4();
        let target = Uuid::new_v4();
        let good = serde_json::json!([
            { "id": id, "type": "calendar", "dataSourceId": target,
              "x": 0, "y": 0, "w": 4, "h": 4,
              "config": { "dateProperty": null } }
        ]);
        assert!(validate_layout_value(&good).is_ok());
    }

    #[test]
    fn validate_layout_rejects_w_5_at_correct_origin() {
        // Per-axis cap fires before the boundary rule.
        let id = Uuid::new_v4();
        let target = Uuid::new_v4();
        let bad = serde_json::json!([
            { "id": id, "type": "list", "dataSourceId": target,
              "x": 0, "y": 0, "w": 5, "h": 2,
              "config": {} }
        ]);
        let err = validate_layout_value(&bad).unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.contains("w and h must each be ≤ 4"),
                "per-axis cap should fire first, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
    }

    #[test]
    fn validate_layout_rejects_x5_w4_overflow() {
        // The corrected `x + w*3 ≤ 12` rule. Under the legacy rule
        // (x + w ≤ 12) this widget passed (5 + 4 = 9). Under the fix
        // it fails (5 + 4*3 = 17 > 12). Regression test for AC2.4.
        let id = Uuid::new_v4();
        let target = Uuid::new_v4();
        let bad = serde_json::json!([
            { "id": id, "type": "list", "dataSourceId": target,
              "x": 5, "y": 0, "w": 4, "h": 2,
              "config": {} }
        ]);
        let err = validate_layout_value(&bad).unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.contains("x + w*3 must be ≤ 12"),
                "expected boundary error, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
    }

    #[test]
    fn validate_layout_accepts_x8_w1() {
        // Lower-bound regression for the corrected rule:
        // 8 + 1*3 = 11 ≤ 12 → passes.
        let id = Uuid::new_v4();
        let target = Uuid::new_v4();
        let good = serde_json::json!([
            { "id": id, "type": "metrics", "dataSourceId": target,
              "x": 8, "y": 0, "w": 1, "h": 2,
              "config": { "aggregate": "count", "property": null } }
        ]);
        assert!(validate_layout_value(&good).is_ok());
    }
}
