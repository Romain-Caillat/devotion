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

pub async fn update_page_title(
    pool: &PgPool,
    id: Uuid,
    title: &str,
) -> Result<BlockRow, AppError> {
    let block = blocks::get_block(pool, id).await?;
    if block.block_type != "page" {
        return Err(AppError::NotFound(format!("Page {id} not found")));
    }
    let mut props = block.properties.clone();
    props["title"] = serde_json::Value::String(title.to_string());
    blocks::update_block_properties(pool, id, props).await
}

pub async fn list_pages(pool: &PgPool) -> Result<Vec<BlockRow>, AppError> {
    blocks::list_pages(pool).await
}
