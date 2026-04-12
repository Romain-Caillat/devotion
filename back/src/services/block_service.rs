use crate::db::blocks::{self, BlockRow};
use crate::error::AppError;
use devotion_shared::models::block::BlockType;
use sqlx::PgPool;
use uuid::Uuid;

pub async fn create_page(pool: &PgPool) -> Result<BlockRow, AppError> {
    let properties = serde_json::json!({ "title": "Untitled" });
    blocks::create_block(pool, "page", None, properties, 4).await
}

pub async fn get_page(pool: &PgPool, id: Uuid) -> Result<BlockRow, AppError> {
    let block = blocks::get_block(pool, id).await?;
    if block.block_type != "page" {
        return Err(AppError::NotFound(format!("Page {id} not found")));
    }
    Ok(block)
}

pub async fn create_text_block(
    pool: &PgPool,
    page_id: Uuid,
    after_sort_order: Option<f64>,
) -> Result<BlockRow, AppError> {
    create_typed_child_block(pool, page_id, "text", after_sort_order).await
}

pub async fn create_typed_child_block(
    pool: &PgPool,
    page_id: Uuid,
    block_type_str: &str,
    after_sort_order: Option<f64>,
) -> Result<BlockRow, AppError> {
    let block_type: BlockType = block_type_str
        .parse()
        .map_err(|e: String| AppError::ValidationError(e))?;

    if !block_type.is_child_block_type() {
        return Err(AppError::ValidationError(format!(
            "Cannot create {block_type_str} as a child block"
        )));
    }

    let parent = blocks::get_block(pool, page_id).await?;
    if parent.block_type != "page" {
        return Err(AppError::ValidationError(format!(
            "Parent {page_id} is not a page"
        )));
    }
    let sort_order = match after_sort_order {
        Some(after) => {
            let next = blocks::next_sort_order_after(pool, page_id, after).await?;
            match next {
                Some(next_so) => (after + next_so) / 2.0,
                None => after + 1.0,
            }
        }
        None => blocks::max_child_sort_order(pool, page_id).await? + 1.0,
    };
    let properties = block_type.default_properties();
    blocks::create_child_block(pool, page_id, block_type_str, properties, sort_order).await
}

pub async fn list_page_blocks(pool: &PgPool, page_id: Uuid) -> Result<Vec<BlockRow>, AppError> {
    let parent = blocks::get_block(pool, page_id).await?;
    if parent.block_type != "page" {
        return Err(AppError::ValidationError(format!(
            "Block {page_id} is not a page"
        )));
    }
    blocks::list_children(pool, page_id).await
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
    // Validate: only allow known property keys
    if let Some(obj) = properties.as_object() {
        for key in obj.keys() {
            match key.as_str() {
                "title" | "rich_text" | "level" | "language" | "icon" | "content"
                | "favoritedAt" | "cover" => {}
                _ => {
                    return Err(AppError::ValidationError(format!(
                        "Unknown property: {key}"
                    )));
                }
            }
        }
        // Cross-validate: level only allowed on heading blocks
        if obj.contains_key("level") && block.block_type != "heading" {
            return Err(AppError::ValidationError(format!(
                "Property 'level' is not valid for block type '{}'",
                block.block_type
            )));
        }
        // Cross-validate: language only allowed on code blocks
        if obj.contains_key("language") && block.block_type != "code" {
            return Err(AppError::ValidationError(format!(
                "Property 'language' is not valid for block type '{}'",
                block.block_type
            )));
        }
        // Validate title if present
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
        // Validate rich_text is an array if present
        if let Some(rt) = obj.get("rich_text") {
            if !rt.is_array() {
                return Err(AppError::ValidationError(
                    "rich_text must be an array".into(),
                ));
            }
        }
        // Cross-validate: content only allowed on page blocks
        if obj.contains_key("content") && block.block_type != "page" {
            return Err(AppError::ValidationError(format!(
                "Property 'content' is not valid for block type '{}'",
                block.block_type
            )));
        }
        // Validate content is an array if present
        if let Some(content) = obj.get("content") {
            if !content.is_array() {
                return Err(AppError::ValidationError(
                    "content must be an array".into(),
                ));
            }
        }
    }
    blocks::merge_block_properties(pool, id, properties).await
}

pub async fn list_pages(pool: &PgPool) -> Result<Vec<BlockRow>, AppError> {
    blocks::list_pages(pool).await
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
    if original.block_type != "page" {
        return Err(AppError::ValidationError("Can only duplicate page blocks".into()));
    }
    let mut new_props = original.properties.clone();
    if let Some(obj) = new_props.as_object_mut() {
        let new_title = match obj.get("title").and_then(|t| t.as_str()) {
            Some(title) => format!("{title} (Copy)"),
            None => "Untitled (Copy)".to_string(),
        };
        obj.insert("title".to_string(), serde_json::Value::String(new_title));
    }
    blocks::create_block(pool, "page", original.parent_id, new_props, original.encryption_tier).await
}

pub async fn move_page(
    pool: &PgPool,
    page_id: Uuid,
    new_parent_id: Option<Uuid>,
    new_sort_order: f64,
) -> Result<BlockRow, AppError> {
    let page = blocks::get_block(pool, page_id).await?;
    if page.block_type != "page" {
        return Err(AppError::ValidationError("Can only move page blocks".into()));
    }
    if let Some(parent_id) = new_parent_id {
        if parent_id == page_id {
            return Err(AppError::ValidationError(
                "Cannot move a page under itself".into(),
            ));
        }
        let parent = blocks::get_block(pool, parent_id).await?;
        if parent.block_type != "page" {
            return Err(AppError::ValidationError(
                "Target parent must be a page".into(),
            ));
        }
        // Check for circular reference: walk up parent chain
        let mut current_parent = parent.parent_id;
        while let Some(pid) = current_parent {
            if pid == page_id {
                return Err(AppError::ValidationError(
                    "Cannot create circular page hierarchy".into(),
                ));
            }
            let ancestor = blocks::get_block(pool, pid).await?;
            current_parent = ancestor.parent_id;
        }
    }
    blocks::move_block(pool, page_id, new_parent_id, new_sort_order).await
}
