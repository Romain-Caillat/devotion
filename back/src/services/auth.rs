//! Story 4.1 — sessions and caller identities.
//!
//! - `users` + `sessions` schema (migration 007) is the canonical
//!   identity store for the User variant of `CallerIdentity`. Devices
//!   (Story 4.5) and guests (Story 4.4) populate the other two
//!   variants in their respective stories.
//! - There are no sign-in passwords (access/sign-in-without-password):
//!   a session is issued by a passkey sign-in, an approved new-device
//!   request, the first-run setup or a recovery link.
//! - Tokens are hashed server-side with HMAC-SHA256 using a separate
//!   secret (`DEVOTION_TOKEN_HMAC_KEY`) so a DB dump does not yield
//!   usable raw tokens.
//! - **Single-use refresh-token rotation** under transaction defends
//!   against refresh-token theft, with a short grace window for a token
//!   rotated a moment ago (`REFRESH_REUSE_GRACE_SECONDS`).

use std::sync::OnceLock;

use base64::Engine;
use chrono::{DateTime, Duration, Utc};
use hmac::{Hmac, Mac};
use rand::RngCore;
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::config::Config;
use crate::error::AppError;

const ACCESS_TOKEN_TTL_MINUTES: i64 = 15;
const REFRESH_TOKEN_TTL_DAYS: i64 = 90;

/// How long a refresh token that was just rotated still renews the
/// sign-in it belonged to. Two tabs of one browser share the refresh
/// cookie and may send it at the same instant; a response carrying the
/// new cookie may be lost when the server goes down right after
/// committing. Both then present the rotated token a moment later, and
/// neither is theft. Past this window the rotated token coming back is
/// treated as a replay: the sign-in is ended.
pub const REFRESH_REUSE_GRACE_SECONDS: i64 = 60;

pub(crate) fn email_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^[a-zA-Z0-9.+_-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}$").expect("regex compiles")
    })
}

/// Architecture spec § "CallerIdentity (unified for all access paths)".
/// `User` — a signed-in user, possibly on a paired trusted device
/// (`device_id` set). `Guest` — a share link (Story 4.4). `Device` — a
/// restricted device such as a wall display (access/register-devices):
/// its `subject_id` is the device id, never a user id, and its scope is
/// carried in `scoped_blocks` / `allowed_databases` (see
/// `device_service::identity_for_device_token`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum SubjectType {
    User,
    Device,
    Guest,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum DeviceLevel {
    Trusted,
    Restricted,
    Guest,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallerIdentity {
    pub subject_id: Uuid,
    pub subject_type: SubjectType,
    pub device_id: Option<Uuid>,
    pub device_level: DeviceLevel,
    pub allowed_databases: Option<Vec<Uuid>>,
    pub allowed_dashboards: Option<Vec<Uuid>>,
    pub allowed_actions: Option<Vec<String>>,
    pub scoped_blocks: Option<Vec<Uuid>>,
    pub expires_at: Option<DateTime<Utc>>,
    /// intelligence/share-with-agents — set when an agent acts for the
    /// user (`/api/mcp`): its Zanzibar subject. Every check then needs
    /// both the user's relation and this subject's, so the agent sees
    /// only what the person shared with it (`permission_service`).
    #[serde(default)]
    pub agent: Option<Uuid>,
}

/// Auth state held in `axum::Extension` for the middleware + handlers.
/// `hmac_key` is resolved at boot from `DEVOTION_TOKEN_HMAC_KEY` (or a
/// per-process random key with a warning).
#[derive(Clone)]
pub struct AuthState {
    pub pool: PgPool,
    pub hmac_key: Vec<u8>,
}

#[derive(Debug, Serialize)]
pub struct UserPublic {
    pub id: Uuid,
    pub email: String,
    /// The name the household knows the person by; `None` for the
    /// original owner, created before names existed.
    pub name: Option<String>,
    /// polish-errors-lang — the interface language the person chose
    /// (`fr` / `en`), applied at sign-in on any device; `None` until
    /// they choose.
    pub language: Option<String>,
}

/// Who a freshly issued session belongs to, as the sign-in responses
/// show it. `None` when no such user exists.
pub async fn user_public(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
) -> Result<Option<UserPublic>, AppError> {
    let row: Option<(String, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT email, name, language FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(conn)
            .await
            .map_err(|e| AppError::internal("user lookup", e))?;
    Ok(row.map(|(email, name, language)| UserPublic {
        id: user_id,
        email,
        name,
        language,
    }))
}

/// Interface languages a person can choose (mirrors the interface's).
pub const LANGUAGES: [&str; 2] = ["fr", "en"];

/// polish-errors-lang — store the interface language of `user_id`.
pub async fn set_language(pool: &PgPool, user_id: Uuid, language: &str) -> Result<(), AppError> {
    if !LANGUAGES.contains(&language) {
        return Err(
            AppError::refused("VALIDATION_ERROR_LANGUAGE", "Unsupported language")
                .with("language", language),
        );
    }
    sqlx::query("UPDATE users SET language = $2, updated_at = now() WHERE id = $1")
        .bind(user_id)
        .bind(language)
        .execute(pool)
        .await
        .map_err(|e| AppError::internal("set user language", e))?;
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct LoginOutput {
    pub user: UserPublic,
    pub access_token: String,
    pub refresh_token: String,
    pub access_expires_at: DateTime<Utc>,
    pub refresh_expires_at: DateTime<Utc>,
}

// ---------------- HMAC helpers ----------------

type HmacSha256 = Hmac<Sha256>;

// `pub(crate)` so Story 4.4's `share_token_service` can reuse the
// exact session-token hashing posture (HMAC-SHA256 with the shared
// `DEVOTION_TOKEN_HMAC_KEY`) — a DB dump never yields a usable raw
// token, whether session or share.
pub(crate) fn hmac_token(key: &[u8], token: &str) -> String {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(token.as_bytes());
    let result = mac.finalize().into_bytes();
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(result)
}

// `pub(crate)` so `share_token_service::mint` reuses the same CSPRNG
// token shape (32 bytes → 43-char URL-safe base64; NFR11 keyspace).
pub(crate) fn random_token() -> String {
    // 32 bytes of CSPRNG → 43-char URL-safe base64 (no pad).
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// Resolve the HMAC key from the optional config var. If the var is
/// absent, generate a per-process random 32-byte key and log a warn
/// (dev convenience; prod must set the env var). The same key is
/// re-used for the lifetime of the process.
pub fn resolve_hmac_key(config: &Config) -> Vec<u8> {
    match configured_hmac_key(config) {
        Ok(key) => return key,
        Err(reason) => tracing::warn!(
            "{reason} — generating a per-process random key. Sessions WILL invalidate on restart. Set the env var for production."
        ),
    }
    let mut key = vec![0u8; 32];
    rand::thread_rng().fill_bytes(&mut key);
    key
}

/// The configured HMAC key, or why there is none usable. Commands that
/// run beside the server (`devotion-server recover`) must hash with the
/// server's key, so they use this and refuse rather than fall back.
pub fn configured_hmac_key(config: &Config) -> Result<Vec<u8>, String> {
    let b64 = config
        .token_hmac_key
        .as_deref()
        .ok_or_else(|| "DEVOTION_TOKEN_HMAC_KEY is not set".to_string())?;
    match base64::engine::general_purpose::STANDARD.decode(b64) {
        Ok(bytes) if bytes.len() >= 32 => Ok(bytes),
        Ok(_) => Err("DEVOTION_TOKEN_HMAC_KEY has fewer than 32 bytes".to_string()),
        Err(e) => Err(format!("DEVOTION_TOKEN_HMAC_KEY is not valid base64 ({e})")),
    }
}

// ---------------- Sessions: issue / refresh / logout ----------------

/// `device_id` tags the session as belonging to a paired trusted device
/// (access/register-devices): revoking the device ends it, and refresh
/// rotation carries the tag forward.
pub(crate) async fn issue_session(
    tx: &mut Transaction<'_, Postgres>,
    hmac_key: &[u8],
    user_id: Uuid,
    device_id: Option<Uuid>,
) -> Result<(String, String, DateTime<Utc>, DateTime<Utc>), AppError> {
    let access_token = random_token();
    let refresh_token = random_token();
    let access_hash = hmac_token(hmac_key, &access_token);
    let refresh_hash = hmac_token(hmac_key, &refresh_token);
    let access_expires_at = Utc::now() + Duration::minutes(ACCESS_TOKEN_TTL_MINUTES);
    let refresh_expires_at = Utc::now() + Duration::days(REFRESH_TOKEN_TTL_DAYS);
    sqlx::query(
        "INSERT INTO sessions (user_id, refresh_token_hash, access_token_hash, refresh_expires_at, access_expires_at, device_id)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(user_id)
    .bind(&refresh_hash)
    .bind(&access_hash)
    .bind(refresh_expires_at)
    .bind(access_expires_at)
    .bind(device_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| AppError::InternalError(format!("insert session: {e}")))?;
    Ok((
        access_token,
        refresh_token,
        access_expires_at,
        refresh_expires_at,
    ))
}

/// Open a session for `user_id` (optionally tagged with a trusted
/// device) in its own transaction. For callers that already proved who
/// the user is: server-side tooling and the test harness. No route
/// reaches it with a caller-chosen id.
#[allow(dead_code)] // the binary has no caller; the integration tests do
pub async fn open_session(
    pool: &PgPool,
    hmac_key: &[u8],
    user_id: Uuid,
    device_id: Option<Uuid>,
) -> Result<LoginOutput, AppError> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin tx", e))?;
    let user = user_public(&mut tx, user_id)
        .await?
        .ok_or_else(|| AppError::NotFound("No such user".into()))?;
    let (access_token, refresh_token, access_expires_at, refresh_expires_at) =
        issue_session(&mut tx, hmac_key, user_id, device_id).await?;
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit tx", e))?;
    Ok(LoginOutput {
        user,
        access_token,
        refresh_token,
        access_expires_at,
        refresh_expires_at,
    })
}

pub async fn refresh(
    pool: &PgPool,
    hmac_key: &[u8],
    refresh_token: &str,
) -> Result<LoginOutput, AppError> {
    let refresh_hash = hmac_token(hmac_key, refresh_token);

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::InternalError(format!("begin tx: {e}")))?;

    // Lock the row to prevent two concurrent refreshes from both
    // succeeding (single-use rotation invariant).
    let row: Option<(
        Uuid,
        Uuid,
        DateTime<Utc>,
        Option<DateTime<Utc>>,
        Option<Uuid>,
    )> = sqlx::query_as(
        "SELECT id, user_id, refresh_expires_at, revoked_at, device_id
         FROM sessions
         WHERE refresh_token_hash = $1
         FOR UPDATE",
    )
    .bind(&refresh_hash)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| AppError::InternalError(format!("session lookup: {e}")))?;

    let invalid = || AppError::ValidationError("Invalid or expired refresh token.".to_string());
    let Some((presented_id, user_id, refresh_expires_at, revoked_at, device_id)) = row else {
        return Err(invalid());
    };
    if refresh_expires_at <= Utc::now() {
        return Err(invalid());
    }

    // A rotated token renews the sign-in's current row (the live end of
    // its chain) inside the grace window; after it, it ends the sign-in.
    // A row revoked by a sign-out or a revoked device has no live
    // successor: no grace, no resurrection.
    let session_id = match revoked_at {
        None => presented_id,
        Some(revoked_at) => {
            let Some(head) = lock_live_head(&mut tx, presented_id).await? else {
                return Err(invalid());
            };
            if Utc::now() - revoked_at > Duration::seconds(REFRESH_REUSE_GRACE_SECONDS) {
                sqlx::query("UPDATE sessions SET revoked_at = now() WHERE id = $1")
                    .bind(head)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| AppError::internal("revoke replayed sign-in", e))?;
                tx.commit()
                    .await
                    .map_err(|e| AppError::internal("commit tx", e))?;
                tracing::warn!(%user_id, "rotated refresh token replayed after the grace window; sign-in ended");
                return Err(invalid());
            }
            head
        }
    };

    // Mark old session revoked.
    sqlx::query("UPDATE sessions SET revoked_at = now() WHERE id = $1")
        .bind(session_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::InternalError(format!("revoke old session: {e}")))?;

    // Issue new session under the same transaction.
    let (access_token, new_refresh_token, access_expires_at, refresh_expires_at_new) =
        issue_session(&mut tx, hmac_key, user_id, device_id).await?;

    // access/register-devices — a trusted device's "last activity" is
    // its last refresh (every ~10 minutes while the app is open).
    if let Some(device_id) = device_id {
        sqlx::query("UPDATE devices SET last_seen_at = now() WHERE id = $1")
            .bind(device_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| AppError::InternalError(format!("touch device: {e}")))?;
    }

    // Resolve who the session belongs to, for the response.
    let user = user_public(&mut tx, user_id)
        .await?
        .ok_or_else(|| AppError::InternalError("user lookup: no such user".into()))?;

    tx.commit()
        .await
        .map_err(|e| AppError::InternalError(format!("commit tx: {e}")))?;

    Ok(LoginOutput {
        user,
        access_token,
        refresh_token: new_refresh_token,
        access_expires_at,
        refresh_expires_at: refresh_expires_at_new,
    })
}

/// The live row at the end of the rotation chain that starts at
/// `session_id`, locked for update. Each refresh revokes its row and
/// inserts the successor in one transaction, so a successor's
/// `created_at` equals its predecessor's `revoked_at` (the chain
/// `AccessSession::is_live` follows). `None` when the chain has no live
/// row (signed out, device revoked, expired). Retries when a concurrent
/// refresh rotates the head between the lookup and the lock.
async fn lock_live_head(
    tx: &mut Transaction<'_, Postgres>,
    session_id: Uuid,
) -> Result<Option<Uuid>, AppError> {
    for _ in 0..5 {
        let head: Option<Uuid> = sqlx::query_scalar(
            "WITH RECURSIVE chain AS (
                 SELECT id, user_id, device_id, revoked_at, refresh_expires_at, 0 AS depth
                 FROM sessions WHERE id = $1
                 UNION ALL
                 SELECT s.id, s.user_id, s.device_id, s.revoked_at, s.refresh_expires_at, c.depth + 1
                 FROM chain c
                 JOIN sessions s
                   ON s.user_id = c.user_id
                  AND s.device_id IS NOT DISTINCT FROM c.device_id
                  AND s.created_at = c.revoked_at
                 WHERE c.depth < 100000
             )
             SELECT id FROM chain
             WHERE revoked_at IS NULL AND refresh_expires_at > now()
             ORDER BY depth DESC LIMIT 1",
        )
        .bind(session_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|e| AppError::internal("session chain lookup", e))?;
        let Some(head) = head else { return Ok(None) };
        let locked: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM sessions WHERE id = $1 AND revoked_at IS NULL FOR UPDATE",
        )
        .bind(head)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|e| AppError::internal("session lock", e))?;
        if locked.is_some() {
            return Ok(locked);
        }
    }
    Ok(None)
}

pub async fn logout(pool: &PgPool, hmac_key: &[u8], access_token: &str) -> Result<(), AppError> {
    let access_hash = hmac_token(hmac_key, access_token);
    sqlx::query(
        "UPDATE sessions SET revoked_at = now()
         WHERE access_token_hash = $1 AND revoked_at IS NULL",
    )
    .bind(&access_hash)
    .execute(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("revoke session: {e}")))?;
    // Idempotent — no error if no row matched.
    Ok(())
}

/// The sign-in an access token belongs to, remembered by a long-lived
/// connection (a live-editing socket) so it can check later that the
/// sign-in still stands: HTTP requests are checked one by one, a socket
/// only at its handshake. Holds the token's HMAC, never the token.
///
/// A sign-in is a chain of session rows: each refresh revokes its row
/// and inserts the next one in the same transaction, so the successor
/// was created at the very instant (`now()`, the transaction's time) its
/// predecessor was revoked. Following that chain, a token renewal — by
/// this tab or another one sharing the refresh cookie — keeps the
/// connection, while a sign-out or a revoked device (a row revoked with
/// no successor) or an expired refresh token ends it.
#[derive(Clone, Debug)]
pub struct AccessSession {
    hash: String,
}

impl AccessSession {
    pub fn of(hmac_key: &[u8], access_token: &str) -> Self {
        Self {
            hash: hmac_token(hmac_key, access_token),
        }
    }

    /// False once the sign-in is over (see the type doc).
    pub async fn is_live(&self, pool: &PgPool) -> Result<bool, AppError> {
        let live: Option<bool> = sqlx::query_scalar(
            "WITH RECURSIVE chain AS (
                 SELECT user_id, device_id, revoked_at, refresh_expires_at, 0 AS depth
                 FROM sessions WHERE access_token_hash = $1
                 UNION ALL
                 SELECT s.user_id, s.device_id, s.revoked_at, s.refresh_expires_at, c.depth + 1
                 FROM chain c
                 JOIN sessions s
                   ON s.user_id = c.user_id
                  AND s.device_id IS NOT DISTINCT FROM c.device_id
                  AND s.created_at = c.revoked_at
                 WHERE c.depth < 100000
             )
             SELECT bool_or(revoked_at IS NULL AND refresh_expires_at > now()) FROM chain",
        )
        .bind(&self.hash)
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::internal("session lookup", e))?;
        Ok(live.unwrap_or(false))
    }
}

/// Look up the user behind an access token. Returns `Ok(None)` if
/// the token is missing/invalid; the caller decides whether that's a
/// hard 401 (presented-but-bad token) or a soft pass (no token at
/// all). Used by the middleware.
pub async fn caller_identity_for_access_token(
    pool: &PgPool,
    hmac_key: &[u8],
    access_token: &str,
) -> Result<Option<CallerIdentity>, AppError> {
    let access_hash = hmac_token(hmac_key, access_token);
    let row: Option<(Uuid, DateTime<Utc>, Option<DateTime<Utc>>, Option<Uuid>)> = sqlx::query_as(
        "SELECT user_id, access_expires_at, revoked_at, device_id
         FROM sessions
         WHERE access_token_hash = $1",
    )
    .bind(&access_hash)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("session lookup: {e}")))?;

    let Some((user_id, access_expires_at, revoked_at, device_id)) = row else {
        return Ok(None);
    };
    if revoked_at.is_some() || access_expires_at <= Utc::now() {
        return Ok(None);
    }

    Ok(Some(CallerIdentity {
        subject_id: user_id,
        subject_type: SubjectType::User,
        // A trusted device's session (access/register-devices): the
        // device acts as its owner.
        device_id,
        device_level: DeviceLevel::Trusted,
        allowed_databases: None,
        allowed_dashboards: None,
        allowed_actions: None,
        scoped_blocks: None,
        expires_at: Some(access_expires_at),
        agent: None,
    }))
}

/// Story 4.4 — synthesise a `Guest` `CallerIdentity` from a raw share
/// token. Delegates validation to `share_token_service::validate`
/// (HMAC hash lookup + expiry/revocation check + best-effort
/// `last_used_at` touch). Returns `Ok(None)` when the token is
/// missing / expired / revoked; the middleware turns that into a hard
/// 401. The token id is the guest's pseudo-identity (`subject_id`) —
/// stable per-link, never a `users(id)` row.
pub async fn caller_identity_for_share_token(
    pool: &PgPool,
    hmac_key: &[u8],
    raw_token: &str,
) -> Result<Option<CallerIdentity>, AppError> {
    let Some(ctx) =
        crate::services::share_token_service::validate(pool, hmac_key, raw_token).await?
    else {
        return Ok(None);
    };
    Ok(Some(CallerIdentity {
        subject_id: ctx.share_token_id,
        subject_type: SubjectType::Guest,
        device_id: None,
        device_level: DeviceLevel::Guest,
        allowed_databases: None,
        allowed_dashboards: None,
        // Read-only is enforced by the gate (Guest → Viewer ceiling),
        // not by an action allowlist in v1.
        allowed_actions: None,
        scoped_blocks: Some(ctx.scoped_blocks),
        expires_at: Some(ctx.expires_at),
        agent: None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(key: Option<&str>) -> Config {
        Config {
            database_url: String::new(),
            port: 0,
            allowed_origins: Vec::new(),
            token_hmac_key: key.map(String::from),
            frontend_origin: None,
            webauthn_origins: Vec::new(),
            webauthn_rp_id: None,
            mcp_allowed_hosts: Vec::new(),
        }
    }

    /// `devotion-server recover` must never fall back to a random key:
    /// the server would not recognise the link it prints.
    #[test]
    fn only_a_usable_configured_key_is_accepted() {
        assert!(configured_hmac_key(&config(None)).is_err());
        assert!(configured_hmac_key(&config(Some("not base64 !"))).is_err());
        let short = base64::engine::general_purpose::STANDARD.encode([1u8; 16]);
        assert!(configured_hmac_key(&config(Some(&short))).is_err());
        let good = base64::engine::general_purpose::STANDARD.encode([7u8; 32]);
        assert_eq!(
            configured_hmac_key(&config(Some(&good))).unwrap(),
            vec![7u8; 32]
        );
        // The server itself keeps the same key as the command.
        assert_eq!(resolve_hmac_key(&config(Some(&good))), vec![7u8; 32]);
    }
}
