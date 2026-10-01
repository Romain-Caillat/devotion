//! access/sign-in-without-password — last-resort recovery.
//!
//! With no password, an owner who lost every passkey and every trusted
//! device has no way in. Whoever runs the server can mint a recovery
//! link from its command line (`devotion-server recover <email>`):
//!
//! - the link is **single use** and lives **15 minutes**; minting a new
//!   one voids the account's unused earlier ones;
//! - opening it lets that browser register a new passkey for the
//!   account, which signs it in and makes it a trusted device (like the
//!   first-run setup). Other passkeys and devices are left alone: the
//!   owner removes the lost ones from the app afterwards;
//! - the secret is stored as an HMAC under `DEVOTION_TOKEN_HMAC_KEY`.
//!   The command runs in another process than the server, so without
//!   that key set the two would hash with different random keys and the
//!   link could never work: the command refuses instead;
//! - the link is spent in the same transaction that stores the passkey
//!   (a conditional update), so two tabs cannot both redeem it;
//! - minting and redeeming are journaled.

use chrono::{DateTime, Duration, Utc};
use sqlx::PgPool;
use uuid::Uuid;
use webauthn_rs::prelude::CreationChallengeResponse;

use crate::db;
use crate::error::AppError;
use crate::services::auth::{LoginOutput, hmac_token, random_token};
use crate::services::device_service::{self, DeviceKind, Paired, ValidDevice};
use crate::services::passkey_service::{self, Challenge, NewCredential, PasskeyState};

pub const LINK_TTL_MINUTES: i64 = 15;

/// A freshly minted link.
#[derive(Debug)]
pub struct IssuedLink {
    pub user_id: Uuid,
    pub email: String,
    pub url: String,
    pub expires_at: DateTime<Utc>,
}

fn invalid_link() -> AppError {
    AppError::Unauthorized("INVALID_RECOVERY_LINK".into())
}

/// Mint a link for the account with this email (any case). The URL
/// points at `origin`, the address the passkey will be bound to.
pub async fn issue(
    pool: &PgPool,
    hmac_key: &[u8],
    email: &str,
    origin: &str,
) -> Result<IssuedLink, AppError> {
    let row: Option<(Uuid, String)> =
        sqlx::query_as("SELECT id, email FROM users WHERE LOWER(email) = LOWER($1)")
            .bind(email.trim())
            .fetch_optional(pool)
            .await
            .map_err(|e| AppError::internal("user lookup", e))?;
    let (user_id, email) = row.ok_or_else(|| {
        AppError::NotFound(format!("No account with the email '{}'.", email.trim()))
    })?;
    let token = random_token();
    let expires_at = Utc::now() + Duration::minutes(LINK_TTL_MINUTES);
    db::recovery_links::replace_for_user(pool, user_id, &hmac_token(hmac_key, &token), expires_at)
        .await?;
    let url = format!("{}/recover?token={token}", origin.trim_end_matches('/'));
    Ok(IssuedLink {
        user_id,
        email,
        url,
        expires_at,
    })
}

/// What the recovery screen shows, with the passkey challenge.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryStart {
    pub email: String,
    #[serde(flatten)]
    pub challenge: Challenge<CreationChallengeResponse>,
}

/// Step 1: check the link (without spending it) and hand out the
/// registration challenge. 401 `INVALID_RECOVERY_LINK` on an unknown,
/// used, voided or expired link.
pub async fn begin(
    pool: &PgPool,
    hmac_key: &[u8],
    passkeys: &PasskeyState,
    token: &str,
) -> Result<RecoveryStart, AppError> {
    if !passkeys.is_enabled() {
        return Err(AppError::NotFound("PASSKEYS_UNAVAILABLE".into()));
    }
    let token = token.trim();
    if token.is_empty() {
        return Err(invalid_link());
    }
    let (link_id, user_id, email) =
        db::recovery_links::find_live(pool, &hmac_token(hmac_key, token))
            .await?
            .ok_or_else(invalid_link)?;
    let challenge =
        passkey_service::begin_recovery(pool, passkeys, user_id, &email, link_id).await?;
    Ok(RecoveryStart { email, challenge })
}

/// Step 2: the passkey came back. In one transaction: spend the link,
/// store the passkey, make this browser a trusted device with a
/// session. Returns the session and the passkey's name.
pub async fn finish(
    pool: &PgPool,
    hmac_key: &[u8],
    passkeys: &PasskeyState,
    ceremony_id: &str,
    credential: &NewCredential,
    device_name: &str,
) -> Result<LoginOutput, AppError> {
    let (user_id, link_id, passkey, connection) =
        passkey_service::finish_recovery(passkeys, ceremony_id, credential)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin recovery tx", e))?;
    if !db::recovery_links::take_in_tx(&mut tx, link_id, user_id).await? {
        return Err(invalid_link());
    }
    passkey_service::insert_passkey_in_tx(&mut tx, user_id, &passkey, &connection, device_name)
        .await?;
    let device = ValidDevice {
        name: device_name.to_string(),
        kind: DeviceKind::Trusted,
        allowed_databases: Vec::new(),
        allowed_dashboards: Vec::new(),
        allowed_actions: Vec::new(),
    };
    let (_, paired) =
        device_service::create_paired_in_tx(&mut tx, hmac_key, user_id, &device).await?;
    let Paired::Trusted(login) = paired else {
        return Err(AppError::internal(
            "recovery",
            "trusted device without a session",
        ));
    };
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit recovery tx", e))?;
    Ok(login)
}
