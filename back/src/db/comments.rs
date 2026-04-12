use crate::error::AppError;
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentRow {
    pub id: Uuid,
    pub block_id: Uuid,
    pub discussion_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub content: serde_json::Value,
    pub author_id: Option<Uuid>,
    pub is_resolved: bool,
    pub is_edited: bool,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

pub async fn create_comment(
    pool: &PgPool,
    block_id: Uuid,
    discussion_id: Uuid,
    parent_id: Option<Uuid>,
    content: serde_json::Value,
) -> Result<CommentRow, AppError> {
    sqlx::query_as::<_, CommentRow>(
        r#"
        INSERT INTO comments (block_id, discussion_id, parent_id, content)
        VALUES ($1, $2, $3, $4)
        RETURNING *
        "#,
    )
    .bind(block_id)
    .bind(discussion_id)
    .bind(parent_id)
    .bind(content)
    .fetch_one(pool)
    .await
    .map_err(Into::into)
}

pub async fn list_comments_for_block(
    pool: &PgPool,
    block_id: Uuid,
) -> Result<Vec<CommentRow>, AppError> {
    sqlx::query_as::<_, CommentRow>(
        "SELECT * FROM comments WHERE block_id = $1 ORDER BY created_at ASC",
    )
    .bind(block_id)
    .fetch_all(pool)
    .await
    .map_err(Into::into)
}

pub async fn list_comments_for_discussion(
    pool: &PgPool,
    discussion_id: Uuid,
) -> Result<Vec<CommentRow>, AppError> {
    sqlx::query_as::<_, CommentRow>(
        "SELECT * FROM comments WHERE discussion_id = $1 ORDER BY created_at ASC",
    )
    .bind(discussion_id)
    .fetch_all(pool)
    .await
    .map_err(Into::into)
}

pub async fn update_comment_content(
    pool: &PgPool,
    id: Uuid,
    content: serde_json::Value,
) -> Result<CommentRow, AppError> {
    sqlx::query_as::<_, CommentRow>(
        r#"
        UPDATE comments
        SET content = $2, is_edited = true
        WHERE id = $1
        RETURNING *
        "#,
    )
    .bind(id)
    .bind(content)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Comment {id} not found")))
}

pub async fn resolve_discussion(
    pool: &PgPool,
    discussion_id: Uuid,
    resolved: bool,
) -> Result<u64, AppError> {
    let result = sqlx::query("UPDATE comments SET is_resolved = $2 WHERE discussion_id = $1")
        .bind(discussion_id)
        .bind(resolved)
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}

pub async fn delete_comment(pool: &PgPool, id: Uuid) -> Result<(), AppError> {
    let result = sqlx::query("DELETE FROM comments WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound(format!("Comment {id} not found")));
    }
    Ok(())
}
