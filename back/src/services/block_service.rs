use crate::db::blocks::{self, BlockRow};
use crate::error::AppError;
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
    let parent = blocks::get_block(pool, page_id).await?;
    if parent.block_type != "page" {
        return Err(AppError::ValidationError(format!(
            "Parent {page_id} is not a page"
        )));
    }
    let sort_order = match after_sort_order {
        Some(after) => {
            // Find the next block's sort_order to compute midpoint
            let next = blocks::next_sort_order_after(pool, page_id, after).await?;
            match next {
                Some(next_so) => (after + next_so) / 2.0,
                None => after + 1.0, // No block after — append
            }
        }
        None => blocks::max_child_sort_order(pool, page_id).await? + 1.0,
    };
    let properties = serde_json::json!({ "rich_text": [] });
    blocks::create_child_block(pool, page_id, "text", properties, sort_order).await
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
    let block = blocks::get_block(pool, id).await?;
    if block.block_type == "page" {
        return Err(AppError::ValidationError(
            "Cannot delete a page via this endpoint".into(),
        ));
    }
    blocks::soft_delete_block(pool, id).await
}

pub async fn update_block_properties(
    pool: &PgPool,
    id: Uuid,
    properties: serde_json::Value,
) -> Result<BlockRow, AppError> {
    // Validate: only allow known property keys
    if let Some(obj) = properties.as_object() {
        for key in obj.keys() {
            match key.as_str() {
                "title" | "rich_text" => {}
                _ => {
                    return Err(AppError::ValidationError(format!(
                        "Unknown property: {key}"
                    )));
                }
            }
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
    }
    blocks::merge_block_properties(pool, id, properties).await
}

pub async fn list_pages(pool: &PgPool) -> Result<Vec<BlockRow>, AppError> {
    blocks::list_pages(pool).await
}
