use axum::extract::rejection::JsonRejection;
use axum::extract::{Multipart, Path, RawQuery, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use super::access::Access;
use super::response::{created, ok};
use crate::db::files::FileRow;
use crate::error::AppError;
use crate::services::auth::AuthState;
use crate::services::{file_protection_service, file_service, file_url_service, protected_value};

/// The upload's metadata plus a signed address, so the uploader can
/// show the file before the page that will reference it is saved.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UploadedFile {
    #[serde(flatten)]
    row: FileRow,
    signed_url: String,
    signed_url_expires_at: chrono::DateTime<chrono::Utc>,
}

/// Signed-in users only.
pub async fn upload_file(
    State(pool): State<PgPool>,
    Extension(auth): Extension<AuthState>,
    access: Access,
    mut multipart: Multipart,
) -> Result<impl IntoResponse, AppError> {
    let uploader = access.user_id()?;
    // access/enforce-encryption-tiers — an `encryption` part (JSON, sent
    // before `file`) marks the file as encrypted on the client.
    let mut encryption: Option<serde_json::Value> = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::bad_request_hidden("Invalid multipart upload", e))?
    {
        if field.name() == Some("encryption") {
            let text = field
                .text()
                .await
                .map_err(|e| AppError::bad_request_hidden("Failed to read upload body", e))?;
            let value = serde_json::from_str(&text)
                .map_err(|_| AppError::ValidationError("encryption must be JSON".into()))?;
            encryption = Some(value);
            continue;
        }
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
            .map_err(|e| AppError::bad_request_hidden("Failed to read upload body", e))?;
        let row = match &encryption {
            Some(header) => {
                file_service::store_encrypted_file(&pool, &bytes, header, uploader).await?
            }
            None => file_service::store_file(&pool, &filename, &mime_type, &bytes).await?,
        };
        let exp = file_url_service::expiry_from_now();
        let body = UploadedFile {
            signed_url: file_url_service::signed_url(&auth.hmac_key, row.id, exp),
            signed_url_expires_at: file_url_service::expires_at(exp),
            row,
        };
        return Ok(created(body).into_response());
    }
    Err(AppError::ValidationError("No file field in upload".into()))
}

/// `GET /api/blocks/{id}/file-urls` — signed addresses for the uploads
/// a block references (its body, its cover). 404 when the caller cannot
/// read the block, exactly as for a missing one.
pub async fn block_file_urls(
    State(pool): State<PgPool>,
    Extension(auth): Extension<AuthState>,
    access: Access,
    Path(block_id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    access.linked_view_gate(&pool, block_id).await?;
    access.read(block_id).await?;
    let with_encrypted = protected_value::caller_holds_keys(&access.caller);
    let urls =
        file_url_service::signed_urls_for_block(&pool, &auth.hmac_key, block_id, with_encrypted)
            .await?;
    Ok(ok(urls))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProtectFileBody {
    /// The readable upload attached in the page's body.
    pub file_id: Uuid,
    /// The caller's encrypted upload of it. Absent: only ask whether the
    /// file may be protected (before the passkey gesture and the upload).
    #[serde(default)]
    pub protected_file_id: Option<Uuid>,
}

/// `POST /api/blocks/{id}/protect-file` — access/enforce-encryption-tiers,
/// "Protéger ce fichier…" on a file already attached in clear to the page
/// `{id}`. With `protectedFileId`: the page's file node becomes the
/// protected one and the readable upload is erased everywhere
/// (`file_protection_service`); 200 with the page. Without: 200
/// `{allowed: true}` when it may be done. 400 `FILE_USED_ELSEWHERE` when
/// the file is attached somewhere else too, `FILE_ALREADY_PROTECTED`,
/// `PROTECTED_FILE_INVALID`, `FILE_KEPT_ELSEWHERE` when the erasure would
/// touch a trash, history or capture the caller does not own; 404 when the page or that file in its body
/// is not there for the caller; 403 `FILE_PROTECT_OWNER_ONLY` for a
/// writer who does not own the page. Signed-in person only (the one
/// holding keys).
///
/// Owner only: keys are each person's own, so the file would be
/// encrypted under the caller's key, and the erasure leaves no readable
/// copy to come back to (history and trash included). An editor doing it
/// would lock the owner out of their own file for good.
pub async fn protect_attached_file(
    State(pool): State<PgPool>,
    Path(page_id): Path<Uuid>,
    access: Access,
    body: Result<Json<ProtectFileBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(body) = body.map_err(|r| {
        AppError::ValidationError(format!("Invalid request body: {}", r.body_text()))
    })?;
    let caller = access.user_id()?;
    access.linked_view_gate(&pool, page_id).await?;
    access.write(page_id).await?;
    access
        .own(page_id)
        .await
        .map_err(|_| AppError::Forbidden(file_protection_service::OWNER_ONLY.into()))?;
    match body.protected_file_id {
        None => {
            file_protection_service::check(&pool, &access.graph, caller, page_id, body.file_id)
                .await?;
            Ok(ok(serde_json::json!({ "allowed": true })).into_response())
        }
        Some(protected_id) => {
            let page = file_protection_service::protect(
                &pool,
                &access.graph,
                caller,
                page_id,
                body.file_id,
                protected_id,
            )
            .await?;
            Ok(ok(access.hide_one(&pool, page).await?).into_response())
        }
    }
}

/// `GET /api/files/{id}?exp=…&sig=…` — signed requests only. The
/// signature is checked here even for a signed-in caller: a session
/// alone says nothing about which blocks reference this file.
pub async fn get_file(
    State(pool): State<PgPool>,
    Extension(auth): Extension<AuthState>,
    Path(id): Path<Uuid>,
    RawQuery(query): RawQuery,
) -> Result<impl IntoResponse, AppError> {
    let now = chrono::Utc::now().timestamp();
    let (exp, sig) = file_url_service::parse_query(query.as_deref())
        .ok_or_else(|| AppError::Unauthorized("INVALID_FILE_SIGNATURE".into()))?;
    if !file_url_service::verify(&auth.hmac_key, id, exp, &sig, now) {
        return Err(AppError::Unauthorized("INVALID_FILE_SIGNATURE".into()));
    }
    let row = file_service::get_file_metadata(&pool, id).await?;
    let bytes = file_service::load_file(&row).await?;
    let mime = row.mime_type.clone();
    let disposition_type = if row.encryption.is_none() && file_service::should_serve_inline(&mime) {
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
    let disposition =
        format!("{disposition_type}; filename=\"{safe_filename}\"; filename*=UTF-8''{encoded}");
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
            // The address itself expires: never cache past it, never in
            // a shared cache.
            (
                header::CACHE_CONTROL,
                format!("private, max-age={}", (exp - now).max(0)),
            ),
        ],
        bytes,
    ))
}

/// Replace characters that could break Content-Disposition or enable
/// injection: quotes, backslashes, CR/LF, and path separators.
pub(crate) fn sanitize_filename_for_header(name: &str) -> String {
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
pub(crate) fn percent_encode_for_header(name: &str) -> String {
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
