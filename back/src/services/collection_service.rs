use crate::db::blocks::{self, BlockRow};
use crate::error::AppError;
use devotion_shared::DEFAULT_ENCRYPTION_TIER;
use devotion_shared::models::block::BlockType;
use devotion_shared::models::property::{
    BehavioralTag, Decorator, Property, PropertyType, SemanticTag,
};
use sqlx::PgPool;
use std::collections::HashSet;
use std::hash::Hash;
use uuid::Uuid;

const MAX_PROPERTY_NAME_LEN: usize = 128;
/// Maximum number of properties (columns) allowed in a single collection
/// schema. Loose cap that prevents runaway growth and Postgres TOAST
/// pressure on the `properties` JSONB row. Matches Notion's practical
/// per-database property cap.
const MAX_SCHEMA_COLUMNS: usize = 100;

/// Create a new top-level `collection` block (aka database).
///
/// The collection's initial schema contains a single `Title` (Text) property
/// defined in `BlockType::Collection::default_properties()`. Encryption tier
/// defaults to `DEFAULT_ENCRYPTION_TIER` (at-rest) — tiered encryption is
/// Epic 4 territory.
pub async fn create_database(pool: &PgPool) -> Result<BlockRow, AppError> {
    let properties = BlockType::Collection.default_properties();
    blocks::create_block(
        pool,
        "collection",
        None,
        properties,
        DEFAULT_ENCRYPTION_TIER,
    )
    .await
}

/// Append a property to a collection's schema.
///
/// Contract:
/// - `collection_id` must refer to an alive block with `type = "collection"`,
///   otherwise returns `NotFound` (aligned with Gap #13 — no 403 leaks).
/// - `name` is trimmed; empty/whitespace, > 128 chars, or containing NUL
///   bytes / ASCII control characters → `ValidationError`.
/// - `property_type` is parsed through `PropertyType::from_str`; unknown
///   types → `ValidationError`. Disabled types (Formula, Rollup, ApiEmbed)
///   are rejected at this layer even though the schema would accept them.
/// - Duplicate names are rejected case-insensitively (Unicode-aware via
///   `to_lowercase()` to match the frontend's `String.prototype.toLowerCase`).
/// - Schemas are capped at `MAX_SCHEMA_COLUMNS` columns.
/// - Tag arrays (semantic / decorators / behavioral) are already parsed into
///   typed enums at the API boundary (`api::rest::collections::parse_tag_array`);
///   duplicates inside each array are collapsed via `normalize_tags`
///   preserving order-of-first-occurrence.
///
/// Concurrency: the entire read + validate + write sequence runs inside a
/// single Postgres transaction with `SELECT ... FOR UPDATE` on the target
/// row (see `db::blocks::with_schema_locked`). Two concurrent
/// `add_property` calls on the same collection serialize naturally — the
/// second blocks until the first commits, then runs its validation against
/// the post-update schema.
pub async fn add_property(
    pool: &PgPool,
    collection_id: Uuid,
    name: &str,
    property_type: &str,
    semantic_tags: Vec<SemanticTag>,
    decorators: Vec<Decorator>,
    behavioral_tags: Vec<BehavioralTag>,
) -> Result<BlockRow, AppError> {
    // Parse and validate the new property definition BEFORE opening the
    // transaction — invalid input never needs to lock anything.
    let new_property = validate_new_property(
        name,
        property_type,
        semantic_tags,
        decorators,
        behavioral_tags,
    )?;

    blocks::with_schema_locked(pool, collection_id, move |current_schema| {
        let mut schema: Vec<Property> = serde_json::from_value(current_schema)
            .map_err(|e| AppError::internal("Collection schema is malformed", e))?;

        if schema.len() >= MAX_SCHEMA_COLUMNS {
            return Err(AppError::ValidationError(format!(
                "Schema is at the maximum of {MAX_SCHEMA_COLUMNS} columns"
            )));
        }

        // Unicode-aware case-insensitive duplicate check. Aligns with the
        // frontend's `toLowerCase()` so accented names like "Título" /
        // "título" are detected as duplicates on both sides.
        let new_lower = new_property.name.to_lowercase();
        if schema.iter().any(|p| p.name.to_lowercase() == new_lower) {
            return Err(AppError::ValidationError(
                "Property name already exists".to_string(),
            ));
        }

        schema.push(new_property);
        serde_json::to_value(&schema)
            .map_err(|e| AppError::internal("Failed to serialize collection schema", e))
    })
    .await
}

/// Replace the tag arrays on an existing property in a collection's schema.
///
/// Contract:
/// - `collection_id` must refer to an alive `collection` block; otherwise
///   returns `NotFound` (handled inside `with_schema_locked`).
/// - `property_name` is resolved case-insensitively (Unicode-aware) against
///   the existing schema. Missing target → `NotFound`.
/// - The tag arrays are already typed enums — the REST layer has already
///   rejected unknown values. Duplicates inside each incoming array are
///   collapsed deterministically (`normalize_tags`, first-occurrence order).
/// - `name` and `property_type` are **never** mutated by this function.
///   Callers that want to rename or retype a property need a different
///   endpoint (scoped out of Story 2.2).
/// - The entire read-validate-write runs inside the same locked transaction
///   as `add_property`, so concurrent updates serialize cleanly.
pub async fn update_property_tags(
    pool: &PgPool,
    collection_id: Uuid,
    property_name: &str,
    semantic_tags: Vec<SemanticTag>,
    decorators: Vec<Decorator>,
    behavioral_tags: Vec<BehavioralTag>,
) -> Result<BlockRow, AppError> {
    let owned_name = property_name.to_string();
    let normalized_semantic = normalize_tags(semantic_tags);
    let normalized_decorators = normalize_tags(decorators);
    let normalized_behavioral = normalize_tags(behavioral_tags);

    blocks::with_schema_locked(pool, collection_id, move |current_schema| {
        let mut schema: Vec<Property> = serde_json::from_value(current_schema)
            .map_err(|e| AppError::internal("Collection schema is malformed", e))?;

        let target_lower = owned_name.to_lowercase();
        let target_index = schema
            .iter()
            .position(|p| p.name.to_lowercase() == target_lower)
            .ok_or_else(|| {
                AppError::NotFound(format!(
                    "Property '{owned_name}' not found in collection {collection_id}"
                ))
            })?;

        // Replace only the tag fields. `name` and `property_type` are
        // preserved verbatim (AC4 hard invariant).
        let entry = &mut schema[target_index];
        entry.semantic_tags = normalized_semantic;
        entry.decorators = normalized_decorators;
        entry.behavioral_tags = normalized_behavioral;

        serde_json::to_value(&schema)
            .map_err(|e| AppError::internal("Failed to serialize collection schema", e))
    })
    .await
}

/// Deduplicate a tag Vec while preserving the insertion order of the
/// **first** occurrence of each element. Story 2.2 AC6: duplicate tags in
/// an incoming request are silently collapsed in a deterministic order
/// rather than rejected.
///
/// Kept private to this module because the only legitimate callers are
/// the two service functions above — the REST layer deals in untyped
/// strings and the `shared/` crate should stay free of business logic.
fn normalize_tags<T: Eq + Hash + Clone>(tags: Vec<T>) -> Vec<T> {
    let mut seen = HashSet::with_capacity(tags.len());
    let mut out = Vec::with_capacity(tags.len());
    for tag in tags {
        if seen.insert(tag.clone()) {
            out.push(tag);
        }
    }
    out
}

/// Validate a property name + type string and return a typed `Property`.
/// Private to this module — the only call sites that should ever invoke
/// this are `add_property` (above) and the in-module unit tests. Keeping
/// it private prevents a future handler from accidentally bypassing the
/// `with_schema_locked` SELECT FOR UPDATE wrapper that closes the lost-
/// update race.
fn validate_new_property(
    name: &str,
    property_type: &str,
    semantic_tags: Vec<SemanticTag>,
    decorators: Vec<Decorator>,
    behavioral_tags: Vec<BehavioralTag>,
) -> Result<Property, AppError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(AppError::ValidationError(
            "Property name cannot be empty".to_string(),
        ));
    }
    if trimmed.chars().count() > MAX_PROPERTY_NAME_LEN {
        return Err(AppError::ValidationError(format!(
            "Property name exceeds {MAX_PROPERTY_NAME_LEN} characters"
        )));
    }
    // Reject NUL bytes and ASCII control characters (except tab/newline,
    // which a user might paste accidentally — strip them at a higher layer
    // if needed). Unprintables in property names break CSV export, search
    // indexing, and any downstream that assumes well-formed text.
    if trimmed
        .bytes()
        .any(|b| b == 0 || (b < 0x20 && b != b'\t' && b != b'\n'))
    {
        return Err(AppError::ValidationError(
            "Property name contains invalid control characters".to_string(),
        ));
    }

    let parsed: PropertyType = property_type
        .parse()
        .map_err(|e: String| AppError::ValidationError(e))?;
    if !parsed.is_enabled() {
        return Err(AppError::ValidationError(format!(
            "Property type '{property_type}' is not yet supported"
        )));
    }

    Ok(Property {
        name: trimmed.to_string(),
        property_type: parsed,
        semantic_tags: normalize_tags(semantic_tags),
        decorators: normalize_tags(decorators),
        behavioral_tags: normalize_tags(behavioral_tags),
    })
}


#[cfg(test)]
mod tests {
    use super::*;

    fn validate(name: &str, property_type: &str) -> Result<Property, AppError> {
        validate_new_property(name, property_type, vec![], vec![], vec![])
    }

    #[test]
    fn validate_rejects_empty_name() {
        let err = validate("", "text").unwrap_err();
        assert!(matches!(err, AppError::ValidationError(msg) if msg.contains("empty")));
    }

    #[test]
    fn validate_rejects_whitespace_only_name() {
        let err = validate("   ", "text").unwrap_err();
        assert!(matches!(err, AppError::ValidationError(msg) if msg.contains("empty")));
    }

    #[test]
    fn validate_rejects_too_long_name() {
        let long = "x".repeat(129);
        let err = validate(&long, "text").unwrap_err();
        assert!(matches!(err, AppError::ValidationError(msg) if msg.contains("exceeds")));
    }

    #[test]
    fn validate_rejects_unknown_type() {
        let err = validate("Amount", "unknown").unwrap_err();
        assert!(matches!(err, AppError::ValidationError(_)));
    }

    #[test]
    fn validate_rejects_nul_bytes() {
        let err = validate("Foo\0Bar", "text").unwrap_err();
        assert!(matches!(err, AppError::ValidationError(msg) if msg.contains("invalid control")));
    }

    #[test]
    fn validate_rejects_ascii_control_chars() {
        // Carriage return should be rejected.
        let err = validate("Foo\rBar", "text").unwrap_err();
        assert!(matches!(err, AppError::ValidationError(_)));
        // Bell character.
        let err = validate("Foo\x07Bar", "text").unwrap_err();
        assert!(matches!(err, AppError::ValidationError(_)));
    }

    #[test]
    fn validate_allows_tab_and_newline() {
        // Tab and newline are technically control chars but a user might
        // paste them accidentally; accepted (callers can strip if needed).
        assert!(validate("Foo\tBar", "text").is_ok());
        assert!(validate("Foo\nBar", "text").is_ok());
    }

    #[test]
    fn validate_rejects_disabled_types() {
        for t in ["formula", "rollup", "api-embed"] {
            let err = validate("Foo", t).unwrap_err();
            assert!(
                matches!(&err, AppError::ValidationError(msg) if msg.contains("not yet supported")),
                "expected 'not yet supported' error for {t}, got {err:?}"
            );
        }
    }

    #[test]
    fn validate_accepts_enabled_types() {
        for t in [
            "text",
            "number",
            "date",
            "boolean",
            "select",
            "multi-select",
            "relation",
            "file",
        ] {
            let prop = validate("Foo", t).unwrap();
            assert_eq!(prop.name, "Foo");
        }
    }

    #[test]
    fn validate_trims_name() {
        let prop = validate("  Amount  ", "number").unwrap();
        assert_eq!(prop.name, "Amount");
    }

    #[test]
    fn validate_default_tags_are_empty() {
        // Backward-compat: validating a property without providing any
        // tags yields empty Vecs, which then serialize out of the wire
        // format via `skip_serializing_if`.
        let prop = validate("Amount", "number").unwrap();
        assert!(prop.semantic_tags.is_empty());
        assert!(prop.decorators.is_empty());
        assert!(prop.behavioral_tags.is_empty());
    }

    #[test]
    fn validate_preserves_provided_tags() {
        let prop = validate_new_property(
            "Due Date",
            "date",
            vec![SemanticTag::IsDeadline],
            vec![Decorator::EncryptedRest],
            vec![BehavioralTag::Indexed],
        )
        .unwrap();
        assert_eq!(prop.semantic_tags, vec![SemanticTag::IsDeadline]);
        assert_eq!(prop.decorators, vec![Decorator::EncryptedRest]);
        assert_eq!(prop.behavioral_tags, vec![BehavioralTag::Indexed]);
    }

    #[test]
    fn validate_deduplicates_provided_tags() {
        // Duplicates inside each tag array must be collapsed preserving
        // first-occurrence order (AC6).
        let prop = validate_new_property(
            "Amount",
            "number",
            vec![
                SemanticTag::IsAmount,
                SemanticTag::IsAmount,
                SemanticTag::IsStatus,
            ],
            vec![
                Decorator::Workflow,
                Decorator::AutoCaptured,
                Decorator::Workflow,
            ],
            vec![BehavioralTag::Required, BehavioralTag::Required],
        )
        .unwrap();
        assert_eq!(
            prop.semantic_tags,
            vec![SemanticTag::IsAmount, SemanticTag::IsStatus]
        );
        assert_eq!(
            prop.decorators,
            vec![Decorator::Workflow, Decorator::AutoCaptured]
        );
        assert_eq!(prop.behavioral_tags, vec![BehavioralTag::Required]);
    }

    #[test]
    fn normalize_tags_empty_vec_stays_empty() {
        let input: Vec<SemanticTag> = vec![];
        assert_eq!(normalize_tags(input), Vec::<SemanticTag>::new());
    }

    #[test]
    fn normalize_tags_preserves_unique_order() {
        let input = vec![SemanticTag::IsDeadline, SemanticTag::IsEvent];
        assert_eq!(
            normalize_tags(input),
            vec![SemanticTag::IsDeadline, SemanticTag::IsEvent]
        );
    }

    #[test]
    fn normalize_tags_drops_adjacent_duplicates() {
        let input = vec![
            SemanticTag::IsDeadline,
            SemanticTag::IsDeadline,
            SemanticTag::IsEvent,
        ];
        assert_eq!(
            normalize_tags(input),
            vec![SemanticTag::IsDeadline, SemanticTag::IsEvent]
        );
    }

    #[test]
    fn normalize_tags_preserves_first_occurrence_order() {
        // [IsEvent, IsDeadline, IsEvent] → [IsEvent, IsDeadline]
        // IsEvent wins the first slot because it appears first.
        let input = vec![
            SemanticTag::IsEvent,
            SemanticTag::IsDeadline,
            SemanticTag::IsEvent,
        ];
        assert_eq!(
            normalize_tags(input),
            vec![SemanticTag::IsEvent, SemanticTag::IsDeadline]
        );
    }

    #[test]
    fn normalize_tags_is_generic_over_decorators() {
        let input = vec![
            Decorator::EncryptedRest,
            Decorator::Workflow,
            Decorator::EncryptedRest,
        ];
        assert_eq!(
            normalize_tags(input),
            vec![Decorator::EncryptedRest, Decorator::Workflow]
        );
    }

    /// Simulates the in-memory mutation `add_property` performs between
    /// the locked SELECT and the UPDATE inside `with_schema_locked`, without
    /// touching the DB. Verifies order preservation and Unicode case-folding.
    #[test]
    fn schema_mutation_preserves_order_and_rejects_unicode_duplicates() {
        let props = BlockType::Collection.default_properties();
        let mut schema: Vec<Property> = serde_json::from_value(props["schema"].clone()).unwrap();
        assert_eq!(schema.len(), 1);

        let amount = validate("Amount", "number").unwrap();
        let amount_lower = amount.name.to_lowercase();
        assert!(!schema.iter().any(|p| p.name.to_lowercase() == amount_lower));
        schema.push(amount);

        let due = validate("Due Date", "date").unwrap();
        schema.push(due);

        assert_eq!(schema.len(), 3);
        assert_eq!(schema[0].name, "Title");
        assert_eq!(schema[1].name, "Amount");
        assert_eq!(schema[2].name, "Due Date");

        // Unicode-aware duplicate check on "title".
        let dup = validate("title", "text").unwrap();
        let dup_lower = dup.name.to_lowercase();
        assert!(schema.iter().any(|p| p.name.to_lowercase() == dup_lower));

        // And on accented chars: "Título" / "título" must collide.
        let upper = validate("Título", "text").unwrap();
        schema.push(upper);
        let lower = validate("título", "text").unwrap();
        let lower_lower = lower.name.to_lowercase();
        assert!(schema.iter().any(|p| p.name.to_lowercase() == lower_lower));
    }

    /// Drives `update_property_tags`-like logic in-memory: given a schema,
    /// find a property by case-insensitive name, replace its tag fields,
    /// preserve name/type and the order of other entries. (The actual
    /// service function wraps this logic in `with_schema_locked`; this
    /// test covers the business rules without a database round-trip.)
    #[test]
    fn update_property_tags_logic_preserves_name_type_and_order() {
        let mut schema: Vec<Property> = vec![
            Property {
                name: "Title".to_string(),
                property_type: PropertyType::Text,
                semantic_tags: vec![],
                decorators: vec![],
                behavioral_tags: vec![],
            },
            Property {
                name: "Due Date".to_string(),
                property_type: PropertyType::Date,
                semantic_tags: vec![],
                decorators: vec![],
                behavioral_tags: vec![],
            },
            Property {
                name: "Amount".to_string(),
                property_type: PropertyType::Number,
                semantic_tags: vec![],
                decorators: vec![],
                behavioral_tags: vec![],
            },
        ];

        // Case-insensitive lookup for "due date".
        let target_lower = "due date".to_lowercase();
        let index = schema
            .iter()
            .position(|p| p.name.to_lowercase() == target_lower)
            .expect("Due Date should be found");
        assert_eq!(index, 1);

        schema[index].semantic_tags = normalize_tags(vec![SemanticTag::IsDeadline]);
        schema[index].behavioral_tags = normalize_tags(vec![BehavioralTag::Indexed]);

        // Name + type preserved.
        assert_eq!(schema[1].name, "Due Date");
        assert_eq!(schema[1].property_type, PropertyType::Date);
        assert_eq!(schema[1].semantic_tags, vec![SemanticTag::IsDeadline]);
        assert_eq!(schema[1].behavioral_tags, vec![BehavioralTag::Indexed]);

        // Order of other entries unchanged.
        assert_eq!(schema[0].name, "Title");
        assert_eq!(schema[2].name, "Amount");

        // Untouched properties still have empty tag arrays.
        assert!(schema[0].semantic_tags.is_empty());
        assert!(schema[2].semantic_tags.is_empty());
    }

    #[test]
    fn update_property_tags_logic_missing_name_is_error() {
        let schema: Vec<Property> = vec![Property {
            name: "Title".to_string(),
            property_type: PropertyType::Text,
            semantic_tags: vec![],
            decorators: vec![],
            behavioral_tags: vec![],
        }];

        let target_lower = "nonexistent".to_lowercase();
        let result = schema
            .iter()
            .position(|p| p.name.to_lowercase() == target_lower);
        assert!(result.is_none());
    }
}
