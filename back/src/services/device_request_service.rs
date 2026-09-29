//! access/sign-in-without-password — letting a new device in from a
//! trusted one.
//!
//! 1. The new device (no identity) asks: it names an account by email
//!    and gets a **secret** to poll with and a **four-digit number** to
//!    show. The request lives 5 minutes. An email that matches no
//!    account gets exactly the same answer; that request can never be
//!    approved (no enumeration).
//! 2. A signed-in **trusted** session of that account (never a
//!    restricted device, never a share-link guest) lists the pending
//!    requests — **without** the number — and approves one by **typing
//!    the number** the new device shows (access/type-approval-number),
//!    then a **fresh passkey assertion** bound to that request, choosing
//!    trusted or restricted (restricted takes the usual device
//!    allowlist) — or denies it. The step-up challenge is handed out
//!    only for the right number; each wrong one counts on the request,
//!    and the third closes it.
//! 3. The new device polls with its secret. Pending: nothing yet.
//!    Approved: the device is created and its credential minted in the
//!    one transaction that closes the request (single use). Denied,
//!    closed by wrong numbers, expired, already collected or unknown:
//!    the same "closed" answer.
//!
//! Why four digits and three tries: the approver never sees the
//! number, so a blind guess wins 3 times in 9 000, and typing the
//! number of one's own new device into a stranger's concurrent request
//! matches once in 9 000. Two digits left both in the percent range;
//! six would be safer still but slower to read across a room and type.
//!
//! Secrets are stored as HMACs, like every token. Creating requests is
//! throttled per address and per account (every creation counts).

use chrono::{DateTime, Duration, Utc};
use rand::Rng;
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::db;
use crate::db::device_requests::DeviceRequestRow;
use crate::error::AppError;
use crate::services::auth::{
    CallerIdentity, DeviceLevel, SubjectType, email_regex, hmac_token, random_token,
};
use crate::services::device_service::{self, DeviceKind, NewDevice, Paired, ValidDevice};
use crate::services::passkey_service::{self, PasskeyState, StepUpProof, StepUpPurpose};
use crate::services::permission_service::PermissionGraph;

pub const REQUEST_TTL_MINUTES: i64 = 5;
/// How long an approved request stays collectable after the approval.
const COLLECT_WINDOW_MINUTES: i64 = 2;
const MAX_DESCRIPTION_CHARS: usize = 80;

const STATUS_PENDING: &str = "pending";
const STATUS_APPROVED: &str = "approved";
const STATUS_WRONG_NUMBER: &str = "wrong_number";

/// The number the new device shows: four digits, never a leading zero.
pub const MATCH_NUMBER_RANGE: std::ops::RangeInclusive<i16> = 1000..=9999;
/// Wrong numbers a request survives, all approving devices together.
pub const NUMBER_ATTEMPTS: i16 = 3;

/// What the new device gets back when it asks.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Created {
    pub secret: String,
    /// Shown by the new device only; the approver types it.
    pub match_number: i16,
    pub expires_at: DateTime<Utc>,
}

/// What an approving device sees. Never the number: the approver
/// types the one the new device shows.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingView {
    pub id: Uuid,
    pub description: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

fn pending_view(r: DeviceRequestRow) -> PendingView {
    PendingView {
        id: r.id,
        description: r.description,
        created_at: r.created_at,
        expires_at: r.expires_at,
    }
}

/// A coarse, human description of the asking device from its
/// User-Agent: browser and system, nothing finer.
pub fn describe_user_agent(ua: Option<&str>) -> String {
    let ua = ua.unwrap_or("");
    let os = if ua.contains("iPhone") {
        "iPhone"
    } else if ua.contains("iPad") {
        "iPad"
    } else if ua.contains("Android") {
        "Android"
    } else if ua.contains("CrOS") {
        "ChromeOS"
    } else if ua.contains("Mac OS X") || ua.contains("Macintosh") {
        "macOS"
    } else if ua.contains("Windows") {
        "Windows"
    } else if ua.contains("Linux") {
        "Linux"
    } else {
        ""
    };
    let browser = if ua.contains("Edg/") {
        "Edge"
    } else if ua.contains("Firefox/") || ua.contains("FxiOS/") {
        "Firefox"
    } else if ua.contains("OPR/") {
        "Opera"
    } else if ua.contains("Chrome/") || ua.contains("CriOS/") {
        "Chrome"
    } else if ua.contains("Safari/") {
        "Safari"
    } else if ua.contains("Tauri") || ua.contains("tauri") {
        "Devotion app"
    } else {
        ""
    };
    let out = match (browser, os) {
        ("", "") => "Unknown device".to_string(),
        (b, "") => b.to_string(),
        ("", o) => o.to_string(),
        (b, o) => format!("{b} on {o}"),
    };
    out.chars().take(MAX_DESCRIPTION_CHARS).collect()
}

/// Step 1. `user_id` is `None` when the email is unknown (or malformed):
/// the answer is the same.
pub async fn create(
    pool: &PgPool,
    hmac_key: &[u8],
    email: &str,
    user_agent: Option<&str>,
) -> Result<(Created, Option<Uuid>), AppError> {
    let email = email.trim();
    let user_id: Option<Uuid> = if email_regex().is_match(email) {
        sqlx::query_scalar("SELECT id FROM users WHERE LOWER(email) = LOWER($1)")
            .bind(email)
            .fetch_optional(pool)
            .await
            .map_err(|e| AppError::internal("user lookup", e))?
    } else {
        None
    };
    let secret = random_token();
    let match_number: i16 = rand::thread_rng().gen_range(MATCH_NUMBER_RANGE);
    let expires_at = Utc::now() + Duration::minutes(REQUEST_TTL_MINUTES);
    db::device_requests::insert(
        pool,
        &hmac_token(hmac_key, &secret),
        user_id,
        match_number,
        &describe_user_agent(user_agent),
        expires_at,
    )
    .await?;
    Ok((
        Created {
            secret,
            match_number,
            expires_at,
        },
        user_id,
    ))
}

/// Only a signed-in user on a trusted session decides.
pub(crate) fn approver(caller: &CallerIdentity) -> Result<Uuid, AppError> {
    if caller.subject_type != SubjectType::User || caller.device_level != DeviceLevel::Trusted {
        return Err(AppError::Unauthorized("INVALID_ACCESS_TOKEN".into()));
    }
    Ok(caller.subject_id)
}

pub async fn list_pending(
    pool: &PgPool,
    caller: &CallerIdentity,
) -> Result<Vec<PendingView>, AppError> {
    let user_id = approver(caller)?;
    Ok(db::device_requests::list_pending_for_user(pool, user_id)
        .await?
        .into_iter()
        .map(pending_view)
        .collect())
}

fn not_found() -> AppError {
    AppError::NotFound("Sign-in request not found".into())
}

/// The request, locked, if it names the caller and is still pending.
/// Anything else (another account's, unknown, decided, expired) is the
/// same 404.
async fn lock_pending(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: Uuid,
    user_id: Uuid,
) -> Result<DeviceRequestRow, AppError> {
    let row = db::device_requests::lock_for_user_in_tx(tx, id, user_id)
        .await?
        .ok_or_else(not_found)?;
    if row.status != STATUS_PENDING || row.expires_at <= Utc::now() {
        return Err(not_found());
    }
    Ok(row)
}

/// Is `id` a pending request of the caller? Checked first when
/// approving, so an id alone reveals nothing.
pub async fn ensure_pending(
    pool: &PgPool,
    caller: &CallerIdentity,
    id: Uuid,
) -> Result<(), AppError> {
    let user_id = approver(caller)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin tx", e))?;
    lock_pending(&mut tx, id, user_id).await?;
    Ok(())
}

pub enum NumberCheck {
    Match,
    /// Wrong. `closed`: that was the last try, the request is over.
    Miss {
        closed: bool,
    },
}

/// The number typed on the approving device, checked before a step-up
/// challenge is handed out for the request. A miss is counted (and
/// committed) under the request's row lock; the last one closes it.
pub async fn check_number(
    pool: &PgPool,
    caller: &CallerIdentity,
    id: Uuid,
    typed: i32,
) -> Result<NumberCheck, AppError> {
    let user_id = approver(caller)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin tx", e))?;
    let row = lock_pending(&mut tx, id, user_id).await?;
    if i32::from(row.match_number) == typed {
        return Ok(NumberCheck::Match);
    }
    let misses = db::device_requests::record_number_miss_in_tx(&mut tx, id).await?;
    let closed = misses >= NUMBER_ATTEMPTS;
    if closed {
        db::device_requests::close_in_tx(&mut tx, id, STATUS_WRONG_NUMBER).await?;
    }
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit tx", e))?;
    Ok(NumberCheck::Miss { closed })
}

pub struct Approval {
    pub step_up: StepUpProof,
    pub device: NewDevice,
}

/// Step 2 (yes). The device description is checked, then the step-up
/// (single use, bound to this request), then the decision is written
/// under the request's row lock.
pub async fn approve(
    pool: &PgPool,
    graph: &PermissionGraph,
    passkeys: &PasskeyState,
    caller: &CallerIdentity,
    id: Uuid,
    approval: Approval,
) -> Result<ValidDevice, AppError> {
    let user_id = approver(caller)?;
    // 404 before anything else for someone else's or a closed request.
    ensure_pending(pool, caller, id).await?;
    // The description is checked before the (single-use) step-up is
    // spent, so a mistake in the allowlist does not cost a Face ID.
    let device = device_service::validate_new_device(pool, graph, caller, approval.device).await?;
    passkey_service::verify_step_up(
        pool,
        passkeys,
        user_id,
        StepUpPurpose::Approve(id),
        approval.step_up,
    )
    .await?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin tx", e))?;
    lock_pending(&mut tx, id, user_id).await?;
    db::device_requests::approve_in_tx(
        &mut tx,
        id,
        device.kind.as_wire_str(),
        &device.name,
        &device.allowed_databases,
        &device.allowed_dashboards,
        &device.allowed_actions,
        Utc::now() + Duration::minutes(COLLECT_WINDOW_MINUTES),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit tx", e))?;
    Ok(device)
}

/// Step 2 (no).
pub async fn deny(pool: &PgPool, caller: &CallerIdentity, id: Uuid) -> Result<(), AppError> {
    let user_id = approver(caller)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin tx", e))?;
    lock_pending(&mut tx, id, user_id).await?;
    db::device_requests::deny_in_tx(&mut tx, id).await?;
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit tx", e))?;
    Ok(())
}

pub enum Collected {
    Pending,
    /// Denied, expired, already collected, or no such request.
    Closed,
    Approved {
        paired: Paired,
    },
}

/// Step 3. The new device's poll.
pub async fn collect(pool: &PgPool, hmac_key: &[u8], secret: &str) -> Result<Collected, AppError> {
    if secret.is_empty() {
        return Ok(Collected::Closed);
    }
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin tx", e))?;
    let Some(row) =
        db::device_requests::lock_by_secret_in_tx(&mut tx, &hmac_token(hmac_key, secret)).await?
    else {
        return Ok(Collected::Closed);
    };
    if row.expires_at <= Utc::now() {
        return Ok(Collected::Closed);
    }
    match row.status.as_str() {
        STATUS_PENDING => return Ok(Collected::Pending),
        STATUS_APPROVED => {}
        _ => return Ok(Collected::Closed),
    }
    let (Some(owner_id), Some(kind)) = (
        row.user_id,
        row.device_level
            .as_deref()
            .and_then(DeviceKind::from_wire_str),
    ) else {
        return Ok(Collected::Closed);
    };
    let device = ValidDevice {
        name: row
            .device_name
            .clone()
            .unwrap_or_else(|| row.description.clone()),
        kind,
        allowed_databases: row.allowed_databases.clone(),
        allowed_dashboards: row.allowed_dashboards.clone(),
        allowed_actions: row.allowed_actions.clone(),
    };
    let (device_id, paired) =
        device_service::create_paired_in_tx(&mut tx, hmac_key, owner_id, &device).await?;
    db::device_requests::mark_collected_in_tx(&mut tx, row.id, device_id).await?;
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit tx", e))?;
    tracing::info!(request_id = %row.id, device_id = %device_id, "sign-in request collected");
    Ok(Collected::Approved { paired })
}

#[cfg(test)]
mod tests {
    use super::describe_user_agent;

    #[test]
    fn user_agents_are_described_coarsely() {
        assert_eq!(
            describe_user_agent(Some(
                "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1"
            )),
            "Safari on iPhone"
        );
        assert_eq!(
            describe_user_agent(Some(
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36 Edg/120.0"
            )),
            "Edge on Windows"
        );
        assert_eq!(
            describe_user_agent(Some(
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36"
            )),
            "Chrome on macOS"
        );
        assert_eq!(describe_user_agent(None), "Unknown device");
    }
}
