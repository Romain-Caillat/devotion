//! access/manage-household — `household_invitations` and member
//! removal SQL adapter.
//!
//! Pure SQL: who may invite, approve or remove, the number check and
//! the page-transfer rule live in `services::household_service`.

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::error::AppError;

type Tx<'a> = Transaction<'a, Postgres>;

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct InvitationRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub email: String,
    pub status: String,
    pub code_expires_at: DateTime<Utc>,
    pub passkey: Option<serde_json::Value>,
    /// How that passkey is reached, as reported (migration 044).
    pub passkey_connection: Option<serde_json::Value>,
    pub description: Option<String>,
    pub match_number: Option<i16>,
    pub requested_at: Option<DateTime<Utc>>,
    pub request_expires_at: Option<DateTime<Utc>>,
    pub collect_expires_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

const COLUMNS: &str = "id, user_id, name, email, status, code_expires_at, passkey, \
     passkey_connection, description, match_number, requested_at, request_expires_at, \
     collect_expires_at, created_at";

fn internal(what: &str, e: sqlx::Error) -> AppError {
    AppError::internal(what, e)
}

/// Serialises every change to who is in the household with the account
/// inserts of the first-run setup (same lock).
pub(crate) async fn lock_users_in_tx(tx: &mut Tx<'_>) -> Result<(), AppError> {
    sqlx::query("LOCK TABLE users IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut **tx)
        .await
        .map(|_| ())
        .map_err(|e| internal("lock users", e))
}

/// Whether an account or an open invitation already uses this email.
pub(crate) async fn email_taken_in_tx(
    tx: &mut Tx<'_>,
    email: &str,
    except_invitation: Option<Uuid>,
) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM users WHERE LOWER(email) = LOWER($1))
             OR EXISTS (SELECT 1 FROM household_invitations
                        WHERE LOWER(email) = LOWER($1) AND status IN ('invited', 'requested')
                          AND ($2::uuid IS NULL OR id <> $2))",
    )
    .bind(email)
    .bind(except_invitation)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| internal("email taken", e))
}

pub(crate) async fn insert_in_tx(
    tx: &mut Tx<'_>,
    user_id: Uuid,
    name: &str,
    email: &str,
    invited_by: Uuid,
    code_hash: &str,
    code_expires_at: DateTime<Utc>,
) -> Result<InvitationRow, AppError> {
    sqlx::query_as::<_, InvitationRow>(&format!(
        "INSERT INTO household_invitations (user_id, name, email, invited_by, code_hash, code_expires_at)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING {COLUMNS}"
    ))
    .bind(user_id)
    .bind(name)
    .bind(email)
    .bind(invited_by)
    .bind(code_hash)
    .bind(code_expires_at)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| internal("insert invitation", e))
}

/// Open invitations (invited or requested, expired or not), oldest first.
pub(crate) async fn list_open(pool: &PgPool) -> Result<Vec<InvitationRow>, AppError> {
    sqlx::query_as::<_, InvitationRow>(&format!(
        "SELECT {COLUMNS} FROM household_invitations
         WHERE status IN ('invited', 'requested')
         ORDER BY created_at, id"
    ))
    .fetch_all(pool)
    .await
    .map_err(|e| internal("list invitations", e))
}

/// An invitation still waiting for its person, by its code.
pub(crate) async fn find_by_live_code(
    pool: &PgPool,
    code_hash: &str,
) -> Result<Option<InvitationRow>, AppError> {
    sqlx::query_as::<_, InvitationRow>(&format!(
        "SELECT {COLUMNS} FROM household_invitations
         WHERE code_hash = $1 AND status = 'invited' AND code_expires_at > now()"
    ))
    .bind(code_hash)
    .fetch_optional(pool)
    .await
    .map_err(|e| internal("find invitation by code", e))
}

pub(crate) async fn lock_in_tx(
    tx: &mut Tx<'_>,
    id: Uuid,
) -> Result<Option<InvitationRow>, AppError> {
    sqlx::query_as::<_, InvitationRow>(&format!(
        "SELECT {COLUMNS} FROM household_invitations WHERE id = $1 FOR UPDATE"
    ))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| internal("lock invitation", e))
}

pub(crate) async fn lock_by_secret_in_tx(
    tx: &mut Tx<'_>,
    secret_hash: &str,
) -> Result<Option<InvitationRow>, AppError> {
    sqlx::query_as::<_, InvitationRow>(&format!(
        "SELECT {COLUMNS} FROM household_invitations WHERE secret_hash = $1 FOR UPDATE"
    ))
    .bind(secret_hash)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| internal("lock invitation by secret", e))
}

/// Spend the code: only an `invited` row with a live code moves to
/// `requested`. False when the code was spent or revoked meanwhile.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn record_request_in_tx(
    tx: &mut Tx<'_>,
    id: Uuid,
    passkey: &serde_json::Value,
    passkey_connection: &serde_json::Value,
    description: &str,
    secret_hash: &str,
    match_number: i16,
    request_expires_at: DateTime<Utc>,
) -> Result<bool, AppError> {
    let r = sqlx::query(
        "UPDATE household_invitations
         SET status = 'requested', passkey = $2, description = $3, secret_hash = $4,
             match_number = $5, number_misses = 0, requested_at = now(), request_expires_at = $6,
             passkey_connection = $7
         WHERE id = $1 AND status = 'invited' AND code_expires_at > now()",
    )
    .bind(id)
    .bind(passkey)
    .bind(description)
    .bind(secret_hash)
    .bind(match_number)
    .bind(request_expires_at)
    .bind(passkey_connection)
    .execute(&mut **tx)
    .await
    .map_err(|e| internal("record join request", e))?;
    Ok(r.rows_affected() == 1)
}

/// Count one wrong number; returns the misses so far.
pub(crate) async fn record_number_miss_in_tx(tx: &mut Tx<'_>, id: Uuid) -> Result<i16, AppError> {
    sqlx::query_scalar(
        "UPDATE household_invitations SET number_misses = number_misses + 1
         WHERE id = $1 RETURNING number_misses",
    )
    .bind(id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| internal("record number miss", e))
}

pub(crate) async fn set_status_in_tx(
    tx: &mut Tx<'_>,
    id: Uuid,
    status: &str,
) -> Result<(), AppError> {
    sqlx::query("UPDATE household_invitations SET status = $2, decided_at = now() WHERE id = $1")
        .bind(id)
        .bind(status)
        .execute(&mut **tx)
        .await
        .map(|_| ())
        .map_err(|e| internal("close invitation", e))
}

pub(crate) async fn mark_approved_in_tx(
    tx: &mut Tx<'_>,
    id: Uuid,
    collect_expires_at: DateTime<Utc>,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE household_invitations
         SET status = 'approved', decided_at = now(), collect_expires_at = $2
         WHERE id = $1",
    )
    .bind(id)
    .bind(collect_expires_at)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(|e| internal("approve invitation", e))
}

pub(crate) async fn mark_collected_in_tx(tx: &mut Tx<'_>, id: Uuid) -> Result<(), AppError> {
    sqlx::query("UPDATE household_invitations SET status = 'collected' WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map(|_| ())
        .map_err(|e| internal("collect invitation", e))
}

pub(crate) async fn insert_user_in_tx(
    tx: &mut Tx<'_>,
    id: Uuid,
    email: &str,
    name: &str,
) -> Result<(), AppError> {
    sqlx::query("INSERT INTO users (id, email, name, is_admin) VALUES ($1, $2, $3, false)")
        .bind(id)
        .bind(email)
        .bind(name)
        .execute(&mut **tx)
        .await
        .map(|_| ())
        .map_err(|e| internal("insert member", e))
}

pub(crate) async fn user_exists_in_tx(tx: &mut Tx<'_>, id: Uuid) -> Result<bool, AppError> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)")
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| internal("user exists", e))
}

/// Find-or-create a group by name and add a member to it, inside `tx`.
/// Returns the group id.
pub(crate) async fn add_to_group_in_tx(
    tx: &mut Tx<'_>,
    group_name: &str,
    user_id: Uuid,
) -> Result<Uuid, AppError> {
    sqlx::query("INSERT INTO groups (name) VALUES ($1) ON CONFLICT (name) DO NOTHING")
        .bind(group_name)
        .execute(&mut **tx)
        .await
        .map_err(|e| internal("create group", e))?;
    let group_id: Uuid = sqlx::query_scalar("SELECT id FROM groups WHERE name = $1")
        .bind(group_name)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| internal("find group", e))?;
    sqlx::query(
        "INSERT INTO group_members (group_id, user_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(group_id)
    .bind(user_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| internal("add group member", e))?;
    Ok(group_id)
}

// ------------------------------------------------------------ members

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct MemberRow {
    pub id: Uuid,
    pub name: Option<String>,
    pub email: String,
    pub is_admin: bool,
    pub created_at: DateTime<Utc>,
}

pub(crate) async fn list_members(pool: &PgPool) -> Result<Vec<MemberRow>, AppError> {
    sqlx::query_as::<_, MemberRow>(
        "SELECT id, name, email, is_admin, created_at FROM users ORDER BY created_at, id",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| internal("list members", e))
}

pub(crate) async fn lock_member_in_tx(
    tx: &mut Tx<'_>,
    id: Uuid,
) -> Result<Option<MemberRow>, AppError> {
    sqlx::query_as::<_, MemberRow>(
        "SELECT id, name, email, is_admin, created_at FROM users WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| internal("lock member", e))
}

/// A permission tuple touched by a removal, for the in-memory mirror.
#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct TupleRow {
    pub id: Uuid,
    pub object_id: Uuid,
    pub relation: String,
    pub subject_type: String,
    pub subject_id: Uuid,
    pub granted_by: Option<Uuid>,
}

/// Give `heir` the `relation` tuple (with `subject_type`) on every
/// object where `member` holds it directly. Objects the heir already
/// holds it on are skipped. Returns the new tuples.
pub(crate) async fn copy_tuples_to_in_tx(
    tx: &mut Tx<'_>,
    subject_type: &str,
    relation: &str,
    member: Uuid,
    heir: Uuid,
) -> Result<Vec<TupleRow>, AppError> {
    sqlx::query_as::<_, TupleRow>(
        "INSERT INTO permissions (object_type, object_id, relation, subject_type, subject_id, granted_by)
         SELECT object_type, object_id, relation, subject_type, $4, $4
         FROM permissions
         WHERE subject_type = $1 AND relation = $2 AND subject_id = $3
         ON CONFLICT (object_id, relation, subject_type, subject_id) DO NOTHING
         RETURNING id, object_id, relation, subject_type, subject_id, granted_by",
    )
    .bind(subject_type)
    .bind(relation)
    .bind(member)
    .bind(heir)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| internal("transfer tuples", e))
}

/// How many objects `member` holds `relation` on directly.
pub(crate) async fn count_owned_in_tx(
    tx: &mut Tx<'_>,
    subject_type: &str,
    relation: &str,
    member: Uuid,
) -> Result<usize, AppError> {
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM permissions WHERE subject_type = $1 AND relation = $2 AND subject_id = $3",
    )
    .bind(subject_type)
    .bind(relation)
    .bind(member)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| internal("count owned", e))?;
    Ok(usize::try_from(n).unwrap_or(0))
}

/// Re-attribute grants `member` made (to anyone but themselves) to `heir`.
pub(crate) async fn reassign_grantor_in_tx(
    tx: &mut Tx<'_>,
    subject_type: &str,
    member: Uuid,
    heir: Uuid,
) -> Result<Vec<TupleRow>, AppError> {
    sqlx::query_as::<_, TupleRow>(
        "UPDATE permissions SET granted_by = $3
         WHERE granted_by = $2 AND NOT (subject_type = $1 AND subject_id = $2)
         RETURNING id, object_id, relation, subject_type, subject_id, granted_by",
    )
    .bind(subject_type)
    .bind(member)
    .bind(heir)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| internal("reassign grantor", e))
}

/// Delete every tuple naming `member` as its subject. Returns their ids.
pub(crate) async fn delete_subject_tuples_in_tx(
    tx: &mut Tx<'_>,
    subject_type: &str,
    member: Uuid,
) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "DELETE FROM permissions WHERE subject_type = $1 AND subject_id = $2 RETURNING id",
    )
    .bind(subject_type)
    .bind(member)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| internal("delete member tuples", e))
}

/// Revoke every live share link `member` created. Returns how many.
pub(crate) async fn revoke_share_tokens_of_in_tx(
    tx: &mut Tx<'_>,
    member: Uuid,
) -> Result<u64, AppError> {
    sqlx::query(
        "UPDATE share_tokens SET revoked_at = now() WHERE created_by = $1 AND revoked_at IS NULL",
    )
    .bind(member)
    .execute(&mut **tx)
    .await
    .map(|r| r.rows_affected())
    .map_err(|e| internal("revoke member share links", e))
}

pub(crate) async fn group_ids_of_in_tx(
    tx: &mut Tx<'_>,
    member: Uuid,
) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar("SELECT group_id FROM group_members WHERE user_id = $1")
        .bind(member)
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| internal("member groups", e))
}

/// What a removal cuts, counted before the account row goes.
#[derive(Debug, Clone, Default, sqlx::FromRow)]
pub(crate) struct CredentialCounts {
    pub sessions: i64,
    pub devices: i64,
    pub passkeys: i64,
    pub app_passwords: i64,
}

pub(crate) async fn credential_counts_in_tx(
    tx: &mut Tx<'_>,
    member: Uuid,
) -> Result<CredentialCounts, AppError> {
    sqlx::query_as::<_, CredentialCounts>(
        "SELECT
           (SELECT COUNT(*) FROM sessions WHERE user_id = $1 AND revoked_at IS NULL AND refresh_expires_at > now()) AS sessions,
           (SELECT COUNT(*) FROM devices WHERE owner_id = $1 AND revoked_at IS NULL) AS devices,
           (SELECT COUNT(*) FROM passkeys WHERE user_id = $1) AS passkeys,
           (SELECT COUNT(*) FROM app_passwords WHERE user_id = $1 AND revoked_at IS NULL) AS app_passwords",
    )
    .bind(member)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| internal("count member credentials", e))
}

/// Delete the account. Its sessions, devices (and their sessions),
/// passkeys, app passwords, recovery links, sign-in requests, group
/// memberships, import sources and calendar subscriptions go with it
/// (`ON DELETE CASCADE`).
pub(crate) async fn delete_user_in_tx(tx: &mut Tx<'_>, member: Uuid) -> Result<(), AppError> {
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(member)
        .execute(&mut **tx)
        .await
        .map(|_| ())
        .map_err(|e| internal("delete member", e))
}

/// editor/run-action-buttons — how a person is written in text (`{me}`):
/// their name, or their email when they have none.
pub(crate) async fn display_name(pool: &PgPool, id: Uuid) -> Result<Option<String>, AppError> {
    sqlx::query_scalar("SELECT COALESCE(NULLIF(btrim(name), ''), email) FROM users WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|e| internal("display name", e))
}
