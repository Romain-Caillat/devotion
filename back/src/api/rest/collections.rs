use axum::Json;
use axum::extract::{Path, State};
use axum::response::IntoResponse;
use serde::Deserialize;
use sqlx::PgPool;
use uuid::Uuid;

use super::response::created;
use crate::error::AppError;
use crate::services::collection_service;

/// `POST /api/blocks/collections`
/// Create a new top-level database (collection block) with the default
/// `Title` (Text) property in its schema. Returns 201 Created with the
/// standard `{ data: Block }` envelope.
pub async fn create_database(State(pool): State<PgPool>) -> Result<impl IntoResponse, AppError> {
    let block = collection_service::create_database(&pool).await?;
    Ok(created(block))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddPropertyBody {
    pub name: String,
    #[serde(rename = "type")]
    pub property_type: String,
}

/// `POST /api/blocks/{id}/properties`
/// Append a typed property to an existing collection's schema. Returns
/// 201 Created — the operation creates a new schema entry.
pub async fn add_property(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    Json(body): Json<AddPropertyBody>,
) -> Result<impl IntoResponse, AppError> {
    let block =
        collection_service::add_property(&pool, id, &body.name, &body.property_type).await?;
    Ok(created(block))
}
