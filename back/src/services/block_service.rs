use crate::db::blocks::{self, BlockRow};
use crate::error::AppError;
use devotion_shared::DEFAULT_ENCRYPTION_TIER;
use devotion_shared::models::block::BlockType;
use sqlx::PgPool;
use uuid::Uuid;

pub async fn create_page(pool: &PgPool) -> Result<BlockRow, AppError> {
    let properties = BlockType::Page.default_properties();
    blocks::create_block(pool, "page", None, properties, DEFAULT_ENCRYPTION_TIER).await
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

pub async fn update_block_properties(
    pool: &PgPool,
    id: Uuid,
    properties: serde_json::Value,
) -> Result<BlockRow, AppError> {
    let block = blocks::get_block(pool, id).await?;
    if let Some(obj) = properties.as_object() {
        validate_property_keys(obj)?;
        validate_type_constraints(obj, &block)?;
        validate_field_values(obj)?;
    }
    blocks::merge_block_properties(pool, id, properties).await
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
            "title" | "rich_text" | "level" | "language" | "icon" | "content"
            | "favoritedAt" | "cover" => {}
            "schema" => {
                return Err(AppError::ValidationError(
                    "Schema cannot be updated through PATCH /api/blocks/{id}; use POST /api/blocks/{id}/properties".into(),
                ));
            }
            _ => {
                return Err(AppError::ValidationError(format!("Unknown property: {key}")));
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
    Ok(())
}

/// Shape/length checks for individual field values. The title length
/// cap is our only "hard" rule here; array shape checks guard against
/// accidentally persisting a scalar where the renderer expects a list.
fn validate_field_values(obj: &PropMap) -> Result<(), AppError> {
    if let Some(title) = obj.get("title") {
        let title_str = title
            .as_str()
            .ok_or_else(|| AppError::ValidationError("title must be a string".into()))?;
        if title_str.chars().count() > 512 {
            return Err(AppError::ValidationError(
                "Title exceeds 512 characters".into(),
            ));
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
    Ok(())
}

pub async fn list_page_tree(pool: &PgPool) -> Result<Vec<BlockRow>, AppError> {
    blocks::list_page_tree(pool).await
}

pub async fn list_trashed_pages(pool: &PgPool) -> Result<Vec<BlockRow>, AppError> {
    blocks::list_trashed_pages(pool).await
}

pub async fn restore_page(pool: &PgPool, id: Uuid) -> Result<BlockRow, AppError> {
    blocks::restore_block(pool, id).await
}

pub async fn permanent_delete_block(pool: &PgPool, id: Uuid) -> Result<(), AppError> {
    blocks::permanent_delete_block(pool, id).await
}

pub async fn search_pages(pool: &PgPool, query: &str) -> Result<Vec<BlockRow>, AppError> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    if trimmed.len() > 256 {
        return Err(AppError::ValidationError(
            "Search query too long (max 256 chars)".into(),
        ));
    }
    blocks::search_pages(pool, trimmed).await
}

pub async fn duplicate_page(pool: &PgPool, id: Uuid) -> Result<BlockRow, AppError> {
    let original = blocks::get_block(pool, id).await?;
    if original.block_type != BlockType::Page {
        return Err(AppError::ValidationError(
            "Can only duplicate page blocks".into(),
        ));
    }
    let mut new_props = original.properties.clone();
    if let Some(obj) = new_props.as_object_mut() {
        let new_title = match obj.get("title").and_then(|t| t.as_str()) {
            Some(title) => format!("{title} (Copy)"),
            None => "Untitled (Copy)".to_string(),
        };
        obj.insert("title".to_string(), serde_json::Value::String(new_title));
    }
    blocks::create_block(
        pool,
        "page",
        original.parent_id,
        new_props,
        original.encryption_tier,
    )
    .await
}

pub async fn move_page(
    pool: &PgPool,
    page_id: Uuid,
    new_parent_id: Option<Uuid>,
    new_sort_order: f64,
) -> Result<BlockRow, AppError> {
    let page = blocks::get_block(pool, page_id).await?;
    if page.block_type != BlockType::Page {
        return Err(AppError::ValidationError(
            "Can only move page blocks".into(),
        ));
    }
    if let Some(parent_id) = new_parent_id {
        if parent_id == page_id {
            return Err(AppError::ValidationError(
                "Cannot move a page under itself".into(),
            ));
        }
        let parent = blocks::get_block(pool, parent_id).await?;
        if parent.block_type != BlockType::Page {
            return Err(AppError::ValidationError(
                "Target parent must be a page".into(),
            ));
        }
        // Detect circular reference in a single recursive CTE query instead
        // of walking the parent chain with N get_block() round-trips. If
        // `parent_id` is a descendant of `page_id`, moving `page_id` under
        // `parent_id` would create a cycle.
        if blocks::is_descendant(pool, page_id, parent_id).await? {
            return Err(AppError::ValidationError(
                "Cannot create circular page hierarchy".into(),
            ));
        }
    }
    blocks::move_block(pool, page_id, new_parent_id, new_sort_order).await
}
