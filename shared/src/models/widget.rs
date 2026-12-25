use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Story 3.2 — kinds of widget that can sit inside a Dashboard's
/// `properties.layout`. Mirrors `BlockType`'s pattern: kebab-case wire
/// strings, exhaustive enum so per-type validation rules stay typed at
/// compile time.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "kebab-case")]
pub enum WidgetType {
    List,
    Metrics,
    Calendar,
    Text,
    /// intelligence/answer-questions — a question pinned from "Demander
    /// à Devotion". Only the question is stored; each reader's screen
    /// asks it with that reader's own rights (never a stored answer:
    /// a dashboard is shared, the answer is not).
    Question,
    /// dashboards/live-widgets — one panel of the operator's live
    /// collector (`config.panel`). Only the panel's name is stored.
    Live,
    /// plugins/register-widget-types — one panel of a plugin
    /// (`config.plugin`, `config.panel`). Only that is stored: what it
    /// shows comes from the plugin, for administrators.
    Plugin,
}

/// Story 3.3 — default geometry per widget kind. Each unit of `w` maps
/// to 3 grid columns at render time (12-col grid divided by max `w=4`);
/// each unit of `h` maps to 1 row. Story 3.4 will let the user override
/// via drag/resize.
///
/// - `Text` → (2, 2) → 6 cols × 2 rows (short note).
/// - `List` → (2, 3) → 6 cols × 3 rows (room for 8-12 visible rows).
/// - `Metrics` → (1, 2) → 3 cols × 2 rows (a single big number).
/// - `Calendar` → (4, 4) → 12 cols × 4 rows (full-width month grid).
pub const fn default_geometry(widget_type: WidgetType) -> (u8, u8) {
    match widget_type {
        WidgetType::Text => (2, 2),
        WidgetType::List => (2, 3),
        WidgetType::Metrics => (1, 2),
        WidgetType::Calendar => (4, 4),
        WidgetType::Question | WidgetType::Live => (2, 3),
        WidgetType::Plugin => (2, 4),
    }
}

/// The size a new widget takes: `default_geometry`, except for a live
/// panel, whose content follows its size (`panelBody` in
/// `LiveWidgetBody.tsx`): one number is small, a list or gauges medium.
pub fn default_size(widget_type: WidgetType, config: &serde_json::Value) -> (u8, u8) {
    if widget_type != WidgetType::Live {
        return default_geometry(widget_type);
    }
    match config["panel"].as_str() {
        Some("jellyfin" | "netbird" | "minecraft" | "music") => (1, 1),
        _ => (2, 2),
    }
}

/// Story 3.3 — per-type seed config returned by `default_for`. The
/// shape matches `validate_new_widget`'s rules:
///
/// - `Text` → `{ markdown: "" }`
/// - `Metrics` → `{ aggregate: "count", property: null }`
/// - `Calendar` → `{ dateProperty: null }`
/// - `List` → `{}`
pub fn default_config_for(widget_type: WidgetType) -> serde_json::Value {
    match widget_type {
        WidgetType::Text => serde_json::json!({ "markdown": "" }),
        WidgetType::Metrics => serde_json::json!({ "aggregate": "count", "property": null }),
        WidgetType::Calendar => serde_json::json!({ "dateProperty": null }),
        WidgetType::List => serde_json::json!({}),
        WidgetType::Question => serde_json::json!({ "question": "" }),
        WidgetType::Live => serde_json::json!({ "panel": "services" }),
        // Not usable as it is: the plugin is required.
        WidgetType::Plugin => serde_json::json!({ "plugin": null, "panel": "" }),
    }
}

/// Helper used by `#[serde(default = "...")]` so a stale Story 3.2 row
/// (no `config` key on the wire) deserialises with an explicit empty
/// object rather than `Value::Null`. Keeps the wire shape uniform.
fn empty_object() -> serde_json::Value {
    serde_json::Value::Object(serde_json::Map::new())
}

/// Story 3.2 — one entry inside a Dashboard's `properties.layout`.
///
/// Wire shape is camelCase (`#[serde(rename_all = "camelCase")]`); the
/// `widget_type` field is renamed to `"type"` on the wire to match the
/// existing block payload convention (`block.type`). Geometry fields
/// (`x`, `y`, `w`, `h`) are honored as they are by the frontend grid: two
/// entries at the same spot cover each other. `widget_service` finds a
/// new widget its spot.
///
/// `data_source_id` is `Option<Uuid>` (NOT a typed enum) because:
///   - `Text` widgets have no source; `List` / `Metrics` / `Calendar`
///     point at a `Collection` block.
///   - Future widget kinds (saved view, page, dashboard-as-source — J4)
///     may need different source kinds; keeping a single optional UUID
///     leaves the wire shape stable across that evolution.
///
/// Per-(widget_type, data_source_id) validation lives in
/// `back/src/services/widget_service::validate_new_widget` — the shared
/// crate intentionally does not embed that rule because it requires a
/// DB lookup (collection-existence check).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WidgetLayoutEntry {
    pub id: Uuid,
    #[serde(rename = "type")]
    pub widget_type: WidgetType,
    /// `null` when the widget has no source (Text widgets) — explicit
    /// null preserves the round-trip shape across all widget kinds.
    pub data_source_id: Option<Uuid>,
    pub x: u8,
    pub y: u8,
    pub w: u8,
    pub h: u8,
    /// Story 3.3 — opaque per-type config bag. Per-type schema is
    /// enforced by `widget_service::validate_new_widget` (server) and
    /// `parseDashboardLayout` / `parse{Text,Metrics,Calendar}Config`
    /// (client). Default is `{}` so the round-trip stays bit-identical
    /// across all widget kinds: Story 3.2 rows that lack `config` on
    /// the wire still deserialise cleanly via `#[serde(default)]`.
    #[serde(default = "empty_object")]
    pub config: serde_json::Value,
}

impl WidgetLayoutEntry {
    /// Construct a fresh entry with per-type default geometry and
    /// per-type default config. Story 3.4 will let the user override
    /// the geometry via drag/resize; Story 3.3's seeds (1×2 Metrics,
    /// 4×4 Calendar, etc.) ship the right first-impression sizes.
    pub fn default_for(widget_type: WidgetType, data_source_id: Option<Uuid>) -> Self {
        let (w, h) = default_geometry(widget_type);
        Self {
            id: Uuid::new_v4(),
            widget_type,
            data_source_id,
            x: 0,
            y: 0,
            w,
            h,
            config: default_config_for(widget_type),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widget_type_serializes_to_kebab_case() {
        assert_eq!(
            serde_json::to_value(WidgetType::Calendar).unwrap(),
            serde_json::json!("calendar")
        );
        assert_eq!(
            serde_json::to_value(WidgetType::List).unwrap(),
            serde_json::json!("list")
        );
        assert_eq!(
            serde_json::to_value(WidgetType::Metrics).unwrap(),
            serde_json::json!("metrics")
        );
        assert_eq!(
            serde_json::to_value(WidgetType::Text).unwrap(),
            serde_json::json!("text")
        );
        // Round-trip back through the deserializer.
        let back: WidgetType = serde_json::from_value(serde_json::json!("text")).unwrap();
        assert_eq!(back, WidgetType::Text);
    }

    #[test]
    fn widget_layout_entry_serializes_to_camel_case() {
        let entry = WidgetLayoutEntry {
            id: Uuid::nil(),
            widget_type: WidgetType::List,
            data_source_id: Some(Uuid::nil()),
            x: 0,
            y: 0,
            w: 2,
            h: 2,
            config: serde_json::json!({}),
        };
        let v = serde_json::to_value(&entry).unwrap();
        // Wire keys: id, type, dataSourceId, x, y, w, h, config.
        assert!(v.get("id").is_some());
        assert_eq!(v.get("type").and_then(|t| t.as_str()), Some("list"));
        assert!(v.get("dataSourceId").is_some());
        // The Rust field name `widget_type` MUST NOT leak to the wire —
        // the rename to `"type"` is what keeps payloads bit-identical to
        // the block payload convention.
        assert!(v.get("widgetType").is_none());
        assert!(v.get("widget_type").is_none());
        assert!(v.get("data_source_id").is_none());
        assert!(v.get("x").is_some());
        assert!(v.get("y").is_some());
        assert!(v.get("w").is_some());
        assert!(v.get("h").is_some());
        assert!(v.get("config").is_some());
    }

    #[test]
    fn widget_layout_entry_default_for_seed() {
        let entry = WidgetLayoutEntry::default_for(WidgetType::Text, None);
        assert_eq!(entry.widget_type, WidgetType::Text);
        assert!(entry.data_source_id.is_none());
        // Story 3.3 — per-type default geometry. Text seeds at 2×2.
        assert_eq!((entry.x, entry.y, entry.w, entry.h), (0, 0, 2, 2));
        // Each call mints a fresh id so two consecutive defaults are
        // distinct — the per-dashboard id-uniqueness invariant relies
        // on this.
        let other = WidgetLayoutEntry::default_for(WidgetType::Text, None);
        assert_ne!(entry.id, other.id);
    }

    #[test]
    fn widget_layout_entry_text_omits_data_source() {
        let entry = WidgetLayoutEntry::default_for(WidgetType::Text, None);
        let v = serde_json::to_value(&entry).unwrap();
        // `dataSourceId` is present and explicitly `null` (NOT absent),
        // so the wire shape is uniform across every widget kind. Future
        // consumers (frontend `parseDashboardLayout`, the in-tx merge)
        // can treat null and absent identically, but persisting null
        // means a round-trip never silently downgrades the shape.
        assert_eq!(v.get("dataSourceId"), Some(&serde_json::Value::Null));
    }

    #[test]
    fn widget_layout_entry_round_trips_through_block_properties() {
        // The Story 3.1 seed shape is `{ "title": "...", "layout": [] }`.
        // Adding a single entry round-trips through serde without any
        // structural drift.
        let mut props = serde_json::json!({ "title": "Untitled dashboard", "layout": [] });
        let entry = WidgetLayoutEntry::default_for(WidgetType::List, Some(Uuid::new_v4()));
        props["layout"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::to_value(&entry).unwrap());

        let serialized = serde_json::to_string(&props).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&serialized).unwrap();
        let layout: Vec<WidgetLayoutEntry> =
            serde_json::from_value(parsed["layout"].clone()).unwrap();
        assert_eq!(layout.len(), 1);
        assert_eq!(layout[0], entry);
        // Story 3.3 — `config` is preserved verbatim across the
        // round-trip and (for List) is the empty object literal.
        assert_eq!(layout[0].config, serde_json::json!({}));
    }

    // ----------------------------------------------------------------
    // Story 3.3 tests
    // ----------------------------------------------------------------

    #[test]
    fn widget_layout_entry_default_for_seeds_per_type_geometry() {
        // Per AC1.3 / AC10 — each kind gets its own seed `(w, h)`.
        // Story 3.4 will let the user override; the seeds make new
        // dashboards look right out of the box.
        assert_eq!(
            (
                WidgetLayoutEntry::default_for(WidgetType::Text, None).w,
                WidgetLayoutEntry::default_for(WidgetType::Text, None).h
            ),
            (2, 2)
        );
        assert_eq!(
            (
                WidgetLayoutEntry::default_for(WidgetType::List, Some(Uuid::nil())).w,
                WidgetLayoutEntry::default_for(WidgetType::List, Some(Uuid::nil())).h
            ),
            (2, 3)
        );
        assert_eq!(
            (
                WidgetLayoutEntry::default_for(WidgetType::Metrics, Some(Uuid::nil())).w,
                WidgetLayoutEntry::default_for(WidgetType::Metrics, Some(Uuid::nil())).h
            ),
            (1, 2)
        );
        assert_eq!(
            (
                WidgetLayoutEntry::default_for(WidgetType::Calendar, Some(Uuid::nil())).w,
                WidgetLayoutEntry::default_for(WidgetType::Calendar, Some(Uuid::nil())).h
            ),
            (4, 4)
        );
    }

    #[test]
    fn widget_layout_entry_default_for_seeds_per_type_config() {
        // Per AC1 — Text → `{ markdown: "" }`, Metrics → count seed,
        // Calendar → null-dateProperty seed, List → empty object.
        let text = WidgetLayoutEntry::default_for(WidgetType::Text, None);
        assert_eq!(text.config, serde_json::json!({ "markdown": "" }));

        let metrics = WidgetLayoutEntry::default_for(WidgetType::Metrics, Some(Uuid::nil()));
        assert_eq!(
            metrics.config,
            serde_json::json!({ "aggregate": "count", "property": null })
        );

        let calendar = WidgetLayoutEntry::default_for(WidgetType::Calendar, Some(Uuid::nil()));
        assert_eq!(calendar.config, serde_json::json!({ "dateProperty": null }));

        let list = WidgetLayoutEntry::default_for(WidgetType::List, Some(Uuid::nil()));
        assert_eq!(list.config, serde_json::json!({}));
    }

    #[test]
    fn widget_layout_entry_serializes_config_as_camel_case() {
        // Per AC1.4 — the wire keys inside `config` stay camelCase
        // (`aggregate`, `dataSourceId`, `dateProperty`, `markdown`).
        // Round-trip a Metrics entry and assert the keys land at the
        // top level of `config` without any Rust-side rename leaking.
        let mut entry = WidgetLayoutEntry::default_for(WidgetType::Metrics, Some(Uuid::nil()));
        entry.config = serde_json::json!({ "aggregate": "sum", "property": "Amount" });
        let v = serde_json::to_value(&entry).unwrap();
        let cfg = v.get("config").unwrap();
        assert_eq!(cfg.get("aggregate").and_then(|x| x.as_str()), Some("sum"));
        assert_eq!(cfg.get("property").and_then(|x| x.as_str()), Some("Amount"));
        // Confirm there is no accidental snake_case leak.
        assert!(cfg.get("aggregate_kind").is_none());
    }

    #[test]
    fn widget_layout_entry_round_trips_calendar_date_property_case_preserved() {
        // Per AC1.4 — case is preserved on the wire; case-folding is a
        // validation-time concern, not a storage concern. A user typing
        // "Due Date" must round-trip with that exact casing.
        let mut entry = WidgetLayoutEntry::default_for(WidgetType::Calendar, Some(Uuid::nil()));
        entry.config = serde_json::json!({ "dateProperty": "Due Date" });
        let s = serde_json::to_string(&entry).unwrap();
        let parsed: WidgetLayoutEntry = serde_json::from_str(&s).unwrap();
        assert_eq!(
            parsed.config.get("dateProperty").and_then(|x| x.as_str()),
            Some("Due Date")
        );
    }

    #[test]
    fn widget_layout_entry_default_config_is_object_not_null() {
        // Per AC1.4 — every kind's default `config` is an object, never
        // `null`. Future consumers (validators, frontend accessors) can
        // assume `Value::Object(_)` without a null branch.
        for kind in [
            WidgetType::Text,
            WidgetType::List,
            WidgetType::Metrics,
            WidgetType::Calendar,
        ] {
            let entry = WidgetLayoutEntry::default_for(kind, Some(Uuid::nil()));
            assert!(
                entry.config.is_object(),
                "{kind:?} default config must be an object, got {:?}",
                entry.config
            );
        }
    }

    #[test]
    fn widget_layout_entry_deserializes_legacy_3_2_row_without_config() {
        // Backwards compat — a Story 3.2 row had no `config` key on the
        // wire. `#[serde(default = "empty_object")]` fills it in as `{}`.
        let legacy = serde_json::json!({
            "id": Uuid::nil(),
            "type": "list",
            "dataSourceId": Uuid::nil(),
            "x": 0, "y": 0, "w": 2, "h": 2
        });
        let parsed: WidgetLayoutEntry = serde_json::from_value(legacy).unwrap();
        assert_eq!(parsed.config, serde_json::json!({}));
    }
}
