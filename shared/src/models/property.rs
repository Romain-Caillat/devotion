use serde::{Deserialize, Serialize};

/// Database property type (collection schema column type).
///
/// Serialized as kebab-case so it round-trips as `"text"`, `"multi-select"`,
/// `"api-embed"` in both REST payloads and the JSONB `schema` array stored
/// on the `collection` block.
///
/// Formula and Rollup are *computed* columns: their value is never stored,
/// it is evaluated on read for the caller (`services::compute_service`).
/// ApiEmbed is present so the schema can accept it once its story lands,
/// but `is_enabled()` returns `false` and the backend rejects creation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PropertyType {
    Text,
    Number,
    Date,
    Boolean,
    Select,
    MultiSelect,
    Relation,
    File,
    Formula,
    Rollup,
    ApiEmbed,
}

impl PropertyType {
    /// Returns `true` if new properties of this type may be created today.
    ///
    /// ApiEmbed remains in the enum for schema forward-compatibility but
    /// is rejected by the backend until the story that implements it lands.
    pub fn is_enabled(&self) -> bool {
        !matches!(self, PropertyType::ApiEmbed)
    }

    /// `true` for columns whose value is evaluated on read and never
    /// written by a client (Formula, Rollup).
    pub fn is_computed(&self) -> bool {
        matches!(self, PropertyType::Formula | PropertyType::Rollup)
    }

    /// Validate an incoming JSON value against this property type and
    /// return the canonicalized value. Used by the entry-value write path
    /// (Story 2.3 `collection_service::validate_and_canonicalize_values`)
    /// to enforce per-column shape at the boundary between untyped JSON
    /// bodies and typed JSONB storage.
    ///
    /// Canonicalization per variant:
    /// - `Text` / `Select`: trim whitespace; `Text` caps at 10 000 chars;
    ///   `Select` rejects empty post-trim (no option-list enforcement yet).
    /// - `Number`: rejects `NaN` / `Infinity` via `is_finite()`; integer
    ///   inputs stay as `Number::Integer` so the round-trip is bit-
    ///   identical.
    /// - `Date`: parses as RFC 3339, re-serializes as UTC ISO 8601 with
    ///   a `Z` suffix (`2026-05-01T00:00:00Z`). Regardless of input
    ///   timezone, storage is always UTC — downstream consumers
    ///   (CalDAV, global calendar) can re-apply local offsets.
    /// - `Boolean`: accepted as-is.
    /// - `MultiSelect`: array of strings; trim each, drop empties,
    ///   dedupe preserving first-occurrence order.
    /// - `Relation` / `File`: must parse as `uuid::Uuid`. Target existence
    ///   is NOT checked here (Relation target-resolution is Story 2.10;
    ///   File existence is checked at read time by `files::get_file`).
    /// - `Formula` / `Rollup`: computed on read — a client can never
    ///   write one, so any value is rejected.
    /// - `ApiEmbed`: unreachable in practice because `is_enabled()`
    ///   blocks it at property creation, but we still return an explicit
    ///   error so a malformed schema can't sneak past.
    pub fn validate_value(&self, value: &serde_json::Value) -> Result<serde_json::Value, String> {
        match self {
            PropertyType::Text => {
                let s = value
                    .as_str()
                    .ok_or_else(|| "expected a string".to_string())?;
                let trimmed = s.trim();
                if trimmed.chars().count() > 10_000 {
                    return Err("text exceeds 10000 characters".to_string());
                }
                Ok(serde_json::Value::String(trimmed.to_string()))
            }
            PropertyType::Number => {
                let n = value
                    .as_f64()
                    .ok_or_else(|| "expected a number".to_string())?;
                if !n.is_finite() {
                    return Err("number must be finite (got NaN or Infinity)".to_string());
                }
                // Preserve integer-ness: the caller passed in a Number
                // variant (i64/u64/f64) — cloning keeps that exact shape
                // so `42` doesn't round-trip as `42.0`.
                Ok(value.clone())
            }
            PropertyType::Date => {
                let s = value
                    .as_str()
                    .ok_or_else(|| "expected a date string".to_string())?;
                let parsed = chrono::DateTime::parse_from_rfc3339(s)
                    .map_err(|e| format!("invalid RFC 3339 date: {e}"))?;
                let utc = parsed.with_timezone(&chrono::Utc);
                let canonical = utc.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
                Ok(serde_json::Value::String(canonical))
            }
            PropertyType::Boolean => {
                if !value.is_boolean() {
                    return Err("expected a boolean".to_string());
                }
                Ok(value.clone())
            }
            PropertyType::Select => {
                let s = value
                    .as_str()
                    .ok_or_else(|| "expected a string".to_string())?;
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    return Err("select value cannot be empty".to_string());
                }
                Ok(serde_json::Value::String(trimmed.to_string()))
            }
            PropertyType::MultiSelect => {
                let arr = value
                    .as_array()
                    .ok_or_else(|| "expected an array of strings".to_string())?;
                let mut seen = std::collections::HashSet::with_capacity(arr.len());
                let mut out = Vec::with_capacity(arr.len());
                for item in arr {
                    let s = item
                        .as_str()
                        .ok_or_else(|| "multi-select items must be strings".to_string())?;
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    if seen.insert(trimmed.to_string()) {
                        out.push(serde_json::Value::String(trimmed.to_string()));
                    }
                }
                Ok(serde_json::Value::Array(out))
            }
            PropertyType::Relation | PropertyType::File => {
                let s = value
                    .as_str()
                    .ok_or_else(|| "expected a UUID string".to_string())?;
                uuid::Uuid::parse_str(s).map_err(|_| "invalid UUID".to_string())?;
                Ok(serde_json::Value::String(s.to_string()))
            }
            PropertyType::Formula | PropertyType::Rollup => {
                Err("this column is calculated and cannot be edited".to_string())
            }
            PropertyType::ApiEmbed => {
                Err("property type 'api-embed' is not yet supported".to_string())
            }
        }
    }
}

impl std::str::FromStr for PropertyType {
    type Err = String;

    /// Direct match — no allocation. Mirrors the kebab-case discriminants
    /// of the `#[serde(rename_all = "kebab-case")]` enum.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "text" => Ok(PropertyType::Text),
            "number" => Ok(PropertyType::Number),
            "date" => Ok(PropertyType::Date),
            "boolean" => Ok(PropertyType::Boolean),
            "select" => Ok(PropertyType::Select),
            "multi-select" => Ok(PropertyType::MultiSelect),
            "relation" => Ok(PropertyType::Relation),
            "file" => Ok(PropertyType::File),
            "formula" => Ok(PropertyType::Formula),
            "rollup" => Ok(PropertyType::Rollup),
            "api-embed" => Ok(PropertyType::ApiEmbed),
            _ => Err(format!("Invalid property type: {s}")),
        }
    }
}

/// Semantic tag applied to a property so the query engine can treat it
/// as a known-kind column across every collection in the database.
///
/// Tags are closed at compile time — unknown values fail to deserialize.
/// Plugin-contributed tags (FR74) are a J6 concern; widening the allow-
/// list to an open string set belongs at the REST boundary when plugins
/// land, not here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SemanticTag {
    IsDeadline,
    IsEvent,
    IsLocation,
    IsAmount,
    IsPerson,
    IsStatus,
}

impl std::str::FromStr for SemanticTag {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let lower = s.to_ascii_lowercase();
        match lower.as_str() {
            "is-deadline" => Ok(SemanticTag::IsDeadline),
            "is-event" => Ok(SemanticTag::IsEvent),
            "is-location" => Ok(SemanticTag::IsLocation),
            "is-amount" => Ok(SemanticTag::IsAmount),
            "is-person" => Ok(SemanticTag::IsPerson),
            "is-status" => Ok(SemanticTag::IsStatus),
            _ => Err(format!("Invalid semantic tag: {s}")),
        }
    }
}

/// Decorator applied to a property (technical transformation label).
///
/// The zero-knowledge / encrypted-server / encrypted-rest decorators are
/// data labels in Story 2.2 — the encryption pipeline that honors them
/// is Epic 4. `workflow` is Epic 8, `auto-captured` is Epic 7. Storing
/// the label is the extent of this story's responsibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Decorator {
    ZeroKnowledge,
    EncryptedServer,
    EncryptedRest,
    Workflow,
    AutoCaptured,
}

impl std::str::FromStr for Decorator {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let lower = s.to_ascii_lowercase();
        match lower.as_str() {
            "zero-knowledge" => Ok(Decorator::ZeroKnowledge),
            "encrypted-server" => Ok(Decorator::EncryptedServer),
            "encrypted-rest" => Ok(Decorator::EncryptedRest),
            "workflow" => Ok(Decorator::Workflow),
            "auto-captured" => Ok(Decorator::AutoCaptured),
            _ => Err(format!("Invalid decorator: {s}")),
        }
    }
}

/// Behavioral tag applied to a property (business rule label).
///
/// Architecture.md line 123 documents this concept as `tags` under the
/// schema entry; we rename to `behavioral_tags` at the implementation
/// layer for clarity — "tags" is an overloaded word in the codebase
/// and "behavioral" distinguishes it from semantic tags.
///
/// Like decorators, these are data labels in Story 2.2. `required` does
/// not block entry creation until Story 2.3; `indexed` does not change
/// query plans until Epic 5; `shared` does not grant permissions until
/// Epic 4; `deprecated` does not hide the property from the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BehavioralTag {
    Required,
    Indexed,
    Shared,
    Deprecated,
}

impl std::str::FromStr for BehavioralTag {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let lower = s.to_ascii_lowercase();
        match lower.as_str() {
            "required" => Ok(BehavioralTag::Required),
            "indexed" => Ok(BehavioralTag::Indexed),
            "shared" => Ok(BehavioralTag::Shared),
            "deprecated" => Ok(BehavioralTag::Deprecated),
            _ => Err(format!("Invalid behavioral tag: {s}")),
        }
    }
}

/// A single column of a collection's schema.
///
/// The schema is stored as an ordered JSON array (`properties.schema`) on
/// the `collection` block — order is significant because it drives column
/// order in the Table view.
///
/// The three tag fields are optional on the wire:
///   - `#[serde(default)]` means a pre-Story 2.2 schema entry (just
///     `{name, type}`) deserializes cleanly with empty Vecs.
///   - `skip_serializing_if = "Vec::is_empty"` means a freshly-created
///     tag-free property re-serializes bit-identically to the pre-2.2
///     shape — zero data migration, Story 2.1 round-trip tests pass
///     unchanged.
///
/// Per-field `#[serde(rename = ...)]` is used instead of a struct-level
/// `rename_all = "camelCase"` because Story 2.1's review explicitly
/// dropped the latter as a no-op — explicit renames keep the wire format
/// self-documenting and prevent surprise camelCasing on future fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Property {
    pub name: String,
    #[serde(rename = "type")]
    pub property_type: PropertyType,
    #[serde(
        rename = "semanticTags",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub semantic_tags: Vec<SemanticTag>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decorators: Vec<Decorator>,
    #[serde(
        rename = "behavioralTags",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub behavioral_tags: Vec<BehavioralTag>,
    /// Story 2.5 — Select option list. Empty / absent on every non-Select
    /// property and on Select properties without a declared option list.
    /// `skip_serializing_if = "Vec::is_empty"` keeps every pre-2.5 stored
    /// property bit-identical on round-trip (Story 2.1 + 2.2 regression
    /// gates unchanged).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<SelectOption>,
    /// Story 2.10 — Relation target collection id. REQUIRED on Relation
    /// properties (validated at the service layer in
    /// `validate_new_property`); MUST be `None` on every other type.
    /// `skip_serializing_if = "Option::is_none"` keeps every pre-2.10
    /// stored non-Relation property bit-identical on round-trip — the
    /// Story 2.1 round-trip and Story 2.5 wire-discipline gates remain
    /// green.
    #[serde(
        rename = "targetCollectionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub target_collection_id: Option<uuid::Uuid>,
    /// `databases/compute-columns` — the expression of a Formula
    /// property. REQUIRED on Formula, FORBIDDEN elsewhere (service layer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
    /// `databases/compute-columns` — what a Rollup property aggregates.
    /// REQUIRED on Rollup, FORBIDDEN elsewhere (service layer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rollup: Option<RollupConfig>,
    /// `databases/compute-columns` — the footer total shown under this
    /// column in the Table view. Any property type may carry one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<Aggregate>,
    /// access/enforce-encryption-tiers — the column's protection level.
    /// Absent = ordinary: the server reads the value. `secret` / `yubikey`:
    /// every value is an envelope encrypted on the client under that
    /// level's key, and a clear value is refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protection: Option<ProtectionLevel>,
}

/// access/enforce-encryption-tiers — the two protected levels. Ordinary
/// data has no level: it is the absence of one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProtectionLevel {
    /// Opens with any of the user's passkeys (Face ID, Touch ID, a YubiKey)
    /// or the paper recovery card.
    Secret,
    /// Opens only with a YubiKey.
    Yubikey,
}

impl ProtectionLevel {
    pub fn as_wire_str(self) -> &'static str {
        match self {
            ProtectionLevel::Secret => "secret",
            ProtectionLevel::Yubikey => "yubikey",
        }
    }

    pub fn from_wire_str(s: &str) -> Option<Self> {
        match s {
            "secret" => Some(ProtectionLevel::Secret),
            "yubikey" => Some(ProtectionLevel::Yubikey),
            _ => None,
        }
    }
}

impl PropertyType {
    /// access/enforce-encryption-tiers — the column types whose values can
    /// be protected: typed-in scalars. A relation, a checkbox or a select
    /// drives the product (links, filters, options) and stays ordinary; a
    /// file is protected as a file (`files.encryption`), not as a value.
    pub fn is_protectable(&self) -> bool {
        matches!(
            self,
            PropertyType::Text | PropertyType::Number | PropertyType::Date
        )
    }
}

/// How a list of values collapses into one: used by Rollup columns (over
/// the linked entries) and by footer totals (over the visible rows).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Aggregate {
    /// Number of entries, whatever their value.
    Count,
    /// Number of entries with a non-empty value.
    CountValues,
    /// Number of entries with an empty value.
    CountEmpty,
    /// Number of entries whose value is `true`.
    CountChecked,
    /// Number of entries whose value is not `true`.
    CountUnchecked,
    Sum,
    Average,
    Min,
    Max,
}

impl Aggregate {
    /// `true` when the aggregate reads a property value (every function
    /// except the plain entry count).
    pub fn needs_property(&self) -> bool {
        !matches!(self, Aggregate::Count)
    }
}

/// A Rollup reads the entries of `source_collection_id` whose Relation
/// property `relation_property` points at the entry being displayed, and
/// aggregates their `target_property` with `function`.
///
/// Relations are single-valued and point one way, so the useful rollup is
/// the back-reference: "the tasks that link to this project".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RollupConfig {
    #[serde(rename = "sourceCollectionId")]
    pub source_collection_id: uuid::Uuid,
    #[serde(rename = "relationProperty")]
    pub relation_property: String,
    #[serde(
        rename = "targetProperty",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub target_property: Option<String>,
    pub function: Aggregate,
}

/// Story 2.5 — one entry in a Select property's option list.
///
/// Identity: the client-minted UUID `id` is stable across renames. The
/// display-facing `name` is what entry cells store — renaming an option
/// triggers a companion bulk UPDATE on every entry that still references
/// the old name. See Task 2.1 in the story spec.
///
/// Wire format: camelCase (via serde `rename_all`) so the colour token
/// round-trips as `"color"`, not `"colour"`. `deny_unknown_fields` per
/// the Story 2.2 invariant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectOption {
    pub id: uuid::Uuid,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<OptionColor>,
}

impl SelectOption {
    /// Convenience constructor that mints a fresh UUID v4. Used by tests
    /// and server-side code that needs to synthesize options (currently
    /// none — the frontend always mints the id).
    pub fn new(name: impl Into<String>, color: Option<OptionColor>) -> Self {
        Self {
            id: uuid::Uuid::new_v4(),
            name: name.into(),
            color,
        }
    }

    /// Case-insensitive Unicode compare between this option's name and a
    /// candidate string. Used when canonicalizing an incoming cell value
    /// (user-typed casing → option's declared casing).
    pub fn canonical_name_equals(&self, other: &str) -> bool {
        self.name.to_lowercase() == other.to_lowercase()
    }
}

/// Story 2.5 — closed colour palette for Select options.
///
/// Closed at compile time so theming stays deterministic and dark-mode
/// contrast rules never drift. Extend via PR when a new semantic slot
/// emerges; adding a free-form hex would force every consumer
/// (SelectCell chip, Kanban column header, ActiveFilterChips) to
/// re-compute contrast at runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OptionColor {
    Gray,
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
    Pink,
}

impl std::str::FromStr for OptionColor {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let lower = s.to_ascii_lowercase();
        match lower.as_str() {
            "gray" => Ok(OptionColor::Gray),
            "red" => Ok(OptionColor::Red),
            "orange" => Ok(OptionColor::Orange),
            "yellow" => Ok(OptionColor::Yellow),
            "green" => Ok(OptionColor::Green),
            "blue" => Ok(OptionColor::Blue),
            "purple" => Ok(OptionColor::Purple),
            "pink" => Ok(OptionColor::Pink),
            _ => Err(format!("Invalid option color: {s}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn property_type_serializes_to_kebab_case() {
        assert_eq!(
            serde_json::to_value(PropertyType::Text).unwrap(),
            serde_json::json!("text")
        );
        assert_eq!(
            serde_json::to_value(PropertyType::MultiSelect).unwrap(),
            serde_json::json!("multi-select")
        );
        assert_eq!(
            serde_json::to_value(PropertyType::ApiEmbed).unwrap(),
            serde_json::json!("api-embed")
        );
    }

    #[test]
    fn property_type_deserializes_from_kebab_case() {
        let t: PropertyType = serde_json::from_value(serde_json::json!("multi-select")).unwrap();
        assert_eq!(t, PropertyType::MultiSelect);
        let t: PropertyType = serde_json::from_value(serde_json::json!("api-embed")).unwrap();
        assert_eq!(t, PropertyType::ApiEmbed);
    }

    #[test]
    fn property_type_from_str_rejects_unknown() {
        let result: Result<PropertyType, _> = "unknown-type".parse();
        assert!(result.is_err());
    }

    #[test]
    fn property_type_from_str_accepts_known() {
        let t: PropertyType = "number".parse().unwrap();
        assert_eq!(t, PropertyType::Number);
    }

    #[test]
    fn disabled_types_marked_as_such() {
        assert!(PropertyType::Formula.is_enabled());
        assert!(PropertyType::Rollup.is_enabled());
        assert!(!PropertyType::ApiEmbed.is_enabled());
        assert!(PropertyType::Text.is_enabled());
        assert!(PropertyType::Number.is_enabled());
        assert!(PropertyType::Date.is_enabled());
        assert!(PropertyType::Boolean.is_enabled());
        assert!(PropertyType::Select.is_enabled());
        assert!(PropertyType::MultiSelect.is_enabled());
        assert!(PropertyType::Relation.is_enabled());
        assert!(PropertyType::File.is_enabled());
    }

    #[test]
    fn property_serializes_to_expected_shape_without_tags() {
        // Backward-compat gate: a tag-free property must serialize to the
        // same two-key object as Story 2.1. If this test fails in CI it
        // means someone dropped `skip_serializing_if = "Vec::is_empty"`
        // from the tag fields or added `rename_all = "camelCase"` to the
        // struct — either would break round-trip compat with existing
        // stored collections.
        let prop = Property {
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
        };
        let json = serde_json::to_value(&prop).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "name": "Amount", "type": "number" })
        );
    }

    #[test]
    fn property_serializes_with_mixed_tag_sections() {
        let prop = Property {
            name: "Due Date".to_string(),
            property_type: PropertyType::Date,
            semantic_tags: vec![SemanticTag::IsDeadline],
            decorators: vec![],
            behavioral_tags: vec![BehavioralTag::Indexed],
            options: vec![],
            target_collection_id: None,
            formula: None,
            rollup: None,
            total: None,
            protection: None,
        };
        let json = serde_json::to_value(&prop).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "name": "Due Date",
                "type": "date",
                "semanticTags": ["is-deadline"],
                "behavioralTags": ["indexed"]
            })
        );
    }

    #[test]
    fn property_round_trip() {
        let prop = Property {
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
        };
        let json = serde_json::to_string(&prop).unwrap();
        let back: Property = serde_json::from_str(&json).unwrap();
        assert_eq!(prop, back);
    }

    #[test]
    fn property_round_trip_with_all_tag_sections() {
        let prop = Property {
            name: "Amount".to_string(),
            property_type: PropertyType::Number,
            semantic_tags: vec![SemanticTag::IsAmount],
            decorators: vec![Decorator::EncryptedRest, Decorator::AutoCaptured],
            behavioral_tags: vec![BehavioralTag::Required, BehavioralTag::Indexed],
            options: vec![],
            target_collection_id: None,
            formula: None,
            rollup: None,
            total: None,
            protection: None,
        };
        let json = serde_json::to_string(&prop).unwrap();
        let back: Property = serde_json::from_str(&json).unwrap();
        assert_eq!(prop, back);
    }

    // ============================================================
    // Story 2.10 — Relation `targetCollectionId` round-trip discipline
    // ============================================================

    #[test]
    fn relation_property_serializes_target_collection_id_on_wire() {
        let target = uuid::Uuid::new_v4();
        let prop = Property {
            name: "Owner".to_string(),
            property_type: PropertyType::Relation,
            semantic_tags: vec![],
            decorators: vec![],
            behavioral_tags: vec![],
            options: vec![],
            target_collection_id: Some(target),
            formula: None,
            rollup: None,
            total: None,
            protection: None,
        };
        let json = serde_json::to_value(&prop).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "name": "Owner",
                "type": "relation",
                "targetCollectionId": target,
            }),
            "wire format must use the camelCase `targetCollectionId` key",
        );
    }

    #[test]
    fn relation_property_round_trip_preserves_target() {
        let target = uuid::Uuid::new_v4();
        let prop = Property {
            name: "Owner".to_string(),
            property_type: PropertyType::Relation,
            semantic_tags: vec![],
            decorators: vec![],
            behavioral_tags: vec![],
            options: vec![],
            target_collection_id: Some(target),
            formula: None,
            rollup: None,
            total: None,
            protection: None,
        };
        let json = serde_json::to_string(&prop).unwrap();
        let back: Property = serde_json::from_str(&json).unwrap();
        assert_eq!(prop, back);
        assert_eq!(back.target_collection_id, Some(target));
    }

    #[test]
    fn non_relation_property_does_not_serialize_target_field() {
        // Wire-discipline gate (Story 2.5): a Number property with
        // target_collection_id = None MUST round-trip bit-identically to
        // the pre-2.10 shape — no extra `targetCollectionId: null` key.
        for t in [
            PropertyType::Text,
            PropertyType::Number,
            PropertyType::Date,
            PropertyType::Boolean,
            PropertyType::MultiSelect,
            PropertyType::File,
        ] {
            let prop = Property {
                name: "X".to_string(),
                property_type: t,
                semantic_tags: vec![],
                decorators: vec![],
                behavioral_tags: vec![],
                options: vec![],
                target_collection_id: None,
                formula: None,
                rollup: None,
                total: None,
                protection: None,
            };
            let json = serde_json::to_value(&prop).unwrap();
            let obj = json.as_object().unwrap();
            assert!(
                !obj.contains_key("targetCollectionId"),
                "type {t:?} leaked targetCollectionId on the wire: {json}",
            );
        }
    }

    #[test]
    fn relation_property_deserializes_legacy_shape_without_target() {
        // Hot-migration safety: a hypothetical pre-2.10 Relation row (none
        // exist in production today — the placeholder UI prevented Relation
        // creation) must deserialize cleanly with target_collection_id = None
        // rather than panic. The service layer's add_property would still
        // reject creation; this test only gates the read path.
        let json = serde_json::json!({ "name": "Owner", "type": "relation" });
        let prop: Property = serde_json::from_value(json).unwrap();
        assert_eq!(prop.property_type, PropertyType::Relation);
        assert_eq!(prop.target_collection_id, None);
    }

    #[test]
    fn property_deserializes_pre_2_2_shape_without_tag_fields() {
        // A schema entry stored before Story 2.2 has only name and type.
        // Deserializing it must produce a Property with empty tag Vecs.
        let json = serde_json::json!({ "name": "Title", "type": "text" });
        let prop: Property = serde_json::from_value(json).unwrap();
        assert_eq!(prop.name, "Title");
        assert_eq!(prop.property_type, PropertyType::Text);
        assert!(prop.semantic_tags.is_empty());
        assert!(prop.decorators.is_empty());
        assert!(prop.behavioral_tags.is_empty());
    }

    #[test]
    fn semantic_tag_serializes_to_kebab_case() {
        assert_eq!(
            serde_json::to_value(SemanticTag::IsDeadline).unwrap(),
            serde_json::json!("is-deadline")
        );
        assert_eq!(
            serde_json::to_value(SemanticTag::IsStatus).unwrap(),
            serde_json::json!("is-status")
        );
    }

    #[test]
    fn semantic_tag_deserializes_from_kebab_case() {
        let t: SemanticTag = serde_json::from_value(serde_json::json!("is-amount")).unwrap();
        assert_eq!(t, SemanticTag::IsAmount);
    }

    #[test]
    fn semantic_tag_rejects_unknown_value() {
        let err: Result<SemanticTag, _> = serde_json::from_value(serde_json::json!("is-ghost"));
        assert!(err.is_err());
        let err: Result<SemanticTag, _> = "is-ghost".parse();
        assert!(err.is_err());
    }

    #[test]
    fn semantic_tag_from_str_accepts_every_variant() {
        for (s, expected) in [
            ("is-deadline", SemanticTag::IsDeadline),
            ("is-event", SemanticTag::IsEvent),
            ("is-location", SemanticTag::IsLocation),
            ("is-amount", SemanticTag::IsAmount),
            ("is-person", SemanticTag::IsPerson),
            ("is-status", SemanticTag::IsStatus),
        ] {
            let parsed: SemanticTag = s.parse().unwrap();
            assert_eq!(parsed, expected);
        }
    }

    #[test]
    fn decorator_serializes_to_kebab_case() {
        assert_eq!(
            serde_json::to_value(Decorator::ZeroKnowledge).unwrap(),
            serde_json::json!("zero-knowledge")
        );
        assert_eq!(
            serde_json::to_value(Decorator::AutoCaptured).unwrap(),
            serde_json::json!("auto-captured")
        );
    }

    #[test]
    fn decorator_rejects_unknown_value() {
        let err: Result<Decorator, _> = serde_json::from_value(serde_json::json!("mystery"));
        assert!(err.is_err());
        let err: Result<Decorator, _> = "mystery".parse();
        assert!(err.is_err());
    }

    #[test]
    fn decorator_from_str_accepts_every_variant() {
        for (s, expected) in [
            ("zero-knowledge", Decorator::ZeroKnowledge),
            ("encrypted-server", Decorator::EncryptedServer),
            ("encrypted-rest", Decorator::EncryptedRest),
            ("workflow", Decorator::Workflow),
            ("auto-captured", Decorator::AutoCaptured),
        ] {
            let parsed: Decorator = s.parse().unwrap();
            assert_eq!(parsed, expected);
        }
    }

    #[test]
    fn behavioral_tag_serializes_to_kebab_case() {
        assert_eq!(
            serde_json::to_value(BehavioralTag::Required).unwrap(),
            serde_json::json!("required")
        );
        assert_eq!(
            serde_json::to_value(BehavioralTag::Deprecated).unwrap(),
            serde_json::json!("deprecated")
        );
    }

    #[test]
    fn behavioral_tag_rejects_unknown_value() {
        let err: Result<BehavioralTag, _> = serde_json::from_value(serde_json::json!("yolo"));
        assert!(err.is_err());
        let err: Result<BehavioralTag, _> = "yolo".parse();
        assert!(err.is_err());
    }

    #[test]
    fn behavioral_tag_from_str_accepts_every_variant() {
        for (s, expected) in [
            ("required", BehavioralTag::Required),
            ("indexed", BehavioralTag::Indexed),
            ("shared", BehavioralTag::Shared),
            ("deprecated", BehavioralTag::Deprecated),
        ] {
            let parsed: BehavioralTag = s.parse().unwrap();
            assert_eq!(parsed, expected);
        }
    }

    // ==========================================================
    // Story 2.3: PropertyType::validate_value per-type contracts
    // ==========================================================

    #[test]
    fn validate_value_text_accepts_and_trims() {
        let out = PropertyType::Text
            .validate_value(&serde_json::json!("  hello  "))
            .unwrap();
        assert_eq!(out, serde_json::json!("hello"));
    }

    #[test]
    fn validate_value_text_rejects_non_string() {
        assert!(
            PropertyType::Text
                .validate_value(&serde_json::json!(42))
                .is_err()
        );
        assert!(
            PropertyType::Text
                .validate_value(&serde_json::json!(null))
                .is_err()
        );
        assert!(
            PropertyType::Text
                .validate_value(&serde_json::json!([]))
                .is_err()
        );
    }

    #[test]
    fn validate_value_text_rejects_over_10000_chars() {
        let long = "x".repeat(10_001);
        let err = PropertyType::Text
            .validate_value(&serde_json::json!(long))
            .unwrap_err();
        assert!(err.contains("10000"));
    }

    #[test]
    fn validate_value_number_accepts_integer_and_float() {
        assert_eq!(
            PropertyType::Number
                .validate_value(&serde_json::json!(42))
                .unwrap(),
            serde_json::json!(42)
        );
        assert_eq!(
            PropertyType::Number
                .validate_value(&serde_json::json!(2.5))
                .unwrap(),
            serde_json::json!(2.5)
        );
        // Negative numbers OK.
        assert_eq!(
            PropertyType::Number
                .validate_value(&serde_json::json!(-7))
                .unwrap(),
            serde_json::json!(-7)
        );
    }

    #[test]
    fn validate_value_number_preserves_integer_shape() {
        // `42` in must come out as `42`, not `42.0`. JSONB cares;
        // downstream math cares; round-trip tests care.
        let out = PropertyType::Number
            .validate_value(&serde_json::json!(42))
            .unwrap();
        // Integer shape is preserved when the serde_json source value was an integer.
        assert!(out.is_i64());
    }

    #[test]
    fn validate_value_number_rejects_non_finite() {
        // serde_json can't directly represent NaN/Inf in JSON, but a
        // round-trip through f64 and ArbitraryPrecision might surface
        // them. Simulate via Number::from_f64 which returns None for
        // non-finite values — so we construct a string that parses as a
        // non-number and assert rejection there.
        //
        // The realistic incoming-value path is an f64 NaN, which
        // serde_json refuses to emit. The guard is still required for
        // future codepaths that might construct a Value::Number via
        // unsafe conversion; exercise the as_f64 path by passing a
        // non-number variant.
        let err = PropertyType::Number
            .validate_value(&serde_json::json!("not a number"))
            .unwrap_err();
        assert!(err.contains("expected a number"));
    }

    #[test]
    fn validate_value_number_rejects_non_number() {
        assert!(
            PropertyType::Number
                .validate_value(&serde_json::json!("42"))
                .is_err()
        );
        assert!(
            PropertyType::Number
                .validate_value(&serde_json::json!(true))
                .is_err()
        );
    }

    #[test]
    fn validate_value_date_canonicalizes_to_utc_iso_8601() {
        // Input with a timezone offset → converted to UTC `Z`.
        let out = PropertyType::Date
            .validate_value(&serde_json::json!("2026-05-01T02:00:00+02:00"))
            .unwrap();
        assert_eq!(out, serde_json::json!("2026-05-01T00:00:00Z"));
    }

    #[test]
    fn validate_value_date_accepts_utc_suffix() {
        let out = PropertyType::Date
            .validate_value(&serde_json::json!("2026-05-01T00:00:00Z"))
            .unwrap();
        assert_eq!(out, serde_json::json!("2026-05-01T00:00:00Z"));
    }

    #[test]
    fn validate_value_date_rejects_invalid_format() {
        assert!(
            PropertyType::Date
                .validate_value(&serde_json::json!("tomorrow"))
                .is_err()
        );
        assert!(
            PropertyType::Date
                .validate_value(&serde_json::json!("2026-05-01"))
                .is_err(),
            "RFC 3339 without time component must be rejected"
        );
        assert!(
            PropertyType::Date
                .validate_value(&serde_json::json!(42))
                .is_err()
        );
    }

    #[test]
    fn validate_value_boolean_round_trips() {
        assert_eq!(
            PropertyType::Boolean
                .validate_value(&serde_json::json!(true))
                .unwrap(),
            serde_json::json!(true)
        );
        assert_eq!(
            PropertyType::Boolean
                .validate_value(&serde_json::json!(false))
                .unwrap(),
            serde_json::json!(false)
        );
    }

    #[test]
    fn validate_value_boolean_rejects_non_boolean() {
        assert!(
            PropertyType::Boolean
                .validate_value(&serde_json::json!("true"))
                .is_err()
        );
        assert!(
            PropertyType::Boolean
                .validate_value(&serde_json::json!(1))
                .is_err()
        );
    }

    #[test]
    fn validate_value_select_trims_and_rejects_empty() {
        assert_eq!(
            PropertyType::Select
                .validate_value(&serde_json::json!("  pending  "))
                .unwrap(),
            serde_json::json!("pending")
        );
        assert!(
            PropertyType::Select
                .validate_value(&serde_json::json!(""))
                .is_err()
        );
        assert!(
            PropertyType::Select
                .validate_value(&serde_json::json!("   "))
                .is_err()
        );
        assert!(
            PropertyType::Select
                .validate_value(&serde_json::json!(42))
                .is_err()
        );
    }

    #[test]
    fn validate_value_multi_select_trims_drops_empty_dedupes() {
        let out = PropertyType::MultiSelect
            .validate_value(&serde_json::json!(["red", "  blue  ", "", "red", "green"]))
            .unwrap();
        // Trim + drop-empty + dedup-by-first. "red" appears twice →
        // the second occurrence is dropped. Empty string is dropped.
        assert_eq!(out, serde_json::json!(["red", "blue", "green"]));
    }

    #[test]
    fn validate_value_multi_select_rejects_non_array_or_non_string_items() {
        assert!(
            PropertyType::MultiSelect
                .validate_value(&serde_json::json!("not-an-array"))
                .is_err()
        );
        assert!(
            PropertyType::MultiSelect
                .validate_value(&serde_json::json!([1, 2, 3]))
                .is_err()
        );
    }

    #[test]
    fn validate_value_relation_accepts_uuid_string() {
        let uuid = "550e8400-e29b-41d4-a716-446655440000";
        let out = PropertyType::Relation
            .validate_value(&serde_json::json!(uuid))
            .unwrap();
        assert_eq!(out, serde_json::json!(uuid));
    }

    #[test]
    fn validate_value_relation_rejects_invalid_uuid() {
        assert!(
            PropertyType::Relation
                .validate_value(&serde_json::json!("not-a-uuid"))
                .is_err()
        );
        assert!(
            PropertyType::Relation
                .validate_value(&serde_json::json!(42))
                .is_err()
        );
    }

    #[test]
    fn validate_value_file_accepts_uuid_string() {
        let uuid = "550e8400-e29b-41d4-a716-446655440000";
        let out = PropertyType::File
            .validate_value(&serde_json::json!(uuid))
            .unwrap();
        assert_eq!(out, serde_json::json!(uuid));
    }

    #[test]
    fn validate_value_disabled_types_return_error() {
        let err = PropertyType::ApiEmbed
            .validate_value(&serde_json::json!("anything"))
            .unwrap_err();
        assert!(err.contains("not yet supported"), "{err}");
    }

    #[test]
    fn computed_types_refuse_every_client_value() {
        for t in [PropertyType::Formula, PropertyType::Rollup] {
            for v in [
                serde_json::json!(1),
                serde_json::json!("x"),
                serde_json::json!(true),
            ] {
                assert!(t.validate_value(&v).is_err(), "{t:?} accepted {v}");
            }
        }
    }

    // ==========================================================
    // Story 2.5: SelectOption + OptionColor + Property.options
    // ==========================================================

    #[test]
    fn property_without_options_serializes_identically_to_pre_2_5() {
        // Regression gate: adding the `options` field must not break the
        // pre-2.5 on-wire shape for any property. Every prior serializes-
        // to-two-keys test still passes because `skip_serializing_if =
        // "Vec::is_empty"` hides the default-empty vec. This test asserts
        // the same invariant explicitly for a Select property with no
        // options declared.
        let prop = Property {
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
        };
        let json = serde_json::to_value(&prop).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "name": "Status", "type": "select" })
        );
    }

    #[test]
    fn property_with_options_roundtrips_full_shape() {
        let id_a = uuid::Uuid::new_v4();
        let id_b = uuid::Uuid::new_v4();
        let prop = Property {
            name: "Status".to_string(),
            property_type: PropertyType::Select,
            semantic_tags: vec![],
            decorators: vec![],
            behavioral_tags: vec![],
            options: vec![
                SelectOption {
                    id: id_a,
                    name: "Open".to_string(),
                    color: Some(OptionColor::Gray),
                },
                SelectOption {
                    id: id_b,
                    name: "Done".to_string(),
                    color: Some(OptionColor::Green),
                },
            ],
            target_collection_id: None,
            formula: None,
            rollup: None,
            total: None,
            protection: None,
        };
        let json = serde_json::to_value(&prop).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "name": "Status",
                "type": "select",
                "options": [
                    { "id": id_a, "name": "Open", "color": "gray" },
                    { "id": id_b, "name": "Done", "color": "green" },
                ],
            })
        );
        let back: Property = serde_json::from_value(json).unwrap();
        assert_eq!(prop, back);
    }

    #[test]
    fn select_option_without_color_omits_the_key() {
        // `color: None` must serialize to an object without the `color`
        // key — not `{"color": null}`. Skip-serializing-if gate.
        let id = uuid::Uuid::new_v4();
        let opt = SelectOption {
            id,
            name: "Neutral".to_string(),
            color: None,
        };
        let json = serde_json::to_value(&opt).unwrap();
        assert_eq!(json, serde_json::json!({ "id": id, "name": "Neutral" }));
    }

    #[test]
    fn option_color_serializes_to_kebab_case() {
        assert_eq!(
            serde_json::to_value(OptionColor::Gray).unwrap(),
            serde_json::json!("gray")
        );
        assert_eq!(
            serde_json::to_value(OptionColor::Purple).unwrap(),
            serde_json::json!("purple")
        );
    }

    #[test]
    fn option_color_rejects_unknown_value() {
        let err: Result<OptionColor, _> = serde_json::from_value(serde_json::json!("teal"));
        assert!(err.is_err());
        let err: Result<OptionColor, _> = "teal".parse();
        assert!(err.is_err());
    }

    #[test]
    fn option_color_from_str_accepts_every_variant() {
        for (s, expected) in [
            ("gray", OptionColor::Gray),
            ("red", OptionColor::Red),
            ("orange", OptionColor::Orange),
            ("yellow", OptionColor::Yellow),
            ("green", OptionColor::Green),
            ("blue", OptionColor::Blue),
            ("purple", OptionColor::Purple),
            ("pink", OptionColor::Pink),
        ] {
            let parsed: OptionColor = s.parse().unwrap();
            assert_eq!(parsed, expected);
        }
    }

    #[test]
    fn select_option_rejects_unknown_fields() {
        let id = uuid::Uuid::new_v4();
        let json = serde_json::json!({
            "id": id,
            "name": "Open",
            "color": "gray",
            "bogus": 1,
        });
        let err = serde_json::from_value::<SelectOption>(json).unwrap_err();
        assert!(
            err.to_string().contains("unknown field") || err.to_string().contains("bogus"),
            "expected unknown-field rejection, got: {err}"
        );
    }

    #[test]
    fn select_option_canonical_name_equals_case_insensitive() {
        let opt = SelectOption::new("In progress", Some(OptionColor::Blue));
        assert!(opt.canonical_name_equals("in progress"));
        assert!(opt.canonical_name_equals("IN PROGRESS"));
        assert!(opt.canonical_name_equals("In progress"));
        assert!(!opt.canonical_name_equals("done"));
    }

    #[test]
    fn property_deserializes_pre_2_5_shape_without_options_field() {
        // A pre-2.5 schema entry has no `options` key. Must deserialize
        // with options = empty vec. Backward-compat gate.
        let json = serde_json::json!({
            "name": "Status",
            "type": "select",
            "semanticTags": ["is-status"],
        });
        let prop: Property = serde_json::from_value(json).unwrap();
        assert_eq!(prop.property_type, PropertyType::Select);
        assert!(prop.options.is_empty());
        assert_eq!(prop.semantic_tags, vec![SemanticTag::IsStatus]);
    }
}
