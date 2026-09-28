use serde::{Deserialize, Serialize};

/// Default encryption tier for newly created blocks. Tier 4 is
/// "at-rest only" — the lowest of the four tiers in the security model
/// (see `docs/security-model.md`). Pages, collections, child blocks all
/// start at this tier today; Epic 4 will introduce per-block tier
/// selection at creation time and may flip the default to tier 3.
pub const DEFAULT_ENCRYPTION_TIER: i16 = 4;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum BlockType {
    Page,
    Text,
    Heading,
    BulletList,
    NumberedList,
    ToggleList,
    Image,
    Video,
    Embed,
    Code,
    Quote,
    Divider,
    Table,
    Callout,
    Collection,
    CollectionView,
    Dashboard,
    /// global-query/save-global-views — a cross-database query saved
    /// under a name. It stores the query only; the result is computed
    /// every time the view is opened, for whoever opens it.
    GlobalView,
    /// databases/embed-linked-views — a database shown inside a page
    /// that is not its own: one view (presentation, filters, sorts,
    /// grouping, hidden columns) of a source collection living elsewhere.
    /// Its parent is the host page; `properties.sourceCollectionId`
    /// names the source and never changes.
    LinkedView,
}

impl std::fmt::Display for BlockType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = serde_json::to_value(self)
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default();
        write!(f, "{s}")
    }
}

impl std::str::FromStr for BlockType {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        serde_json::from_value(serde_json::Value::String(s.to_string()))
            .map_err(|_| format!("Invalid block type: {s}"))
    }
}

/// Infallible-to-fallible bridge so `BlockRow` can use the sqlx attribute
/// `#[sqlx(try_from = "String")]` to decode a Postgres `text` column
/// directly into a `BlockType` — no string comparisons leaking into
/// service code, and the compiler forces every match to stay exhaustive.
impl TryFrom<String> for BlockType {
    type Error = String;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl BlockType {
    /// Returns the default JSONB properties for a new block of this type.
    pub fn default_properties(&self) -> serde_json::Value {
        match self {
            // Titles start empty: each reader's interface shows its own
            // "Untitled", in the reader's language.
            BlockType::Page => serde_json::json!({ "title": "" }),
            BlockType::Text => serde_json::json!({ "rich_text": [] }),
            BlockType::Heading => serde_json::json!({ "rich_text": [], "level": 1 }),
            BlockType::BulletList => serde_json::json!({ "rich_text": [] }),
            BlockType::NumberedList => serde_json::json!({ "rich_text": [] }),
            BlockType::ToggleList => serde_json::json!({ "rich_text": [] }),
            BlockType::Image => serde_json::json!({ "url": "" }),
            BlockType::Video => serde_json::json!({ "url": "" }),
            BlockType::Embed => serde_json::json!({ "url": "" }),
            BlockType::Code => serde_json::json!({ "rich_text": [], "language": "" }),
            BlockType::Quote => serde_json::json!({ "rich_text": [] }),
            BlockType::Divider => serde_json::json!({}),
            BlockType::Table => serde_json::json!({ "rows": [] }),
            BlockType::Callout => serde_json::json!({ "rich_text": [], "icon": "💡" }),
            BlockType::Collection => {
                serde_json::json!({ "schema": [{ "name": "Title", "type": "text" }] })
            }
            // Story 2.5: camelCase `viewType` aligns with the wire shape
            // produced by `ViewConfig` serialization (snake_case values,
            // camelCase keys). The one-shot 2026-04 migration rewrites
            // legacy `view_type` rows in the DB.
            BlockType::CollectionView => serde_json::json!({ "viewType": "table" }),
            // Story 3.1: `layout` is reserved for the future
            // `WidgetLayoutEntry[]` shape (Stories 3.2 / 3.4). An empty
            // array on creation keeps the round-trip shape stable from
            // day one — pre-3.1 dashboards do not exist, post-3.1 every
            // dashboard ships with `layout: []`.
            BlockType::Dashboard => {
                serde_json::json!({ "title": "", "layout": [] })
            }
            // The global calendar's question, without a date window.
            BlockType::GlobalView => serde_json::json!({
                "title": "",
                "query": { "tags": ["is-deadline", "is-event"], "conditions": [] }
            }),
            // Never created from defaults: `linked_view_service::create`
            // copies the source's first view and adds the source id.
            BlockType::LinkedView => serde_json::json!({ "viewType": "table" }),
        }
    }

    /// Block types that can be created as children of a page via the slash command.
    pub fn is_child_block_type(&self) -> bool {
        !matches!(
            self,
            BlockType::Page
                | BlockType::Collection
                | BlockType::CollectionView
                | BlockType::Dashboard
                | BlockType::GlobalView
                | BlockType::LinkedView
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_type_serializes_to_kebab_case() {
        let bt = BlockType::BulletList;
        let json = serde_json::to_value(&bt).unwrap();
        assert_eq!(json, serde_json::json!("bullet-list"));
    }

    #[test]
    fn collection_default_properties_contains_title_schema() {
        let props = BlockType::Collection.default_properties();
        let schema = props
            .get("schema")
            .and_then(|s| s.as_array())
            .expect("schema should be an array");
        assert_eq!(schema.len(), 1);
        assert_eq!(
            schema[0],
            serde_json::json!({ "name": "Title", "type": "text" })
        );
    }

    #[test]
    fn block_type_roundtrip() {
        let bt = BlockType::CollectionView;
        let json = serde_json::to_string(&bt).unwrap();
        let back: BlockType = serde_json::from_str(&json).unwrap();
        assert_eq!(bt, back);
    }

    #[test]
    fn collection_view_default_properties_uses_camelcase_view_type() {
        // Story 2.5 regression gate: the default view shape MUST use
        // camelCase `viewType` so freshly-created views match the
        // wire shape of `ViewConfig` after the Story 2.4 round-trip.
        let props = BlockType::CollectionView.default_properties();
        assert_eq!(props, serde_json::json!({ "viewType": "table" }));
        assert!(props.get("view_type").is_none());
    }

    #[test]
    fn block_type_dashboard_serializes_to_kebab_case() {
        let bt = BlockType::Dashboard;
        let json = serde_json::to_value(&bt).unwrap();
        assert_eq!(json, serde_json::json!("dashboard"));
        // Round-trip back to the enum to confirm both directions.
        let back: BlockType = serde_json::from_str(&json.to_string()).unwrap();
        assert_eq!(back, BlockType::Dashboard);
    }

    #[test]
    fn block_type_dashboard_default_properties_seed() {
        let props = BlockType::Dashboard.default_properties();
        assert_eq!(
            props,
            serde_json::json!({ "title": "", "layout": [] })
        );
        // Layout MUST be an empty array (not null, not absent) so the
        // round-trip shape stays stable from creation; future stories
        // append entries without touching the seed shape.
        let layout = props.get("layout").and_then(|v| v.as_array()).unwrap();
        assert!(layout.is_empty());
    }
}
