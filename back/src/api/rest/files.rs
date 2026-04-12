use axum::extract::{Multipart, Path, State};
use axum::http::{header, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;
use crate::services::file_service;

pub async fn upload_file(
    State(pool): State<PgPool>,
    mut multipart: Multipart,
) -> Result<impl IntoResponse, AppError> {
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::ValidationError(format!("Invalid multipart: {e}")))?
    {
        if field.name() != Some("file") {
            continue;
        }
        let filename = field
            .file_name()
            .map(|s| s.to_string())
            .ok_or_else(|| AppError::ValidationError("Missing filename".into()))?;
        let mime_type = field
            .content_type()
            .map(|s| s.to_string())
            .unwrap_or_else(|| "application/octet-stream".to_string());
        let bytes = field
            .bytes()
            .await
            .map_err(|e| AppError::ValidationError(format!("Failed to read upload: {e}")))?;
        let row = file_service::store_file(&pool, &filename, &mime_type, &bytes).await?;
        return Ok((StatusCode::CREATED, Json(json!({ "data": row }))));
    }
    Err(AppError::ValidationError("No file field in upload".into()))
}

pub async fn get_file(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    let row = file_service::get_file_metadata(&pool, id).await?;
    let bytes = file_service::load_file(&row).await?;
    let mime = row.mime_type.clone();
    let filename = row.filename.clone();
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, mime),
            (
                header::CONTENT_DISPOSITION,
                format!("inline; filename=\"{filename}\""),
            ),
        ],
        bytes,
    ))
}

pub async fn get_file_metadata(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    let row = file_service::get_file_metadata(&pool, id).await?;
    Ok(Json(json!({ "data": row })))
}
