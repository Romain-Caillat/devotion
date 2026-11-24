//! intelligence/open-to-external-agents — the credential an external
//! agent (an MCP client) presents on `/api/mcp`.
//!
//! Same posture as app passwords: server-minted (`auth::random_token`,
//! 256 bits) behind the [`PREFIX`], returned exactly once, stored only
//! as its HMAC (`auth::hmac_token`). Two differences, both because an
//! agent token opens the whole space rather than calendars:
//! - it opens `/api/mcp` only (the middleware refuses it anywhere else),
//!   so it can never mint, list or revoke tokens, nor reach REST;
//! - it always expires (1 to 365 days).
//!
//! It resolves to a plain `User` identity: the agent reads and writes
//! with exactly the rights of the person who created the token.

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::db;
use crate::error::AppError;
use crate::services::auth::{CallerIdentity, DeviceLevel, SubjectType, hmac_token, random_token};
use crate::services::permission_service::{AgentChannel, agent_subject_id};

/// Prefix of every raw agent token: the middleware routes on it, and a
/// leaked token is recognisable in a log or a secret scanner.
pub const PREFIX: &str = "dva_";
pub const DEFAULT_LIFETIME_DAYS: i64 = 30;
pub const MAX_LIFETIME_DAYS: i64 = 365;
const MAX_NAME_CHARS: usize = 100;
/// Live tokens per user, like app passwords.
const MAX_ACTIVE_PER_USER: usize = 50;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentToken {
    pub id: Uuid,
    pub name: String,
    pub expires_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
    /// Granted by OAuth consent (a claude.ai connector), renewed on its
    /// own; `expiresAt` is then when it dies if left unused.
    pub connector: bool,
}

impl From<db::agent_tokens::AgentTokenRow> for AgentToken {
    fn from(r: db::agent_tokens::AgentTokenRow) -> Self {
        Self {
            id: r.id,
            name: r.name,
            expires_at: r.expires_at,
            created_at: r.created_at,
            last_used_at: r.last_used_at,
            connector: r.connector,
        }
    }
}

/// Returned once at creation; `token` is never readable again.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedAgentToken {
    #[serde(flatten)]
    pub agent_token: AgentToken,
    pub token: String,
}

/// The agent behind a request, next to its `CallerIdentity`: which token
/// and the name the person gave it (shown on the tasks it drives).
#[derive(Debug, Clone)]
pub struct AgentAuth {
    pub token_id: Uuid,
    pub name: String,
}

pub async fn create(
    pool: &PgPool,
    hmac_key: &[u8],
    user_id: Uuid,
    name: &str,
    lifetime_days: Option<i64>,
) -> Result<CreatedAgentToken, AppError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::refused(
            "VALIDATION_ERROR_NAME_EMPTY",
            "Agent token name cannot be empty",
        ));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(AppError::refused(
            "VALIDATION_ERROR_NAME_TOO_LONG",
            format!("Agent token name exceeds {MAX_NAME_CHARS} characters"),
        )
        .with("max", MAX_NAME_CHARS));
    }
    let days = lifetime_days.unwrap_or(DEFAULT_LIFETIME_DAYS);
    if !(1..=MAX_LIFETIME_DAYS).contains(&days) {
        return Err(AppError::refused(
            "VALIDATION_ERROR_AGENT_TOKEN_LIFETIME",
            format!("An agent token lives 1 to {MAX_LIFETIME_DAYS} days"),
        )
        .with("max", MAX_LIFETIME_DAYS));
    }
    if db::agent_tokens::list_active_for_user(pool, user_id)
        .await?
        .len()
        >= MAX_ACTIVE_PER_USER
    {
        return Err(AppError::refused(
            "VALIDATION_ERROR_TOO_MANY_AGENT_TOKENS",
            format!("At most {MAX_ACTIVE_PER_USER} agent tokens; revoke one first"),
        )
        .with("max", MAX_ACTIVE_PER_USER));
    }
    let token = format!("{PREFIX}{}", random_token());
    let expires_at = Utc::now() + Duration::days(days);
    let row = db::agent_tokens::insert(
        pool,
        user_id,
        name,
        &hmac_token(hmac_key, &token),
        expires_at,
    )
    .await?;
    Ok(CreatedAgentToken {
        agent_token: row.into(),
        token,
    })
}

pub async fn list(pool: &PgPool, user_id: Uuid) -> Result<Vec<AgentToken>, AppError> {
    Ok(db::agent_tokens::list_active_for_user(pool, user_id)
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
}

/// Another user's token and an unknown id both answer 404.
pub async fn revoke(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<(), AppError> {
    if db::agent_tokens::revoke(pool, user_id, id).await? {
        Ok(())
    } else {
        Err(AppError::NotFound("Agent token not found".into()))
    }
}

/// intelligence/share-with-agents — calls an agent may make per minute,
/// per token or grant: room for a real conversation, a ceiling for a
/// runaway loop or a stolen token.
pub const CALLS_PER_MINUTE: usize = 120;
const CALL_WINDOW: std::time::Duration = std::time::Duration::from_secs(60);

type CallLog = std::collections::HashMap<Uuid, std::collections::VecDeque<std::time::Instant>>;

fn call_log() -> &'static std::sync::Mutex<CallLog> {
    static LOG: std::sync::OnceLock<std::sync::Mutex<CallLog>> = std::sync::OnceLock::new();
    LOG.get_or_init(Default::default)
}

/// Count one call of `token_id` (in memory, one server process). Past
/// the budget, `Err` with the seconds to wait; the refused call is not
/// counted.
pub fn take_call(token_id: Uuid) -> Result<(), u64> {
    let now = std::time::Instant::now();
    let mut log = call_log().lock().unwrap_or_else(|p| p.into_inner());
    // Forget tokens idle for a whole window, so the map stays small.
    log.retain(|_, calls| {
        calls
            .back()
            .is_some_and(|t| now.duration_since(*t) < CALL_WINDOW)
    });
    let calls = log.entry(token_id).or_default();
    while calls
        .front()
        .is_some_and(|t| now.duration_since(*t) >= CALL_WINDOW)
    {
        calls.pop_front();
    }
    if calls.len() >= CALLS_PER_MINUTE {
        let oldest = *calls.front().expect("non-empty past the budget");
        return Err(CALL_WINDOW
            .saturating_sub(now.duration_since(oldest))
            .as_secs()
            .max(1));
    }
    calls.push_back(now);
    Ok(())
}

/// Resolve a raw agent token. `None` for anything that is not a live,
/// unexpired token.
pub async fn identity_for_token(
    pool: &PgPool,
    hmac_key: &[u8],
    raw: &str,
) -> Result<Option<(CallerIdentity, AgentAuth)>, AppError> {
    if !raw.starts_with(PREFIX) || raw.len() > 256 {
        return Ok(None);
    }
    let Some((token_id, user_id, name, expires_at, oauth)) =
        db::agent_tokens::find_active_by_hash(pool, &hmac_token(hmac_key, raw)).await?
    else {
        return Ok(None);
    };
    if let Err(e) = db::agent_tokens::touch_last_used(pool, token_id).await {
        tracing::warn!("agent token last_used_at update failed: {e:?}");
    }
    // intelligence/share-with-agents — a pasted token is the person's
    // local Claude, an OAuth grant (reachable from the Internet) their
    // mobile one: each sees only what was shared with it.
    let channel = if oauth {
        AgentChannel::Mobile
    } else {
        AgentChannel::Local
    };
    let identity = CallerIdentity {
        subject_id: user_id,
        subject_type: SubjectType::User,
        device_id: None,
        device_level: DeviceLevel::Trusted,
        allowed_databases: None,
        allowed_dashboards: None,
        allowed_actions: None,
        scoped_blocks: None,
        expires_at: Some(expires_at),
        agent: Some(agent_subject_id(user_id, channel)),
    };
    Ok(Some((identity, AgentAuth { token_id, name })))
}
