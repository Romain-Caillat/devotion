use crate::error::AppError;
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockRow {
    pub id: Uuid,
    #[serde(rename = "type")]
    #[sqlx(rename = "type")]
    pub block_type: String,
    pub parent_id: Option<Uuid>,
    pub sort_order: f64,
    pub version: i64,
    pub properties: serde_json::Value,
    pub encryption_tier: i16,
    pub alive: bool,
    pub created_by: Option<Uuid>,
    pub updated_by: Option<Uuid>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

pub async fn create_block(
    pool: &PgPool,
    block_type: &str,
    parent_id: Option<Uuid>,
    properties: serde_json::Value,
    encryption_tier: i16,
) -> Result<BlockRow, AppError> {
    let row = sqlx::query_as::<_, BlockRow>(
        r#"
        INSERT INTO blocks (type, parent_id, properties, encryption_tier)
        VALUES ($1, $2, $3, $4)
        RETURNING *
        "#,
    )
    .bind(block_type)
    .bind(parent_id)
    .bind(properties)
    .bind(encryption_tier)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn get_block(pool: &PgPool, id: Uuid) -> Result<BlockRow, AppError> {
    let row =
        sqlx::query_as::<_, BlockRow>("SELECT * FROM blocks WHERE id = $1 AND alive = true")
            .bind(id)
            .fetch_optional(pool)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("Block {id} not found")))?;
    Ok(row)
}

pub async fn update_block_properties(
    pool: &PgPool,
    id: Uuid,
    properties: serde_json::Value,
) -> Result<BlockRow, AppError> {
    let row = sqlx::query_as::<_, BlockRow>(
        r#"
        UPDATE blocks
        SET properties = $2, version = version + 1
        WHERE id = $1 AND alive = true
        RETURNING *
        "#,
    )
    .bind(id)
    .bind(properties)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Block {id} not found")))?;
    Ok(row)
}

pub async fn merge_block_properties(
    pool: &PgPool,
    id: Uuid,
    patch: serde_json::Value,
) -> Result<BlockRow, AppError> {
    let row = sqlx::query_as::<_, BlockRow>(
        r#"
        UPDATE blocks
        SET properties = properties || $2, version = version + 1
        WHERE id = $1 AND alive = true
        RETURNING *
        "#,
    )
    .bind(id)
    .bind(patch)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Block {id} not found")))?;
    Ok(row)
}

pub async fn list_pages(pool: &PgPool) -> Result<Vec<BlockRow>, AppError> {
    let rows = sqlx::query_as::<_, BlockRow>(
        "SELECT * FROM blocks WHERE type = 'page' AND alive = true ORDER BY created_at DESC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}
