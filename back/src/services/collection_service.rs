use crate::db::blocks::{self, BlockRow};
use crate::error::AppError;
use devotion_shared::DEFAULT_ENCRYPTION_TIER;
use devotion_shared::models::block::BlockType;
use devotion_shared::models::property::{Property, PropertyType};
use sqlx::PgPool;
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
) -> Result<BlockRow, AppError> {
    // Parse and validate the new property definition BEFORE opening the
    // transaction — invalid input never needs to lock anything.
    let new_property = validate_new_property(name, property_type)?;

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

/// Validate a property name + type string and return a typed `Property`.
/// Private to this module — the only call sites that should ever invoke
/// this are `add_property` (above) and the in-module unit tests. Keeping
/// it private prevents a future handler from accidentally bypassing the
/// `with_schema_locked` SELECT FOR UPDATE wrapper that closes the lost-
/// update race.
fn validate_new_property(name: &str, property_type: &str) -> Result<Property, AppError> {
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
    })
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_rejects_empty_name() {
        let err = validate_new_property("", "text").unwrap_err();
        assert!(matches!(err, AppError::ValidationError(msg) if msg.contains("empty")));
    }

    #[test]
    fn validate_rejects_whitespace_only_name() {
        let err = validate_new_property("   ", "text").unwrap_err();
        assert!(matches!(err, AppError::ValidationError(msg) if msg.contains("empty")));
    }

    #[test]
    fn validate_rejects_too_long_name() {
        let long = "x".repeat(129);
        let err = validate_new_property(&long, "text").unwrap_err();
        assert!(matches!(err, AppError::ValidationError(msg) if msg.contains("exceeds")));
    }

    #[test]
    fn validate_rejects_unknown_type() {
        let err = validate_new_property("Amount", "unknown").unwrap_err();
        assert!(matches!(err, AppError::ValidationError(_)));
    }

    #[test]
    fn validate_rejects_nul_bytes() {
        let err = validate_new_property("Foo\0Bar", "text").unwrap_err();
        assert!(matches!(err, AppError::ValidationError(msg) if msg.contains("invalid control")));
    }

    #[test]
    fn validate_rejects_ascii_control_chars() {
        // Carriage return should be rejected.
        let err = validate_new_property("Foo\rBar", "text").unwrap_err();
        assert!(matches!(err, AppError::ValidationError(_)));
        // Bell character.
        let err = validate_new_property("Foo\x07Bar", "text").unwrap_err();
        assert!(matches!(err, AppError::ValidationError(_)));
    }

    #[test]
    fn validate_allows_tab_and_newline() {
        // Tab and newline are technically control chars but a user might
        // paste them accidentally; accepted (callers can strip if needed).
        assert!(validate_new_property("Foo\tBar", "text").is_ok());
        assert!(validate_new_property("Foo\nBar", "text").is_ok());
    }

    #[test]
    fn validate_rejects_disabled_types() {
        for t in ["formula", "rollup", "api-embed"] {
            let err = validate_new_property("Foo", t).unwrap_err();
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
            let prop = validate_new_property("Foo", t).unwrap();
            assert_eq!(prop.name, "Foo");
        }
    }

    #[test]
    fn validate_trims_name() {
        let prop = validate_new_property("  Amount  ", "number").unwrap();
        assert_eq!(prop.name, "Amount");
    }

    /// Simulates the in-memory mutation `add_property` performs between
    /// the locked SELECT and the UPDATE inside `with_schema_locked`, without
    /// touching the DB. Verifies order preservation and Unicode case-folding.
    #[test]
    fn schema_mutation_preserves_order_and_rejects_unicode_duplicates() {
        let props = BlockType::Collection.default_properties();
        let mut schema: Vec<Property> = serde_json::from_value(props["schema"].clone()).unwrap();
        assert_eq!(schema.len(), 1);

        let amount = validate_new_property("Amount", "number").unwrap();
        let amount_lower = amount.name.to_lowercase();
        assert!(!schema.iter().any(|p| p.name.to_lowercase() == amount_lower));
        schema.push(amount);

        let due = validate_new_property("Due Date", "date").unwrap();
        schema.push(due);

        assert_eq!(schema.len(), 3);
        assert_eq!(schema[0].name, "Title");
        assert_eq!(schema[1].name, "Amount");
        assert_eq!(schema[2].name, "Due Date");

        // Unicode-aware duplicate check on "title".
        let dup = validate_new_property("title", "text").unwrap();
        let dup_lower = dup.name.to_lowercase();
        assert!(schema.iter().any(|p| p.name.to_lowercase() == dup_lower));

        // And on accented chars: "Título" / "título" must collide.
        let upper = validate_new_property("Título", "text").unwrap();
        schema.push(upper);
        let lower = validate_new_property("título", "text").unwrap();
        let lower_lower = lower.name.to_lowercase();
        assert!(schema.iter().any(|p| p.name.to_lowercase() == lower_lower));
    }
}
