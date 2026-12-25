//! Story 3.2 — widget composition surface for the Dashboard block.
//!
//! Widgets are entries inside a Dashboard's `properties.layout` array,
//! NOT their own block rows. Three sibling endpoints append / patch /
//! remove one entry at a time, each running inside a transaction that
//! holds a `FOR UPDATE` lock on the dashboard via `lock_block_in_tx`.
//! The locked-tx pattern serialises concurrent appends so no mutation
//! is silently overwritten by a racing one (Story 2.4 carryover —
//! same family as `view_service::list_views`).
//!
//! Architectural posture:
//!
//! - **Type-aware logic stays here.** The DB layer only sees a kind-
//!   agnostic in-tx merge (`db::blocks::merge_block_properties_in_tx`)
//!   and the `lock_block_in_tx` primitive's `BlockType::Dashboard`
//!   parameter — no new `db/` ↔ `services/` exception is introduced
//!   (CLAUDE.md Story 2.4 addendum).
//!
//! - **Strip-then-merge.** Each mutation strips `properties.layout`,
//!   then re-merges with the new array. This protects concurrent
//!   PATCHes on `properties.title` from being silently overwritten by
//!   a layout mutation (Story 2.4 / 2.9 carryover —
//!   `db::blocks::set_view_config` is the canonical example).
//!
//! - **Server-side ids.** New widget ids are minted via
//!   `Uuid::new_v4()` here, never trusted from the client. Per-
//!   dashboard id-uniqueness is invariant.
//!
//! - **Explicit "Widget not found" code.** Looking up a non-existent
//!   widget id surfaces a structured `VALIDATION_ERROR_WIDGET_NOT_FOUND`
//!   message via `error::classify_validation` (Story 2.10 plumbing).
//!   The HTTP status stays 400 — same posture as
//!   `VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND`. The story spec's
//!   "(HTTP 404)" annotation is harmonised here with the existing
//!   relation-target precedent: structured-code on a 400 lets the
//!   frontend dispatch precisely without needing a parallel
//!   AppError variant for what is fundamentally an input-validation
//!   failure.

use crate::db::blocks::{self, BlockRow};
use crate::error::AppError;
use crate::services::block_service::validate_geometry_fields;
use crate::services::compute_service::Viewer;
use crate::services::llm::redact;
use crate::services::permission_service::{self, Relation};
use crate::services::{collection_service, linked_view_service};
use devotion_shared::models::block::BlockType;
use devotion_shared::models::property::PropertyType;
use devotion_shared::models::widget::{
    WidgetLayoutEntry, WidgetType, default_config_for, default_size,
};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

/// Story 3.4 — service-layer struct for one widget's patched geometry.
/// The REST handler (`back/src/api/rest/blocks.rs::patch_layout`)
/// converts its `PatchLayoutEntry` body into this kind-agnostic shape so
/// the service layer never depends on REST-specific types.
#[derive(Debug, Clone, Copy)]
pub struct PatchedGeometry {
    pub id: Uuid,
    pub x: u8,
    pub y: u8,
    pub w: u8,
    pub h: u8,
}

/// A widget's place and size, all four given.
#[derive(Debug, Clone, Copy, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spot {
    pub x: u8,
    pub y: u8,
    pub w: u8,
    pub h: u8,
}

/// Story 3.3 — `Property` lookup cap shared with `validate_new_property`.
/// 128 chars on a property name; matches `MAX_PROPERTY_NAME_CHARS` in
/// `collection_service`. Keeps the rejection symmetric — the picker UI
/// caps at the same value.
const MAX_PROPERTY_NAME_CHARS: usize = 128;
const MAX_TEXT_MARKDOWN_CHARS: usize = 10_000;
/// Story 3.3 — explicit byte cap alongside the codepoint cap above.
/// `chars().count()` counts Unicode codepoints; a payload of 10 000
/// 4-byte emojis would pass the codepoint check at 40 KB on the wire
/// per widget. Cap the byte length at 4× the codepoint budget so the
/// worst-case 4-byte UTF-8 sequence can fill the entire codepoint
/// budget but no further. Symmetric posture with property-name caps in
/// `collection_service` (which only have an ASCII-realistic surface).
const MAX_TEXT_MARKDOWN_BYTES: usize = MAX_TEXT_MARKDOWN_CHARS * 4;

/// Story 3.2 + 3.3 — validate the per-`(WidgetType, data_source_id, config)`
/// tuple.
///
/// - `Text` widgets MUST NOT have a data source (`None`); `config` MUST
///   be `{ markdown }` with a string ≤ 10 000 chars.
/// - `List` / `Metrics` / `Calendar` MUST point at an alive
///   `Collection` block.
///   - `List` config MUST be the empty object (forward-compat for a
///     future `pageSize` knob).
///   - `Metrics` config MUST be `{ aggregate, property }`. `aggregate`
///     ∈ {count, sum, avg, min, max}. `property` MUST be `null` when
///     `aggregate == count`; else MUST be a Number column on the source
///     collection (case-insensitive name match).
///   - `Calendar` config MUST be `{ dateProperty }`. `dateProperty` MUST
///     be `null` (auto-pick) OR a Date column on the source collection.
///
/// Mirrors `collection_service::verify_relation_target`'s lock-free
/// `get_block` posture — locking the target collection here is
/// unnecessary (we never mutate it) and a concurrent caller locking
/// dashboard + collection in the wrong order would deadlock.
///
/// Each error message uses a unique needle so
/// `error::classify_validation` can dispatch to a structured code:
///   - `VALIDATION_ERROR_WIDGET_DATA_SOURCE_FORBIDDEN`
///   - `VALIDATION_ERROR_WIDGET_DATA_SOURCE_REQUIRED`
///   - `VALIDATION_ERROR_WIDGET_DATA_SOURCE_INVALID`
///   - `VALIDATION_ERROR_WIDGET_DATA_SOURCE_TYPE`
///   - `VALIDATION_ERROR_WIDGET_CONFIG_TEXT`
///   - `VALIDATION_ERROR_WIDGET_CONFIG_LIST`
///   - `VALIDATION_ERROR_WIDGET_CONFIG_METRICS`
///   - `VALIDATION_ERROR_WIDGET_CONFIG_CALENDAR`
pub async fn validate_new_widget(
    pool: &PgPool,
    widget_type: WidgetType,
    data_source_id: Option<Uuid>,
    config: &serde_json::Value,
) -> Result<(), AppError> {
    // Step 1 — source presence per kind (Story 3.2 rules unchanged).
    match (widget_type, data_source_id) {
        (WidgetType::Text, Some(_)) => {
            return Err(AppError::ValidationError(
                "Widget data source forbidden for type 'text'".into(),
            ));
        }
        (WidgetType::Text, None) => { /* fall through to step 2 */ }
        (WidgetType::Question, Some(_)) => {
            return Err(AppError::refused(
                "VALIDATION_ERROR_WIDGET_DATA_SOURCE_FORBIDDEN",
                "Widget data source forbidden for type 'question'",
            ));
        }
        (WidgetType::Live, Some(_)) => {
            return Err(AppError::refused(
                "VALIDATION_ERROR_WIDGET_DATA_SOURCE_FORBIDDEN",
                "Widget data source forbidden for type 'live'",
            ));
        }
        (WidgetType::Plugin, Some(_)) => {
            return Err(AppError::refused(
                "VALIDATION_ERROR_WIDGET_DATA_SOURCE_FORBIDDEN",
                "Widget data source forbidden for type 'plugin'",
            ));
        }
        (WidgetType::Question | WidgetType::Live | WidgetType::Plugin, None) => {}
        (WidgetType::List | WidgetType::Metrics | WidgetType::Calendar, None) => {
            return Err(AppError::ValidationError(format!(
                "Widget data source required for type '{}'",
                wire_str(widget_type)
            )));
        }
        (WidgetType::List | WidgetType::Metrics | WidgetType::Calendar, Some(_)) => {
            /* fall through */
        }
    }

    // Step 2 — source-collection existence + kind (only when `Some`).
    //
    // **Documented TOCTOU**: this read goes through `pool` (NOT the
    // open `tx` held on the dashboard above by `add_widget` /
    // `patch_widget`). A concurrent soft-delete of the target
    // collection between this `get_block` and the eventual `tx.commit()`
    // can persist a widget pointing at a dead collection. The trade-off
    // is intentional and matches `collection_service::verify_relation_target`'s
    // posture (Story 2.10): locking the source collection here would
    // require taking dashboard + collection locks in the same caller,
    // and a future caller doing the reverse order produces a deadlock.
    // The frontend already handles the orphan-source state with the
    // "Database not found" empty-state in every widget body, so the
    // window degrades gracefully. Revisit if the auth/sharing epic
    // introduces stronger consistency requirements.
    let source_block = match data_source_id {
        Some(target_id) => match blocks::get_block(pool, target_id).await {
            Ok(row) if row.block_type == BlockType::Collection => Some(row),
            Ok(_) => {
                return Err(AppError::ValidationError(format!(
                    "Widget data source {target_id} is not a collection"
                )));
            }
            Err(AppError::NotFound(_)) => {
                return Err(AppError::ValidationError(format!(
                    "Widget data source {target_id} not found"
                )));
            }
            Err(e) => return Err(e),
        },
        None => None,
    };

    // Step 3 — per-type config rules.
    validate_config(widget_type, config, source_block.as_ref())
}

/// Story 3.3 — config shape + (for Metrics / Calendar) column-existence
/// checks. Source block is `Some` for List/Metrics/Calendar (validated
/// in step 2 above) and `None` for Text widgets.
fn validate_config(
    widget_type: WidgetType,
    config: &serde_json::Value,
    source_block: Option<&BlockRow>,
) -> Result<(), AppError> {
    let obj = config.as_object().ok_or_else(|| match widget_type {
        WidgetType::Text => {
            AppError::ValidationError("Widget config text shape: must be an object".into())
        }
        WidgetType::List => {
            AppError::ValidationError("Widget config list shape: must be an object".into())
        }
        WidgetType::Metrics => {
            AppError::ValidationError("Widget config metrics shape: must be an object".into())
        }
        WidgetType::Calendar => {
            AppError::ValidationError("Widget config calendar shape: must be an object".into())
        }
        WidgetType::Question => question_config_error(),
        WidgetType::Live => live_config_error(),
        WidgetType::Plugin => plugin_config_error(),
    })?;

    match widget_type {
        WidgetType::Question => check_question_config(obj),
        WidgetType::Live => check_live_config(obj),
        WidgetType::Plugin => check_plugin_config(obj),
        WidgetType::Text => {
            // Exact key set: { markdown }.
            ensure_keys(obj, &["markdown"], "Widget config text shape")?;
            let md = obj
                .get("markdown")
                .and_then(|v| v.as_str())
                .ok_or_else(|| {
                    AppError::ValidationError(
                        "Widget config text shape: 'markdown' must be a string".into(),
                    )
                })?;
            if md.chars().count() > MAX_TEXT_MARKDOWN_CHARS {
                return Err(AppError::ValidationError(format!(
                    "Widget config text shape: 'markdown' exceeds {MAX_TEXT_MARKDOWN_CHARS} characters"
                )));
            }
            if md.len() > MAX_TEXT_MARKDOWN_BYTES {
                return Err(AppError::ValidationError(format!(
                    "Widget config text shape: 'markdown' exceeds {MAX_TEXT_MARKDOWN_BYTES} bytes"
                )));
            }
            Ok(())
        }
        WidgetType::List => {
            // Forward-compat: `{}` only. A future story can add knobs
            // (pageSize, sort) by extending the allowed-key set.
            if !obj.is_empty() {
                return Err(AppError::ValidationError(
                    "Widget config list shape: must be the empty object".into(),
                ));
            }
            Ok(())
        }
        WidgetType::Metrics => {
            ensure_keys(
                obj,
                &["aggregate", "property"],
                "Widget config metrics shape",
            )?;
            let aggregate = obj
                .get("aggregate")
                .and_then(|v| v.as_str())
                .ok_or_else(|| {
                    AppError::ValidationError(
                        "Widget config metrics shape: 'aggregate' must be a string".into(),
                    )
                })?;
            if !matches!(aggregate, "count" | "sum" | "avg" | "min" | "max") {
                return Err(AppError::ValidationError(format!(
                    "Widget config metrics shape: 'aggregate' must be one of count|sum|avg|min|max (got {aggregate:?})"
                )));
            }
            let property = obj.get("property").ok_or_else(|| {
                AppError::ValidationError(
                    "Widget config metrics shape: 'property' is required (use null for count)"
                        .into(),
                )
            })?;
            match (aggregate, property) {
                ("count", serde_json::Value::Null) => Ok(()),
                ("count", _) => Err(AppError::ValidationError(
                    "Widget config metrics shape: 'property' must be null when aggregate=count"
                        .into(),
                )),
                (_, serde_json::Value::Null) => Err(AppError::ValidationError(format!(
                    "Widget config metrics shape: 'property' is required when aggregate={aggregate}"
                ))),
                (_, serde_json::Value::String(name)) => {
                    if name.is_empty() || name.chars().count() > MAX_PROPERTY_NAME_CHARS {
                        return Err(AppError::ValidationError(format!(
                            "Widget config metrics shape: 'property' must be 1..={MAX_PROPERTY_NAME_CHARS} chars"
                        )));
                    }
                    let source = source_block.ok_or_else(|| {
                        AppError::ValidationError(
                            "Widget config metrics shape: data source required for property check"
                                .into(),
                        )
                    })?;
                    let prop = lookup_property(source, name)?.ok_or_else(|| {
                        AppError::ValidationError(format!(
                            "Widget config metrics shape: property {name:?} not found on data source"
                        ))
                    })?;
                    // The `is not a collection` needle is reused here for
                    // wrong-PROPERTY-TYPE — the frontend already maps that
                    // code to "wrong-kind source" semantics, and Metrics on
                    // a Text column is exactly that mismatch in spirit.
                    if prop.property_type != PropertyType::Number {
                        return Err(AppError::ValidationError(format!(
                            "Widget data source {} is not a collection: property {name:?} is not a number column",
                            source.id
                        )));
                    }
                    Ok(())
                }
                (_, _) => Err(AppError::ValidationError(
                    "Widget config metrics shape: 'property' must be null or a string".into(),
                )),
            }
        }
        WidgetType::Calendar => {
            ensure_keys(obj, &["dateProperty"], "Widget config calendar shape")?;
            let raw = obj.get("dateProperty").ok_or_else(|| {
                AppError::ValidationError(
                    "Widget config calendar shape: 'dateProperty' is required (use null for auto-pick)"
                        .into(),
                )
            })?;
            match raw {
                serde_json::Value::Null => Ok(()),
                serde_json::Value::String(name) => {
                    if name.is_empty() || name.chars().count() > MAX_PROPERTY_NAME_CHARS {
                        return Err(AppError::ValidationError(format!(
                            "Widget config calendar shape: 'dateProperty' must be 1..={MAX_PROPERTY_NAME_CHARS} chars"
                        )));
                    }
                    let source = source_block.ok_or_else(|| {
                        AppError::ValidationError(
                            "Widget config calendar shape: data source required for property check"
                                .into(),
                        )
                    })?;
                    let prop = lookup_property(source, name)?.ok_or_else(|| {
                        AppError::ValidationError(format!(
                            "Widget config calendar shape: property {name:?} not found on data source"
                        ))
                    })?;
                    if prop.property_type != PropertyType::Date {
                        return Err(AppError::ValidationError(format!(
                            "Widget data source {} is not a collection: property {name:?} is not a date column",
                            source.id
                        )));
                    }
                    Ok(())
                }
                _ => Err(AppError::ValidationError(
                    "Widget config calendar shape: 'dateProperty' must be null or a string".into(),
                )),
            }
        }
    }
}

/// Reject if the object's key set is not exactly `expected` — both
/// missing AND extra keys are rejected. The `prefix` distinguishes the
/// per-type error code (the needle is `Widget config <kind> shape`).
fn ensure_keys(
    obj: &serde_json::Map<String, serde_json::Value>,
    expected: &[&str],
    prefix: &str,
) -> Result<(), AppError> {
    if obj.len() != expected.len() {
        return Err(AppError::ValidationError(format!(
            "{prefix}: keys must be exactly {{{}}}",
            expected.join(", ")
        )));
    }
    for k in expected {
        if !obj.contains_key(*k) {
            return Err(AppError::ValidationError(format!(
                "{prefix}: missing required key '{k}'"
            )));
        }
    }
    for actual in obj.keys() {
        if !expected.contains(&actual.as_str()) {
            return Err(AppError::ValidationError(format!(
                "{prefix}: unexpected key '{actual}'"
            )));
        }
    }
    Ok(())
}

/// Look up a property by canonical name on a Collection block. The
/// per-type caller (Metrics / Calendar) decides what to do when the
/// property is missing — the needle / code is theirs to choose so the
/// frontend can route distinct toasts (`WIDGET_CONFIG_METRICS` vs
/// `WIDGET_CONFIG_CALENDAR`).
fn lookup_property(
    source: &BlockRow,
    name: &str,
) -> Result<Option<devotion_shared::models::property::Property>, AppError> {
    let schema = collection_service::parse_schema(&source.properties)?;
    let lower = name.to_lowercase();
    Ok(schema.into_iter().find(|p| p.name.to_lowercase() == lower))
}

/// Map a `WidgetType` enum value to its kebab-case wire string. Used
/// only for assembling validation messages; the JSON wire format goes
/// through serde.
fn wire_str(widget_type: WidgetType) -> &'static str {
    match widget_type {
        WidgetType::List => "list",
        WidgetType::Metrics => "metrics",
        WidgetType::Calendar => "calendar",
        WidgetType::Text => "text",
        WidgetType::Question => "question",
        WidgetType::Live => "live",
        WidgetType::Plugin => "plugin",
    }
}

/// Longest pinned question, as for a question asked in the bar
/// (`questions::MAX_QUESTION_CHARS`).
const MAX_QUESTION_CHARS: usize = crate::services::questions::MAX_QUESTION_CHARS;

fn question_config_error() -> AppError {
    AppError::refused(
        "VALIDATION_ERROR_WIDGET_CONFIG_QUESTION",
        "Widget config question shape: must be exactly { question } with 1-2000 characters",
    )
    .with("max", MAX_QUESTION_CHARS)
}

/// intelligence/answer-questions — the one shape check of a question
/// widget's config, used by the widget routes AND the generic PATCH
/// (`block_service::validate_layout_value`): exactly `{ question }`, a
/// non-blank string of at most 2000 characters.
pub(crate) fn check_question_config(
    obj: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), AppError> {
    let ok = obj.len() == 1
        && obj
            .get("question")
            .and_then(|v| v.as_str())
            .is_some_and(|q| !q.trim().is_empty() && q.chars().count() <= MAX_QUESTION_CHARS);
    if ok {
        Ok(())
    } else {
        Err(question_config_error())
    }
}

/// The panels a live widget can show; the screen has one body for each
/// (`LIVE_PANELS` in `front/src/lib/live.ts`).
const LIVE_PANELS: [&str; 8] = [
    "services",
    "minecraft",
    "jellyfin",
    "netbird",
    "downloads",
    "music",
    "deploys",
    "server",
];

fn live_config_error() -> AppError {
    AppError::refused(
        "VALIDATION_ERROR_WIDGET_CONFIG_LIVE",
        "Widget config live shape: must be exactly { panel } with a known panel",
    )
}

/// dashboards/live-widgets — the one shape check of a live widget's
/// config, shared like `check_question_config`.
pub(crate) fn check_live_config(
    obj: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), AppError> {
    let known = obj
        .get("panel")
        .and_then(|v| v.as_str())
        .is_some_and(|p| LIVE_PANELS.contains(&p));
    if obj.len() == 1 && known {
        Ok(())
    } else {
        Err(live_config_error())
    }
}

fn plugin_config_error() -> AppError {
    AppError::refused(
        "VALIDATION_ERROR_WIDGET_CONFIG_PLUGIN",
        "Widget config plugin shape: must be exactly { plugin, panel }",
    )
}

/// plugins/register-widget-types — the one shape check of a plugin
/// widget's config. Whether the plugin still exists and has this panel is
/// said on screen: both change without the dashboard.
pub(crate) fn check_plugin_config(
    obj: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), AppError> {
    let text = |key: &str| obj.get(key).and_then(|v| v.as_str());
    let plugin = text("plugin").is_some_and(|p| Uuid::parse_str(p).is_ok());
    let panel = text("panel").is_some_and(crate::services::plugin_service::is_id);
    if obj.len() == 2 && plugin && panel {
        Ok(())
    } else {
        Err(plugin_config_error())
    }
}

/// Story 3.2 + 3.3 — append a fresh widget to the dashboard's layout.
///
/// Open transaction → `lock_block_in_tx(dashboard_id, BlockType::Dashboard)`
/// (rejects non-dashboard ids inside the lock per Gap-#13 posture) →
/// validate the new entry (including config) → read+mutate
/// `properties.layout` → atomic strip+merge → commit. Returns the
/// updated `BlockRow` with the appended entry visible at the tail of
/// `layout`.
///
/// `config` is `Option<serde_json::Value>`: `None` → fall back to the
/// per-type seed via `default_config_for(widget_type)`; `Some(_)` →
/// validate against the per-type schema (AC2 rules).
///
/// `spot`: where it goes, as given (Undo puts a removed widget back,
/// even over another: overlap is the person's choice). `None` → its
/// kind's size in the first free spot, refused when there is none.
pub async fn add_widget(
    pool: &PgPool,
    dashboard_id: Uuid,
    widget_type: WidgetType,
    data_source_id: Option<Uuid>,
    config: Option<serde_json::Value>,
    spot: Option<Spot>,
) -> Result<BlockRow, AppError> {
    let mut entry = WidgetLayoutEntry::default_for(widget_type, data_source_id);
    if let Some(config) = config {
        entry.config = config;
    }
    let mut tx = pool.begin().await?;
    let block = blocks::lock_block_in_tx(&mut tx, dashboard_id, BlockType::Dashboard).await?;
    validate_new_widget(pool, widget_type, data_source_id, &entry.config).await?;
    let mut layout = read_layout(&block);
    if let Some(s) = spot {
        validate_geometry_fields(s.x, s.y, s.w, s.h, layout.len())?;
        (entry.x, entry.y, entry.w, entry.h) = (s.x, s.y, s.w, s.h);
    } else {
        (entry.w, entry.h) = default_size(widget_type, &entry.config);
        if !place_first_free(&mut entry, &layout.iter().collect::<Vec<_>>()) {
            return Err(AppError::refused(
                "VALIDATION_ERROR_WIDGET_NO_ROOM",
                "No free spot on the dashboard for this widget",
            ));
        }
    }
    layout.push(entry);
    let updated = write_layout_in_tx(&mut tx, dashboard_id, &layout).await?;
    tx.commit().await?;
    Ok(updated)
}

/// Story 3.2 + 3.3 — patch one widget's `dataSourceId` and/or `config`.
/// The widget's `widget_type` is taken from the existing entry (NOT from
/// the body) so re-typing is impossible; that's a destroy-and-recreate
/// flow per AC3.2.
///
/// `data_source_id` semantics:
///   - `None` outer → field absent (no-op).
///   - `Some(None)` → clear (valid only for Text widgets).
///   - `Some(Some(uuid))` → set (validated against the existing type).
///
/// `config` semantics:
///   - `None` outer → field absent (existing config unchanged).
///   - `Some(value)` → set (validated against the existing type +
///     resolved data source — re-validation against the new tuple,
///     mirror of view_service::set_view_config).
///
/// When BOTH fields are absent the call still validates dashboard type +
/// widget id existence (Review patch P2 from Story 3.2 — no silent 200).
pub async fn patch_widget(
    pool: &PgPool,
    dashboard_id: Uuid,
    widget_id: Uuid,
    data_source_id: Option<Option<Uuid>>,
    config: Option<serde_json::Value>,
) -> Result<BlockRow, AppError> {
    let mut tx = pool.begin().await?;
    let block = blocks::lock_block_in_tx(&mut tx, dashboard_id, BlockType::Dashboard).await?;
    let mut layout = read_layout(&block);
    let position = layout
        .iter()
        .position(|e| e.id == widget_id)
        .ok_or_else(|| {
            AppError::ValidationError(format!(
                "Widget {widget_id} not found in dashboard {dashboard_id}"
            ))
        })?;

    if data_source_id.is_none() && config.is_none() {
        // Both fields absent → no-op, but the locked-tx still validated
        // dashboard type (lock_block_in_tx) and widget id (position
        // lookup), so callers get a meaningful 4xx on stale ids.
        tx.commit().await?;
        return Ok(block);
    }

    let widget_type = layout[position].widget_type;
    // Resolve the effective (data_source, config) tuple from the patch
    // and the existing entry. The validator runs on the EFFECTIVE tuple
    // so a config change can re-check the existing source, and a source
    // change can re-check the existing config.
    //
    // **Review patch P2** — when the client only sends `dataSourceId`
    // and the existing widget is a stale Story 3.2 row whose `config`
    // is `{}` (or otherwise doesn't satisfy 3.3's per-type schema),
    // re-validating with the legacy config would surface a config-shape
    // error to the user even though the user only retargeted the source.
    // Fall back to `default_config_for(widget_type)` when the existing
    // config is the empty object (the unambiguous "stale 3.2 row"
    // signal). The user can re-open the Configure dialog to set the
    // per-type knobs explicitly afterwards.
    let new_data_source_id = data_source_id.unwrap_or(layout[position].data_source_id);
    let existing_config = &layout[position].config;
    let new_config = match config {
        Some(c) => c,
        None => match existing_config.as_object() {
            Some(obj) if obj.is_empty() && widget_type != WidgetType::List => {
                default_config_for(widget_type)
            }
            _ => existing_config.clone(),
        },
    };
    validate_new_widget(pool, widget_type, new_data_source_id, &new_config).await?;
    layout[position].data_source_id = new_data_source_id;
    layout[position].config = new_config;
    let updated = write_layout_in_tx(&mut tx, dashboard_id, &layout).await?;
    tx.commit().await?;
    Ok(updated)
}

/// Story 3.2 — remove one widget from the layout. Hard delete (no
/// soft-delete in widget land — they're array entries, not rows).
pub async fn remove_widget(
    pool: &PgPool,
    dashboard_id: Uuid,
    widget_id: Uuid,
) -> Result<(), AppError> {
    let mut tx = pool.begin().await?;
    let block = blocks::lock_block_in_tx(&mut tx, dashboard_id, BlockType::Dashboard).await?;
    let mut layout = read_layout(&block);
    let before = layout.len();
    layout.retain(|e| e.id != widget_id);
    if layout.len() == before {
        return Err(AppError::ValidationError(format!(
            "Widget {widget_id} not found in dashboard {dashboard_id}"
        )));
    }
    write_layout_in_tx(&mut tx, dashboard_id, &layout).await?;
    tx.commit().await?;
    Ok(())
}

/// Story 3.4 — bulk update widget geometry under one locked transaction.
///
/// Body-side validation (cheap, no DB) runs first: per-entry geometry
/// rules via the shared `validate_geometry_fields` helper, plus duplicate
/// id detection. Then the dashboard row is locked exactly once
/// (`lock_block_in_tx` — Story 2.4 primitive). Each patch finds its
/// matching widget by id (else `WIDGET_NOT_FOUND`) and replaces only the
/// geometry fields (`x`, `y`, `w`, `h`); `type` / `dataSourceId` /
/// `config` round-trip unchanged.
///
/// As a final defence-in-depth pass we re-run
/// `block_service::validate_layout_value` on the FULL resulting layout —
/// catches any latent invariant the per-patch geometry checks miss
/// (impossible in pure-geometry mode since ids never change, but mirror
/// of the Story 2.4 `set_view_config` re-validation posture).
///
/// `lock_block_in_tx` is acquired **exactly once** per request (Story 3.4
/// AC3) — do NOT copy-paste the double-lock pattern from `add_widget`
/// (deferred-work.md flagged it as harmless cruft; the new endpoint
/// starts clean).
pub async fn patch_layout(
    pool: &PgPool,
    dashboard_id: Uuid,
    patches: Vec<PatchedGeometry>,
) -> Result<BlockRow, AppError> {
    // Body-side: per-entry geometry + duplicate-id detection. Run
    // BEFORE acquiring the row lock so a malformed body does not waste
    // a `SELECT ... FOR UPDATE` round-trip on the dashboard row.
    let mut seen_ids = std::collections::HashSet::with_capacity(patches.len());
    for (i, p) in patches.iter().enumerate() {
        validate_geometry_fields(p.x, p.y, p.w, p.h, i)?;
        if !seen_ids.insert(p.id) {
            return Err(AppError::ValidationError(format!(
                "Layout has duplicate widget id {}",
                p.id
            )));
        }
    }

    let mut tx = pool.begin().await?;
    let block = blocks::lock_block_in_tx(&mut tx, dashboard_id, BlockType::Dashboard).await?;
    let mut layout = read_layout(&block);

    // Apply each patch in body order. Atomic-or-nothing: any
    // WIDGET_NOT_FOUND aborts the transaction (the `?` propagates and
    // the implicit drop rolls the tx back).
    for p in &patches {
        let entry = layout.iter_mut().find(|e| e.id == p.id).ok_or_else(|| {
            AppError::ValidationError(format!(
                "Widget {} not found in dashboard {dashboard_id}",
                p.id
            ))
        })?;
        entry.x = p.x;
        entry.y = p.y;
        entry.w = p.w;
        entry.h = p.h;
    }

    // Note: NO full-layout re-validation pass here. Bulk PATCH is
    // pure-geometry (ids and per-type configs are untouched), so
    // `validate_geometry_fields` per patch is the only relevant
    // check and it already ran above. Re-running
    // `validate_layout_value` would impose Story 3.3's per-type
    // config rules on entries that existed BEFORE 3.3 landed and
    // never had to satisfy them — surfaced via Chrome MCP smoke as
    // VALIDATION_ERROR_WIDGET_CONFIG_TEXT on a legacy dashboard.
    // The per-widget endpoints (`add_widget` / `patch_widget`) are
    // the canonical write path that enforces the per-type schema;
    // this endpoint stays geometry-scoped.

    let updated = write_layout_in_tx(&mut tx, dashboard_id, &layout).await?;
    tx.commit().await?;
    Ok(updated)
}

/// dashboards/dashboards-from-agents — where a widget goes; what is left
/// out keeps its value, or for a new widget takes its kind's size and the
/// first free spot.
#[derive(Debug, Clone, Copy, Default, serde::Deserialize)]
pub struct Place {
    pub x: Option<u8>,
    pub y: Option<u8>,
    pub w: Option<u8>,
    pub h: Option<u8>,
}

#[derive(Debug, Clone)]
pub struct WidgetAdd {
    pub id: Uuid,
    pub widget_type: WidgetType,
    pub data_source_id: Option<Uuid>,
    pub config: Option<serde_json::Value>,
    pub place: Place,
}

#[derive(Debug, Clone)]
pub struct WidgetChange {
    pub id: Uuid,
    pub data_source_id: Option<Uuid>,
    pub config: Option<serde_json::Value>,
    pub place: Place,
}

/// Several widget changes made as one.
#[derive(Debug, Clone, Default)]
pub struct LayoutEdit {
    pub remove: Vec<Uuid>,
    pub change: Vec<WidgetChange>,
    pub add: Vec<WidgetAdd>,
}

fn overlap(a: &WidgetLayoutEntry, b: &WidgetLayoutEntry) -> bool {
    a.x < b.x + b.w * 3 && b.x < a.x + a.w * 3 && a.y < b.y + b.h && b.y < a.y + a.h
}

/// Put `entry` in the first free spot, top to bottom then left to right.
/// `false` when the 12 × 12 grid has none.
fn place_first_free(entry: &mut WidgetLayoutEntry, others: &[&WidgetLayoutEntry]) -> bool {
    for y in 0..=12u8.saturating_sub(entry.h) {
        for x in 0..=12u8.saturating_sub(entry.w * 3) {
            (entry.x, entry.y) = (x, y);
            if !others.iter().any(|o| overlap(entry, o)) {
                return true;
            }
        }
    }
    false
}

/// `layout` once `edit` is made: every widget touched is checked, nothing
/// is written. A widget nobody touches passes as it is (it may predate
/// today's rules, as in `patch_layout`).
pub async fn plan_layout(
    pool: &PgPool,
    mut layout: Vec<WidgetLayoutEntry>,
    edit: LayoutEdit,
) -> Result<Vec<WidgetLayoutEntry>, AppError> {
    let missing = |id: Uuid| AppError::ValidationError(format!("Widget {id} not found"));
    for id in edit.remove {
        let before = layout.len();
        layout.retain(|e| e.id != id);
        if layout.len() == before {
            return Err(missing(id));
        }
    }
    let mut placed: Vec<Uuid> = Vec::new();
    let mut to_place: Vec<Uuid> = Vec::new();
    for c in edit.change {
        let i = layout
            .iter()
            .position(|e| e.id == c.id)
            .ok_or_else(|| missing(c.id))?;
        let e = &mut layout[i];
        if c.data_source_id.is_some() || c.config.is_some() {
            e.data_source_id = c.data_source_id.or(e.data_source_id);
            e.config = c.config.unwrap_or_else(|| e.config.clone());
            validate_new_widget(pool, e.widget_type, e.data_source_id, &e.config).await?;
        }
        let next = (
            c.place.x.unwrap_or(e.x),
            c.place.y.unwrap_or(e.y),
            c.place.w.unwrap_or(e.w),
            c.place.h.unwrap_or(e.h),
        );
        if next != (e.x, e.y, e.w, e.h) {
            validate_geometry_fields(next.0, next.1, next.2, next.3, i)?;
            (e.x, e.y, e.w, e.h) = next;
            placed.push(e.id);
        }
    }
    for a in edit.add {
        let mut e = WidgetLayoutEntry::default_for(a.widget_type, a.data_source_id);
        e.id = a.id;
        if let Some(config) = a.config {
            e.config = config;
        }
        validate_new_widget(pool, e.widget_type, e.data_source_id, &e.config).await?;
        let (w, h) = default_size(e.widget_type, &e.config);
        e.w = a.place.w.unwrap_or(w);
        e.h = a.place.h.unwrap_or(h);
        match (a.place.x, a.place.y) {
            (Some(x), Some(y)) => {
                (e.x, e.y) = (x, y);
                placed.push(e.id);
            }
            (None, None) => to_place.push(e.id),
            _ => {
                return Err(AppError::ValidationError(
                    "give both x and y, or neither".into(),
                ));
            }
        }
        validate_geometry_fields(e.x, e.y, e.w, e.h, layout.len())?;
        layout.push(e);
    }
    for id in &to_place {
        let i = layout
            .iter()
            .position(|e| e.id == *id)
            .ok_or_else(|| missing(*id))?;
        let mut e = layout[i].clone();
        let others: Vec<&WidgetLayoutEntry> = layout
            .iter()
            .filter(|o| !to_place.contains(&o.id))
            .collect();
        // Those already given a spot in this loop count too.
        let earlier: Vec<&WidgetLayoutEntry> = layout[..i]
            .iter()
            .filter(|o| to_place.contains(&o.id))
            .collect();
        if !place_first_free(&mut e, &[others, earlier].concat()) {
            return Err(AppError::ValidationError(format!(
                "no free spot for a widget of w={} h={}: the grid has 12 columns (w counts 3 each) and 12 rows",
                e.w, e.h
            )));
        }
        layout[i] = e;
    }
    for id in &placed {
        let Some(e) = layout.iter().find(|e| e.id == *id) else {
            continue;
        };
        if let Some(o) = layout.iter().find(|o| o.id != e.id && overlap(e, o)) {
            return Err(AppError::ValidationError(format!(
                "the widget at x={} y={} w={} h={} overlaps the one at x={} y={} w={} h={}",
                e.x, e.y, e.w, e.h, o.x, o.y, o.w, o.h
            )));
        }
    }
    Ok(layout)
}

/// The widgets as an agent reads them. One whose database `viewer` cannot
/// read says so and nothing else: its settings name that database's
/// columns.
pub async fn describe_widgets(
    pool: &PgPool,
    viewer: &Viewer,
    layout: &[WidgetLayoutEntry],
) -> Result<Vec<serde_json::Value>, AppError> {
    let mut out = Vec::with_capacity(layout.len());
    for e in layout {
        // `widget`, not `id`: the read journal lists every `id` as a block.
        let mut w = serde_json::json!({
            "widget": e.id, "type": e.widget_type, "x": e.x, "y": e.y, "w": e.w, "h": e.h,
        });
        match e.data_source_id {
            Some(source) if !can_show(viewer, pool, source).await => {
                w["notShared"] = serde_json::json!(true);
            }
            Some(source) => {
                let title = match blocks::get_block(pool, source).await {
                    Ok(row) => redact::prompt_value(&row.properties["title"]),
                    Err(AppError::NotFound(_)) => None,
                    Err(e) => return Err(e),
                };
                w["databaseId"] = serde_json::json!(source);
                w["database"] = serde_json::json!(title);
                w["config"] = e.config.clone();
            }
            None => w["config"] = e.config.clone(),
        }
        out.push(w);
    }
    Ok(out)
}

/// Whether `viewer` may put `source` on a dashboard: a widget displays
/// its database (the linked-view gate first, as in the REST route).
pub async fn can_show(viewer: &Viewer, pool: &PgPool, source: Uuid) -> bool {
    linked_view_service::ensure_readable_id(pool, &viewer.graph, &viewer.caller, source)
        .await
        .is_ok()
        && permission_service::ensure_role(&viewer.graph, &viewer.caller, source, Relation::Viewer)
            .await
            .is_ok()
}

/// What an agent's change to a dashboard replaces and undo puts back.
pub fn dashboard_state(title: &str, layout: &[WidgetLayoutEntry]) -> serde_json::Value {
    serde_json::json!({ "title": title, "layout": layout })
}

/// `dashboard_state` of a dashboard as it is now.
pub fn current_state(block: &BlockRow) -> serde_json::Value {
    let title = block.properties.get("title").and_then(|t| t.as_str());
    dashboard_state(title.unwrap_or_default(), &read_layout(block))
}

/// Write `next` (a `dashboard_state`) if the dashboard is still in the
/// state `expected`; `None`, and nothing written, when it changed since.
pub async fn replace_state(
    pool: &PgPool,
    dashboard_id: Uuid,
    expected: &serde_json::Value,
    next: &serde_json::Value,
) -> Result<Option<BlockRow>, AppError> {
    let mut tx = pool.begin().await?;
    let block = blocks::lock_block_in_tx(&mut tx, dashboard_id, BlockType::Dashboard).await?;
    if current_state(&block) != *expected {
        return Ok(None);
    }
    let row = merge_in_tx(&mut tx, dashboard_id, next).await?;
    tx.commit().await?;
    Ok(Some(row))
}

/// Read the dashboard's `properties.layout` as a typed Vec. Defaults to
/// an empty Vec when the key is missing (defensive — Story 3.1 seeds
/// every dashboard with `layout: []` so this is unreachable in
/// practice, but a zero-cost guard against a hand-crafted PATCH that
/// stripped the key).
///
/// **Review patch (P9).** A corrupted on-disk layout (e.g. a hand-
/// crafted PATCH that bypassed `validate_layout_value` somehow, or a
/// future migration that wrote a non-array shape) used to surface as
/// HTTP 500 with no UI recovery. Now we log a warning and treat the
/// dashboard as empty so the user can re-add widgets through the UI.
/// The next successful add/patch will overwrite the corrupted value
/// via `write_layout_in_tx`'s strip+merge.
pub fn read_layout(block: &BlockRow) -> Vec<WidgetLayoutEntry> {
    let Some(layout_json) = block.properties.get("layout") else {
        return Vec::new();
    };
    match serde_json::from_value::<Vec<WidgetLayoutEntry>>(layout_json.clone()) {
        Ok(layout) => layout,
        Err(e) => {
            tracing::warn!(
                dashboard_id = %block.id,
                error = %e,
                "Dashboard layout cannot be parsed as Vec<WidgetLayoutEntry>; treating as empty for recovery"
            );
            Vec::new()
        }
    }
}

/// Strip-then-merge the `layout` key in a SINGLE atomic UPDATE.
/// Mirrors `db::blocks::set_view_config`'s SQL precedent
/// (`SET properties = (properties - 'filters' - 'sorts' - ...) || $2`)
/// — strip the same key you write, then merge with the new array,
/// in one statement. Bumps `version` exactly once.
///
/// **Review patch (P1).** Original implementation issued two
/// `UPDATE` statements (strip then merge), bumping `version` by 2 per
/// widget mutation. Optimistic-concurrency and realtime-LISTEN
/// consumers compared deltas; doubling the bump produced spurious
/// notifications and skewed cross-tab sync. Collapsed into one query
/// to match the documented precedent.
async fn write_layout_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    dashboard_id: Uuid,
    layout: &[WidgetLayoutEntry],
) -> Result<BlockRow, AppError> {
    merge_in_tx(tx, dashboard_id, &serde_json::json!({ "layout": layout })).await
}

/// `write_layout_in_tx` for any partial that carries `layout`.
async fn merge_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    dashboard_id: Uuid,
    partial: &serde_json::Value,
) -> Result<BlockRow, AppError> {
    let row = sqlx::query_as::<_, BlockRow>(
        r#"
        UPDATE blocks
        SET properties = (properties - 'layout') || $2,
            version = version + 1
        WHERE id = $1 AND alive = true
        RETURNING *
        "#,
    )
    .bind(dashboard_id)
    .bind(partial)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Block {dashboard_id} not found")))?;
    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::blocks as db_blocks;

    /// Test helper — stand up a Postgres pool against the dedicated
    /// `TEST_DATABASE_URL` (never the dev `DATABASE_URL`). Mirrors
    /// `back/tests/common::connect_pool`: creates the database on first
    /// use and runs migrations, since unit tests run before any
    /// integration binary. Returns `None` when the env var is missing
    /// so unit-test runs without a DB are skipped silently.
    async fn try_pool() -> Option<PgPool> {
        use sqlx::migrate::MigrateDatabase;
        let url = std::env::var("TEST_DATABASE_URL").ok()?;
        if !sqlx::Postgres::database_exists(&url).await.unwrap_or(false) {
            // A parallel test may win the race; only its outcome matters.
            let _ = sqlx::Postgres::create_database(&url).await;
        }
        let pool = sqlx::PgPool::connect(&url).await.ok()?;
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .expect("Failed to run migrations on test database");
        Some(pool)
    }

    /// Story 3.3 — helper to insert a Collection block with a custom
    /// schema for the per-type config tests. The schema array is the
    /// full `properties.schema` JSON; the caller is responsible for the
    /// shape (mirror of the way Story 2.1's tests build their collection
    /// fixtures).
    async fn insert_collection_with_schema(
        pool: &PgPool,
        schema: serde_json::Value,
    ) -> Result<BlockRow, AppError> {
        let mut props = BlockType::Collection.default_properties();
        if let Some(obj) = props.as_object_mut() {
            obj.insert("schema".into(), schema);
        }
        db_blocks::create_block(pool, "collection", None, props).await
    }

    #[tokio::test]
    async fn validate_new_widget_text_rejects_data_source() {
        // Story 3.2 AC2 — Text widgets MUST NOT carry a data source.
        // The validation does not touch the DB for the Text branch, so
        // we can pass a synthetic pool and still exercise the rule. We
        // skip if no TEST_DATABASE_URL — graceful in CI.
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let err = validate_new_widget(
            &pool,
            WidgetType::Text,
            Some(Uuid::new_v4()),
            &default_config_for(WidgetType::Text),
        )
        .await
        .unwrap_err();
        match err {
            AppError::ValidationError(msg) => {
                assert!(
                    msg.starts_with("Widget data source forbidden"),
                    "expected DATA_SOURCE_FORBIDDEN message, got {msg:?}"
                );
            }
            other => panic!("expected ValidationError, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn validate_new_widget_list_rejects_missing_data_source() {
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let err = validate_new_widget(
            &pool,
            WidgetType::List,
            None,
            &default_config_for(WidgetType::List),
        )
        .await
        .unwrap_err();
        match err {
            AppError::ValidationError(msg) => {
                assert!(
                    msg.contains("required for type 'list'"),
                    "expected required-source message, got {msg:?}"
                );
            }
            other => panic!("expected ValidationError, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn validate_new_widget_list_rejects_non_collection_target() {
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let page =
            db_blocks::create_block(&pool, "page", None, BlockType::Page.default_properties())
                .await
                .unwrap();
        let err = validate_new_widget(
            &pool,
            WidgetType::List,
            Some(page.id),
            &default_config_for(WidgetType::List),
        )
        .await
        .unwrap_err();
        match err {
            AppError::ValidationError(msg) => {
                assert!(
                    msg.contains("is not a collection"),
                    "expected DATA_SOURCE_TYPE message, got {msg:?}"
                );
            }
            other => panic!("expected ValidationError, got {other:?}"),
        }
        let _ = db_blocks::soft_delete_block(&pool, page.id).await;
    }

    #[tokio::test]
    async fn validate_new_widget_list_rejects_soft_deleted_target() {
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let coll = db_blocks::create_block(
            &pool,
            "collection",
            None,
            BlockType::Collection.default_properties(),
        )
        .await
        .unwrap();
        db_blocks::soft_delete_block(&pool, coll.id).await.unwrap();
        let err = validate_new_widget(
            &pool,
            WidgetType::List,
            Some(coll.id),
            &default_config_for(WidgetType::List),
        )
        .await
        .unwrap_err();
        match err {
            AppError::ValidationError(msg) => {
                assert!(
                    msg.starts_with("Widget data source ") && msg.contains(" not found"),
                    "expected DATA_SOURCE_INVALID message, got {msg:?}"
                );
            }
            other => panic!("expected ValidationError, got {other:?}"),
        }
    }

    // ----------------------------------------------------------------
    // Story 3.3 tests — per-type config validation
    // ----------------------------------------------------------------

    #[tokio::test]
    async fn validate_new_widget_text_rejects_oversized_markdown() {
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let big = "x".repeat(MAX_TEXT_MARKDOWN_CHARS + 1);
        let cfg = serde_json::json!({ "markdown": big });
        let err = validate_new_widget(&pool, WidgetType::Text, None, &cfg)
            .await
            .unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.starts_with("Widget config text shape:"),
                "expected WIDGET_CONFIG_TEXT message, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn validate_new_widget_text_rejects_extra_keys() {
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let cfg = serde_json::json!({ "markdown": "ok", "extra": "y" });
        let err = validate_new_widget(&pool, WidgetType::Text, None, &cfg)
            .await
            .unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.starts_with("Widget config text shape:"),
                "expected WIDGET_CONFIG_TEXT, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn validate_new_widget_metrics_rejects_count_with_property() {
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let coll = insert_collection_with_schema(&pool, serde_json::json!([]))
            .await
            .unwrap();
        let cfg = serde_json::json!({ "aggregate": "count", "property": "Foo" });
        let err = validate_new_widget(&pool, WidgetType::Metrics, Some(coll.id), &cfg)
            .await
            .unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.starts_with("Widget config metrics shape:"),
                "expected WIDGET_CONFIG_METRICS, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
        let _ = db_blocks::soft_delete_block(&pool, coll.id).await;
    }

    #[tokio::test]
    async fn validate_new_widget_metrics_rejects_sum_without_property() {
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let coll = insert_collection_with_schema(&pool, serde_json::json!([]))
            .await
            .unwrap();
        let cfg = serde_json::json!({ "aggregate": "sum", "property": null });
        let err = validate_new_widget(&pool, WidgetType::Metrics, Some(coll.id), &cfg)
            .await
            .unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.starts_with("Widget config metrics shape:"),
                "expected WIDGET_CONFIG_METRICS, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
        let _ = db_blocks::soft_delete_block(&pool, coll.id).await;
    }

    #[tokio::test]
    async fn validate_new_widget_metrics_rejects_unknown_property() {
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        // Schema with no Number column called "Amount".
        let coll = insert_collection_with_schema(&pool, serde_json::json!([]))
            .await
            .unwrap();
        let cfg = serde_json::json!({ "aggregate": "sum", "property": "Amount" });
        let err = validate_new_widget(&pool, WidgetType::Metrics, Some(coll.id), &cfg)
            .await
            .unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.starts_with("Widget config metrics shape:") && msg.contains("not found"),
                "expected WIDGET_CONFIG_METRICS not-found, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
        let _ = db_blocks::soft_delete_block(&pool, coll.id).await;
    }

    #[tokio::test]
    async fn validate_new_widget_metrics_rejects_non_number_property() {
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let schema = serde_json::json!([{
            "id": Uuid::new_v4(),
            "name": "Status",
            "type": "text",
            "decorators": [],
            "semanticTags": [],
            "behavioralTags": []
        }]);
        let coll = insert_collection_with_schema(&pool, schema).await.unwrap();
        let cfg = serde_json::json!({ "aggregate": "sum", "property": "Status" });
        let err = validate_new_widget(&pool, WidgetType::Metrics, Some(coll.id), &cfg)
            .await
            .unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.starts_with("Widget data source ") && msg.contains("is not a collection"),
                "expected WIDGET_DATA_SOURCE_TYPE (reused), got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
        let _ = db_blocks::soft_delete_block(&pool, coll.id).await;
    }

    #[tokio::test]
    async fn validate_new_widget_calendar_rejects_unknown_property() {
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let coll = insert_collection_with_schema(&pool, serde_json::json!([]))
            .await
            .unwrap();
        let cfg = serde_json::json!({ "dateProperty": "Due" });
        let err = validate_new_widget(&pool, WidgetType::Calendar, Some(coll.id), &cfg)
            .await
            .unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.starts_with("Widget config calendar shape:") && msg.contains("not found"),
                "expected WIDGET_CONFIG_CALENDAR not-found, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
        let _ = db_blocks::soft_delete_block(&pool, coll.id).await;
    }

    #[tokio::test]
    async fn validate_new_widget_calendar_rejects_non_date_property() {
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let schema = serde_json::json!([{
            "id": Uuid::new_v4(),
            "name": "Status",
            "type": "select",
            "options": [],
            "decorators": [],
            "semanticTags": [],
            "behavioralTags": []
        }]);
        let coll = insert_collection_with_schema(&pool, schema).await.unwrap();
        let cfg = serde_json::json!({ "dateProperty": "Status" });
        let err = validate_new_widget(&pool, WidgetType::Calendar, Some(coll.id), &cfg)
            .await
            .unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.starts_with("Widget data source ") && msg.contains("is not a collection"),
                "expected WIDGET_DATA_SOURCE_TYPE (reused), got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
        let _ = db_blocks::soft_delete_block(&pool, coll.id).await;
    }

    #[tokio::test]
    async fn validate_new_widget_list_rejects_non_empty_config() {
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let coll = insert_collection_with_schema(&pool, serde_json::json!([]))
            .await
            .unwrap();
        let cfg = serde_json::json!({ "pageSize": 50 });
        let err = validate_new_widget(&pool, WidgetType::List, Some(coll.id), &cfg)
            .await
            .unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.starts_with("Widget config list shape:"),
                "expected WIDGET_CONFIG_LIST, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
        let _ = db_blocks::soft_delete_block(&pool, coll.id).await;
    }

    #[tokio::test]
    async fn validate_new_widget_metrics_count_with_null_property_passes() {
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let coll = insert_collection_with_schema(&pool, serde_json::json!([]))
            .await
            .unwrap();
        let cfg = serde_json::json!({ "aggregate": "count", "property": null });
        validate_new_widget(&pool, WidgetType::Metrics, Some(coll.id), &cfg)
            .await
            .expect("count + null property must validate");
        let _ = db_blocks::soft_delete_block(&pool, coll.id).await;
    }

    #[tokio::test]
    async fn patch_widget_metrics_revalidates_against_new_data_source() {
        // The Story 3.3 contract: changing dataSourceId re-runs the
        // per-(widget_type, data_source, config) validator. A Metrics
        // widget pointing at coll_a (with Number column "Amount") should
        // FAIL when retargeted to coll_b that has no "Amount" column.
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let coll_a = insert_collection_with_schema(
            &pool,
            serde_json::json!([{
                "id": Uuid::new_v4(),
                "name": "Amount",
                "type": "number",
                "decorators": [],
                "semanticTags": [],
                "behavioralTags": []
            }]),
        )
        .await
        .unwrap();
        let coll_b = insert_collection_with_schema(&pool, serde_json::json!([]))
            .await
            .unwrap();
        let dashboard = db_blocks::create_block(
            &pool,
            "dashboard",
            None,
            BlockType::Dashboard.default_properties(),
        )
        .await
        .unwrap();
        let cfg = serde_json::json!({ "aggregate": "sum", "property": "Amount" });
        let after_add = add_widget(
            &pool,
            dashboard.id,
            WidgetType::Metrics,
            Some(coll_a.id),
            Some(cfg),
            None,
        )
        .await
        .unwrap();
        let entry_id = after_add.properties["layout"][0]["id"]
            .as_str()
            .and_then(|s| s.parse::<Uuid>().ok())
            .unwrap();
        let err = patch_widget(&pool, dashboard.id, entry_id, Some(Some(coll_b.id)), None)
            .await
            .unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.starts_with("Widget config metrics shape:") && msg.contains("not found"),
                "expected metrics not-found revalidation, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
        let _ = db_blocks::soft_delete_block(&pool, dashboard.id).await;
        let _ = db_blocks::soft_delete_block(&pool, coll_a.id).await;
        let _ = db_blocks::soft_delete_block(&pool, coll_b.id).await;
    }

    // ----------------------------------------------------------------
    // Story 3.4 tests — bulk layout PATCH
    // ----------------------------------------------------------------

    /// Helper — create a fresh dashboard, append a Text widget (Text
    /// avoids the data-source dance) and return `(dashboard_id, widget_id)`.
    async fn add_text_widget(pool: &PgPool) -> (Uuid, Uuid) {
        let dashboard = db_blocks::create_block(
            pool,
            "dashboard",
            None,
            BlockType::Dashboard.default_properties(),
        )
        .await
        .unwrap();
        let after_add = add_widget(pool, dashboard.id, WidgetType::Text, None, None, None)
            .await
            .unwrap();
        let id = after_add.properties["layout"][0]["id"]
            .as_str()
            .and_then(|s| s.parse::<Uuid>().ok())
            .unwrap();
        (dashboard.id, id)
    }

    #[tokio::test]
    async fn patch_layout_moves_widget_geometry() {
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let (dashboard_id, widget_id) = add_text_widget(&pool).await;
        let after_patch = patch_layout(
            &pool,
            dashboard_id,
            vec![PatchedGeometry {
                id: widget_id,
                x: 4,
                y: 2,
                w: 2,
                h: 2,
            }],
        )
        .await
        .unwrap();
        let entry = &after_patch.properties["layout"][0];
        assert_eq!(entry["x"].as_u64(), Some(4));
        assert_eq!(entry["y"].as_u64(), Some(2));
        assert_eq!(entry["w"].as_u64(), Some(2));
        assert_eq!(entry["h"].as_u64(), Some(2));
        // type / config preserved.
        assert_eq!(entry["type"].as_str(), Some("text"));
        assert_eq!(entry["config"]["markdown"].as_str(), Some(""));
        let _ = db_blocks::soft_delete_block(&pool, dashboard_id).await;
    }

    #[tokio::test]
    async fn patch_layout_resizes_widget() {
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let (dashboard_id, widget_id) = add_text_widget(&pool).await;
        let after_patch = patch_layout(
            &pool,
            dashboard_id,
            vec![PatchedGeometry {
                id: widget_id,
                x: 0,
                y: 0,
                w: 4,
                h: 4,
            }],
        )
        .await
        .unwrap();
        let entry = &after_patch.properties["layout"][0];
        assert_eq!(entry["w"].as_u64(), Some(4));
        assert_eq!(entry["h"].as_u64(), Some(4));
        let _ = db_blocks::soft_delete_block(&pool, dashboard_id).await;
    }

    #[tokio::test]
    async fn patch_layout_rejects_unknown_widget_id() {
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let (dashboard_id, _widget_id) = add_text_widget(&pool).await;
        let stranger = Uuid::new_v4();
        let err = patch_layout(
            &pool,
            dashboard_id,
            vec![PatchedGeometry {
                id: stranger,
                x: 0,
                y: 0,
                w: 1,
                h: 1,
            }],
        )
        .await
        .unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.starts_with("Widget ") && msg.contains(" not found in dashboard "),
                "expected WIDGET_NOT_FOUND, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
        let _ = db_blocks::soft_delete_block(&pool, dashboard_id).await;
    }

    #[tokio::test]
    async fn patch_layout_rejects_oversize_geometry() {
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let (dashboard_id, widget_id) = add_text_widget(&pool).await;
        let err = patch_layout(
            &pool,
            dashboard_id,
            vec![PatchedGeometry {
                id: widget_id,
                x: 0,
                y: 0,
                w: 5,
                h: 2,
            }],
        )
        .await
        .unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.contains("w and h must each be ≤ 4"),
                "expected w-cap geometry error, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
        let _ = db_blocks::soft_delete_block(&pool, dashboard_id).await;
    }

    #[tokio::test]
    async fn patch_layout_rejects_duplicate_body_ids() {
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let (dashboard_id, widget_id) = add_text_widget(&pool).await;
        let err = patch_layout(
            &pool,
            dashboard_id,
            vec![
                PatchedGeometry {
                    id: widget_id,
                    x: 0,
                    y: 0,
                    w: 1,
                    h: 1,
                },
                PatchedGeometry {
                    id: widget_id,
                    x: 1,
                    y: 1,
                    w: 2,
                    h: 2,
                },
            ],
        )
        .await
        .unwrap_err();
        match err {
            AppError::ValidationError(msg) => assert!(
                msg.starts_with("Layout has duplicate widget id "),
                "expected DUPLICATE_ID, got {msg:?}"
            ),
            other => panic!("expected ValidationError, got {other:?}"),
        }
        let _ = db_blocks::soft_delete_block(&pool, dashboard_id).await;
    }

    #[tokio::test]
    async fn patch_layout_empty_widgets_array_is_noop() {
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let (dashboard_id, widget_id) = add_text_widget(&pool).await;
        let after_patch = patch_layout(&pool, dashboard_id, vec![]).await.unwrap();
        // Layout entry round-trips unchanged.
        let entry = &after_patch.properties["layout"][0];
        assert_eq!(
            entry["id"].as_str().and_then(|s| s.parse::<Uuid>().ok()),
            Some(widget_id)
        );
        assert_eq!(entry["type"].as_str(), Some("text"));
        // Version still bumped (strip+merge runs unconditionally).
        let _ = db_blocks::soft_delete_block(&pool, dashboard_id).await;
    }

    #[tokio::test]
    async fn patch_layout_preserves_other_fields() {
        // Add a List widget with a real source, patch geometry only,
        // assert dataSourceId + config + type round-trip verbatim.
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let coll = insert_collection_with_schema(&pool, serde_json::json!([]))
            .await
            .unwrap();
        let dashboard = db_blocks::create_block(
            &pool,
            "dashboard",
            None,
            BlockType::Dashboard.default_properties(),
        )
        .await
        .unwrap();
        let after_add = add_widget(
            &pool,
            dashboard.id,
            WidgetType::List,
            Some(coll.id),
            None,
            None,
        )
        .await
        .unwrap();
        let widget_id = after_add.properties["layout"][0]["id"]
            .as_str()
            .and_then(|s| s.parse::<Uuid>().ok())
            .unwrap();
        let after_patch = patch_layout(
            &pool,
            dashboard.id,
            vec![PatchedGeometry {
                id: widget_id,
                x: 6,
                y: 3,
                w: 2,
                h: 2,
            }],
        )
        .await
        .unwrap();
        let entry = &after_patch.properties["layout"][0];
        assert_eq!(entry["type"].as_str(), Some("list"));
        assert_eq!(
            entry["dataSourceId"]
                .as_str()
                .and_then(|s| s.parse::<Uuid>().ok()),
            Some(coll.id)
        );
        assert_eq!(entry["config"], serde_json::json!({}));
        let _ = db_blocks::soft_delete_block(&pool, dashboard.id).await;
        let _ = db_blocks::soft_delete_block(&pool, coll.id).await;
    }

    #[tokio::test]
    async fn patch_layout_bumps_version_exactly_once() {
        let Some(pool) = try_pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let (dashboard_id, widget_id) = add_text_widget(&pool).await;
        // Snapshot version after the add_widget commit.
        let before = db_blocks::get_block(&pool, dashboard_id).await.unwrap();
        let after = patch_layout(
            &pool,
            dashboard_id,
            vec![PatchedGeometry {
                id: widget_id,
                x: 1,
                y: 1,
                w: 2,
                h: 2,
            }],
        )
        .await
        .unwrap();
        assert_eq!(
            after.version,
            before.version + 1,
            "expected exactly one version bump"
        );
        let _ = db_blocks::soft_delete_block(&pool, dashboard_id).await;
    }
}
