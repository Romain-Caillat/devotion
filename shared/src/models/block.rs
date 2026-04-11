use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Block {
    pub id: Uuid,
    #[serde(rename = "type")]
    pub block_type: String,
    pub parent_id: Option<Uuid>,
    pub sort_order: f64,
    pub version: i64,
    pub properties: serde_json::Value,
    pub encryption_tier: i16,
    pub alive: bool,
    pub created_by: Option<Uuid>,
    pub updated_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    #[test]
    fn block_serializes_to_camel_case() {
        let block = Block {
            id: Uuid::nil(),
            block_type: "page".to_string(),
            parent_id: None,
            sort_order: 0.0,
            version: 1,
            properties: serde_json::json!({}),
            encryption_tier: 4,
            alive: true,
            created_by: None,
            updated_by: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };

        let json = serde_json::to_value(&block).unwrap();
        assert!(json.get("parentId").is_some(), "expected camelCase 'parentId'");
        assert!(json.get("sortOrder").is_some(), "expected camelCase 'sortOrder'");
        assert!(json.get("encryptionTier").is_some(), "expected camelCase 'encryptionTier'");
        assert!(json.get("createdAt").is_some(), "expected camelCase 'createdAt'");
        assert!(json.get("updatedAt").is_some(), "expected camelCase 'updatedAt'");
        assert!(json.get("createdBy").is_some(), "expected camelCase 'createdBy'");
        assert!(json.get("type").is_some(), "expected 'type' field");
        assert!(json.get("block_type").is_none(), "should not have 'block_type'");
    }

    #[test]
    fn block_type_serializes_to_kebab_case() {
        let bt = BlockType::BulletList;
        let json = serde_json::to_value(&bt).unwrap();
        assert_eq!(json, serde_json::json!("bullet-list"));
    }

    #[test]
    fn block_type_roundtrip() {
        let bt = BlockType::CollectionView;
        let json = serde_json::to_string(&bt).unwrap();
        let back: BlockType = serde_json::from_str(&json).unwrap();
        assert_eq!(bt, back);
    }
}
