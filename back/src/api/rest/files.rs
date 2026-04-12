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
    let disposition_type = if file_service::should_serve_inline(&mime) {
        "inline"
    } else {
        "attachment"
    };
    // Sanitize the filename for Content-Disposition: strip quotes, control
    // chars, and directory separators. Browsers accept RFC 5987 encoding
    // (filename*=) but the simple quoted form is enough for safe names.
    let safe_filename = sanitize_filename_for_header(&row.filename);
    // RFC 5987 encoded variant for non-ASCII characters
    let encoded = percent_encode_for_header(&row.filename);
    let disposition = format!(
        "{disposition_type}; filename=\"{safe_filename}\"; filename*=UTF-8''{encoded}"
    );
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, mime),
            (header::CONTENT_DISPOSITION, disposition),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
            // Prevent the response from being framed (defense-in-depth for
            // any inline-served HTML that slips through — shouldn't happen
            // with the allowlist, but belt and suspenders)
            (header::X_FRAME_OPTIONS, "DENY".to_string()),
        ],
        bytes,
    ))
}

/// Replace characters that could break Content-Disposition or enable
/// injection: quotes, backslashes, CR/LF, and path separators.
fn sanitize_filename_for_header(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '"' | '\\' | '\r' | '\n' | '/' => '_',
            c if c.is_control() => '_',
            // Replace any non-ASCII with an underscore in the quoted form;
            // the RFC 5987 `filename*` variant carries the real name.
            c if !c.is_ascii() => '_',
            c => c,
        })
        .collect()
}

/// Percent-encode for the RFC 5987 `filename*=UTF-8''...` format.
/// Only unreserved characters per RFC 3986 stay unencoded.
fn percent_encode_for_header(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for byte in name.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => {
                out.push_str(&format!("%{:02X}", byte));
            }
        }
    }
    out
}

pub async fn get_file_metadata(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    let row = file_service::get_file_metadata(&pool, id).await?;
    Ok(Json(json!({ "data": row })))
}
