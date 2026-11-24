//! access/manage-household — adding and removing household members.
//!
//! A **member** is an account (`users` row): one instance is one
//! household. The members list is readable by any signed-in member
//! (a share-link guest is refused, a restricted device never reaches
//! the routes); only an administrator (`users.is_admin`) on a trusted
//! session invites, approves and removes.
//!
//! Joining, with no password anywhere:
//! 1. The admin adds a person (name, email) and gets an **invitation
//!    link** to hand over (single use, valid `CODE_TTL_DAYS`). The
//!    account id is chosen now.
//! 2. The person opens it on their own device and registers a passkey
//!    there (Face ID, a YubiKey). That spends the code, stores the
//!    verified *public* credential on the invitation, and gives the
//!    device a **secret** to poll with and a **four-digit number** to
//!    show (`REQUEST_TTL_HOURS`). No account exists yet.
//! 3. The admin, on a trusted device, **types the number** the person's
//!    device shows (three misses close the request, counted under the
//!    row lock, as for new-device requests), then confirms with a
//!    **passkey step-up** bound to this invitation. That creates the
//!    account with the passkey the person registered, adds it to the
//!    household group, and lets the person's device collect a session
//!    (once, within `COLLECT_WINDOW_MINUTES`). Past that window the
//!    person simply signs in with their passkey.
//!
//! Removing a member (never oneself, so an administrator always
//! remains): the account row is deleted in one transaction, which
//! takes with it every session, device (restricted tokens included),
//! passkey, app password, recovery link and pending sign-in request
//! (`ON DELETE CASCADE`). What has no foreign key is handled here:
//! - **pages are transferred to the removing administrator**: every
//!   object the member owned directly gets the admin as owner, so no
//!   page is orphaned or silently lost; the member's other tuples are
//!   deleted;
//! - grants the member made to others stay, re-attributed to the admin
//!   (`granted_by`), so revoking them later still cascades;
//! - share links the member created are revoked: a person who left
//!   keeps no guest access either.
//!
//! SQL commits first, then the in-memory permission graph is mirrored
//! (single write source).

use chrono::{DateTime, Duration, Utc};
use rand::Rng;
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;
use webauthn_rs::prelude::{CreationChallengeResponse, Passkey};

use crate::db;
use crate::db::household::InvitationRow;
use crate::error::AppError;
use crate::services::auth::{CallerIdentity, email_regex, hmac_token, random_token};
use crate::services::device_request_service::{
    self, MATCH_NUMBER_RANGE, NUMBER_ATTEMPTS, NumberCheck,
};
use crate::services::device_service::{self, DeviceKind, Paired, ValidDevice};
use crate::services::passkey_service::{
    self, Challenge, Connection, NewCredential, PasskeyState, StepUpProof, StepUpPurpose,
};
use crate::services::permission_service::{
    AgentChannel, HOUSEHOLD_GROUP_NAME, PermissionGraph, PermissionSubjectType, PermissionTuple,
    Relation, agent_subject_id,
};

pub const CODE_TTL_DAYS: i64 = 7;
pub const REQUEST_TTL_HOURS: i64 = 24;
const COLLECT_WINDOW_MINUTES: i64 = 60;
const MAX_NAME_CHARS: usize = 80;

const STATUS_INVITED: &str = "invited";
const STATUS_REQUESTED: &str = "requested";
const STATUS_APPROVED: &str = "approved";
const STATUS_DENIED: &str = "denied";
const STATUS_WRONG_NUMBER: &str = "wrong_number";
const STATUS_REVOKED: &str = "revoked";

// ------------------------------------------------------------ who

/// An administrator on a trusted session. A member without the right
/// gets 403 (they can see the household, not change it).
async fn admin(pool: &PgPool, caller: &CallerIdentity) -> Result<Uuid, AppError> {
    let user_id = device_request_service::approver(caller)?;
    if !db::audit::is_admin(pool, user_id).await? {
        return Err(AppError::Forbidden(
            "INSUFFICIENT_ROLE_TO_MANAGE_HOUSEHOLD".into(),
        ));
    }
    Ok(user_id)
}

// ------------------------------------------------------------ views

/// What the members list shows.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberView {
    pub id: Uuid,
    pub name: Option<String>,
    pub email: String,
    pub is_admin: bool,
    pub joined_at: DateTime<Utc>,
}

/// What the administrator sees of an open invitation. Never the code
/// (shown once, at creation) nor the number (the admin types it).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InvitationView {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    /// `invited` (link not used yet), `code_expired`, `requested` (the
    /// person registered a passkey and waits for approval), or
    /// `request_expired`.
    pub state: &'static str,
    pub created_at: DateTime<Utc>,
    pub code_expires_at: DateTime<Utc>,
    /// The asking device ("Safari on iPhone"), once requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requested_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_expires_at: Option<DateTime<Utc>>,
}

fn invitation_view(r: InvitationRow) -> InvitationView {
    let now = Utc::now();
    let state = match r.status.as_str() {
        STATUS_INVITED if r.code_expires_at > now => "invited",
        STATUS_INVITED => "code_expired",
        _ if r.request_expires_at.is_some_and(|t| t > now) => "requested",
        _ => "request_expired",
    };
    InvitationView {
        id: r.id,
        name: r.name,
        email: r.email,
        state,
        created_at: r.created_at,
        code_expires_at: r.code_expires_at,
        description: r.description,
        requested_at: r.requested_at,
        request_expires_at: r.request_expires_at,
    }
}

// ------------------------------------------------------------ members

/// Any signed-in member (a user session; guests and devices are
/// refused before this, by the caller).
pub async fn list_members(pool: &PgPool) -> Result<Vec<MemberView>, AppError> {
    Ok(db::household::list_members(pool)
        .await?
        .into_iter()
        .map(|m| MemberView {
            id: m.id,
            name: m.name,
            email: m.email,
            is_admin: m.is_admin,
            joined_at: m.created_at,
        })
        .collect())
}

// ------------------------------------------------------------ inviting

/// A new invitation, with its code (shown once).
#[derive(Debug)]
pub struct Invited {
    pub invitation: InvitationView,
    pub code: String,
}

fn clean_name(name: &str) -> Result<String, AppError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::refused(
            "VALIDATION_ERROR_NAME_EMPTY",
            "Enter the person's name.",
        ));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(AppError::refused(
            "VALIDATION_ERROR_NAME_TOO_LONG",
            format!("Name is too long (max {MAX_NAME_CHARS} characters)"),
        )
        .with("max", MAX_NAME_CHARS));
    }
    Ok(name.to_string())
}

pub async fn invite(
    pool: &PgPool,
    hmac_key: &[u8],
    caller: &CallerIdentity,
    name: &str,
    email: &str,
) -> Result<Invited, AppError> {
    let admin_id = admin(pool, caller).await?;
    let name = clean_name(name)?;
    let email = email.trim();
    if !email_regex().is_match(email) {
        return Err(AppError::refused(
            "VALIDATION_ERROR_EMAIL_INVALID",
            "Enter a valid email address.",
        ));
    }
    let code = random_token();
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin tx", e))?;
    db::household::lock_users_in_tx(&mut tx).await?;
    if db::household::email_taken_in_tx(&mut tx, email, None).await? {
        return Err(AppError::refused(
            "VALIDATION_ERROR_EMAIL_TAKEN",
            "This email is already a member or already invited.",
        ));
    }
    let row = db::household::insert_in_tx(
        &mut tx,
        Uuid::new_v4(),
        &name,
        email,
        admin_id,
        &hmac_token(hmac_key, &code),
        Utc::now() + Duration::days(CODE_TTL_DAYS),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit tx", e))?;
    Ok(Invited {
        invitation: invitation_view(row),
        code,
    })
}

pub async fn list_invitations(
    pool: &PgPool,
    caller: &CallerIdentity,
) -> Result<Vec<InvitationView>, AppError> {
    admin(pool, caller).await?;
    Ok(db::household::list_open(pool)
        .await?
        .into_iter()
        .map(invitation_view)
        .collect())
}

fn invitation_not_found() -> AppError {
    AppError::NotFound("Invitation not found".into())
}

/// Withdraw an open invitation (used or not). Returns it, for the journal.
pub async fn revoke(
    pool: &PgPool,
    caller: &CallerIdentity,
    id: Uuid,
) -> Result<InvitationView, AppError> {
    admin(pool, caller).await?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin tx", e))?;
    let row = db::household::lock_in_tx(&mut tx, id)
        .await?
        .ok_or_else(invitation_not_found)?;
    if row.status != STATUS_INVITED && row.status != STATUS_REQUESTED {
        return Err(invitation_not_found());
    }
    db::household::set_status_in_tx(&mut tx, id, STATUS_REVOKED).await?;
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit tx", e))?;
    Ok(invitation_view(row))
}

// ------------------------------------------------------------ joining

fn invalid_invitation() -> AppError {
    AppError::Unauthorized("INVALID_INVITATION".into())
}

/// What the join screen shows, with the passkey challenge.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JoinStart {
    pub name: String,
    pub email: String,
    #[serde(flatten)]
    pub challenge: Challenge<CreationChallengeResponse>,
}

/// Step 2a: check the code (without spending it) and hand out the
/// passkey registration challenge for the future account. 401
/// `INVALID_INVITATION` on an unknown, spent, revoked or expired code.
pub async fn begin_join(
    pool: &PgPool,
    hmac_key: &[u8],
    passkeys: &PasskeyState,
    code: &str,
) -> Result<JoinStart, AppError> {
    if !passkeys.is_enabled() {
        return Err(AppError::NotFound("PASSKEYS_UNAVAILABLE".into()));
    }
    let code = code.trim();
    if code.is_empty() {
        return Err(invalid_invitation());
    }
    let row = db::household::find_by_live_code(pool, &hmac_token(hmac_key, code))
        .await?
        .ok_or_else(invalid_invitation)?;
    let challenge = passkey_service::begin_join(passkeys, row.id, row.user_id, &row.email)?;
    Ok(JoinStart {
        name: row.name,
        email: row.email,
        challenge,
    })
}

/// What the joining device gets once its passkey is registered.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JoinRequested {
    pub secret: String,
    /// Shown by the joining device only; the admin types it.
    pub match_number: i16,
    pub expires_at: DateTime<Utc>,
}

/// Step 2b: the passkey came back. Spends the code (a conditional
/// update: two tabs cannot both use it) and records the request.
/// Returns the request and the invitation id.
pub async fn finish_join(
    pool: &PgPool,
    hmac_key: &[u8],
    passkeys: &PasskeyState,
    ceremony_id: &str,
    credential: &NewCredential,
    description: &str,
) -> Result<(JoinRequested, InvitationView), AppError> {
    let (invitation_id, user_id, passkey, connection) =
        passkey_service::finish_join(passkeys, ceremony_id, credential)?;
    let json =
        serde_json::to_value(&passkey).map_err(|e| AppError::internal("serialize passkey", e))?;
    let connection = serde_json::to_value(&connection)
        .map_err(|e| AppError::internal("serialize passkey connection", e))?;
    let secret = random_token();
    let match_number: i16 = rand::thread_rng().gen_range(MATCH_NUMBER_RANGE);
    let expires_at = Utc::now() + Duration::hours(REQUEST_TTL_HOURS);
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin tx", e))?;
    let row = db::household::lock_in_tx(&mut tx, invitation_id)
        .await?
        .ok_or_else(invalid_invitation)?;
    if row.user_id != user_id
        || !db::household::record_request_in_tx(
            &mut tx,
            invitation_id,
            &json,
            &connection,
            description,
            &hmac_token(hmac_key, &secret),
            match_number,
            expires_at,
        )
        .await?
    {
        return Err(invalid_invitation());
    }
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit tx", e))?;
    Ok((
        JoinRequested {
            secret,
            match_number,
            expires_at,
        },
        invitation_view(row),
    ))
}

// ------------------------------------------------------------ deciding

/// The invitation, locked, if it waits for a decision. Anything else
/// (unknown, still unused, decided, expired) is the same 404.
async fn lock_requested(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: Uuid,
) -> Result<InvitationRow, AppError> {
    let not_found = || AppError::NotFound("Join request not found".into());
    let row = db::household::lock_in_tx(tx, id)
        .await?
        .ok_or_else(not_found)?;
    if row.status != STATUS_REQUESTED || row.request_expires_at.is_none_or(|t| t <= Utc::now()) {
        return Err(not_found());
    }
    Ok(row)
}

/// The number typed by the administrator, checked before a step-up
/// challenge is handed out. A miss is counted (and committed) under the
/// row lock; the last one closes the request.
pub async fn check_number(
    pool: &PgPool,
    caller: &CallerIdentity,
    id: Uuid,
    typed: i32,
) -> Result<NumberCheck, AppError> {
    admin(pool, caller).await?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin tx", e))?;
    let row = lock_requested(&mut tx, id).await?;
    if row.match_number.map(i32::from) == Some(typed) {
        return Ok(NumberCheck::Match);
    }
    let misses = db::household::record_number_miss_in_tx(&mut tx, id).await?;
    let closed = misses >= NUMBER_ATTEMPTS;
    if closed {
        db::household::set_status_in_tx(&mut tx, id, STATUS_WRONG_NUMBER).await?;
    }
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit tx", e))?;
    Ok(NumberCheck::Miss { closed })
}

/// Step 3 (yes). 404 first for anything not waiting; then the step-up
/// (single use, bound to this invitation); then, under the row lock and
/// the users lock: the account, its passkey, its household membership.
/// Returns the new member.
pub async fn approve(
    pool: &PgPool,
    graph: &PermissionGraph,
    passkeys: &PasskeyState,
    caller: &CallerIdentity,
    id: Uuid,
    step_up: StepUpProof,
) -> Result<MemberView, AppError> {
    let admin_id = admin(pool, caller).await?;
    {
        let mut tx = pool
            .begin()
            .await
            .map_err(|e| AppError::internal("begin tx", e))?;
        lock_requested(&mut tx, id).await?;
    }
    passkey_service::verify_step_up(
        pool,
        passkeys,
        admin_id,
        StepUpPurpose::ApproveMember(id),
        step_up,
    )
    .await?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin tx", e))?;
    let row = lock_requested(&mut tx, id).await?;
    let passkey: Passkey = row
        .passkey
        .clone()
        .and_then(|v| serde_json::from_value(v).ok())
        .ok_or_else(|| {
            AppError::internal("approve member", "stored join passkey does not parse")
        })?;
    db::household::lock_users_in_tx(&mut tx).await?;
    if db::household::email_taken_in_tx(&mut tx, &row.email, Some(row.id)).await? {
        return Err(AppError::refused(
            "VALIDATION_ERROR_EMAIL_TAKEN",
            "This email is already a member.",
        ));
    }
    db::household::insert_user_in_tx(&mut tx, row.user_id, &row.email, &row.name).await?;
    let passkey_name = row.description.clone().unwrap_or_else(|| "Passkey".into());
    // Unknown (as for a request recorded before migration 044) when absent.
    let connection: Connection = row
        .passkey_connection
        .clone()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    passkey_service::insert_passkey_in_tx(
        &mut tx,
        row.user_id,
        &passkey,
        &connection,
        &passkey_name,
    )
    .await?;
    let group_id =
        db::household::add_to_group_in_tx(&mut tx, HOUSEHOLD_GROUP_NAME, row.user_id).await?;
    db::household::mark_approved_in_tx(
        &mut tx,
        id,
        Utc::now() + Duration::minutes(COLLECT_WINDOW_MINUTES),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit tx", e))?;
    graph.add_group_member(group_id, row.user_id).await;
    Ok(MemberView {
        id: row.user_id,
        name: Some(row.name),
        email: row.email,
        is_admin: false,
        joined_at: Utc::now(),
    })
}

/// Step 3 (no). Returns the invitation, for the journal.
pub async fn deny(
    pool: &PgPool,
    caller: &CallerIdentity,
    id: Uuid,
) -> Result<InvitationView, AppError> {
    admin(pool, caller).await?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin tx", e))?;
    let row = lock_requested(&mut tx, id).await?;
    db::household::set_status_in_tx(&mut tx, id, STATUS_DENIED).await?;
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit tx", e))?;
    Ok(invitation_view(row))
}

pub enum Collected {
    Pending,
    /// Denied, revoked, expired, already collected, or no such request.
    Closed,
    Approved {
        paired: Paired,
    },
}

/// The joining device's poll. Approved: this device becomes a trusted
/// device of the new account, with a session, in the transaction that
/// closes the invitation (single use).
pub async fn collect(pool: &PgPool, hmac_key: &[u8], secret: &str) -> Result<Collected, AppError> {
    if secret.is_empty() {
        return Ok(Collected::Closed);
    }
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin tx", e))?;
    let Some(row) =
        db::household::lock_by_secret_in_tx(&mut tx, &hmac_token(hmac_key, secret)).await?
    else {
        return Ok(Collected::Closed);
    };
    let now = Utc::now();
    match row.status.as_str() {
        STATUS_REQUESTED if row.request_expires_at.is_some_and(|t| t > now) => {
            return Ok(Collected::Pending);
        }
        STATUS_APPROVED if row.collect_expires_at.is_some_and(|t| t > now) => {}
        _ => return Ok(Collected::Closed),
    }
    // Removed between approval and collection: nothing to sign in to.
    if !db::household::user_exists_in_tx(&mut tx, row.user_id).await? {
        return Ok(Collected::Closed);
    }
    let device = ValidDevice {
        name: row
            .description
            .clone()
            .unwrap_or_else(|| "Unknown device".into()),
        kind: DeviceKind::Trusted,
        allowed_databases: Vec::new(),
        allowed_dashboards: Vec::new(),
        allowed_actions: Vec::new(),
    };
    let (_, paired) =
        device_service::create_paired_in_tx(&mut tx, hmac_key, row.user_id, &device).await?;
    db::household::mark_collected_in_tx(&mut tx, row.id).await?;
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit tx", e))?;
    Ok(Collected::Approved { paired })
}

// ------------------------------------------------------------ removing

/// What a removal did, for the journal (the account row is gone).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Removed {
    pub user_id: Uuid,
    pub email: String,
    pub name: Option<String>,
    /// Objects the member owned that the removing admin now owns.
    pub pages_transferred: usize,
    pub share_links_revoked: u64,
    pub sessions_ended: i64,
    pub devices_revoked: i64,
    pub passkeys_removed: i64,
    pub app_passwords_revoked: i64,
}

pub async fn remove(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller: &CallerIdentity,
    member: Uuid,
) -> Result<Removed, AppError> {
    let admin_id = admin(pool, caller).await?;
    if member == admin_id {
        return Err(AppError::Forbidden("CANNOT_REMOVE_SELF".into()));
    }
    let user = PermissionSubjectType::User.as_wire_str();
    let owner = Relation::Owner.as_wire_str();

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin tx", e))?;
    db::household::lock_users_in_tx(&mut tx).await?;
    // Checked again under the lock: two administrators removing each
    // other at once must not both succeed and leave none.
    if !db::household::lock_member_in_tx(&mut tx, admin_id)
        .await?
        .is_some_and(|a| a.is_admin)
    {
        return Err(AppError::Forbidden(
            "INSUFFICIENT_ROLE_TO_MANAGE_HOUSEHOLD".into(),
        ));
    }
    let row = db::household::lock_member_in_tx(&mut tx, member)
        .await?
        .ok_or_else(|| AppError::NotFound("Member not found".into()))?;
    let counts = db::household::credential_counts_in_tx(&mut tx, member).await?;
    let groups = db::household::group_ids_of_in_tx(&mut tx, member).await?;
    let owned = db::household::count_owned_in_tx(&mut tx, user, owner, member).await?;
    let inherited =
        db::household::copy_tuples_to_in_tx(&mut tx, user, owner, member, admin_id).await?;
    let regranted = db::household::reassign_grantor_in_tx(&mut tx, user, member, admin_id).await?;
    let mut deleted = db::household::delete_subject_tuples_in_tx(&mut tx, user, member).await?;
    // intelligence/share-with-agents — what they shared with their agents.
    for channel in AgentChannel::ALL {
        deleted.extend(
            db::household::delete_subject_tuples_in_tx(
                &mut tx,
                PermissionSubjectType::Agent.as_wire_str(),
                agent_subject_id(member, channel),
            )
            .await?,
        );
    }
    let links = db::household::revoke_share_tokens_of_in_tx(&mut tx, member).await?;
    db::household::delete_user_in_tx(&mut tx, member).await?;
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit tx", e))?;

    // In-memory mirror, after the commit.
    for id in deleted {
        graph.remove_tuple_by_id(id).await;
    }
    for t in inherited.into_iter().chain(regranted) {
        let (Some(relation), Some(subject_type)) = (
            Relation::from_wire_str(&t.relation),
            PermissionSubjectType::from_wire_str(&t.subject_type),
        ) else {
            continue;
        };
        graph
            .add_tuple(
                t.object_id,
                PermissionTuple {
                    id: t.id,
                    relation,
                    subject_type,
                    subject_id: t.subject_id,
                    granted_by: t.granted_by,
                },
            )
            .await;
    }
    for group_id in groups {
        graph.remove_group_member(group_id, member).await;
    }

    Ok(Removed {
        user_id: member,
        email: row.email,
        name: row.name,
        pages_transferred: owned,
        share_links_revoked: links,
        sessions_ended: counts.sessions,
        devices_revoked: counts.devices,
        passkeys_removed: counts.passkeys,
        app_passwords_revoked: counts.app_passwords,
    })
}
