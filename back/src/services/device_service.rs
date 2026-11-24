//! access/register-devices + access/enforce-device-scope — registered
//! devices.
//!
//! Two kinds:
//! - **Trusted** — a personal device. Pairing it mints an ordinary user
//!   session tagged with the device (`sessions.device_id`): the device
//!   *is* its owner, signed in without a password. Revoking the device
//!   revokes those sessions.
//! - **Restricted** — a permanent display (wall, kitchen tablet).
//!   Pairing it hands over a permanent device token. Its identity is a
//!   `SubjectType::Device` whose `subject_id` is the **device id**, never
//!   the owner's: any code path that mistakes it for a user finds no
//!   tuple and denies (fail-closed).
//!
//! Effective access of a restricted device = what its owner may see ∩
//! its allowlist. The intersection is computed once per request, when
//! the token is resolved (`identity_for_device_token`), and stored in
//! the identity the gates read (`permission_service::ensure_*`).
//!
//! Pairing codes and device tokens are CSPRNG, full-length and stored as
//! HMAC hashes (no rate limiting exists, so no short code). A pairing
//! code is single-use and lives 15 minutes.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::db;
use crate::db::devices::DeviceRow;
use crate::error::AppError;
use crate::services::auth::{
    self, CallerIdentity, DeviceLevel, LoginOutput, SubjectType, hmac_token, random_token,
};
use crate::services::permission_service::{self, PermissionGraph, Relation};
use devotion_shared::models::block::BlockType;

pub const PAIRING_TTL_MINUTES: i64 = 15;
/// Write actions a restricted device can be granted on top of reading
/// its allowlist. Both apply to the allowed databases only.
pub const ACTION_CREATE_ENTRY: &str = "create_entry";
pub const ACTION_UPDATE_ENTRY: &str = "update_entry";
const WRITE_ACTIONS: [&str; 2] = [ACTION_CREATE_ENTRY, ACTION_UPDATE_ENTRY];
const MAX_NAME_CHARS: usize = 80;
const MAX_ALLOWLIST: usize = 100;

const LEVEL_TRUSTED: &str = "trusted";
const LEVEL_RESTRICTED: &str = "restricted";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceKind {
    Trusted,
    Restricted,
}

impl DeviceKind {
    pub fn as_wire_str(self) -> &'static str {
        match self {
            DeviceKind::Trusted => LEVEL_TRUSTED,
            DeviceKind::Restricted => LEVEL_RESTRICTED,
        }
    }

    pub fn from_wire_str(s: &str) -> Option<Self> {
        match s {
            LEVEL_TRUSTED => Some(DeviceKind::Trusted),
            LEVEL_RESTRICTED => Some(DeviceKind::Restricted),
            _ => None,
        }
    }
}

/// What the owner's device list shows. No token, no code: both exist
/// only as hashes.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceView {
    pub id: Uuid,
    pub name: String,
    /// `"trusted"` | `"restricted"`. Unknown stored values are skipped
    /// from lists (wire-string posture), never guessed.
    pub kind: String,
    pub allowed_databases: Vec<Uuid>,
    pub allowed_dashboards: Vec<Uuid>,
    pub allowed_actions: Vec<String>,
    /// `"pending"` (waiting for its pairing link), `"expired"` (the link
    /// ran out before use) or `"paired"`.
    pub status: &'static str,
    pub pairing_expires_at: Option<DateTime<Utc>>,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

fn view(row: DeviceRow) -> DeviceView {
    let status = if row.paired_at.is_some() {
        "paired"
    } else if row.pairing_expires_at.is_some_and(|e| e > Utc::now()) {
        "pending"
    } else {
        "expired"
    };
    DeviceView {
        id: row.id,
        name: row.name,
        kind: row.device_level,
        allowed_databases: row.allowed_databases,
        allowed_dashboards: row.allowed_dashboards,
        allowed_actions: row.allowed_actions,
        status,
        pairing_expires_at: row.pairing_expires_at,
        last_seen_at: row.last_seen_at,
        created_at: row.created_at,
    }
}

pub struct NewDevice {
    pub name: String,
    pub kind: DeviceKind,
    pub allowed_databases: Vec<Uuid>,
    pub allowed_dashboards: Vec<Uuid>,
    pub allowed_actions: Vec<String>,
}

/// Returned once at registration (and at a pairing-link renewal): the
/// raw code only exists here.
pub struct Registered {
    pub device: DeviceView,
    pub raw_code: String,
}

fn clean_name(name: &str) -> Result<String, AppError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::ValidationError(
            "Device name must not be empty".into(),
        ));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(AppError::refused(
            "VALIDATION_ERROR_NAME_TOO_LONG",
            format!("Device name is too long (max {MAX_NAME_CHARS} characters)"),
        )
        .with("max", MAX_NAME_CHARS));
    }
    Ok(name.to_string())
}

fn dedup(ids: Vec<Uuid>) -> Vec<Uuid> {
    let mut out: Vec<Uuid> = Vec::with_capacity(ids.len());
    for id in ids {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// Every allowlisted id must be readable by the owner (404 otherwise,
/// like any unreadable block) and of the right kind.
async fn check_allowlist(
    pool: &PgPool,
    graph: &PermissionGraph,
    owner: &CallerIdentity,
    ids: &[Uuid],
    expected: BlockType,
    noun: &str,
) -> Result<(), AppError> {
    for id in ids {
        permission_service::ensure_can_read(graph, owner, *id).await?;
    }
    let rows = db::blocks::list_blocks_by_ids(pool, ids).await?;
    for id in ids {
        match rows.iter().find(|r| r.id == *id) {
            None => return Err(AppError::NotFound("Block not found".into())),
            Some(r) if r.block_type != expected => {
                return Err(AppError::ValidationError(format!(
                    "Block {id} is not a {noun}"
                )));
            }
            Some(_) => {}
        }
    }
    Ok(())
}

/// A device description that passed every check: what `register` and
/// an approved sign-in request (access/sign-in-without-password) store.
#[derive(Debug, Clone)]
pub struct ValidDevice {
    pub name: String,
    pub kind: DeviceKind,
    pub allowed_databases: Vec<Uuid>,
    pub allowed_dashboards: Vec<Uuid>,
    pub allowed_actions: Vec<String>,
}

/// The rules of a new device: a clean name, a trusted device takes no
/// allowlist, a restricted one needs one the owner can read.
pub async fn validate_new_device(
    pool: &PgPool,
    graph: &PermissionGraph,
    owner: &CallerIdentity,
    input: NewDevice,
) -> Result<ValidDevice, AppError> {
    if owner.subject_type != SubjectType::User {
        return Err(AppError::Unauthorized("INVALID_ACCESS_TOKEN".into()));
    }
    let name = clean_name(&input.name)?;
    let databases = dedup(input.allowed_databases);
    let dashboards = dedup(input.allowed_dashboards);
    let mut actions: Vec<String> = Vec::new();
    for a in input.allowed_actions {
        if !WRITE_ACTIONS.contains(&a.as_str()) {
            return Err(AppError::ValidationError(format!(
                "Unknown device action '{a}'"
            )));
        }
        if !actions.contains(&a) {
            actions.push(a);
        }
    }
    match input.kind {
        DeviceKind::Trusted => {
            // A trusted device is its owner: an allowlist would be a lie.
            if !databases.is_empty() || !dashboards.is_empty() || !actions.is_empty() {
                return Err(AppError::ValidationError(
                    "A trusted device has its owner's access; it takes no allowlist".into(),
                ));
            }
        }
        DeviceKind::Restricted => {
            if databases.is_empty() && dashboards.is_empty() {
                return Err(AppError::ValidationError(
                    "A restricted device needs at least one database or dashboard".into(),
                ));
            }
            if databases.len() + dashboards.len() > MAX_ALLOWLIST {
                return Err(AppError::refused(
                    "VALIDATION_ERROR_ALLOWLIST_TOO_LONG",
                    format!("A device allowlist holds at most {MAX_ALLOWLIST} items"),
                )
                .with("max", MAX_ALLOWLIST));
            }
            if !actions.is_empty() && databases.is_empty() {
                return Err(AppError::refused(
                    "VALIDATION_ERROR_ACTIONS_NEED_DATABASE",
                    "Write actions apply to databases: allow at least one database",
                ));
            }
            check_allowlist(
                pool,
                graph,
                owner,
                &databases,
                BlockType::Collection,
                "database",
            )
            .await?;
            check_allowlist(
                pool,
                graph,
                owner,
                &dashboards,
                BlockType::Dashboard,
                "dashboard",
            )
            .await?;
        }
    }
    Ok(ValidDevice {
        name,
        kind: input.kind,
        allowed_databases: databases,
        allowed_dashboards: dashboards,
        allowed_actions: actions,
    })
}

pub async fn register(
    pool: &PgPool,
    hmac_key: &[u8],
    graph: &PermissionGraph,
    owner: &CallerIdentity,
    input: NewDevice,
) -> Result<Registered, AppError> {
    let valid = validate_new_device(pool, graph, owner, input).await?;
    let raw_code = random_token();
    let expires_at = Utc::now() + Duration::minutes(PAIRING_TTL_MINUTES);
    let row = db::devices::insert_device(
        pool,
        owner.subject_id,
        &valid.name,
        valid.kind.as_wire_str(),
        &valid.allowed_databases,
        &valid.allowed_dashboards,
        &valid.allowed_actions,
        &hmac_token(hmac_key, &raw_code),
        expires_at,
    )
    .await?;
    Ok(Registered {
        device: view(row),
        raw_code,
    })
}

pub async fn list(pool: &PgPool, owner_id: Uuid) -> Result<Vec<DeviceView>, AppError> {
    let rows = db::devices::list_active_by_owner(pool, owner_id).await?;
    Ok(rows
        .into_iter()
        .filter(|r| {
            let known = r.device_level == LEVEL_TRUSTED || r.device_level == LEVEL_RESTRICTED;
            if !known {
                tracing::warn!(
                    "device {} has unknown level '{}'; skipped",
                    r.id,
                    r.device_level
                );
            }
            known
        })
        .map(view)
        .collect())
}

pub async fn rename(
    pool: &PgPool,
    owner_id: Uuid,
    id: Uuid,
    name: &str,
) -> Result<DeviceView, AppError> {
    let name = clean_name(name)?;
    db::devices::rename(pool, id, owner_id, &name)
        .await?
        .map(view)
        .ok_or_else(|| AppError::NotFound("Device not found".into()))
}

/// Cuts the device off at once: its token and pairing code stop
/// matching, its sessions are revoked, and its open subscriptions end
/// at the next event.
pub async fn revoke(pool: &PgPool, owner_id: Uuid, id: Uuid) -> Result<(), AppError> {
    if db::devices::revoke(pool, id, owner_id).await? {
        tracing::info!(device_id = %id, "device revoked");
        Ok(())
    } else {
        Err(AppError::NotFound("Device not found".into()))
    }
}

/// A fresh pairing link for a device that has not paired yet (the first
/// one expired or was lost). A paired device is revoked and re-added
/// instead: re-pairing would hand a second machine the same identity.
pub async fn renew_pairing(
    pool: &PgPool,
    hmac_key: &[u8],
    owner_id: Uuid,
    id: Uuid,
) -> Result<Registered, AppError> {
    let row = db::devices::find_active_owned(pool, id, owner_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Device not found".into()))?;
    if row.paired_at.is_some() {
        return Err(AppError::refused(
            "VALIDATION_ERROR_DEVICE_ALREADY_PAIRED",
            "This device is already paired",
        ));
    }
    let raw_code = random_token();
    let expires_at = Utc::now() + Duration::minutes(PAIRING_TTL_MINUTES);
    if !db::devices::reset_pairing_code(
        pool,
        id,
        owner_id,
        &hmac_token(hmac_key, &raw_code),
        expires_at,
    )
    .await?
    {
        return Err(AppError::NotFound("Device not found".into()));
    }
    let row = db::devices::find_active_owned(pool, id, owner_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Device not found".into()))?;
    Ok(Registered {
        device: view(row),
        raw_code,
    })
}

pub enum Paired {
    /// A user session for the owner, tagged with the device.
    Trusted(LoginOutput),
    /// The permanent token of a restricted device (returned once).
    Restricted {
        device_id: Uuid,
        name: String,
        raw_token: String,
    },
}

/// The credential of a device that just paired: a session of its owner
/// tagged with the device (trusted), or a permanent device token
/// (restricted). `None` for an unknown stored level.
async fn issue_credential_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    hmac_key: &[u8],
    row: &DeviceRow,
) -> Result<Option<Paired>, AppError> {
    Ok(Some(match row.device_level.as_str() {
        LEVEL_TRUSTED => {
            let (access_token, refresh_token, access_expires_at, refresh_expires_at) =
                auth::issue_session(tx, hmac_key, row.owner_id, Some(row.id)).await?;
            let user = auth::user_public(tx, row.owner_id)
                .await?
                .ok_or_else(|| AppError::InternalError("user lookup: no such user".into()))?;
            Paired::Trusted(LoginOutput {
                user,
                access_token,
                refresh_token,
                access_expires_at,
                refresh_expires_at,
            })
        }
        LEVEL_RESTRICTED => {
            let raw_token = random_token();
            db::devices::set_token_hash_in_tx(tx, row.id, &hmac_token(hmac_key, &raw_token))
                .await?;
            Paired::Restricted {
                device_id: row.id,
                name: row.name.clone(),
                raw_token,
            }
        }
        _ => return Ok(None),
    }))
}

/// access/sign-in-without-password — create an already-paired device
/// for `owner_id` and hand over its credential, inside the caller's
/// transaction (the one that closes the approved sign-in request).
pub(crate) async fn create_paired_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    hmac_key: &[u8],
    owner_id: Uuid,
    device: &ValidDevice,
) -> Result<(Uuid, Paired), AppError> {
    let row = db::devices::insert_paired_in_tx(
        tx,
        owner_id,
        &device.name,
        device.kind.as_wire_str(),
        &device.allowed_databases,
        &device.allowed_dashboards,
        &device.allowed_actions,
    )
    .await?;
    let paired = issue_credential_in_tx(tx, hmac_key, &row)
        .await?
        .ok_or_else(|| AppError::internal("create paired device", "unknown device level"))?;
    Ok((row.id, paired))
}

/// Exchange a pairing code (from the link the owner opened on the new
/// device) for that device's credential. Single-use: the code is
/// consumed under the same transaction that issues the credential.
pub async fn pair(pool: &PgPool, hmac_key: &[u8], raw_code: &str) -> Result<Paired, AppError> {
    let invalid = || AppError::Unauthorized("INVALID_PAIRING_CODE".into());
    if raw_code.is_empty() {
        return Err(invalid());
    }
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::InternalError(format!("begin tx: {e}")))?;
    let row = db::devices::take_pairing_code_in_tx(&mut tx, &hmac_token(hmac_key, raw_code))
        .await?
        .ok_or_else(invalid)?;
    let paired = issue_credential_in_tx(&mut tx, hmac_key, &row)
        .await?
        .ok_or_else(invalid)?;
    tx.commit()
        .await
        .map_err(|e| AppError::InternalError(format!("commit tx: {e}")))?;
    tracing::info!(device_id = %row.id, level = %row.device_level, "device paired");
    Ok(paired)
}

/// Resolve a restricted device's permanent token into its identity.
/// `Ok(None)` when the token matches no live device.
///
/// The identity carries the effective scope, already intersected with
/// the owner's current access:
/// - `scoped_blocks` — what the device may read: its allowed databases
///   and dashboards the owner can read (their descendants follow);
/// - `allowed_databases` — what it may write into: its allowed
///   databases the owner can edit, and only when it holds a write
///   action (empty otherwise);
/// - `allowed_dashboards` / `allowed_actions` — as declared.
pub async fn identity_for_device_token(
    pool: &PgPool,
    hmac_key: &[u8],
    graph: &PermissionGraph,
    raw_token: &str,
) -> Result<Option<CallerIdentity>, AppError> {
    if raw_token.is_empty() {
        return Ok(None);
    }
    let Some(row) =
        db::devices::find_active_by_token_hash(pool, &hmac_token(hmac_key, raw_token)).await?
    else {
        return Ok(None);
    };
    if row.device_level != LEVEL_RESTRICTED {
        return Ok(None);
    }
    let mut readable = Vec::new();
    for id in row
        .allowed_databases
        .iter()
        .chain(row.allowed_dashboards.iter())
    {
        if graph.can_access(row.owner_id, *id, Relation::Viewer).await {
            readable.push(*id);
        }
    }
    let mut writable = Vec::new();
    if !row.allowed_actions.is_empty() {
        for id in &row.allowed_databases {
            if graph.can_access(row.owner_id, *id, Relation::Editor).await {
                writable.push(*id);
            }
        }
    }
    db::devices::touch_last_seen(pool, row.id).await?;
    Ok(Some(CallerIdentity {
        subject_id: row.id,
        subject_type: SubjectType::Device,
        device_id: Some(row.id),
        device_level: DeviceLevel::Restricted,
        allowed_databases: Some(writable),
        allowed_dashboards: Some(row.allowed_dashboards),
        allowed_actions: Some(row.allowed_actions),
        scoped_blocks: Some(readable),
        expires_at: None,
        agent: None,
    }))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardRef {
    pub id: Uuid,
    pub title: String,
}

/// What a restricted device learns about itself: its name, what it may
/// do, and the dashboards it can show (those it can still read).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceSelf {
    pub id: Uuid,
    pub name: String,
    pub allowed_actions: Vec<String>,
    pub dashboards: Vec<DashboardRef>,
    /// Its allowed databases it can still read. A wall keeps only these
    /// and its dashboards on the device (platform/work-offline): when one
    /// leaves the list, the wall drops its copy.
    pub databases: Vec<Uuid>,
}

pub async fn describe_self(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller: &CallerIdentity,
) -> Result<DeviceSelf, AppError> {
    let not_found = || AppError::NotFound("Not found".into());
    if caller.subject_type != SubjectType::Device {
        return Err(not_found());
    }
    let id = caller.device_id.ok_or_else(not_found)?;
    let row = db::devices::find_active(pool, id)
        .await?
        .ok_or_else(not_found)?;
    let mut ids = Vec::new();
    for d in &row.allowed_dashboards {
        if permission_service::ensure_can_read(graph, caller, *d)
            .await
            .is_ok()
        {
            ids.push(*d);
        }
    }
    let rows = db::blocks::list_blocks_by_ids(pool, &ids).await?;
    let dashboards = ids
        .iter()
        .filter_map(|d| rows.iter().find(|r| r.id == *d))
        .map(|r| DashboardRef {
            id: r.id,
            title: r
                .properties
                .get("title")
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .to_string(),
        })
        .collect();
    let mut databases = Vec::new();
    for d in &row.allowed_databases {
        if permission_service::ensure_can_read(graph, caller, *d)
            .await
            .is_ok()
        {
            databases.push(*d);
        }
    }
    Ok(DeviceSelf {
        id: row.id,
        name: row.name,
        allowed_actions: row.allowed_actions,
        dashboards,
        databases,
    })
}
