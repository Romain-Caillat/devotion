//! platform/deploy-self-hosted — guided first start.
//!
//! A fresh install has no account and no default password. The owner
//! account is created once, through the setup screen, with a **passkey**
//! (access/sign-in-without-password), by whoever holds the **setup code**: a random token minted at boot while the `users`
//! table is empty and printed in the server log (or supplied by the
//! installer through `DEVOTION_SETUP_TOKEN`). Without the code, reaching
//! the server first is not enough to claim it.
//!
//! - The code lives in memory only. A restart before setup mints a new
//!   one (unless the installer pinned it), and setup closes for good
//!   once any account exists — the check runs under a table lock, so
//!   two concurrent submissions cannot both create an owner.
//! - Once an owner exists, every setup call answers the same 404,
//!   whatever the code: the route then behaves as if it did not exist.

use std::sync::{Arc, Mutex};

use sqlx::PgPool;

use webauthn_rs::prelude::CreationChallengeResponse;

use crate::error::AppError;
use crate::services::auth::{self, LoginOutput, email_regex, hmac_token};
use crate::services::device_service::{self, DeviceKind, Paired, ValidDevice};
use crate::services::passkey_service::{self, Challenge, NewCredential, PasskeyState};

/// Shortest installer-supplied code accepted; anything weaker is
/// replaced by a random one.
const MIN_PINNED_TOKEN_LEN: usize = 16;

/// The setup code while setup is open, `None` once it is closed.
#[derive(Clone, Default)]
pub struct SetupState {
    token: Arc<Mutex<Option<String>>>,
}

impl SetupState {
    /// Setup open with this code (tests, and `init` below).
    pub fn open_with(token: String) -> Self {
        Self {
            token: Arc::new(Mutex::new(Some(token))),
        }
    }

    /// Setup closed: an account already exists.
    pub fn closed() -> Self {
        Self::default()
    }

    /// Open setup when no account exists yet. `pinned` is the
    /// installer's `DEVOTION_SETUP_TOKEN`, used when long enough.
    pub async fn init(pool: &PgPool, pinned: Option<String>) -> Result<Self, AppError> {
        if count_users(pool).await? > 0 {
            return Ok(Self::closed());
        }
        let token = match pinned.filter(|t| !t.trim().is_empty()) {
            Some(t) if t.trim().len() >= MIN_PINNED_TOKEN_LEN => t.trim().to_string(),
            Some(_) => {
                tracing::warn!(
                    "DEVOTION_SETUP_TOKEN is shorter than {MIN_PINNED_TOKEN_LEN} characters; using a random setup code instead"
                );
                auth::random_token()
            }
            None => auth::random_token(),
        };
        Ok(Self::open_with(token))
    }

    /// The current code, for the boot log line.
    pub fn token(&self) -> Option<String> {
        self.token.lock().expect("setup token lock").clone()
    }

    fn close(&self) {
        *self.token.lock().expect("setup token lock") = None;
    }

    /// Compare without leaking the code through timing: both sides go
    /// through the HMAC first, so the string comparison only ever sees
    /// digests the caller cannot steer byte by byte.
    fn matches(&self, key: &[u8], candidate: &str) -> Option<bool> {
        let guard = self.token.lock().expect("setup token lock");
        let expected = guard.as_deref()?;
        Some(hmac_token(key, expected) == hmac_token(key, candidate.trim()))
    }
}

async fn count_users(pool: &PgPool) -> Result<i64, AppError> {
    sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM users")
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::internal("count users", e))
}

/// True while no account exists: the app should show the setup screen.
pub async fn needs_setup(pool: &PgPool) -> Result<bool, AppError> {
    Ok(count_users(pool).await? == 0)
}

fn setup_closed() -> AppError {
    AppError::NotFound("Setup is already complete.".into())
}

/// Step 1 of creating the owner account (access/sign-in-without-password):
/// check the code and the email, and hand out the passkey registration
/// challenge. Fails with 404 once any account exists, 403
/// `INVALID_SETUP_TOKEN` on a wrong code, 400 on a bad email.
pub async fn begin_owner_passkey(
    pool: &PgPool,
    hmac_key: &[u8],
    state: &SetupState,
    passkeys: &PasskeyState,
    token: &str,
    email: &str,
) -> Result<Challenge<CreationChallengeResponse>, AppError> {
    match state.matches(hmac_key, token) {
        None => return Err(setup_closed()),
        Some(false) => return Err(AppError::Forbidden("INVALID_SETUP_TOKEN".into())),
        Some(true) => {}
    }
    if count_users(pool).await? > 0 {
        state.close();
        return Err(setup_closed());
    }
    let email = email.trim();
    if !email_regex().is_match(email) {
        return Err(AppError::refused(
            "VALIDATION_ERROR_EMAIL_INVALID",
            "Enter a valid email address.",
        ));
    }
    passkey_service::begin_setup(passkeys, email)
}

/// Step 2: the passkey came back. Creates, in one transaction, the owner
/// (administrator, no password), their passkey, and this browser as a
/// trusted device with a session. Fails with 404 once any account
/// exists (the second of two racing setups), 401 `INVALID_PASSKEY` on
/// an unknown, spent or forged answer.
pub async fn create_owner_with_passkey(
    pool: &PgPool,
    hmac_key: &[u8],
    state: &SetupState,
    passkeys: &PasskeyState,
    ceremony_id: &str,
    credential: &NewCredential,
    device_name: &str,
) -> Result<LoginOutput, AppError> {
    if state.token().is_none() {
        return Err(setup_closed());
    }
    let verified = passkey_service::finish_setup(passkeys, ceremony_id, credential)?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin setup tx", e))?;
    // Serialises concurrent setups (and any other user insert): the
    // second one waits, then sees the first owner and gets the 404.
    sqlx::query("LOCK TABLE users IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::internal("lock users", e))?;
    let existing: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| AppError::internal("count users", e))?;
    if existing > 0 {
        drop(tx);
        state.close();
        return Err(setup_closed());
    }
    let stored_email: String = sqlx::query_scalar(
        // The owner is the first account, so the instance administrator
        // (access/build-audit-log) from the start. No password: the
        // passkey is the way in.
        "INSERT INTO users (id, email, is_admin) VALUES ($1, $2, true) RETURNING email",
    )
    .bind(verified.user_id)
    .bind(&verified.email)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| AppError::internal("insert owner", e))?;
    passkey_service::insert_passkey_in_tx(
        &mut tx,
        verified.user_id,
        &verified.passkey,
        &verified.connection,
        device_name,
    )
    .await?;
    // This first browser is a trusted device of the owner.
    let device = ValidDevice {
        name: device_name.to_string(),
        kind: DeviceKind::Trusted,
        allowed_databases: Vec::new(),
        allowed_dashboards: Vec::new(),
        allowed_actions: Vec::new(),
    };
    let (_, paired) =
        device_service::create_paired_in_tx(&mut tx, hmac_key, verified.user_id, &device).await?;
    let Paired::Trusted(login) = paired else {
        return Err(AppError::internal(
            "setup",
            "trusted device without a session",
        ));
    };
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit setup tx", e))?;
    state.close();
    tracing::info!("Owner account {stored_email} created through the setup screen");
    Ok(login)
}
