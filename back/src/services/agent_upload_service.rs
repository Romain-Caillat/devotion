//! intelligence/attach-files-from-agents — how a file an agent has at
//! hand reaches Devotion.
//!
//! A model cannot write megabytes into a tool call. So `request_upload`
//! hands it a one-time address, its shell sends the bytes there
//! (`curl -T file URL`), and `add_files` / `add_images` place the file by
//! its upload id. The address is the whole grant (no agent token to put
//! in a shell command): random, stored hashed, valid [`MINUTES`], one
//! file, dead with the agent's token. The file itself goes through
//! `file_service::store_file`, so size, type and disk rules are the same
//! as for a person's upload.

use sqlx::PgPool;
use uuid::Uuid;

use crate::db::agent_uploads::{self, AgentUploadRow};
use crate::db::files::FileRow;
use crate::error::AppError;
use crate::services::auth::{hmac_token, random_token};
use crate::services::file_service;

/// How long an address may be used.
pub const MINUTES: i32 = 15;
const MAX_NAME_CHARS: usize = 150;

pub struct Requested {
    pub row: AgentUploadRow,
    /// Shown once, in the address.
    pub token: String,
}

/// A name safe to store: the last path segment, without control
/// characters. `None` when nothing is left or it is too long.
pub fn clean_filename(raw: &str) -> Option<String> {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or_default().trim();
    let name = last.trim_start_matches('.');
    let fits = !name.is_empty()
        && name.chars().count() <= MAX_NAME_CHARS
        && name.len() <= 255
        && !name.chars().any(char::is_control);
    fits.then(|| name.to_string())
}

/// The type a name announces, for the texts whose bytes say nothing.
/// Everything else is recognised from its bytes or refused.
pub fn declared_mime(filename: &str) -> &'static str {
    let ext = filename
        .rsplit_once('.')
        .map(|(_, e)| e.to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "txt" | "log" => "text/plain",
        "md" | "markdown" => "text/markdown",
        "csv" => "text/csv",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
}

pub async fn request(
    pool: &PgPool,
    hmac_key: &[u8],
    user_id: Uuid,
    agent_token_id: Uuid,
    filename: &str,
) -> Result<Requested, AppError> {
    let name = clean_filename(filename)
        .ok_or_else(|| AppError::ValidationError("Invalid filename".into()))?;
    agent_uploads::delete_expired(pool).await?;
    let token = random_token();
    let row = agent_uploads::insert(
        pool,
        &hmac_token(hmac_key, &token),
        user_id,
        agent_token_id,
        &name,
        MINUTES,
    )
    .await?;
    Ok(Requested { row, token })
}

/// The upload this address still opens. Unknown, used, expired and
/// revoked all answer alike.
pub async fn open(pool: &PgPool, hmac_key: &[u8], token: &str) -> Result<AgentUploadRow, AppError> {
    agent_uploads::open(pool, &hmac_token(hmac_key, token))
        .await?
        .ok_or_else(gone)
}

fn gone() -> AppError {
    AppError::NotFound("Upload address not found".into())
}

/// Keep `bytes` as the file of `upload`. A refused file (type, size)
/// leaves the address usable for another try.
pub async fn receive(
    pool: &PgPool,
    upload: &AgentUploadRow,
    bytes: &[u8],
) -> Result<FileRow, AppError> {
    if !agent_uploads::claim(pool, upload.id).await? {
        return Err(gone());
    }
    let mime = declared_mime(&upload.filename);
    match file_service::store_file(pool, &upload.filename, mime, bytes).await {
        Ok(file) => {
            agent_uploads::set_file(pool, upload.id, file.id).await?;
            Ok(file)
        }
        Err(e) => {
            agent_uploads::release(pool, upload.id).await?;
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filename_never_carries_a_path() {
        assert_eq!(
            clean_filename("/mnt/a/schema.png").as_deref(),
            Some("schema.png")
        );
        assert_eq!(clean_filename("..\\x\\b.pdf").as_deref(), Some("b.pdf"));
        assert_eq!(clean_filename("été 1.md").as_deref(), Some("été 1.md"));
        for bad in ["", "a/", "..", "a\nb.txt"] {
            assert_eq!(clean_filename(bad), None, "{bad:?}");
        }
        assert_eq!(clean_filename(&"a".repeat(151)), None);
    }

    #[test]
    fn only_texts_are_taken_at_their_name() {
        assert_eq!(declared_mime("a.CSV"), "text/csv");
        assert_eq!(declared_mime("a.html"), "application/octet-stream");
        assert_eq!(declared_mime("noext"), "application/octet-stream");
    }
}
