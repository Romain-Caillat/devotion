//! What a mail shows on request (capture/read-mails-as-sent): its
//! embedded images, its attachments, its remote images.
//!
//! - Embedded images and attachments are read from the mailbox when the
//!   person opens the mail or clicks, through the same read-only session
//!   as the copy (EXAMINE, `BODY.PEEK`): nothing is marked read, nothing
//!   of their content is stored. All the embedded images of one mail come
//!   in one login.
//! - A remote image is fetched by the server, never by the screen, and
//!   only an address found in that person's own mail, picked by its
//!   number: the server is no proxy for any other address. The SSRF guard
//!   of `outbound_http` applies; only real raster images are answered.
//! - Every read takes the owner's id: another person's mail answers 404.

use std::time::Duration;

use base64::Engine as _;
use mail_parser::{MessageParser, PartType};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use super::imap::{PART_RESPONSE_MAX, ReadOnlySession};
use super::{ErrorCode, MailConfig};
use crate::db::mailboxes::{self as db, MailSource};
use crate::error::AppError;
use crate::services::outbound_http::{self, FetchLimits};

/// Largest attachment served, transfer-encoded (about 30 MB decoded).
const ATTACHMENT_MAX: u32 = 40 * 1024 * 1024;
/// Largest embedded image, and all of one mail's embedded images.
const INLINE_IMAGE_MAX: u32 = 5 * 1024 * 1024;
const INLINE_TOTAL_MAX: usize = 15 * 1024 * 1024;
const INLINE_IMAGES_MAX: usize = 40;
/// One remote image.
const REMOTE_IMAGE_MAX: usize = 5 * 1024 * 1024;
const REMOTE_IMAGE_TIMEOUT: Duration = Duration::from_secs(15);

fn not_found() -> AppError {
    AppError::NotFound("Mail not found".into())
}

/// The raster image type of these bytes, from their first bytes (never
/// from what the sender declared). SVG and anything else are refused.
pub(crate) fn sniff_image(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("image/webp"),
        [b'B', b'M', ..] => Some("image/bmp"),
        _ => None,
    }
}

/// The types an attachment may be opened as (preview); anything else is
/// served as bytes to save. HTML, SVG and XML never open: under the
/// application's origin they could run code.
pub(crate) fn previewable(mime: &str) -> Option<&'static str> {
    match mime {
        "application/pdf" => Some("application/pdf"),
        "image/png" => Some("image/png"),
        "image/jpeg" | "image/jpg" | "image/pjpeg" => Some("image/jpeg"),
        "image/gif" => Some("image/gif"),
        "image/webp" => Some("image/webp"),
        _ => None,
    }
}

/// One entry of `mails.attachments`.
#[derive(Debug, Clone)]
pub(crate) struct StoredPart {
    pub name: Option<String>,
    pub mime: Option<String>,
    pub path: Vec<u32>,
    pub encoding: String,
    pub cid: Option<String>,
    pub inline: bool,
}

pub(crate) fn stored_parts(v: &Value) -> Vec<StoredPart> {
    v.as_array()
        .map(|list| {
            list.iter()
                .map(|a| StoredPart {
                    name: a.get("name").and_then(Value::as_str).map(str::to_string),
                    mime: a.get("mime").and_then(Value::as_str).map(str::to_string),
                    path: a
                        .get("part")
                        .and_then(Value::as_str)
                        .map(|p| p.split('.').filter_map(|n| n.parse().ok()).collect())
                        .unwrap_or_default(),
                    encoding: a
                        .get("enc")
                        .and_then(Value::as_str)
                        .unwrap_or("7bit")
                        .to_string(),
                    cid: a.get("cid").and_then(Value::as_str).map(str::to_string),
                    inline: a.get("inline").and_then(Value::as_bool).unwrap_or(false),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Transfer-decode one part's bytes (base64, quoted-printable…).
fn decode(encoding: &str, bytes: &[u8]) -> Vec<u8> {
    let encoding = if encoding
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        encoding
    } else {
        "binary"
    };
    let mut entity = format!(
        "Content-Type: application/octet-stream\r\nContent-Transfer-Encoding: {encoding}\r\n\r\n"
    )
    .into_bytes();
    entity.extend_from_slice(bytes);
    MessageParser::default()
        .parse(&entity)
        .and_then(|m| match m.parts.first().map(|p| &p.body) {
            Some(PartType::Binary(b) | PartType::InlineBinary(b)) => Some(b.to_vec()),
            Some(PartType::Text(t) | PartType::Html(t)) => Some(t.as_bytes().to_vec()),
            _ => None,
        })
        .unwrap_or_default()
}

/// The mail's folder, opened read-only, after checking it still numbers
/// its messages as when the mail was copied.
async fn open_folder(
    pool: &PgPool,
    cfg: &MailConfig,
    src: &MailSource,
) -> Result<ReadOnlySession, AppError> {
    let target = db::sync_target(pool, src.mailbox_id)
        .await?
        .ok_or_else(not_found)?;
    let remote = src
        .remote_name
        .as_deref()
        .ok_or_else(|| ErrorCode::Gone.refusal())?;
    let sealing = cfg
        .sealing
        .as_ref()
        .ok_or_else(|| ErrorCode::Other.refusal())?;
    let password = sealing
        .open(src.mailbox_id.as_bytes(), &target.password_sealed)
        .ok_or_else(|| ErrorCode::Other.refusal())?;
    let port = u16::try_from(target.port).map_err(|_| ErrorCode::InvalidAddress.refusal())?;
    let mut session = ReadOnlySession::open(
        &target.host,
        port,
        &target.username,
        &password,
        cfg,
        PART_RESPONSE_MAX,
    )
    .await
    .map_err(ErrorCode::refusal)?;
    drop(password);
    match session.examine(remote).await {
        Ok(validity) if i64::from(validity) == src.uidvalidity => Ok(session),
        Ok(_) => {
            session.logout().await;
            Err(ErrorCode::Gone.refusal())
        }
        Err(e) => {
            session.logout().await;
            Err(e.refusal())
        }
    }
}

fn uid_of(src: &MailSource) -> Result<u32, AppError> {
    u32::try_from(src.uid).map_err(|_| ErrorCode::Gone.refusal())
}

#[derive(Debug, Clone, Serialize)]
pub struct InlineImage {
    pub cid: String,
    pub mime: &'static str,
    /// Base64.
    pub data: String,
}

/// The images the mail's layout embeds, read in one login. An image that
/// cannot be read or is no raster image is left out (the layout shows
/// its place empty).
pub async fn inline_images(
    pool: &PgPool,
    cfg: &MailConfig,
    user_id: Uuid,
    id: Uuid,
) -> Result<Vec<InlineImage>, AppError> {
    let src = db::mail_source(pool, user_id, id)
        .await?
        .ok_or_else(not_found)?;
    let wanted: Vec<StoredPart> = stored_parts(&src.attachments)
        .into_iter()
        .filter(|p| p.inline && p.cid.is_some() && !p.path.is_empty())
        .take(INLINE_IMAGES_MAX)
        .collect();
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    let uid = uid_of(&src)?;
    let mut session = open_folder(pool, cfg, &src).await?;
    let mut out = Vec::new();
    let mut total = 0usize;
    for part in wanted {
        let bytes = match session.fetch_part(uid, &part.path, INLINE_IMAGE_MAX).await {
            Ok(Some(b)) if b.len() < INLINE_IMAGE_MAX as usize => b,
            Ok(_) => continue,
            Err(e) => {
                session.logout().await;
                return Err(e.refusal());
            }
        };
        let data = decode(&part.encoding, &bytes);
        let Some(mime) = sniff_image(&data) else {
            continue;
        };
        total += data.len();
        if total > INLINE_TOTAL_MAX {
            break;
        }
        out.push(InlineImage {
            cid: part.cid.unwrap_or_default(),
            mime,
            data: base64::engine::general_purpose::STANDARD.encode(&data),
        });
    }
    session.logout().await;
    Ok(out)
}

/// An attachment as served: its name, the type it may be opened as
/// (`None`: to save only) and its bytes.
pub struct Download {
    pub name: Option<String>,
    pub preview: Option<&'static str>,
    pub bytes: Vec<u8>,
}

/// One attachment, by its place in the mail's list, read from the
/// mailbox now.
pub async fn attachment(
    pool: &PgPool,
    cfg: &MailConfig,
    user_id: Uuid,
    id: Uuid,
    index: usize,
) -> Result<Download, AppError> {
    let src = db::mail_source(pool, user_id, id)
        .await?
        .ok_or_else(not_found)?;
    let part = stored_parts(&src.attachments)
        .into_iter()
        .nth(index)
        .filter(|p| !p.path.is_empty())
        .ok_or_else(not_found)?;
    let uid = uid_of(&src)?;
    let mut session = open_folder(pool, cfg, &src).await?;
    let fetched = session.fetch_part(uid, &part.path, ATTACHMENT_MAX).await;
    session.logout().await;
    let bytes = match fetched {
        Ok(Some(b)) if b.len() < ATTACHMENT_MAX as usize => b,
        Ok(Some(_)) => return Err(ErrorCode::TooLarge.refusal()),
        Ok(None) => return Err(ErrorCode::Gone.refusal()),
        Err(e) => return Err(e.refusal()),
    };
    let bytes = decode(&part.encoding, &bytes);
    let preview = part
        .mime
        .as_deref()
        .and_then(previewable)
        .filter(|declared| {
            // An image must also look like one.
            !declared.starts_with("image/") || sniff_image(&bytes).is_some()
        });
    Ok(Download {
        name: part.name,
        preview,
        bytes,
    })
}

/// capture/send-mails — attachments of a mail, by their place, read in
/// one login: what a forward carries. A part that cannot be read stops
/// the send (`Gone`): a forward never leaves without what it announced.
pub(crate) async fn read_parts(
    pool: &PgPool,
    cfg: &MailConfig,
    user_id: Uuid,
    id: Uuid,
    indices: &[usize],
) -> Result<Vec<(Option<String>, Option<String>, Vec<u8>)>, ErrorCode> {
    let src = db::mail_source(pool, user_id, id)
        .await
        .map_err(|_| ErrorCode::Other)?
        .ok_or(ErrorCode::Gone)?;
    let stored = stored_parts(&src.attachments);
    let wanted: Vec<StoredPart> = indices
        .iter()
        .map(|i| {
            stored
                .get(*i)
                .cloned()
                .filter(|p| !p.path.is_empty())
                .ok_or(ErrorCode::Gone)
        })
        .collect::<Result<_, _>>()?;
    let uid = u32::try_from(src.uid).map_err(|_| ErrorCode::Gone)?;
    let mut session = open_folder(pool, cfg, &src)
        .await
        .map_err(|e| code_of(&e))?;
    let mut out = Vec::new();
    for part in wanted {
        match session.fetch_part(uid, &part.path, ATTACHMENT_MAX).await {
            Ok(Some(b)) if b.len() < ATTACHMENT_MAX as usize => {
                out.push((part.name, part.mime, decode(&part.encoding, &b)));
            }
            Ok(Some(_)) => {
                session.logout().await;
                return Err(ErrorCode::TooLarge);
            }
            Ok(None) => {
                session.logout().await;
                return Err(ErrorCode::Gone);
            }
            Err(e) => {
                session.logout().await;
                return Err(e);
            }
        }
    }
    session.logout().await;
    Ok(out)
}

/// The mail error code a refusal carries, else `Other`.
fn code_of(e: &AppError) -> ErrorCode {
    match e {
        AppError::Refused(r) => r
            .params
            .get("error")
            .and_then(Value::as_str)
            .map(ErrorCode::from_wire)
            .unwrap_or(ErrorCode::Other),
        AppError::NotFound(_) => ErrorCode::Gone,
        _ => ErrorCode::Other,
    }
}

/// A remote image of the mail, by its number, fetched by the server.
pub async fn remote_image(
    pool: &PgPool,
    cfg: &MailConfig,
    user_id: Uuid,
    id: Uuid,
    n: usize,
) -> Result<(&'static str, Vec<u8>), AppError> {
    let src = db::mail_source(pool, user_id, id)
        .await?
        .ok_or_else(not_found)?;
    let address = src
        .remote_images
        .as_array()
        .and_then(|list| list.get(n))
        .and_then(Value::as_str)
        .ok_or_else(not_found)?;
    let url = url::Url::parse(address).map_err(|_| not_found())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(not_found());
    }
    let limits = FetchLimits {
        allow_private: cfg.allow_private,
        max_bytes: REMOTE_IMAGE_MAX,
        timeout: REMOTE_IMAGE_TIMEOUT,
        max_redirects: 3,
        user_agent: "Devotion",
    };
    let bytes = outbound_http::fetch_public(&url, &limits)
        .await
        .map_err(|_| not_found())?;
    let mime = sniff_image(&bytes).ok_or_else(not_found)?;
    Ok((mime, bytes))
}

/// Show (or stop showing) the remote images of this mail's sender
/// without asking.
pub async fn set_sender_images(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
    allowed: bool,
) -> Result<bool, AppError> {
    let src = db::mail_source(pool, user_id, id)
        .await?
        .ok_or_else(not_found)?;
    let address = src
        .from_address
        .as_deref()
        .map(str::to_lowercase)
        .ok_or_else(|| AppError::ValidationError("This mail has no sender address".into()))?;
    db::set_images_allowed(pool, user_id, &address, allowed).await?;
    Ok(allowed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_raster_images_are_answered() {
        assert_eq!(sniff_image(b"\x89PNG\r\n\x1a\n...."), Some("image/png"));
        assert_eq!(sniff_image(b"\xFF\xD8\xFF\xE0...."), Some("image/jpeg"));
        assert_eq!(sniff_image(b"GIF89a.."), Some("image/gif"));
        assert_eq!(sniff_image(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(sniff_image(b"<svg onload=alert(1)>"), None);
        assert_eq!(sniff_image(b"<html>"), None);
        assert_eq!(sniff_image(b""), None);
    }

    #[test]
    fn only_pdf_and_raster_images_open_in_place() {
        assert_eq!(previewable("application/pdf"), Some("application/pdf"));
        assert_eq!(previewable("image/jpg"), Some("image/jpeg"));
        for mime in [
            "text/html",
            "image/svg+xml",
            "application/xml",
            "text/plain",
            "application/zip",
        ] {
            assert_eq!(previewable(mime), None, "{mime}");
        }
    }

    #[test]
    fn a_part_is_transfer_decoded() {
        assert_eq!(decode("base64", b"aGVsbG8=\r\n"), b"hello");
        assert_eq!(decode("quoted-printable", b"caf=C3=A9"), "café".as_bytes());
        assert_eq!(decode("7bit", b"plain"), b"plain");
    }
}
