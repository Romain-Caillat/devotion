//! access/enforce-encryption-tiers — a user's wrapped level keys.
//!
//! Each user has two 256-bit keys, generated on the client and never
//! sent in clear: `K_secret` (Secret fields) and `K_yubikey` (YubiKey
//! fields). The server keeps only **wrapped copies** (AES-256-GCM
//! ciphertext) and hands them back to their owner:
//!
//! - `passkey` copies: wrapped under a key derived (HKDF) from the
//!   passkey's WebAuthn PRF output for this row's `salt`. `K_secret` may
//!   be wrapped for any passkey; `K_yubikey` only for a security key.
//!   The copy is bound to **the passkey that answered the step-up**: the
//!   client cannot name another one, so a copy always sits next to the
//!   authenticator that can open it.
//! - `recovery` copies: `K_secret` only, wrapped under Argon2id of the
//!   paper card's words (`kdf` holds the parameters). The paper card
//!   never opens YubiKey fields (decided model). There is one card at a
//!   time: a new card copy replaces the old one in the same transaction.
//!
//! Copies are added in batches of one or two under a single step-up, so
//! one touch of a YubiKey (PRF `first` and `second`, one salt per level)
//! wraps both keys for it. Adding or removing a copy takes a fresh passkey assertion
//! (`StepUpPurpose::ManageKeys`): a stolen session alone cannot plant a
//! copy it could open later, nor delete the copies that open the data.
//! The last copy of a level's current key cannot be removed: it would
//! make every value at that level unreadable, for good.

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use devotion_shared::models::property::ProtectionLevel;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::wrapped_keys::{self as db, NewWrappedKey, WrappedKeyRow};
use crate::error::AppError;
use crate::services::passkey_service::{self, PasskeyState, StepUpProof, StepUpPurpose};

pub const WRAP_ALG: &str = "A256GCM";
/// Copies per user, all levels and versions together: a household-sized
/// number of passkeys times a rotation or two.
const MAX_COPIES: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Authenticator {
    Platform,
    SecurityKey,
}

impl Authenticator {
    fn wire(self) -> &'static str {
        match self {
            Authenticator::Platform => "platform",
            Authenticator::SecurityKey => "security-key",
        }
    }
}

/// Argon2id parameters of a recovery card copy.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Kdf {
    pub alg: String,
    /// Memory in KiB.
    pub m: u32,
    /// Passes.
    pub t: u32,
    /// Lanes.
    pub p: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase", tag = "kind")]
pub enum Wrapper {
    /// Bound to the passkey that answers the step-up.
    #[serde(rename = "passkey")]
    Passkey { authenticator: Authenticator },
    #[serde(rename = "recovery")]
    Recovery { kdf: Kdf },
}

/// One wrapped copy in a `POST /api/keys` batch.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct NewCopy {
    pub level: ProtectionLevel,
    pub key_version: i32,
    pub key_id: String,
    pub wrapper: Wrapper,
    pub alg: String,
    pub salt: String,
    pub iv: String,
    pub ct: String,
}

/// Copies added under one step-up. Every passkey copy in it is bound to
/// the passkey that signed, so one touch of a YubiKey wraps both level
/// keys for it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct NewCopies {
    pub copies: Vec<NewCopy>,
    pub step_up: StepUpProof,
}

/// Copies per batch: both levels for one passkey, or one card.
const MAX_BATCH: usize = 2;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyView {
    pub id: Uuid,
    pub level: String,
    pub key_version: i32,
    pub key_id: String,
    pub wrapper: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub passkey_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credential_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub passkey_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authenticator: Option<String>,
    pub alg: String,
    pub salt: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kdf: Option<serde_json::Value>,
    pub iv: String,
    pub ct: String,
    pub created_at: DateTime<Utc>,
}

fn view(r: WrappedKeyRow) -> CopyView {
    CopyView {
        id: r.id,
        level: r.level,
        key_version: r.key_version,
        key_id: r.key_id,
        wrapper: r.wrapper,
        passkey_id: r.passkey_id,
        credential_id: r.credential_id,
        passkey_name: r.passkey_name,
        authenticator: r.authenticator,
        alg: r.alg,
        salt: r.salt,
        kdf: r.kdf,
        iv: r.iv,
        ct: r.ct,
        created_at: r.created_at,
    }
}

pub async fn list(pool: &PgPool, user_id: Uuid) -> Result<Vec<CopyView>, AppError> {
    Ok(db::list_by_user(pool, user_id)
        .await?
        .into_iter()
        .map(view)
        .collect())
}

fn b64url(s: &str, bytes: std::ops::RangeInclusive<usize>, what: &str) -> Result<(), AppError> {
    let ok = !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && bytes.contains(&(s.len() * 3 / 4));
    if ok {
        Ok(())
    } else {
        Err(AppError::ValidationError(format!(
            "{what} must be base64url of the expected size"
        )))
    }
}

/// Shape checks that need no database.
fn validate_shape(c: &NewCopy) -> Result<(), AppError> {
    if c.alg != WRAP_ALG {
        return Err(AppError::ValidationError(format!(
            "alg must be '{WRAP_ALG}'"
        )));
    }
    if c.key_version < 1 {
        return Err(AppError::ValidationError(
            "keyVersion must be at least 1".into(),
        ));
    }
    b64url(&c.key_id, 16..=16, "keyId")?;
    b64url(&c.salt, 16..=64, "salt")?;
    b64url(&c.iv, 12..=12, "iv")?;
    // A 32-byte key plus the 16-byte GCM tag.
    b64url(&c.ct, 48..=48, "ct")?;
    match &c.wrapper {
        Wrapper::Passkey { authenticator } => {
            if c.level == ProtectionLevel::Yubikey && *authenticator != Authenticator::SecurityKey {
                return Err(AppError::ValidationError(
                    "the YubiKey key can only be wrapped by a security key".into(),
                ));
            }
        }
        Wrapper::Recovery { kdf } => {
            if c.level != ProtectionLevel::Secret {
                return Err(AppError::ValidationError(
                    "the recovery card only wraps the Secret key".into(),
                ));
            }
            // Floors, not tuning: below these the card's KDF is no speed
            // bump at all.
            if kdf.alg != "argon2id"
                || kdf.m < 19 * 1024
                || kdf.t < 2
                || kdf.p < 1
                || kdf.m > 1024 * 1024
                || kdf.t > 64
                || kdf.p > 16
            {
                return Err(AppError::ValidationError(
                    "kdf must be argon2id with m >= 19456 KiB and t >= 2".into(),
                ));
            }
        }
    }
    Ok(())
}

/// Batch rules that need no database: 1 or 2 copies, at most one per
/// level, each with its own salt.
fn validate_batch(copies: &[NewCopy]) -> Result<(), AppError> {
    if copies.is_empty() || copies.len() > MAX_BATCH {
        return Err(AppError::ValidationError(format!(
            "copies must hold 1 to {MAX_BATCH} copies"
        )));
    }
    for c in copies {
        validate_shape(c)?;
    }
    for (i, c) in copies.iter().enumerate() {
        if copies[..i].iter().any(|o| o.level == c.level) {
            return Err(AppError::ValidationError(
                "at most one copy per level in a batch".into(),
            ));
        }
        // One PRF output must never derive both levels' wrapping keys.
        if copies[..i].iter().any(|o| o.salt == c.salt) {
            return Err(AppError::ValidationError(
                "each copy needs its own salt".into(),
            ));
        }
    }
    Ok(())
}

/// The passkey that answered a `manage_keys` step-up.
#[derive(Debug, Clone)]
pub struct Signer {
    pub passkey_id: Uuid,
    pub name: String,
}

/// What `add` stored, and what the audit log says about it.
#[derive(Debug, Clone)]
pub struct Added {
    pub copies: Vec<CopyView>,
    /// A card copy took the place of an older card's.
    pub replaced_card: bool,
    pub signer: Signer,
}

/// What `remove` removed.
#[derive(Debug, Clone)]
pub struct Removed {
    pub copy: CopyView,
    pub signer: Signer,
}

/// Store wrapped copies for the caller, all or none. The step-up is spent
/// after the shape checks (a refused shape costs no gesture).
///
/// A card copy **replaces** the caller's previous card in the same
/// transaction: regenerating the card makes the old words open nothing.
pub async fn add(
    pool: &PgPool,
    passkeys: &PasskeyState,
    user_id: Uuid,
    batch: NewCopies,
) -> Result<Added, AppError> {
    validate_batch(&batch.copies)?;
    let NewCopies { copies, step_up } = batch;
    let (signer, signer_name) = passkey_service::verify_step_up_signer(
        pool,
        passkeys,
        user_id,
        StepUpPurpose::ManageKeys,
        step_up,
    )
    .await?;

    // The YubiKey key only behind a YubiKey: the client says
    // `security-key` (checked in `validate_shape`), and the server refuses
    // a signer whose registration reported Face ID / Touch ID, a phone
    // reached by QR code or a synced passkey (`NOT_A_SECURITY_KEY`). That
    // report is the browser's word, not a proof: this stops an honest
    // mistake the client cannot see (a phone by QR code answers as
    // `cross-platform`), not a hostile client. A passkey whose mode was
    // never recorded (registered before migration 044) is accepted, as
    // before. Checked once the signer is known, so the gesture is spent;
    // existing copies are never touched.
    if copies.iter().any(|c| {
        c.level == ProtectionLevel::Yubikey && matches!(c.wrapper, Wrapper::Passkey { .. })
    }) {
        let connection = passkey_service::connection_of(pool, user_id, signer).await?;
        if let Some(why) = connection.not_a_security_key() {
            tracing::info!(passkey_id = %signer, reason = why, "YubiKey key copy refused");
            return Err(AppError::Forbidden("NOT_A_SECURITY_KEY".into()));
        }
    }

    let mut tx = pool.begin().await?;
    if !db::lock_user_in_tx(&mut tx, user_id).await? {
        return Err(AppError::NotFound("User not found".into()));
    }
    let existing = db::list_by_user_in_tx(&mut tx, user_id).await?;
    let adds_card = copies
        .iter()
        .any(|c| matches!(c.wrapper, Wrapper::Recovery { .. }));
    let old_cards: Vec<Uuid> = if adds_card {
        existing
            .iter()
            .filter(|r| r.wrapper == "recovery")
            .map(|r| r.id)
            .collect()
    } else {
        Vec::new()
    };
    if existing.len() - old_cards.len() + copies.len() > MAX_COPIES {
        return Err(AppError::Forbidden("KEY_COPIES_LIMIT".into()));
    }
    for c in &copies {
        let level_wire = c.level.as_wire_str();
        // One key per version (every copy of a version wraps the same
        // key), and a key id belongs to one version (a rotation brings a
        // new key).
        if existing
            .iter()
            .filter(|r| r.level == level_wire)
            .any(|r| (r.key_version == c.key_version) != (r.key_id == c.key_id))
        {
            return Err(AppError::Forbidden("KEY_ID_MISMATCH".into()));
        }
    }
    for id in &old_cards {
        db::delete_in_tx(&mut tx, user_id, *id).await?;
    }
    let mut ids = Vec::with_capacity(copies.len());
    for c in copies {
        let NewCopy {
            level,
            key_version,
            key_id,
            wrapper,
            alg,
            salt,
            iv,
            ct,
        } = c;
        let (wrapper_wire, passkey_id, authenticator, kdf) = match wrapper {
            Wrapper::Passkey { authenticator } => {
                ("passkey", Some(signer), Some(authenticator.wire()), None)
            }
            Wrapper::Recovery { kdf } => (
                "recovery",
                None,
                None,
                Some(
                    serde_json::to_value(kdf)
                        .map_err(|e| AppError::internal("serialize kdf", e))?,
                ),
            ),
        };
        let id = db::insert_in_tx(
            &mut tx,
            &NewWrappedKey {
                user_id,
                level: level.as_wire_str(),
                key_version,
                key_id: &key_id,
                wrapper: wrapper_wire,
                passkey_id,
                authenticator,
                alg: &alg,
                salt: &salt,
                kdf: kdf.as_ref(),
                iv: &iv,
                ct: &ct,
            },
        )
        .await?
        .ok_or_else(|| AppError::Forbidden("KEY_COPY_EXISTS".into()))?;
        ids.push(id);
    }
    tx.commit().await?;
    let all = list(pool, user_id).await?;
    Ok(Added {
        copies: ids
            .iter()
            .filter_map(|id| all.iter().find(|c| c.id == *id))
            .cloned()
            .collect(),
        replaced_card: !old_cards.is_empty(),
        signer: Signer {
            passkey_id: signer,
            name: signer_name,
        },
    })
}

/// Remove one of the caller's copies. Someone else's id is a 404, like a
/// missing one. The last copy of a level's newest key is refused
/// (`LAST_KEY_COPY`): nothing could open that level's values any more.
pub async fn remove(
    pool: &PgPool,
    passkeys: &PasskeyState,
    user_id: Uuid,
    id: Uuid,
    step_up: StepUpProof,
) -> Result<Removed, AppError> {
    // Checked before the gesture is spent, and again under the lock.
    check_removable(&db::list_by_user(pool, user_id).await?, id)?;
    let (signer, signer_name) = passkey_service::verify_step_up_signer(
        pool,
        passkeys,
        user_id,
        StepUpPurpose::ManageKeys,
        step_up,
    )
    .await?;
    let mut tx = pool.begin().await?;
    if !db::lock_user_in_tx(&mut tx, user_id).await? {
        return Err(AppError::NotFound("User not found".into()));
    }
    let target = check_removable(&db::list_by_user_in_tx(&mut tx, user_id).await?, id)?;
    if !db::delete_in_tx(&mut tx, user_id, id).await? {
        return Err(AppError::NotFound(format!("Key copy {id} not found")));
    }
    tx.commit().await?;
    Ok(Removed {
        copy: view(target),
        signer: Signer {
            passkey_id: signer,
            name: signer_name,
        },
    })
}

/// The copy `id`, when removing it leaves its level openable.
fn check_removable(rows: &[WrappedKeyRow], id: Uuid) -> Result<WrappedKeyRow, AppError> {
    let target = rows
        .iter()
        .find(|r| r.id == id)
        .ok_or_else(|| AppError::NotFound(format!("Key copy {id} not found")))?;
    let newest = rows
        .iter()
        .filter(|r| r.level == target.level)
        .map(|r| r.key_version)
        .max();
    if Some(target.key_version) != newest {
        return Ok(target.clone());
    }
    let others: HashSet<Uuid> = rows
        .iter()
        .filter(|r| r.level == target.level && r.key_version == target.key_version && r.id != id)
        .map(|r| r.id)
        .collect();
    if others.is_empty() {
        return Err(AppError::Forbidden("LAST_KEY_COPY".into()));
    }
    Ok(target.clone())
}

/// The newest key version of each level that has copies.
fn newest_versions(rows: &[WrappedKeyRow]) -> std::collections::HashMap<&str, i32> {
    let mut out = std::collections::HashMap::new();
    for r in rows {
        let e = out.entry(r.level.as_str()).or_insert(r.key_version);
        if r.key_version > *e {
            *e = r.key_version;
        }
    }
    out
}

/// Called inside a transaction that deletes a passkey (its copies go by
/// FK cascade), with the copies as they were before: refuses
/// `LAST_KEY_COPY` when a level's newest key would be left with no copy.
pub async fn ensure_copies_survive_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    before: &[WrappedKeyRow],
) -> Result<(), AppError> {
    let after = db::list_by_user_in_tx(tx, user_id).await?;
    for (level, version) in newest_versions(before) {
        if !after
            .iter()
            .any(|r| r.level == level && r.key_version == version)
        {
            return Err(AppError::Forbidden("LAST_KEY_COPY".into()));
        }
    }
    Ok(())
}

// ---------------- Audit log ----------------
//
// What the journal keeps of a copy: who holds it (a passkey, by id and
// name, or the paper card), its level and key version, and which passkey
// approved the gesture. Never its salt, IV, ciphertext, KDF parameters or
// key id: the details are built field by field, never by serializing a
// `CopyView`.

fn holder_of(c: &CopyView) -> &'static str {
    if c.wrapper == "recovery" {
        "recovery_card"
    } else {
        "passkey"
    }
}

fn journal_copy(c: &CopyView) -> Value {
    json!({ "id": c.id, "level": c.level, "keyVersion": c.key_version })
}

fn holder_details(c: &CopyView, signer: &Signer) -> Value {
    let mut details = json!({
        "holder": holder_of(c),
        "approvedWithId": signer.passkey_id,
        "approvedWith": signer.name,
    });
    if let (Some(id), Some(name)) = (c.passkey_id, c.passkey_name.as_deref()) {
        details["passkeyId"] = json!(id);
        details["passkey"] = json!(name);
    }
    details
}

/// Details of a `key_copies_added` or `recovery_card_replaced` event:
/// one batch, so one holder.
pub fn added_details(added: &Added) -> Value {
    let Some(first) = added.copies.first() else {
        return json!({ "copies": [] });
    };
    let mut details = holder_details(first, &added.signer);
    details["copies"] = json!(added.copies.iter().map(journal_copy).collect::<Vec<_>>());
    details
}

/// Details of a `key_copy_removed` event.
pub fn removed_details(removed: &Removed) -> Value {
    let mut details = holder_details(&removed.copy, &removed.signer);
    details["copies"] = json!([journal_copy(&removed.copy)]);
    details
}
