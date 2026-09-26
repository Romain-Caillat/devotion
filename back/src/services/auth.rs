//! Story 4.1 — authentication service.
//!
//! - `users` + `sessions` schema (migration 007) is the canonical
//!   identity store for the User variant of `CallerIdentity`. Devices
//!   (Story 4.5) and guests (Story 4.4) populate the other two
//!   variants in their respective stories.
//! - Passwords are hashed with **argon2id** (RFC 9106 / OWASP 2025
//!   recommendation). Tokens are hashed server-side with HMAC-SHA256
//!   using a separate secret (`DEVOTION_TOKEN_HMAC_KEY`) so a DB dump
//!   does not yield usable raw tokens.
//! - **Single-use refresh-token rotation** under transaction defends
//!   against refresh-token theft.
//! - **Constant-time login**: `argon2id` verify dominates the wall
//!   time of a login attempt; the unknown-email path runs a dummy
//!   verify against a fixed-cost stub hash so it takes the same time
//!   as a wrong-password path on a real user. No user-enumeration
//!   leak via timing.

use std::sync::OnceLock;

use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, PasswordHash as _PasswordHash, Version};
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

/// **Review patch [P2]** — pinned argon2id parameters. The default
/// `Argon2::default()` constants change across argon2 crate versions,
/// which silently breaks two invariants:
///   1. Hashes created on version N are still verifiable on version
///      N+1 (argon2 verify reads parameters from the hash string), but
///      NEW hashes minted on N+1 use the new defaults.
///   2. The dummy stub used by `dummy_verify_for_timing` to keep login
///      constant-time wrt user-not-found drifts away from real-user
///      verify cost — re-introducing the timing oracle.
/// Pinning explicit parameters fixes both. The values are the OWASP
/// 2025-stable middle-of-the-road tier (argon2 0.5 defaults: m=19456
/// KiB, t=2, p=1 — same as the dummy hash below).
const ARGON2_M_COST_KIB: u32 = 19456;
const ARGON2_T_COST: u32 = 2;
const ARGON2_P_COST: u32 = 1;

fn argon2_with_pinned_params() -> Argon2<'static> {
    let params = Params::new(ARGON2_M_COST_KIB, ARGON2_T_COST, ARGON2_P_COST, None)
        .expect("pinned argon2 params are valid");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

/// Wall-clock fixed-cost dummy argon2id hash used to keep login
/// constant-time when the email lookup misses. Encodes the pinned
/// `m=19456,t=2,p=1` cost; if you change the pinned params above,
/// regenerate this stub via:
///   cargo run --example mint_dummy_hash 2>/dev/null
/// or via a one-liner: `argon2_with_pinned_params().hash_password(b"_", &SaltString::generate(...))`.
const DUMMY_PASSWORD_HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$YzBjMGMwYzBjMGMwYzBjMA$qJ/pYjqWqbz6WS4oVnK2eqKQk0G42RsHBELdwOAdvQQ";

/// Minimum reasonable password length. argon2id handles entropy; we
/// only enforce a UI-friendly floor here.
pub(crate) const MIN_PASSWORD_LEN: usize = 8;

/// **Review patch [P3]** — hard cap on the password byte-length sent
/// to the login endpoint. argon2id's input is a memory-cost-bounded
/// hash, but the body size still has to be allocated, parsed, and
/// hashed. A 100 MB password forces several CPU-bound copies. The
/// cap is generous (4 KiB) — well above any reasonable passphrase
/// — so legit users never hit it. Combined with axum's body limits
/// at the route level, this defends against a single-attacker DoS
/// path on `/api/auth/login` until rate-limiting (deferred to a
/// follow-up story) lands.
pub(crate) const MAX_PASSWORD_LEN: usize = 4096;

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
    if let Some(b64) = config.token_hmac_key.as_deref() {
        match base64::engine::general_purpose::STANDARD.decode(b64) {
            Ok(bytes) if bytes.len() >= 32 => return bytes,
            Ok(_) => tracing::warn!(
                "DEVOTION_TOKEN_HMAC_KEY decoded successfully but has fewer than 32 bytes; using a random key for this process instead"
            ),
            Err(e) => tracing::warn!(
                "DEVOTION_TOKEN_HMAC_KEY base64-decode failed ({e}); using a random key for this process instead"
            ),
        }
    } else {
        tracing::warn!(
            "DEVOTION_TOKEN_HMAC_KEY not set — generating a per-process random key. Sessions WILL invalidate on restart. Set the env var for production."
        );
    }
    let mut key = vec![0u8; 32];
    rand::thread_rng().fill_bytes(&mut key);
    key
}

// ---------------- Password hashing ----------------

pub(crate) fn hash_password(password: &str) -> Result<String, AppError> {
    let salt = SaltString::generate(&mut OsRng);
    argon2_with_pinned_params()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| AppError::InternalError(format!("argon2 hash failed: {e}")))
}

fn verify_password(password: &str, hash: &str) -> bool {
    match PasswordHash::new(hash) {
        Ok(parsed) => argon2_with_pinned_params()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    }
}

/// Constant-time wrt user-not-found: run a real argon2 verify against
/// a stub hash so the wall time matches a wrong-password verify on a
/// real user. Result is always false (the real user's verify is what
/// the caller cares about). Uses the pinned params so cost stays in
/// lock-step with the real hash path (review patch [P2]).
fn dummy_verify_for_timing(password: &str) {
    let parsed = _PasswordHash::new(DUMMY_PASSWORD_HASH).expect("dummy hash parses");
    let _ = argon2_with_pinned_params().verify_password(password.as_bytes(), &parsed);
}

// ---------------- Bootstrap ----------------

/// On boot, if the `users` table is empty AND
/// `DEVOTION_BOOTSTRAP_USER_EMAIL` + `DEVOTION_BOOTSTRAP_USER_PASSWORD`
/// are set, create a single user. Idempotent: re-booting a populated
/// instance is a no-op.
pub async fn bootstrap_from_env(pool: &PgPool, config: &Config) -> Result<(), AppError> {
    let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::InternalError(format!("count users: {e}")))?;

    if count.0 > 0 {
        tracing::info!("Users table populated ({} rows); skipping bootstrap", count.0);
        return Ok(());
    }

    let (Some(email), Some(password)) = (
        config.bootstrap_user_email.as_deref(),
        config.bootstrap_user_password.as_deref(),
    ) else {
        tracing::warn!(
            "Users table empty; set DEVOTION_BOOTSTRAP_USER_EMAIL + DEVOTION_BOOTSTRAP_USER_PASSWORD or insert a user via psql to log in"
        );
        return Ok(());
    };

    if !email_regex().is_match(email) {
        return Err(AppError::ValidationError(format!(
            "DEVOTION_BOOTSTRAP_USER_EMAIL '{email}' is not a valid email"
        )));
    }
    if password.chars().count() < MIN_PASSWORD_LEN {
        return Err(AppError::ValidationError(format!(
            "DEVOTION_BOOTSTRAP_USER_PASSWORD is too short (need ≥ {MIN_PASSWORD_LEN} chars)"
        )));
    }

    let hash = hash_password(password)?;
    // **Review patch [P5]** — race-safe insert. Two backends booting
    // simultaneously against a fresh DB (blue/green deploy, k8s
    // replicas: 2) both see count=0 and both call INSERT — the second
    // would crash on UNIQUE(email) and propagate `auth bootstrap
    // failed` up to main.rs's `?`, causing the second backend to
    // hard-stop. `ON CONFLICT (email) DO NOTHING` makes the second
    // call a no-op so the second backend boots cleanly.
    let res = sqlx::query(
        "INSERT INTO users (email, password_hash) VALUES ($1, $2)
         ON CONFLICT (email) DO NOTHING",
    )
    .bind(email)
    .bind(&hash)
    .execute(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("insert bootstrap user: {e}")))?;

    if res.rows_affected() > 0 {
        tracing::info!("Bootstrap user {email} created");
    } else {
        tracing::info!("Bootstrap user {email} already exists; skipped");
    }
    Ok(())
}

// ---------------- Login / refresh / logout ----------------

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
    Ok((access_token, refresh_token, access_expires_at, refresh_expires_at))
}

pub async fn login(
    pool: &PgPool,
    hmac_key: &[u8],
    email: &str,
    password: &str,
) -> Result<LoginOutput, AppError> {
    // Review patch [P3] — hard cap on password byte-length. Defends
    // against a memory/CPU DoS where an attacker submits a multi-MB
    // password that forces argon2id (and the body parser) to allocate
    // and hash it. The cap is well above any reasonable passphrase.
    if password.len() > MAX_PASSWORD_LEN {
        return Err(AppError::ValidationError(
            "Invalid email or password.".to_string(),
        ));
    }

    // access/sign-in-without-password — an account created with a
    // passkey has no password: it is refused like a wrong one, after the
    // same dummy verify (no enumeration of passkey-only accounts).
    let row: Option<(Uuid, String, Option<String>)> = sqlx::query_as(
        "SELECT id, email, password_hash FROM users WHERE LOWER(email) = LOWER($1)",
    )
    .bind(email)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("user lookup: {e}")))?;

    let (user_id, user_email) = match row {
        Some((id, em, Some(hash))) => {
            if verify_password(password, &hash) {
                (id, em)
            } else {
                return Err(AppError::ValidationError(
                    "Invalid email or password.".to_string(),
                ));
            }
        }
        Some((_, _, None)) | None => {
            // Constant-time: dummy-verify so this branch takes the
            // same wall time as a real-user wrong-password branch.
            dummy_verify_for_timing(password);
            return Err(AppError::ValidationError(
                "Invalid email or password.".to_string(),
            ));
        }
    };

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::InternalError(format!("begin tx: {e}")))?;
    let (access_token, refresh_token, access_expires_at, refresh_expires_at) =
        issue_session(&mut tx, hmac_key, user_id, None).await?;
    tx.commit()
        .await
        .map_err(|e| AppError::InternalError(format!("commit tx: {e}")))?;

    Ok(LoginOutput {
        user: UserPublic {
            id: user_id,
            email: user_email,
        },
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
    let row: Option<(Uuid, Uuid, DateTime<Utc>, Option<DateTime<Utc>>, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, user_id, refresh_expires_at, revoked_at, device_id
         FROM sessions
         WHERE refresh_token_hash = $1
         FOR UPDATE",
    )
    .bind(&refresh_hash)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| AppError::InternalError(format!("session lookup: {e}")))?;

    let (session_id, user_id, refresh_expires_at, revoked_at, device_id) = match row {
        Some(r) => r,
        None => {
            return Err(AppError::ValidationError(
                "Invalid or expired refresh token.".to_string(),
            ));
        }
    };

    if revoked_at.is_some() || refresh_expires_at <= Utc::now() {
        return Err(AppError::ValidationError(
            "Invalid or expired refresh token.".to_string(),
        ));
    }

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

    // Resolve user email for the response.
    let user_email: (String,) = sqlx::query_as("SELECT email FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| AppError::InternalError(format!("user lookup: {e}")))?;

    tx.commit()
        .await
        .map_err(|e| AppError::InternalError(format!("commit tx: {e}")))?;

    Ok(LoginOutput {
        user: UserPublic {
            id: user_id,
            email: user_email.0,
        },
        access_token,
        refresh_token: new_refresh_token,
        access_expires_at,
        refresh_expires_at: refresh_expires_at_new,
    })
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
    }))
}
