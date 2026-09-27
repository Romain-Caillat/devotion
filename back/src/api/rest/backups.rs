use axum::Extension;
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::api::rest::access::Access;
use crate::api::rest::response::ok;
use crate::error::AppError;
use crate::services::backup_service::{self, BackupConfig};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BackupStatusView {
    /// False when no passphrase is set: backups never run.
    configured: bool,
    interval_hours: u64,
    keep: usize,
    last_attempt_at: Option<DateTime<Utc>>,
    last_success_at: Option<DateTime<Utc>>,
    last_error: Option<String>,
    /// polish-errors-lang — the failure's code and values, translated
    /// on screen; `lastError` stays for the operator.
    last_error_code: Option<String>,
    last_error_params: Option<serde_json::Map<String, serde_json::Value>>,
    last_size_bytes: Option<u64>,
    archive_count: usize,
}

/// What the UI needs to say whether backups are healthy.
pub async fn status(
    Extension(cfg): Extension<BackupConfig>,
    access: Access,
) -> Result<Response, AppError> {
    // Users only: a guest share link must not learn about the server
    // (error messages can carry filesystem paths).
    access.user_id()?;
    let status = backup_service::read_status(&cfg.backup_dir);
    Ok(ok(BackupStatusView {
        configured: cfg.passphrase.is_some(),
        interval_hours: cfg.interval_hours,
        keep: cfg.keep,
        last_attempt_at: status.last_attempt_at,
        last_success_at: status.last_success_at,
        last_error: status.last_error,
        last_error_code: status.last_error_code,
        last_error_params: status.last_error_params,
        last_size_bytes: status.last_size_bytes,
        archive_count: backup_service::list_archives(&cfg.backup_dir).len(),
    })
    .into_response())
}
