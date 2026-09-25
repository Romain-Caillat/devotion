//! platform/deploy-self-hosted — guided first start.
//!
//! A fresh install has no account and no default password. The owner
//! account is created once, through the setup screen, by whoever holds
//! the **setup code**: a random token minted at boot while the `users`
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

use crate::error::AppError;
use crate::services::auth::{
    self, MAX_PASSWORD_LEN, MIN_PASSWORD_LEN, UserPublic, email_regex, hash_password, hmac_token,
};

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

/// Create the owner account. Fails with 404 once any account exists,
/// 403 `INVALID_SETUP_TOKEN` on a wrong code, 400 on a bad email or a
/// too-short password.
pub async fn create_owner(
    pool: &PgPool,
    hmac_key: &[u8],
    state: &SetupState,
    token: &str,
    email: &str,
    password: &str,
) -> Result<UserPublic, AppError> {
    match state.matches(hmac_key, token) {
        None => return Err(setup_closed()),
        Some(false) => return Err(AppError::Forbidden("INVALID_SETUP_TOKEN".into())),
        Some(true) => {}
    }
    let email = email.trim();
    if !email_regex().is_match(email) {
        return Err(AppError::ValidationError(
            "Enter a valid email address.".into(),
        ));
    }
    let len = password.chars().count();
    if len < MIN_PASSWORD_LEN {
        return Err(AppError::ValidationError(format!(
            "The password needs at least {MIN_PASSWORD_LEN} characters."
        )));
    }
    if password.len() > MAX_PASSWORD_LEN {
        return Err(AppError::ValidationError(
            "The password is too long.".into(),
        ));
    }
    // Hash before taking the lock: argon2 is the slow part.
    let hash = hash_password(password)?;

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
    let (id, stored_email): (uuid::Uuid, String) = sqlx::query_as(
        // The owner is the first account, so the instance administrator
        // (access/build-audit-log) from the start, not only after the
        // next boot's `ensure_an_admin`.
        "INSERT INTO users (email, password_hash, is_admin) VALUES ($1, $2, true) RETURNING id, email",
    )
    .bind(email)
    .bind(&hash)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| AppError::internal("insert owner", e))?;
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit setup tx", e))?;
    state.close();
    tracing::info!("Owner account {stored_email} created through the setup screen");
    Ok(UserPublic {
        id,
        email: stored_email,
    })
}
