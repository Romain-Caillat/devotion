use serde::{Deserialize, Serialize};

/// Database property type (collection schema column type).
///
/// Serialized as kebab-case so it round-trips as `"text"`, `"multi-select"`,
/// `"api-embed"` in both REST payloads and the JSONB `schema` array stored
/// on the `collection` block.
///
/// Formula, Rollup, and ApiEmbed are present in the enum so the schema can
/// accept them once later stories implement them, but `is_enabled()` returns
/// `false` for them today and the backend rejects creation with those types.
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
    /// Formula, Rollup, and ApiEmbed remain in the enum for schema
    /// forward-compatibility but are rejected by the backend until the
    /// stories that implement them land.
    pub fn is_enabled(&self) -> bool {
        !matches!(
            self,
            PropertyType::Formula | PropertyType::Rollup | PropertyType::ApiEmbed
        )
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
        assert!(!PropertyType::Formula.is_enabled());
        assert!(!PropertyType::Rollup.is_enabled());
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
        };
        let json = serde_json::to_value(&prop).unwrap();
        assert_eq!(json, serde_json::json!({ "name": "Amount", "type": "number" }));
    }

    #[test]
    fn property_serializes_with_mixed_tag_sections() {
        let prop = Property {
            name: "Due Date".to_string(),
            property_type: PropertyType::Date,
            semantic_tags: vec![SemanticTag::IsDeadline],
            decorators: vec![],
            behavioral_tags: vec![BehavioralTag::Indexed],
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
        };
        let json = serde_json::to_string(&prop).unwrap();
        let back: Property = serde_json::from_str(&json).unwrap();
        assert_eq!(prop, back);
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
}
