use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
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

#[derive(Deserialize, Default)]
pub struct CreateChildBody {
    #[serde(rename = "type", default = "default_block_type")]
    pub block_type: String,
}

fn default_block_type() -> String {
    "text".to_string()
}

pub async fn create_child_block(
    State(pool): State<PgPool>,
    Path(page_id): Path<Uuid>,
    axum::extract::Query(query): axum::extract::Query<CreateChildQuery>,
    body: Option<Json<CreateChildBody>>,
) -> Result<impl IntoResponse, AppError> {
    let block_type = body
        .map(|b| b.0.block_type)
        .unwrap_or_else(|| "text".to_string());
    let block = block_service::create_typed_child_block(
        &pool,
        page_id,
        &block_type,
        query.after_sort_order,
    )
    .await?;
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

pub async fn list_page_tree(State(pool): State<PgPool>) -> Result<impl IntoResponse, AppError> {
    let pages = block_service::list_page_tree(&pool).await?;
    Ok(Json(json!({ "data": pages })))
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
    Ok(Json(json!({ "data": pages })))
}

pub async fn list_trashed_pages(State(pool): State<PgPool>) -> Result<impl IntoResponse, AppError> {
    let pages = block_service::list_trashed_pages(&pool).await?;
    Ok(Json(json!({ "data": pages })))
}

pub async fn restore_page(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    let block = block_service::restore_page(&pool, id).await?;
    Ok(Json(json!({ "data": block })))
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
    Ok((StatusCode::CREATED, Json(json!({ "data": block }))))
}

pub async fn move_page(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    Json(body): Json<MovePageBody>,
) -> Result<impl IntoResponse, AppError> {
    let block = block_service::move_page(&pool, id, body.parent_id, body.sort_order).await?;
    Ok(Json(json!({ "data": block })))
}
