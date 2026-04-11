use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;
use crate::services::block_service;

pub async fn create_page(State(pool): State<PgPool>) -> Result<impl IntoResponse, AppError> {
    let block = block_service::create_page(&pool).await?;
    Ok((StatusCode::CREATED, Json(json!({ "data": block }))))
}

pub async fn get_block(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    let block = block_service::get_page(&pool, id).await?;
    Ok(Json(json!({ "data": block })))
}

#[derive(Deserialize)]
pub struct UpdateBlockBody {
    pub properties: serde_json::Value,
}

pub async fn update_block(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateBlockBody>,
) -> Result<impl IntoResponse, AppError> {
    let title = match body.properties.get("title") {
        Some(v) => v
            .as_str()
            .ok_or_else(|| AppError::ValidationError("title must be a string".into()))?,
        None => return Err(AppError::ValidationError("properties.title is required".into())),
    };
    if title.len() > 512 {
        return Err(AppError::ValidationError("Title exceeds 512 characters".into()));
    }
    let block = block_service::update_page_title(&pool, id, title).await?;
    Ok(Json(json!({ "data": block })))
}

pub async fn list_pages(State(pool): State<PgPool>) -> Result<impl IntoResponse, AppError> {
    let pages = block_service::list_pages(&pool).await?;
    Ok(Json(json!({ "data": pages })))
}
