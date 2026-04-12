use crate::db::comments::{self, CommentRow};
use crate::error::AppError;
use sqlx::PgPool;
use uuid::Uuid;

pub async fn create_comment(
    pool: &PgPool,
    block_id: Uuid,
    discussion_id: Uuid,
    parent_id: Option<Uuid>,
    content: serde_json::Value,
) -> Result<CommentRow, AppError> {
    if !content.is_array() && !content.is_object() {
        return Err(AppError::ValidationError(
            "Comment content must be JSON array or object".into(),
        ));
    }
    comments::create_comment(pool, block_id, discussion_id, parent_id, content).await
}

pub async fn list_comments_for_block(
    pool: &PgPool,
    block_id: Uuid,
) -> Result<Vec<CommentRow>, AppError> {
    comments::list_comments_for_block(pool, block_id).await
}

pub async fn update_comment(
    pool: &PgPool,
    id: Uuid,
    content: serde_json::Value,
) -> Result<CommentRow, AppError> {
    if !content.is_array() && !content.is_object() {
        return Err(AppError::ValidationError(
            "Comment content must be JSON array or object".into(),
        ));
    }
    comments::update_comment_content(pool, id, content).await
}

pub async fn resolve_discussion(
    pool: &PgPool,
    discussion_id: Uuid,
    resolved: bool,
) -> Result<u64, AppError> {
    comments::resolve_discussion(pool, discussion_id, resolved).await
}

pub async fn delete_comment(pool: &PgPool, id: Uuid) -> Result<(), AppError> {
    comments::delete_comment(pool, id).await
}
