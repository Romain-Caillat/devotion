//! platform/import-existing-data — `POST /api/import/preview` and
//! `POST /api/import` (see `services::import_service`).
//!
//! Both take a multipart body: `file` (the export) and, optionally,
//! `options` (JSON, the user's column choices). The upload is streamed
//! to a temp file under a size cap and a disk-space guard, and removed
//! when the request ends.

use axum::extract::{Multipart, State};
use axum::response::IntoResponse;
use sqlx::PgPool;
use tokio::io::AsyncWriteExt;

use super::access::Access;
use super::response::ok;
use crate::error::AppError;
use crate::services::import_service::{self, ImportOptions};
use crate::services::import_source::{self, TempFile};

/// Largest `options` part.
const MAX_OPTIONS_BYTES: usize = 256 * 1024;
/// Re-check free disk space every so many bytes staged.
const ROOM_CHECK_EVERY: u64 = 16 * 1024 * 1024;

/// Body limit of both routes: the file plus the options part and the
/// multipart framing. Must match the `DefaultBodyLimit` in `main.rs`.
pub const BODY_LIMIT: usize = (import_source::MAX_IMPORT_BYTES as usize) + 2 * 1024 * 1024;

struct Upload {
    staged: TempFile,
    file_name: String,
    options: ImportOptions,
}

async fn receive(mut multipart: Multipart) -> Result<Upload, AppError> {
    let tmp_dir = std::env::temp_dir();
    let mut staged: Option<(TempFile, String)> = None;
    let mut options = ImportOptions::default();
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::bad_request_hidden("Invalid multipart upload", e))?
    {
        match field.name() {
            Some("file") => {
                let file_name = field
                    .file_name()
                    .map(str::to_string)
                    .ok_or_else(|| AppError::ValidationError("Missing filename".into()))?;
                import_source::ensure_room(&tmp_dir, 0)?;
                let temp = TempFile::new(&tmp_dir, ".upload");
                let mut out = tokio::fs::File::create(&temp.path)
                    .await
                    .map_err(|e| AppError::internal("import: staging the upload", e))?;
                let mut written: u64 = 0;
                let mut next_check = ROOM_CHECK_EVERY;
                while let Some(chunk) = field
                    .chunk()
                    .await
                    .map_err(|e| AppError::bad_request_hidden("Failed to read upload body", e))?
                {
                    written += chunk.len() as u64;
                    if written > import_source::MAX_IMPORT_BYTES {
                        return Err(AppError::refused(
                            "IMPORT_TOO_LARGE_UPLOAD",
                            "The import is too large: files up to 512 MB are accepted",
                        ));
                    }
                    if written >= next_check {
                        import_source::ensure_room(&tmp_dir, ROOM_CHECK_EVERY)?;
                        next_check += ROOM_CHECK_EVERY;
                    }
                    out.write_all(&chunk)
                        .await
                        .map_err(|e| AppError::internal("import: staging the upload", e))?;
                }
                out.flush()
                    .await
                    .map_err(|e| AppError::internal("import: staging the upload", e))?;
                if written == 0 {
                    return Err(AppError::refused("IMPORT_FILE_EMPTY", "Empty file"));
                }
                staged = Some((temp, file_name));
            }
            Some("options") => {
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|e| AppError::bad_request_hidden("Failed to read upload body", e))?;
                if bytes.len() > MAX_OPTIONS_BYTES {
                    return Err(AppError::refused(
                        "VALIDATION_ERROR_IMPORT_OPTIONS_TOO_LARGE",
                        "Import options are too large",
                    ));
                }
                options = serde_json::from_slice(&bytes).map_err(|e| {
                    AppError::ValidationError(format!("Invalid import options: {e}"))
                })?;
            }
            _ => {}
        }
    }
    let (staged, file_name) =
        staged.ok_or_else(|| AppError::ValidationError("No file field in upload".into()))?;
    Ok(Upload {
        staged,
        file_name,
        options,
    })
}

/// What an import would create. Nothing is written.
pub async fn preview(
    State(pool): State<PgPool>,
    access: Access,
    multipart: Multipart,
) -> Result<impl IntoResponse, AppError> {
    // Users only: a share link or a device never imports.
    let user_id = access.user_id()?;
    let upload = receive(multipart).await?;
    let (_source, plan) = import_service::open(
        &upload.staged,
        upload.file_name,
        &std::env::temp_dir(),
        upload.options,
    )
    .await?;
    let preview = import_service::preview(&pool, &access.graph, user_id, &plan).await?;
    Ok(ok(preview))
}

/// Import, as the caller: everything created is theirs.
pub async fn run(
    State(pool): State<PgPool>,
    access: Access,
    multipart: Multipart,
) -> Result<impl IntoResponse, AppError> {
    let user_id = access.user_id()?;
    let upload = receive(multipart).await?;
    let (source, plan) = import_service::open(
        &upload.staged,
        upload.file_name,
        &std::env::temp_dir(),
        upload.options,
    )
    .await?;
    let report = import_service::run(&pool, &access.graph, user_id, source, &plan).await?;
    Ok(ok(report))
}
