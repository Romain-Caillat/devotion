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

/// A single column of a collection's schema.
///
/// The schema is stored as an ordered JSON array (`properties.schema`) on
/// the `collection` block — order is significant because it drives column
/// order in the Table view. Semantic tags, decorators, and behavioural tags
/// (Story 2.2) will be added here as optional fields.
///
/// Note: no `rename_all` on this struct — `name` round-trips identically
/// in both casing conventions, and `property_type` has its own explicit
/// `rename = "type"` override. Adding `rename_all` here would only matter
/// for future fields and could surprise callers expecting snake_case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Property {
    pub name: String,
    #[serde(rename = "type")]
    pub property_type: PropertyType,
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
    fn property_serializes_to_expected_shape() {
        let prop = Property {
            name: "Amount".to_string(),
            property_type: PropertyType::Number,
        };
        let json = serde_json::to_value(&prop).unwrap();
        assert_eq!(json, serde_json::json!({ "name": "Amount", "type": "number" }));
    }

    #[test]
    fn property_round_trip() {
        let prop = Property {
            name: "Tags".to_string(),
            property_type: PropertyType::MultiSelect,
        };
        let json = serde_json::to_string(&prop).unwrap();
        let back: Property = serde_json::from_str(&json).unwrap();
        assert_eq!(prop, back);
    }
}
