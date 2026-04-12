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

pub async fn create_child_block(
    pool: &PgPool,
    parent_id: Uuid,
    block_type: &str,
    properties: serde_json::Value,
    sort_order: f64,
) -> Result<BlockRow, AppError> {
    let row = sqlx::query_as::<_, BlockRow>(
        r#"
        INSERT INTO blocks (type, parent_id, properties, sort_order, encryption_tier)
        VALUES ($1, $2, $3, $4, 4)
        RETURNING *
        "#,
    )
    .bind(block_type)
    .bind(parent_id)
    .bind(properties)
    .bind(sort_order)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn soft_delete_block(pool: &PgPool, id: Uuid) -> Result<(), AppError> {
    let result = sqlx::query(
        "UPDATE blocks SET alive = false, version = version + 1 WHERE id = $1 AND alive = true",
    )
    .bind(id)
    .execute(pool)
    .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound(format!("Block {id} not found")));
    }
    Ok(())
}

pub async fn list_children(pool: &PgPool, parent_id: Uuid) -> Result<Vec<BlockRow>, AppError> {
    let rows = sqlx::query_as::<_, BlockRow>(
        "SELECT * FROM blocks WHERE parent_id = $1 AND alive = true ORDER BY sort_order ASC",
    )
    .bind(parent_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn max_child_sort_order(pool: &PgPool, parent_id: Uuid) -> Result<f64, AppError> {
    let row: (Option<f64>,) = sqlx::query_as(
        "SELECT MAX(sort_order) FROM blocks WHERE parent_id = $1 AND alive = true",
    )
    .bind(parent_id)
    .fetch_one(pool)
    .await?;
    Ok(row.0.unwrap_or(0.0))
}

pub async fn next_sort_order_after(
    pool: &PgPool,
    parent_id: Uuid,
    after: f64,
) -> Result<Option<f64>, AppError> {
    let row: (Option<f64>,) = sqlx::query_as(
        "SELECT MIN(sort_order) FROM blocks WHERE parent_id = $1 AND alive = true AND sort_order > $2",
    )
    .bind(parent_id)
    .bind(after)
    .fetch_one(pool)
    .await?;
    Ok(row.0)
}

pub async fn list_pages(pool: &PgPool) -> Result<Vec<BlockRow>, AppError> {
    let rows = sqlx::query_as::<_, BlockRow>(
        "SELECT * FROM blocks WHERE type = 'page' AND alive = true ORDER BY created_at DESC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn list_page_tree(pool: &PgPool) -> Result<Vec<BlockRow>, AppError> {
    let rows = sqlx::query_as::<_, BlockRow>(
        "SELECT * FROM blocks WHERE type = 'page' AND alive = true ORDER BY parent_id NULLS FIRST, sort_order ASC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn list_trashed_pages(pool: &PgPool) -> Result<Vec<BlockRow>, AppError> {
    let rows = sqlx::query_as::<_, BlockRow>(
        "SELECT * FROM blocks WHERE type = 'page' AND alive = false ORDER BY updated_at DESC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn restore_block(pool: &PgPool, id: Uuid) -> Result<BlockRow, AppError> {
    let row = sqlx::query_as::<_, BlockRow>(
        r#"
        UPDATE blocks
        SET alive = true, version = version + 1
        WHERE id = $1 AND alive = false
        RETURNING *
        "#,
    )
    .bind(id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Block {id} not found in trash")))?;
    Ok(row)
}

pub async fn permanent_delete_block(pool: &PgPool, id: Uuid) -> Result<(), AppError> {
    let result = sqlx::query("DELETE FROM blocks WHERE id = $1 AND alive = false")
        .bind(id)
        .execute(pool)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound(format!(
            "Block {id} not found in trash"
        )));
    }
    Ok(())
}

pub async fn search_pages(pool: &PgPool, query: &str) -> Result<Vec<BlockRow>, AppError> {
    // Search page titles using trigram similarity, falling back to ILIKE
    let pattern = format!("%{query}%");
    let rows = sqlx::query_as::<_, BlockRow>(
        r#"
        SELECT * FROM blocks
        WHERE type = 'page'
          AND alive = true
          AND (properties->>'title') ILIKE $1
        ORDER BY
          CASE WHEN (properties->>'title') ILIKE $2 THEN 0 ELSE 1 END,
          updated_at DESC
        LIMIT 50
        "#,
    )
    .bind(&pattern)
    .bind(format!("{query}%"))
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn move_block(
    pool: &PgPool,
    id: Uuid,
    new_parent_id: Option<Uuid>,
    new_sort_order: f64,
) -> Result<BlockRow, AppError> {
    let row = sqlx::query_as::<_, BlockRow>(
        r#"
        UPDATE blocks
        SET parent_id = $2, sort_order = $3, version = version + 1
        WHERE id = $1 AND alive = true
        RETURNING *
        "#,
    )
    .bind(id)
    .bind(new_parent_id)
    .bind(new_sort_order)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Block {id} not found")))?;
    Ok(row)
}
