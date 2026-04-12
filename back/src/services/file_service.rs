use crate::db::files::{self, FileRow};
use crate::error::AppError;
use sqlx::PgPool;
use std::path::{Path, PathBuf};
use tokio::fs;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

/// Root directory for uploaded files. Configurable via DEVOTION_FILE_STORAGE env var,
/// defaults to `./uploads` relative to the backend working directory.
pub fn storage_root() -> PathBuf {
    std::env::var("DEVOTION_FILE_STORAGE")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("./uploads"))
}

/// Ensure the storage root directory exists.
pub async fn ensure_storage_dir() -> Result<(), AppError> {
    let root = storage_root();
    fs::create_dir_all(&root)
        .await
        .map_err(|e| AppError::InternalError(format!("Failed to create storage dir: {e}")))?;
    Ok(())
}

/// Store raw file bytes to disk and create a database record.
/// Returns the FileRow with id, which can be used to build a download URL.
pub async fn store_file(
    pool: &PgPool,
    filename: &str,
    mime_type: &str,
    bytes: &[u8],
) -> Result<FileRow, AppError> {
    // Validate filename — no path traversal, reasonable length
    if filename.is_empty() || filename.len() > 255 {
        return Err(AppError::ValidationError("Invalid filename".into()));
    }
    if filename.contains('/') || filename.contains('\\') || filename.starts_with('.') {
        return Err(AppError::ValidationError("Invalid filename".into()));
    }

    // Limit file size to 50MB
    const MAX_SIZE: usize = 50 * 1024 * 1024;
    if bytes.len() > MAX_SIZE {
        return Err(AppError::ValidationError(format!(
            "File exceeds {} MB limit",
            MAX_SIZE / (1024 * 1024)
        )));
    }

    ensure_storage_dir().await?;

    // Use a UUID-based storage filename to avoid collisions and keep original name in DB
    let id = Uuid::new_v4();
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("bin");
    let storage_filename = format!("{id}.{ext}");
    let storage_path = storage_root().join(&storage_filename);

    // Write bytes to disk
    let mut file = fs::File::create(&storage_path)
        .await
        .map_err(|e| AppError::InternalError(format!("Failed to create file: {e}")))?;
    file.write_all(bytes)
        .await
        .map_err(|e| AppError::InternalError(format!("Failed to write file: {e}")))?;
    file.flush()
        .await
        .map_err(|e| AppError::InternalError(format!("Failed to flush file: {e}")))?;

    // Store the storage filename (not full path) so we can relocate the root
    files::create_file(pool, filename, mime_type, bytes.len() as i64, &storage_filename).await
}

/// Load file bytes from disk given a FileRow.
pub async fn load_file(row: &FileRow) -> Result<Vec<u8>, AppError> {
    let path = storage_root().join(&row.storage_path);
    fs::read(&path)
        .await
        .map_err(|e| AppError::InternalError(format!("Failed to read file: {e}")))
}

pub async fn get_file_metadata(pool: &PgPool, id: Uuid) -> Result<FileRow, AppError> {
    files::get_file(pool, id).await
}
