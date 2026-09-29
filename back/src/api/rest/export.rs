//! platform/export-data — `GET /api/export`: a zip of everything the
//! signed-in user owns (see `services::export_service`).

use axum::body::Body;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use sqlx::PgPool;
use tokio_util::io::ReaderStream;

use super::access::Access;
use crate::error::AppError;
use crate::services::{export_service, file_service};

pub async fn export_all(State(pool): State<PgPool>, access: Access) -> Result<Response, AppError> {
    // Users only: a share link or a device never exports.
    let user_id = access.user_id()?;
    let archive = export_service::export_owned(
        &pool,
        &access.viewer(),
        user_id,
        &file_service::storage_root(),
        &std::env::temp_dir(),
    )
    .await?;
    let stream = ReaderStream::new(tokio::fs::File::from_std(archive.file));
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/zip".to_string()),
            (header::CONTENT_LENGTH, archive.size_bytes.to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{}\"", archive.file_name),
            ),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        // Lets the UI say so when some uploads could not be included.
        [(
            "x-export-missing-files",
            archive.summary.missing_files.to_string(),
        )],
        Body::from_stream(stream),
    )
        .into_response())
}
