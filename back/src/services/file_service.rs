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
        .map_err(|e| AppError::internal("Failed to create storage dir", e))?;
    Ok(())
}

/// Free space an upload must leave behind. PostgreSQL shares the disk in
/// a typical self-hosted setup, and a full disk is what corrupted the
/// database on 2026-09-10: refuse the upload before getting there.
const MIN_FREE_AFTER_UPLOAD: u64 = 512 * 1024 * 1024;

pub(crate) fn leaves_enough_room(available: u64, size: u64) -> bool {
    available.saturating_sub(size) >= MIN_FREE_AFTER_UPLOAD
}

/// Maximum upload size — must match the Axum DefaultBodyLimit in main.rs.
pub const MAX_SIZE: usize = 50 * 1024 * 1024;

/// Allowed MIME type prefixes. Anything matching one of these is accepted
/// (subject to further checks in `BLOCKED_MIME`).
const ALLOWED_MIME_PREFIXES: &[&str] = &["image/", "video/", "audio/"];

/// Allowed MIME types (exact match). Union with ALLOWED_MIME_PREFIXES.
const ALLOWED_MIME_EXACT: &[&str] = &[
    "application/pdf",
    "application/json",
    "application/zip",
    "application/x-zip-compressed",
    // Office documents
    "application/msword",            // .doc
    "application/vnd.ms-excel",      // .xls
    "application/vnd.ms-powerpoint", // .ppt
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document", // .docx
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", // .xlsx
    "application/vnd.openxmlformats-officedocument.presentationml.presentation", // .pptx
    "application/vnd.oasis.opendocument.text", // .odt
    "application/vnd.oasis.opendocument.spreadsheet", // .ods
    "application/vnd.oasis.opendocument.presentation", // .odp
    // Plain-text files
    "text/plain",
    "text/csv",
    "text/markdown",
    "text/x-markdown",
];

/// Explicitly blocked MIME types, even if they would otherwise match a prefix.
/// Active XSS vectors (HTML, SVG with scripts, JavaScript) and executables
/// are refused here.
const BLOCKED_MIME: &[&str] = &[
    "text/html",
    "application/xhtml+xml",
    "text/javascript",
    "application/javascript",
    "application/x-javascript",
    "image/svg+xml", // SVG can embed <script> — block until we ship sanitization
    "application/x-msdownload", // .exe / .dll
    "application/x-msdos-program",
    "application/x-executable",
    "application/x-mach-binary",
    "application/x-sh",
    "application/x-csh",
    "application/x-perl",
    "application/x-python",
    "application/x-ruby",
];

/// Check if a given MIME type is acceptable per the allowlist + blocklist.
pub fn is_mime_allowed(mime: &str) -> bool {
    let lower = mime.trim().to_lowercase();
    if BLOCKED_MIME.iter().any(|b| lower == *b) {
        return false;
    }
    if ALLOWED_MIME_EXACT.iter().any(|a| lower == *a) {
        return true;
    }
    ALLOWED_MIME_PREFIXES.iter().any(|p| lower.starts_with(p))
}

/// Detect the real MIME type from the file's magic bytes.
/// Returns None if the type is not recognized.
fn detect_mime(bytes: &[u8]) -> Option<String> {
    infer::get(bytes).map(|k| k.mime_type().to_string())
}

/// Store raw file bytes to disk and create a database record.
///
/// Validation pipeline:
/// 1. Filename shape (no path traversal, reasonable length)
/// 2. Size limit (50 MB)
/// 3. Magic-byte detection: if `infer` recognizes the content, that type
///    MUST be on the allowlist. The client-declared MIME is overridden by
///    the detected one to prevent spoofing.
/// 4. If `infer` does not recognize the content (common for plain text,
///    CSV, JSON, markdown): fall back to the client-declared MIME, which
///    must itself pass the allowlist.
pub async fn store_file(
    pool: &PgPool,
    filename: &str,
    mime_type: &str,
    bytes: &[u8],
) -> Result<FileRow, AppError> {
    store_file_with(pool, filename, mime_type, bytes, None, None).await
}

/// access/enforce-encryption-tiers — an upload encrypted on the client:
/// `bytes` are ciphertext, `encryption` the rest of its envelope. The
/// server cannot look inside, so there is no content sniffing; the real
/// name and type are inside the ciphertext, and the stored ones are
/// neutral (`protected.bin`, `application/octet-stream`, always served
/// as a download). The uploader is recorded: protecting a file already
/// attached takes only an upload of the caller's own
/// (`file_protection_service`).
pub async fn store_encrypted_file(
    pool: &PgPool,
    bytes: &[u8],
    encryption: &serde_json::Value,
    uploaded_by: Uuid,
) -> Result<FileRow, AppError> {
    let header = crate::services::protected_value::validate_file_header(encryption)
        .map_err(AppError::ValidationError)?;
    store_file_with(
        pool,
        PROTECTED_FILENAME,
        PROTECTED_MIME,
        bytes,
        Some(&header),
        Some(uploaded_by),
    )
    .await
}

/// The code of a refusal for lack of disk space (an upload, an export).
pub const DISK_FULL: &str = "VALIDATION_ERROR_DISK_FULL";

pub const PROTECTED_FILENAME: &str = "protected.bin";
pub const PROTECTED_MIME: &str = "application/octet-stream";

async fn store_file_with(
    pool: &PgPool,
    filename: &str,
    mime_type: &str,
    bytes: &[u8],
    encryption: Option<&serde_json::Value>,
    uploaded_by: Option<Uuid>,
) -> Result<FileRow, AppError> {
    // Validate filename — no path traversal, reasonable length
    if filename.is_empty() || filename.len() > 255 {
        return Err(AppError::ValidationError("Invalid filename".into()));
    }
    if filename.contains('/') || filename.contains('\\') || filename.starts_with('.') {
        return Err(AppError::ValidationError("Invalid filename".into()));
    }

    // Size limit
    if bytes.len() > MAX_SIZE {
        return Err(AppError::refused(
            "VALIDATION_ERROR_FILE_TOO_LARGE",
            format!("File exceeds {} MB limit", MAX_SIZE / (1024 * 1024)),
        )
        .with("maxMb", MAX_SIZE / (1024 * 1024)));
    }
    if bytes.is_empty() {
        return Err(AppError::ValidationError("Empty file".into()));
    }

    // Determine the effective MIME type:
    //   * If magic bytes recognize the format → use the detected MIME
    //   * Otherwise, trust the client-declared MIME (still subject to allowlist)
    let effective_mime = match detect_mime(bytes).filter(|_| encryption.is_none()) {
        None if encryption.is_some() => PROTECTED_MIME.to_string(),
        Some(detected) => {
            if !is_mime_allowed(&detected) {
                return Err(AppError::ValidationError(format!(
                    "File content detected as '{detected}' which is not allowed"
                )));
            }
            detected
        }
        None => {
            // Unknown magic bytes — accept only if the declared MIME passes the
            // allowlist (typical for text/plain, text/csv, text/markdown, etc.)
            if !is_mime_allowed(mime_type) {
                return Err(AppError::ValidationError(format!(
                    "File type '{mime_type}' is not allowed"
                )));
            }
            mime_type.to_string()
        }
    };

    ensure_storage_dir().await?;
    let available = fs4::available_space(storage_root())
        .map_err(|e| AppError::internal("Failed to read free disk space", e))?;
    if !leaves_enough_room(available, bytes.len() as u64) {
        tracing::error!(available, "upload refused: storage disk almost full");
        return Err(AppError::refused(
            DISK_FULL,
            "The server is running out of disk space; the file was not saved",
        ));
    }

    // Use a UUID-based storage filename to avoid collisions and keep original name in DB
    let id = Uuid::new_v4();
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("bin");
    let storage_filename = format!("{id}.{ext}");
    let storage_path = storage_root().join(&storage_filename);

    // Write bytes to disk. Any filesystem error is internal — the user
    // doesn't need to know the exact errno or path.
    let mut file = fs::File::create(&storage_path)
        .await
        .map_err(|e| AppError::internal("Failed to create upload file", e))?;
    let written = async {
        file.write_all(bytes).await?;
        file.flush().await
    }
    .await;
    if let Err(e) = written {
        // Never leave a truncated file behind.
        let _ = fs::remove_file(&storage_path).await;
        return Err(AppError::internal("Failed to write upload file", e));
    }

    // Store the storage filename (not full path) so we can relocate the root.
    // Note: we store the *effective* (detected or declared) MIME, not the raw
    // client-declared one — prevents serving a binary blob as image/png later.
    files::create_file(
        pool,
        filename,
        &effective_mime,
        bytes.len() as i64,
        &storage_filename,
        encryption,
        uploaded_by,
    )
    .await
}

/// Remove an upload's bytes from disk (after its row was deleted). A
/// file already gone is fine.
pub async fn remove_stored_bytes(storage_path: &str) -> Result<(), AppError> {
    match fs::remove_file(storage_root().join(storage_path)).await {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(AppError::internal("Failed to remove stored file", e)),
    }
}

/// Load file bytes from disk given a FileRow.
pub async fn load_file(row: &FileRow) -> Result<Vec<u8>, AppError> {
    let path = storage_root().join(&row.storage_path);
    fs::read(&path)
        .await
        .map_err(|e| AppError::internal("Failed to read stored file", e))
}

pub async fn get_file_metadata(pool: &PgPool, id: Uuid) -> Result<FileRow, AppError> {
    files::get_file(pool, id).await
}

/// Decide whether a file should be sent inline (rendered in the browser)
/// or as an attachment (forced download). Only browser-safe image/audio/video
/// types are served inline.
pub fn should_serve_inline(mime: &str) -> bool {
    let lower = mime.to_lowercase();
    lower.starts_with("image/") && lower != "image/svg+xml"
        || lower.starts_with("audio/")
        || lower.starts_with("video/")
        || lower == "application/pdf"
}

#[cfg(test)]
mod tests {

    #[test]
    fn upload_refused_when_it_would_leave_less_than_the_floor() {
        let floor = MIN_FREE_AFTER_UPLOAD;
        assert!(leaves_enough_room(floor + 10, 10));
        assert!(!leaves_enough_room(floor + 10, 11));
        assert!(!leaves_enough_room(5, 10));
    }

    use super::*;

    #[test]
    fn allows_common_image_types() {
        assert!(is_mime_allowed("image/png"));
        assert!(is_mime_allowed("image/jpeg"));
        assert!(is_mime_allowed("image/gif"));
        assert!(is_mime_allowed("image/webp"));
    }

    #[test]
    fn allows_audio_and_video() {
        assert!(is_mime_allowed("audio/mpeg"));
        assert!(is_mime_allowed("audio/wav"));
        assert!(is_mime_allowed("video/mp4"));
        assert!(is_mime_allowed("video/webm"));
    }

    #[test]
    fn allows_office_and_pdf() {
        assert!(is_mime_allowed("application/pdf"));
        assert!(is_mime_allowed(
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
        ));
        assert!(is_mime_allowed(
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
        ));
    }

    #[test]
    fn allows_plain_text_variants() {
        assert!(is_mime_allowed("text/plain"));
        assert!(is_mime_allowed("text/csv"));
        assert!(is_mime_allowed("text/markdown"));
        assert!(is_mime_allowed("application/json"));
    }

    #[test]
    fn blocks_svg_due_to_xss_risk() {
        assert!(!is_mime_allowed("image/svg+xml"));
        assert!(!is_mime_allowed("IMAGE/SVG+XML"));
    }

    #[test]
    fn blocks_html_and_scripts() {
        assert!(!is_mime_allowed("text/html"));
        assert!(!is_mime_allowed("application/javascript"));
        assert!(!is_mime_allowed("text/javascript"));
        assert!(!is_mime_allowed("application/xhtml+xml"));
    }

    #[test]
    fn blocks_executables() {
        assert!(!is_mime_allowed("application/x-msdownload"));
        assert!(!is_mime_allowed("application/x-executable"));
        assert!(!is_mime_allowed("application/x-mach-binary"));
        assert!(!is_mime_allowed("application/x-sh"));
    }

    #[test]
    fn blocks_unknown_types() {
        assert!(!is_mime_allowed("application/octet-stream"));
        assert!(!is_mime_allowed("application/x-custom-weird"));
    }

    #[test]
    fn case_insensitive() {
        assert!(is_mime_allowed("IMAGE/PNG"));
        assert!(is_mime_allowed("Application/Pdf"));
    }

    #[test]
    fn detect_mime_recognizes_png_header() {
        // PNG magic bytes: 89 50 4E 47 0D 0A 1A 0A
        let png = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0];
        assert_eq!(detect_mime(&png), Some("image/png".to_string()));
    }

    #[test]
    fn detect_mime_recognizes_pdf_header() {
        // PDF magic: %PDF
        let pdf = b"%PDF-1.7\n...";
        assert_eq!(detect_mime(pdf), Some("application/pdf".to_string()));
    }

    #[test]
    fn detect_mime_returns_none_for_text() {
        let txt = b"Hello, world!\nJust a text file.";
        assert_eq!(detect_mime(txt), None);
    }

    #[test]
    fn should_serve_inline_for_safe_media() {
        assert!(should_serve_inline("image/png"));
        assert!(should_serve_inline("image/jpeg"));
        assert!(should_serve_inline("audio/mpeg"));
        assert!(should_serve_inline("video/mp4"));
        assert!(should_serve_inline("application/pdf"));
    }

    #[test]
    fn should_not_serve_inline_for_risky_types() {
        assert!(!should_serve_inline("image/svg+xml"));
        assert!(!should_serve_inline("application/zip"));
        assert!(!should_serve_inline("text/plain"));
        assert!(!should_serve_inline("application/vnd.ms-excel"));
    }
}
