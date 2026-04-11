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
    let block = block_service::update_block_properties(&pool, id, body.properties).await?;
    Ok(Json(json!({ "data": block })))
}

#[derive(Deserialize)]
pub struct CreateChildQuery {
    pub after_sort_order: Option<f64>,
}

pub async fn create_child_block(
    State(pool): State<PgPool>,
    Path(page_id): Path<Uuid>,
    axum::extract::Query(query): axum::extract::Query<CreateChildQuery>,
) -> Result<impl IntoResponse, AppError> {
    let block =
        block_service::create_text_block(&pool, page_id, query.after_sort_order).await?;
    Ok((StatusCode::CREATED, Json(json!({ "data": block }))))
}

pub async fn list_children(
    State(pool): State<PgPool>,
    Path(page_id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    let blocks = block_service::list_page_blocks(&pool, page_id).await?;
    Ok(Json(json!({ "data": blocks })))
}

pub async fn delete_block(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    block_service::delete_block(&pool, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_pages(State(pool): State<PgPool>) -> Result<impl IntoResponse, AppError> {
    let pages = block_service::list_pages(&pool).await?;
    Ok(Json(json!({ "data": pages })))
}
