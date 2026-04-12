use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;
use crate::services::comment_service;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateCommentBody {
    pub block_id: Uuid,
    pub discussion_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub content: serde_json::Value,
}

pub async fn create_comment(
    State(pool): State<PgPool>,
    Json(body): Json<CreateCommentBody>,
) -> Result<impl IntoResponse, AppError> {
    let comment = comment_service::create_comment(
        &pool,
        body.block_id,
        body.discussion_id,
        body.parent_id,
        body.content,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(json!({ "data": comment }))))
}

pub async fn list_block_comments(
    State(pool): State<PgPool>,
    Path(block_id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    let comments = comment_service::list_comments_for_block(&pool, block_id).await?;
    Ok(Json(json!({ "data": comments })))
}

#[derive(Deserialize)]
pub struct UpdateCommentBody {
    pub content: serde_json::Value,
}

pub async fn update_comment(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateCommentBody>,
) -> Result<impl IntoResponse, AppError> {
    let comment = comment_service::update_comment(&pool, id, body.content).await?;
    Ok(Json(json!({ "data": comment })))
}

#[derive(Deserialize)]
pub struct ResolveBody {
    pub resolved: bool,
}

pub async fn resolve_discussion(
    State(pool): State<PgPool>,
    Path(discussion_id): Path<Uuid>,
    Json(body): Json<ResolveBody>,
) -> Result<impl IntoResponse, AppError> {
    let count = comment_service::resolve_discussion(&pool, discussion_id, body.resolved).await?;
    Ok(Json(json!({ "data": { "updated": count } })))
}

pub async fn delete_comment(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    comment_service::delete_comment(&pool, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
