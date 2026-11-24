//! calendar-server/serve-caldav — per-application passwords.
//!
//! Calendar and contacts apps authenticate with HTTP Basic: the
//! account email as username, an app password as password. The app
//! password is server-minted (`auth::random_token`, 256 bits), returned
//! exactly once, and stored only as its HMAC (`auth::hmac_token`), the
//! same posture as session and share tokens.
//!
//! The token spaces never cross: an app password is not a Bearer access
//! token (different table), and a session token is not an app password.
//! The account password is never accepted over Basic.

use base64::Engine;
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::db;
use crate::error::AppError;
use crate::services::auth::{CallerIdentity, DeviceLevel, SubjectType, hmac_token, random_token};

const MAX_NAME_CHARS: usize = 100;
/// Live app passwords per user. Each one is a standing credential; a cap
/// keeps a runaway client from filling the table.
const MAX_ACTIVE_PER_USER: usize = 50;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppPassword {
    pub id: Uuid,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

impl From<db::app_passwords::AppPasswordRow> for AppPassword {
    fn from(r: db::app_passwords::AppPasswordRow) -> Self {
        Self {
            id: r.id,
            name: r.name,
            created_at: r.created_at,
            last_used_at: r.last_used_at,
        }
    }
}

/// Returned once at creation; `password` is never readable again.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedAppPassword {
    #[serde(flatten)]
    pub app_password: AppPassword,
    pub password: String,
}

pub async fn create(
    pool: &PgPool,
    hmac_key: &[u8],
    user_id: Uuid,
    name: &str,
) -> Result<CreatedAppPassword, AppError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::refused(
            "VALIDATION_ERROR_NAME_EMPTY",
            "App password name cannot be empty",
        ));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(AppError::refused(
            "VALIDATION_ERROR_NAME_TOO_LONG",
            format!("App password name exceeds {MAX_NAME_CHARS} characters"),
        )
        .with("max", MAX_NAME_CHARS));
    }
    if db::app_passwords::list_active_for_user(pool, user_id)
        .await?
        .len()
        >= MAX_ACTIVE_PER_USER
    {
        return Err(AppError::refused(
            "VALIDATION_ERROR_TOO_MANY_APP_PASSWORDS",
            format!("At most {MAX_ACTIVE_PER_USER} app passwords; revoke one first"),
        )
        .with("max", MAX_ACTIVE_PER_USER));
    }
    let password = random_token();
    let row =
        db::app_passwords::insert(pool, user_id, name, &hmac_token(hmac_key, &password)).await?;
    Ok(CreatedAppPassword {
        app_password: row.into(),
        password,
    })
}

pub async fn list(pool: &PgPool, user_id: Uuid) -> Result<Vec<AppPassword>, AppError> {
    Ok(db::app_passwords::list_active_for_user(pool, user_id)
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
}

/// Another user's password and an unknown id both answer 404.
pub async fn revoke(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<(), AppError> {
    if db::app_passwords::revoke(pool, user_id, id).await? {
        Ok(())
    } else {
        Err(AppError::NotFound("App password not found".into()))
    }
}

/// Resolve an `Authorization: Basic …` header value into the user it
/// belongs to. `None` for anything that is not a live app password of
/// the account named by the username (compared case-insensitively).
/// Returns the identity and the account email.
pub async fn identity_for_basic(
    pool: &PgPool,
    hmac_key: &[u8],
    header_value: &str,
) -> Result<Option<(CallerIdentity, String)>, AppError> {
    let Some((username, password)) = parse_basic(header_value) else {
        return Ok(None);
    };
    if password.is_empty() || password.len() > 256 {
        return Ok(None);
    }
    let Some((password_id, user_id, email)) =
        db::app_passwords::find_active_by_hash(pool, &hmac_token(hmac_key, &password)).await?
    else {
        return Ok(None);
    };
    if !email.eq_ignore_ascii_case(username.trim()) {
        return Ok(None);
    }
    if let Err(e) = db::app_passwords::touch_last_used(pool, password_id).await {
        tracing::warn!("app password last_used_at update failed: {e:?}");
    }
    let identity = CallerIdentity {
        subject_id: user_id,
        subject_type: SubjectType::User,
        device_id: None,
        device_level: DeviceLevel::Trusted,
        allowed_databases: None,
        allowed_dashboards: None,
        allowed_actions: None,
        scoped_blocks: None,
        expires_at: None,
        agent: None,
    };
    Ok(Some((identity, email)))
}

/// The username of a Basic header (the account the throttle counts
/// against), whatever the password.
pub fn basic_username(header_value: &str) -> Option<String> {
    parse_basic(header_value).map(|(user, _)| user)
}

/// `Basic base64(user:password)` → `(user, password)`.
fn parse_basic(header_value: &str) -> Option<(String, String)> {
    let (scheme, encoded) = header_value.trim().split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("basic") {
        return None;
    }
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(encoded.trim())
        .ok()?;
    let decoded = String::from_utf8(decoded).ok()?;
    let (user, password) = decoded.split_once(':')?;
    Some((user.to_string(), password.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_basic_splits_on_first_colon() {
        let v = format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode("a@b.test:pa:ss")
        );
        assert_eq!(parse_basic(&v), Some(("a@b.test".into(), "pa:ss".into())));
    }

    #[test]
    fn parse_basic_rejects_other_schemes_and_garbage() {
        assert_eq!(parse_basic("Bearer abc"), None);
        assert_eq!(parse_basic("Basic !!!"), None);
        assert_eq!(parse_basic("Basic"), None);
    }
}
