use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Deserialize;
use sqlx::PgPool;
use uuid::Uuid;

use super::response::{created, ok};
use crate::error::AppError;
use crate::services::block_service;

pub async fn create_page(State(pool): State<PgPool>) -> Result<impl IntoResponse, AppError> {
    let block = block_service::create_page(&pool).await?;
    Ok(created(block))
}

pub async fn get_block(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    let block = block_service::get_block(&pool, id).await?;
    Ok(ok(block))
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
    Ok(ok(block))
}

pub async fn delete_block(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    block_service::delete_block(&pool, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_page_tree(State(pool): State<PgPool>) -> Result<impl IntoResponse, AppError> {
    let pages = block_service::list_page_tree(&pool).await?;
    Ok(ok(pages))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MovePageBody {
    pub parent_id: Option<Uuid>,
    pub sort_order: f64,
}

#[derive(Deserialize)]
pub struct SearchQuery {
    pub q: Option<String>,
}

pub async fn search_pages(
    State(pool): State<PgPool>,
    axum::extract::Query(query): axum::extract::Query<SearchQuery>,
) -> Result<impl IntoResponse, AppError> {
    let q = query.q.unwrap_or_default();
    let pages = block_service::search_pages(&pool, &q).await?;
    Ok(ok(pages))
}

pub async fn list_trashed_pages(State(pool): State<PgPool>) -> Result<impl IntoResponse, AppError> {
    let pages = block_service::list_trashed_pages(&pool).await?;
    Ok(ok(pages))
}

pub async fn restore_page(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    let block = block_service::restore_page(&pool, id).await?;
    Ok(ok(block))
}

pub async fn permanent_delete_block(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    block_service::permanent_delete_block(&pool, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn duplicate_page(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    let block = block_service::duplicate_page(&pool, id).await?;
    Ok(created(block))
}

pub async fn move_page(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    Json(body): Json<MovePageBody>,
) -> Result<impl IntoResponse, AppError> {
    let block = block_service::move_page(&pool, id, body.parent_id, body.sort_order).await?;
    Ok(ok(block))
}
