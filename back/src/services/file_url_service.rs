//! access/sign-file-urls — short-lived signed addresses for uploads.
//!
//! An uploaded file is served only at `/api/files/{id}?exp=…&sig=…`,
//! where `sig` is an HMAC (server key, `DEVOTION_TOKEN_HMAC_KEY`) over
//! the file id and the expiry. `<img>` / `<video>` tags send no
//! `Authorization` header, so the signature *is* the credential; it is
//! only handed out to a caller who can read a block that references the
//! file (or to the uploader, in the upload response).
//!
//! Stored content keeps the canonical, unsigned `/api/files/{id}`: a
//! signed address expires, so it must never be persisted.

use std::collections::BTreeMap;

use base64::Engine;
use hmac::{Hmac, Mac};
use serde::Serialize;
use serde_json::Value;
use sha2::Sha256;
use sqlx::PgPool;
use uuid::Uuid;

use crate::db;
use crate::error::AppError;
use crate::services::export_markdown::file_id_from_url;

/// How long a signed address stays valid.
pub const SIGNED_URL_TTL_SECS: i64 = 15 * 60;

/// Domain separation: the server key also hashes session and share
/// tokens, so a file signature must never be mistaken for either.
const DOMAIN: &str = "devotion-file-url:v1";

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignedUrls {
    /// File id → signed address (path + query, relative to the origin).
    pub urls: BTreeMap<Uuid, String>,
    pub expires_at: chrono::DateTime<chrono::Utc>,
}

fn mac(key: &[u8], file_id: Uuid, exp: i64) -> HmacSha256 {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(format!("{DOMAIN}:{file_id}:{exp}").as_bytes());
    mac
}

/// Signature for `file_id` valid until the unix time `exp`.
pub fn sign(key: &[u8], file_id: Uuid, exp: i64) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(mac(key, file_id, exp).finalize().into_bytes())
}

/// The signed address of `file_id`, valid until `exp`.
pub fn signed_url(key: &[u8], file_id: Uuid, exp: i64) -> String {
    format!(
        "/api/files/{file_id}?exp={exp}&sig={}",
        sign(key, file_id, exp)
    )
}

/// Expiry for an address signed now.
pub fn expiry_from_now() -> i64 {
    chrono::Utc::now().timestamp() + SIGNED_URL_TTL_SECS
}

/// True when `sig` was made by this server for `file_id` and `exp` is
/// still in the future. Constant-time comparison.
pub fn verify(key: &[u8], file_id: Uuid, exp: i64, sig: &str, now: i64) -> bool {
    if exp <= now {
        return false;
    }
    let Ok(raw) = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(sig) else {
        return false;
    };
    mac(key, file_id, exp).verify_slice(&raw).is_ok()
}

/// Pull `exp` and `sig` out of a raw query string. Both values are
/// URL-safe as issued (digits, base64url), so no percent-decoding.
pub fn parse_query(query: Option<&str>) -> Option<(i64, String)> {
    let mut exp = None;
    let mut sig = None;
    for pair in query?.split('&') {
        if let Some(v) = pair.strip_prefix("exp=") {
            exp = v.parse::<i64>().ok();
        } else if let Some(v) = pair.strip_prefix("sig=") {
            sig = Some(v.to_string());
        }
    }
    Some((exp?, sig?))
}

/// True for a request to `/api/files/{id}` whose signature is valid.
/// Used by the auth middleware: such a request needs no identity.
pub fn is_validly_signed(key: &[u8], path: &str, query: Option<&str>) -> bool {
    let Some(id) = path
        .strip_prefix("/api/files/")
        .and_then(|s| Uuid::parse_str(s).ok())
    else {
        return false;
    };
    let Some((exp, sig)) = parse_query(query) else {
        return false;
    };
    verify(key, id, exp, &sig, chrono::Utc::now().timestamp())
}

/// Every upload a block's properties point at (page body, cover, any
/// string value), in first-seen order.
pub fn referenced_files(properties: &Value) -> Vec<Uuid> {
    fn walk(v: &Value, out: &mut Vec<Uuid>) {
        match v {
            Value::String(s) => {
                if let Some(id) = file_id_from_url(s)
                    && !out.contains(&id)
                {
                    out.push(id);
                }
            }
            Value::Array(items) => items.iter().for_each(|i| walk(i, out)),
            Value::Object(map) => map.values().for_each(|i| walk(i, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(properties, &mut out);
    out
}

/// Signed addresses for every existing upload `block_id` references.
/// The caller's read access on the block is checked by the handler
/// (`Access::read`) before this runs. `with_encrypted = false` (a caller
/// holding no key: restricted device, guest link) leaves out the files
/// encrypted on the client: their bytes are of no use without a key.
pub async fn signed_urls_for_block(
    pool: &PgPool,
    key: &[u8],
    block_id: Uuid,
    with_encrypted: bool,
) -> Result<SignedUrls, AppError> {
    let block = db::blocks::get_block(pool, block_id).await?;
    let referenced = referenced_files(&block.properties);
    let existing = if referenced.is_empty() {
        Vec::new()
    } else {
        db::files::existing_ids(pool, &referenced, with_encrypted).await?
    };
    let exp = expiry_from_now();
    Ok(SignedUrls {
        urls: existing
            .into_iter()
            .map(|id| (id, signed_url(key, id, exp)))
            .collect(),
        expires_at: expires_at(exp),
    })
}

pub fn expires_at(exp: i64) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::from_timestamp(exp, 0).unwrap_or_else(chrono::Utc::now)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &[u8] = b"0123456789abcdef0123456789abcdef";

    #[test]
    fn a_fresh_signature_verifies_and_a_stale_one_does_not() {
        let id = Uuid::new_v4();
        let now = 1_000_000;
        let sig = sign(KEY, id, now + 60);
        assert!(verify(KEY, id, now + 60, &sig, now));
        assert!(!verify(KEY, id, now + 60, &sig, now + 60), "expired at exp");
    }

    #[test]
    fn a_signature_is_bound_to_its_file_expiry_and_key() {
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let sig = sign(KEY, a, 2_000);
        assert!(!verify(KEY, b, 2_000, &sig, 1_000), "other file");
        assert!(!verify(KEY, a, 2_001, &sig, 1_000), "pushed expiry");
        assert!(!verify(
            b"another-key-another-key-another!",
            a,
            2_000,
            &sig,
            1_000
        ));
        assert!(!verify(KEY, a, 2_000, "not base64 !", 1_000));
    }

    #[test]
    fn references_are_found_anywhere_in_the_properties() {
        let (img, cover) = (Uuid::new_v4(), Uuid::new_v4());
        let props = serde_json::json!({
            "title": "Trip",
            "cover": format!("/api/files/{cover}"),
            "content": [{"type": "column_group", "children": [
                {"type": "img", "url": format!("http://host/api/files/{img}?exp=1&sig=x"), "children": []}
            ]}],
        });
        let mut found = referenced_files(&props);
        found.sort();
        let mut want = vec![img, cover];
        want.sort();
        assert_eq!(found, want);
    }
}
