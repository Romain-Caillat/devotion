//! access/sign-in-without-password — passkeys (WebAuthn).
//!
//! A passkey is a key pair held by the authenticator (Face ID / Touch ID
//! through the platform, or a YubiKey); the server keeps the public half
//! only (`passkeys.passkey`). **User verification is required** on every
//! ceremony: the biometric, or the key's PIN, not a mere touch.
//!
//! Ceremonies (a challenge handed out, then the signed answer) are kept
//! **server-side, in memory**, like the setup code and the throttle:
//! - each has a random id, lives 5 minutes and is taken out on first use
//!   (a replayed answer finds nothing);
//! - each is bound to its purpose, and to the user (and sign-in request)
//!   it was issued for: a sign-in assertion never passes as an approval,
//!   an approval for one request never approves another;
//! - the table is capped, so unauthenticated starts cannot grow it.
//!
//! Relying party: `DEVOTION_WEBAUTHN_RP_ID` / `DEVOTION_WEBAUTHN_ORIGINS`
//! (default: the frontend origin and its host), see `docs/passkeys.md`.
//! Passkeys are bound to that domain: changing it means registering them
//! again. When the configuration is unusable passkeys are off (routes
//! answer 404 `PASSKEYS_UNAVAILABLE`): only an already trusted device
//! stays signed in, so the server logs a warning at boot.
//!
//! Registration asks for a **discoverable** credential (resident key),
//! so signing in needs no email: the authenticator says whose it is.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;
use webauthn_rs::prelude::{
    CreationChallengeResponse, DiscoverableAuthentication, DiscoverableKey, Passkey,
    PasskeyAuthentication, PasskeyRegistration, PublicKeyCredential, RegisterPublicKeyCredential,
    RequestChallengeResponse, Url, Webauthn, WebauthnBuilder,
};
use webauthn_rs_proto::{AuthenticatorTransport, ResidentKeyRequirement};

use crate::config::Config;
use crate::db;
use crate::error::AppError;
use crate::services::auth::{self, LoginOutput};

// Longer than the browser's own 5-minute prompt (webauthn-rs default),
// so an answer given at the last second of the prompt is not refused
// as expired; setting a security key's PIN inside the prompt takes time.
const CEREMONY_TTL: Duration = Duration::from_secs(10 * 60);
const MAX_CEREMONIES: usize = 10_000;
const MAX_NAME_CHARS: usize = 80;
const RP_NAME: &str = "Devotion";

/// What a step-up assertion is for. Checked on use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepUpPurpose {
    /// Approving one new-device sign-in request.
    Approve(Uuid),
    /// Adding another passkey to an account that already has one.
    AddPasskey,
    /// Letting one invited person into the household
    /// (access/manage-household): the invitation's id.
    ApproveMember(Uuid),
    /// access/enforce-encryption-tiers — adding or removing a wrapped copy
    /// of a level key. On add, the passkey that answers is the one the
    /// copy is bound to.
    ManageKeys,
    /// access/enforce-encryption-tiers — lowering a column's protection
    /// (to ordinary, or YubiKey to Secret).
    LowerProtection,
}

enum CeremonyKind {
    /// A signed-in user adding a passkey.
    Register {
        user_id: Uuid,
        state: PasskeyRegistration,
    },
    /// The first-run setup creating the owner with a passkey.
    Setup {
        user_id: Uuid,
        email: String,
        state: PasskeyRegistration,
    },
    /// A recovery link letting a browser register a new passkey.
    Recover {
        user_id: Uuid,
        link_id: Uuid,
        state: PasskeyRegistration,
    },
    /// An invited person registering the passkey of their future
    /// account (access/manage-household).
    Join {
        invitation_id: Uuid,
        user_id: Uuid,
        state: PasskeyRegistration,
    },
    /// Signing in with a passkey (no email: discoverable).
    SignIn { state: DiscoverableAuthentication },
    /// A fresh assertion from a signed-in user, for one purpose.
    StepUp {
        user_id: Uuid,
        purpose: StepUpPurpose,
        state: PasskeyAuthentication,
    },
    /// access/sign-in-from-app — a passkey sign-in made in the system
    /// sheet for the installed app: its one-time code, bound to the
    /// SHA-256 of a secret only the app holds.
    AppCode {
        user_id: Uuid,
        passkey_name: String,
        challenge: String,
    },
}

struct Ceremony {
    kind: CeremonyKind,
    expires: Instant,
}

struct Inner {
    webauthn: Option<Webauthn>,
    ceremonies: Mutex<HashMap<String, Ceremony>>,
}

/// The server's relying party plus its pending ceremonies. Cheap to clone.
#[derive(Clone)]
pub struct PasskeyState {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for PasskeyState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasskeyState")
            .field("enabled", &self.inner.webauthn.is_some())
            .finish_non_exhaustive()
    }
}

/// A challenge for the browser, and the id to answer it under.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Challenge<T: Serialize> {
    pub ceremony_id: String,
    pub options: T,
}

/// The answer to a step-up challenge, sent along with the action it
/// authorizes.
#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct StepUpProof {
    pub ceremony_id: String,
    pub credential: PublicKeyCredential,
}

/// access/enforce-encryption-tiers — a registration answer in the
/// browser's own JSON shape (`PublicKeyCredential.toJSON()`): what
/// webauthn-rs verifies, plus `authenticatorAttachment`, which
/// webauthn-rs's type has no field for (it would drop it silently). An
/// attachment value this version does not know is kept as unknown.
#[derive(Debug)]
pub struct NewCredential {
    pub credential: RegisterPublicKeyCredential,
    pub attachment: Option<String>,
}

impl<'de> Deserialize<'de> for NewCredential {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(d)?;
        let attachment = value
            .get("authenticatorAttachment")
            .and_then(serde_json::Value::as_str)
            .filter(|a| matches!(*a, "platform" | "cross-platform"))
            .map(str::to_string);
        let credential = serde_json::from_value(value).map_err(serde::de::Error::custom)?;
        Ok(Self {
            credential,
            attachment,
        })
    }
}

/// access/enforce-encryption-tiers — how a passkey is reached, as the
/// browser and the authenticator **reported** it at registration
/// (`passkeys.attachment`, `transports`, `aaguid`, `backup_eligible`).
/// Every field is `None` when not reported, which is the case of every
/// passkey registered before migration 044.
///
/// Nothing in it is proven: Devotion asks for the "none" attestation, so
/// no manufacturer key signs it. An honest browser reports it truthfully;
/// a hostile client can claim anything. What it buys is
/// `not_a_security_key`: stopping an honest mistake (the YubiKey key
/// wrapped by a phone reached by QR code, which the client alone cannot
/// tell from a YubiKey), not an attacker.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    /// `platform` (this device's own authenticator) or `cross-platform`
    /// (a security key, or a phone reached by QR code).
    pub attachment: Option<String>,
    /// `usb`, `nfc`, `ble`, `internal`, `hybrid`.
    pub transports: Option<Vec<String>>,
    /// The authenticator model; `None` when the browser blanked it.
    pub aaguid: Option<Uuid>,
    /// The authenticator said the credential may be synced between
    /// devices (WebAuthn BE flag). A YubiKey's never is.
    pub backup_eligible: Option<bool>,
}

/// Authenticator data flags (W3C WebAuthn, "Authenticator Data").
const FLAG_BACKUP_ELIGIBLE: u8 = 0x08;
const FLAG_ATTESTED_CREDENTIAL: u8 = 0x40;

/// The flags byte and the AAGUID of a registration's authenticator data:
/// `rpIdHash (32) | flags (1) | signCount (4) | aaguid (16) | ...`, under
/// the `authData` key of the CBOR attestation object. `None` when it does
/// not parse (webauthn-rs has refused the registration then anyway).
fn authenticator_data_facts(attestation_object: &[u8]) -> Option<(u8, Option<Uuid>)> {
    use serde_cbor_2::Value;
    let Value::Map(map) = serde_cbor_2::from_slice::<Value>(attestation_object).ok()? else {
        return None;
    };
    let auth_data = map.iter().find_map(|(k, v)| match (k, v) {
        (Value::Text(k), Value::Bytes(b)) if k == "authData" => Some(b),
        _ => None,
    })?;
    let flags = *auth_data.get(32)?;
    let aaguid = if flags & FLAG_ATTESTED_CREDENTIAL != 0 {
        auth_data
            .get(37..53)
            .and_then(|b| Uuid::from_slice(b).ok())
            .filter(|u| !u.is_nil())
    } else {
        None
    };
    Some((flags, aaguid))
}

fn transport_wire(t: &AuthenticatorTransport) -> Option<&'static str> {
    match t {
        AuthenticatorTransport::Usb => Some("usb"),
        AuthenticatorTransport::Nfc => Some("nfc"),
        AuthenticatorTransport::Ble => Some("ble"),
        AuthenticatorTransport::Internal => Some("internal"),
        AuthenticatorTransport::Hybrid => Some("hybrid"),
        _ => None,
    }
}

impl Connection {
    /// What a registration reported.
    pub fn reported(new: &NewCredential) -> Self {
        let facts = authenticator_data_facts(new.credential.response.attestation_object.as_ref());
        Self {
            attachment: new.attachment.clone(),
            transports: new.credential.response.transports.as_ref().map(|ts| {
                ts.iter()
                    .filter_map(transport_wire)
                    .map(String::from)
                    .collect()
            }),
            aaguid: facts.and_then(|(_, aaguid)| aaguid),
            backup_eligible: facts.map(|(flags, _)| flags & FLAG_BACKUP_ELIGIBLE != 0),
        }
    }

    /// Why this passkey is known **not** to be a YubiKey, or `None` when
    /// nothing reported says so. Unknown is accepted, as before migration
    /// 044 (the owner is never blocked by a passkey whose mode was never
    /// recorded; the client's own check still applies). A YubiKey is a
    /// roaming key (`cross-platform`), reached by USB, NFC or Bluetooth,
    /// whose credentials never sync.
    pub fn not_a_security_key(&self) -> Option<&'static str> {
        if self.attachment.as_deref() == Some("platform") {
            return Some("platform authenticator");
        }
        let has = |t: &str| self.transports.iter().flatten().any(|x| x == t);
        if has("internal") {
            return Some("built-in authenticator");
        }
        if has("hybrid") {
            return Some("phone reached by QR code");
        }
        if self.backup_eligible == Some(true) {
            return Some("synced passkey");
        }
        None
    }
}

/// What the account's passkey list shows. Never the key material.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyView {
    pub id: Uuid,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

fn view(row: db::passkeys::PasskeyRow) -> PasskeyView {
    PasskeyView {
        id: row.id,
        name: row.name,
        created_at: row.created_at,
        last_used_at: row.last_used_at,
    }
}

fn unavailable() -> AppError {
    AppError::NotFound("PASSKEYS_UNAVAILABLE".into())
}

/// Every failed or unknown ceremony answer looks the same.
fn invalid_passkey() -> AppError {
    AppError::Unauthorized("INVALID_PASSKEY".into())
}

pub(crate) fn credential_key(raw: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw)
}

impl PasskeyState {
    /// A relying party for `rp_id`, used from `origins` (the first is
    /// the primary one).
    pub fn new(rp_id: &str, origins: &[String]) -> Result<Self, String> {
        let urls: Vec<Url> = origins
            .iter()
            .map(|o| Url::parse(o).map_err(|e| format!("origin '{o}': {e}")))
            .collect::<Result<_, _>>()?;
        let first = urls.first().ok_or("no origin")?;
        let mut builder = WebauthnBuilder::new(rp_id, first)
            .map_err(|e| format!("relying party '{rp_id}' for '{first}': {e}"))?
            .rp_name(RP_NAME);
        for extra in &urls[1..] {
            builder = builder.append_allowed_origin(extra);
        }
        let webauthn = builder.build().map_err(|e| format!("relying party: {e}"))?;
        Ok(Self::with(Some(webauthn)))
    }

    /// Passkeys off (no usable relying party).
    pub fn disabled() -> Self {
        Self::with(None)
    }

    fn with(webauthn: Option<Webauthn>) -> Self {
        Self {
            inner: Arc::new(Inner {
                webauthn,
                ceremonies: Mutex::new(HashMap::new()),
            }),
        }
    }

    /// From `DEVOTION_WEBAUTHN_*`, falling back to the frontend origin.
    /// A bad configuration turns passkeys off with a warning; it never
    /// stops the server (signed-in devices, CalDAV and backups keep
    /// working while the address is fixed).
    pub fn from_config(config: &Config) -> Self {
        let origins = config.resolve_webauthn_origins();
        let rp_id = config.webauthn_rp_id.clone().or_else(|| {
            origins
                .first()
                .and_then(|o| Url::parse(o).ok())
                .and_then(|u| u.host_str().map(str::to_string))
        });
        let Some(rp_id) = rp_id else {
            tracing::warn!(
                "passkeys disabled: no relying party id could be derived; set DEVOTION_WEBAUTHN_RP_ID"
            );
            return Self::disabled();
        };
        match Self::new(&rp_id, &origins) {
            Ok(state) => {
                tracing::info!(rp_id = %rp_id, origins = ?origins, "passkeys enabled");
                state
            }
            Err(e) => {
                tracing::warn!(
                    "passkeys disabled: {e}. Set DEVOTION_WEBAUTHN_RP_ID and DEVOTION_WEBAUTHN_ORIGINS (see docs/passkeys.md)"
                );
                Self::disabled()
            }
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.inner.webauthn.is_some()
    }

    fn webauthn(&self) -> Result<&Webauthn, AppError> {
        self.inner.webauthn.as_ref().ok_or_else(unavailable)
    }

    fn put(&self, kind: CeremonyKind) -> Result<String, AppError> {
        self.put_for(kind, CEREMONY_TTL)
    }

    fn put_for(&self, kind: CeremonyKind, ttl: Duration) -> Result<String, AppError> {
        let now = Instant::now();
        let mut map = self.inner.ceremonies.lock().expect("ceremony lock");
        if map.len() >= MAX_CEREMONIES {
            map.retain(|_, c| c.expires > now);
            if map.len() >= MAX_CEREMONIES {
                tracing::warn!("passkey ceremony table full; refusing a new challenge");
                return Err(AppError::TooManyRequests {
                    retry_after_secs: 30,
                });
            }
        }
        let id = auth::random_token();
        map.insert(
            id.clone(),
            Ceremony {
                kind,
                expires: now + ttl,
            },
        );
        Ok(id)
    }

    /// Single use: the ceremony leaves the table whatever happens next.
    fn take(&self, id: &str) -> Option<CeremonyKind> {
        let mut map = self.inner.ceremonies.lock().expect("ceremony lock");
        // Logged because the client only sees INVALID_PASSKEY: without
        // this line a refused ceremony leaves no trace in the server log.
        let Some(c) = map.remove(id) else {
            tracing::info!("passkey ceremony refused: unknown or already used");
            return None;
        };
        if c.expires <= Instant::now() {
            tracing::info!("passkey ceremony refused: expired");
            return None;
        }
        Some(c.kind)
    }
}

fn clean_name(name: &str) -> Result<String, AppError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::refused(
            "VALIDATION_ERROR_NAME_EMPTY",
            "Passkey name must not be empty",
        ));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(AppError::refused(
            "VALIDATION_ERROR_NAME_TOO_LONG",
            format!("Passkey name is too long (max {MAX_NAME_CHARS} characters)"),
        )
        .with("max", MAX_NAME_CHARS));
    }
    Ok(name.to_string())
}

fn parse_passkey(row: &db::passkeys::PasskeyRow) -> Option<Passkey> {
    match serde_json::from_value::<Passkey>(row.passkey.clone()) {
        Ok(p) => Some(p),
        Err(e) => {
            tracing::warn!(passkey_id = %row.id, "stored passkey does not parse ({e}); skipped");
            None
        }
    }
}

/// Registration options that ask for a discoverable credential, so a
/// YubiKey signs in on a new device without anyone typing an email.
fn creation_options(
    webauthn: &Webauthn,
    user_id: Uuid,
    email: &str,
    exclude: Vec<webauthn_rs::prelude::CredentialID>,
) -> Result<(CreationChallengeResponse, PasskeyRegistration), AppError> {
    let exclude = (!exclude.is_empty()).then_some(exclude);
    let (mut ccr, state) = webauthn
        .start_passkey_registration(user_id, email, email, exclude)
        .map_err(|e| AppError::internal("start passkey registration", e))?;
    if let Some(sel) = ccr.public_key.authenticator_selection.as_mut() {
        sel.resident_key = Some(ResidentKeyRequirement::Required);
        sel.require_resident_key = true;
    }
    Ok((ccr, state))
}

async fn user_passkeys(
    pool: &PgPool,
    user_id: Uuid,
) -> Result<Vec<(db::passkeys::PasskeyRow, Passkey)>, AppError> {
    Ok(db::passkeys::list_by_user(pool, user_id)
        .await?
        .into_iter()
        .filter_map(|r| parse_passkey(&r).map(|p| (r, p)))
        .collect())
}

async fn email_of(pool: &PgPool, user_id: Uuid) -> Result<String, AppError> {
    sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| AppError::internal("user lookup", e))?
        .ok_or_else(|| AppError::Unauthorized("INVALID_ACCESS_TOKEN".into()))
}

// ------------------------------------------------------------ management

pub async fn list(pool: &PgPool, user_id: Uuid) -> Result<Vec<PasskeyView>, AppError> {
    Ok(db::passkeys::list_by_user(pool, user_id)
        .await?
        .into_iter()
        .map(view)
        .collect())
}

/// Start adding a passkey to a signed-in account. An account that
/// already has one must prove it holds one now (`step_up`): a stolen
/// session alone must not be able to plant a lasting way in.
pub async fn begin_registration(
    pool: &PgPool,
    state: &PasskeyState,
    user_id: Uuid,
    step_up: Option<StepUpProof>,
) -> Result<Challenge<CreationChallengeResponse>, AppError> {
    let webauthn = state.webauthn()?;
    let existing = user_passkeys(pool, user_id).await?;
    if !existing.is_empty() {
        let proof = step_up.ok_or_else(|| AppError::Forbidden("STEP_UP_REQUIRED".into()))?;
        verify_step_up(pool, state, user_id, StepUpPurpose::AddPasskey, proof).await?;
    }
    let email = email_of(pool, user_id).await?;
    let exclude = existing.iter().map(|(_, p)| p.cred_id().clone()).collect();
    let (options, reg) = creation_options(webauthn, user_id, &email, exclude)?;
    let ceremony_id = state.put(CeremonyKind::Register {
        user_id,
        state: reg,
    })?;
    Ok(Challenge {
        ceremony_id,
        options,
    })
}

pub async fn finish_registration(
    pool: &PgPool,
    state: &PasskeyState,
    user_id: Uuid,
    ceremony_id: &str,
    new: &NewCredential,
    name: &str,
) -> Result<PasskeyView, AppError> {
    let credential = &new.credential;
    let webauthn = state.webauthn()?;
    let name = clean_name(name)?;
    // A signed-in caller: a refused answer is a 403, never a 401, which
    // the client would read as an expired session and sign out.
    let refused = || AppError::Forbidden("INVALID_PASSKEY".into());
    let reg = match state.take(ceremony_id) {
        Some(CeremonyKind::Register {
            user_id: owner,
            state,
        }) if owner == user_id => state,
        _ => return Err(refused()),
    };
    let passkey = webauthn
        .finish_passkey_registration(credential, &reg)
        .map_err(|e| {
            tracing::info!("passkey registration refused: {e}");
            refused()
        })?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin tx", e))?;
    let row = insert_passkey_in_tx(
        &mut tx,
        user_id,
        &passkey,
        &Connection::reported(new),
        &name,
    )
    .await?;
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit tx", e))?;
    Ok(view(row))
}

pub(crate) async fn insert_passkey_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    passkey: &Passkey,
    connection: &Connection,
    name: &str,
) -> Result<db::passkeys::PasskeyRow, AppError> {
    let json =
        serde_json::to_value(passkey).map_err(|e| AppError::internal("serialize passkey", e))?;
    // A credential already registered (to this account or another one)
    // is refused: one authenticator credential is one person's.
    db::passkeys::insert_in_tx(
        tx,
        user_id,
        &credential_key(passkey.cred_id().as_ref()),
        &json,
        name,
        0,
        &db::passkeys::NewConnection {
            attachment: connection.attachment.as_deref(),
            transports: connection.transports.as_deref(),
            aaguid: connection.aaguid,
            backup_eligible: connection.backup_eligible,
        },
    )
    .await?
    .ok_or_else(|| {
        AppError::refused(
            "VALIDATION_ERROR_PASSKEY_ALREADY_REGISTERED",
            "This passkey is already registered.",
        )
    })
}

pub async fn rename(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
    name: &str,
) -> Result<PasskeyView, AppError> {
    let name = clean_name(name)?;
    db::passkeys::rename(pool, id, user_id, &name)
        .await?
        .map(view)
        .ok_or_else(|| AppError::NotFound("Passkey not found".into()))
}

/// A removed passkey, for the audit log: its name and the key copies
/// that went with it (level and version only).
#[derive(Debug, Clone)]
pub struct RemovedPasskey {
    pub name: String,
    pub key_copies: Vec<(String, i32)>,
}

/// Remove a passkey. The last one never goes: without it the account
/// has no way in but a recovery link from the server's command line.
pub async fn remove(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<RemovedPasskey, AppError> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin tx", e))?;
    // Serialises removals on one account: two parallel deletes of its
    // last two passkeys cannot both see "one left".
    if !db::passkeys::lock_user_in_tx(&mut tx, user_id).await? {
        return Err(AppError::NotFound("Passkey not found".into()));
    }
    // access/enforce-encryption-tiers — the passkey's wrapped key copies
    // go with it (FK cascade); refuse if they were the last way to open a
    // level (the same users row lock serialises key changes).
    let copies_before = db::wrapped_keys::list_by_user_in_tx(&mut tx, user_id).await?;
    let name = db::passkeys::delete_in_tx(&mut tx, id, user_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Passkey not found".into()))?;
    if db::passkeys::count_in_tx(&mut tx, user_id).await? == 0 {
        return Err(AppError::Forbidden("LAST_PASSKEY".into()));
    }
    crate::services::key_service::ensure_copies_survive_in_tx(&mut tx, user_id, &copies_before)
        .await?;
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit tx", e))?;
    let key_copies = copies_before
        .into_iter()
        .filter(|c| c.passkey_id == Some(id))
        .map(|c| (c.level, c.key_version))
        .collect();
    Ok(RemovedPasskey { name, key_copies })
}

/// The recorded connection of one of `user_id`'s passkeys (all `None`
/// when it was never reported, or the passkey is gone).
pub async fn connection_of(
    pool: &PgPool,
    user_id: Uuid,
    passkey_id: Uuid,
) -> Result<Connection, AppError> {
    Ok(db::passkeys::connection_of(pool, user_id, passkey_id)
        .await?
        .map(|c| Connection {
            attachment: c.attachment,
            transports: c.transports,
            aaguid: c.aaguid,
            backup_eligible: c.backup_eligible,
        })
        .unwrap_or_default())
}

// ------------------------------------------------------------ first-run setup

/// Start creating the owner account with a passkey. The setup code has
/// been checked by the caller; the account id is chosen now (it is the
/// passkey's user handle) and created only when the passkey comes back.
pub fn begin_setup(
    state: &PasskeyState,
    email: &str,
) -> Result<Challenge<CreationChallengeResponse>, AppError> {
    let webauthn = state.webauthn()?;
    let user_id = Uuid::new_v4();
    let (options, reg) = creation_options(webauthn, user_id, email, Vec::new())?;
    let ceremony_id = state.put(CeremonyKind::Setup {
        user_id,
        email: email.to_string(),
        state: reg,
    })?;
    Ok(Challenge {
        ceremony_id,
        options,
    })
}

/// The verified passkey of a setup ceremony, with the account it is for.
pub struct SetupPasskey {
    pub user_id: Uuid,
    pub email: String,
    pub passkey: Passkey,
    pub connection: Connection,
}

pub fn finish_setup(
    state: &PasskeyState,
    ceremony_id: &str,
    new: &NewCredential,
) -> Result<SetupPasskey, AppError> {
    let webauthn = state.webauthn()?;
    let credential = &new.credential;
    let (user_id, email, reg) = match state.take(ceremony_id) {
        Some(CeremonyKind::Setup {
            user_id,
            email,
            state,
        }) => (user_id, email, state),
        _ => return Err(invalid_passkey()),
    };
    let passkey = webauthn
        .finish_passkey_registration(credential, &reg)
        .map_err(|e| {
            tracing::info!("setup passkey refused: {e}");
            invalid_passkey()
        })?;
    Ok(SetupPasskey {
        user_id,
        email,
        passkey,
        connection: Connection::reported(new),
    })
}

// ------------------------------------------------------------ recovery

/// Start registering a new passkey through a recovery link. The link
/// has been checked by the caller; it is spent only when the passkey
/// comes back (`recovery_service::finish`).
pub async fn begin_recovery(
    pool: &PgPool,
    state: &PasskeyState,
    user_id: Uuid,
    email: &str,
    link_id: Uuid,
) -> Result<Challenge<CreationChallengeResponse>, AppError> {
    let webauthn = state.webauthn()?;
    let exclude = user_passkeys(pool, user_id)
        .await?
        .iter()
        .map(|(_, p)| p.cred_id().clone())
        .collect();
    let (options, reg) = creation_options(webauthn, user_id, email, exclude)?;
    let ceremony_id = state.put(CeremonyKind::Recover {
        user_id,
        link_id,
        state: reg,
    })?;
    Ok(Challenge {
        ceremony_id,
        options,
    })
}

/// The verified passkey of a recovery ceremony: `(user id, link id,
/// passkey, connection)`.
pub fn finish_recovery(
    state: &PasskeyState,
    ceremony_id: &str,
    new: &NewCredential,
) -> Result<(Uuid, Uuid, Passkey, Connection), AppError> {
    let webauthn = state.webauthn()?;
    let credential = &new.credential;
    let (user_id, link_id, reg) = match state.take(ceremony_id) {
        Some(CeremonyKind::Recover {
            user_id,
            link_id,
            state,
        }) => (user_id, link_id, state),
        _ => return Err(invalid_passkey()),
    };
    let passkey = webauthn
        .finish_passkey_registration(credential, &reg)
        .map_err(|e| {
            tracing::info!("recovery passkey refused: {e}");
            invalid_passkey()
        })?;
    Ok((user_id, link_id, passkey, Connection::reported(new)))
}

// ------------------------------------------------------------ household

/// Start registering the passkey of an invited person's future account.
/// The invitation code has been checked by the caller. `user_id` is the
/// id the account will be created with: it becomes the passkey's user
/// handle, which discoverable sign-in resolves the account by.
pub fn begin_join(
    state: &PasskeyState,
    invitation_id: Uuid,
    user_id: Uuid,
    email: &str,
) -> Result<Challenge<CreationChallengeResponse>, AppError> {
    let webauthn = state.webauthn()?;
    let (options, reg) = creation_options(webauthn, user_id, email, Vec::new())?;
    let ceremony_id = state.put(CeremonyKind::Join {
        invitation_id,
        user_id,
        state: reg,
    })?;
    Ok(Challenge {
        ceremony_id,
        options,
    })
}

/// The verified passkey of a join ceremony: `(invitation id, user id,
/// passkey, connection)`.
pub fn finish_join(
    state: &PasskeyState,
    ceremony_id: &str,
    new: &NewCredential,
) -> Result<(Uuid, Uuid, Passkey, Connection), AppError> {
    let webauthn = state.webauthn()?;
    let credential = &new.credential;
    let (invitation_id, user_id, reg) = match state.take(ceremony_id) {
        Some(CeremonyKind::Join {
            invitation_id,
            user_id,
            state,
        }) => (invitation_id, user_id, state),
        _ => return Err(invalid_passkey()),
    };
    let passkey = webauthn
        .finish_passkey_registration(credential, &reg)
        .map_err(|e| {
            tracing::info!("join passkey refused: {e}");
            invalid_passkey()
        })?;
    Ok((invitation_id, user_id, passkey, Connection::reported(new)))
}

// ------------------------------------------------------------ sign-in

pub fn begin_sign_in(
    state: &PasskeyState,
) -> Result<Challenge<RequestChallengeResponse>, AppError> {
    let webauthn = state.webauthn()?;
    let (mut options, auth_state) = webauthn
        .start_discoverable_authentication()
        .map_err(|e| AppError::internal("start passkey sign-in", e))?;
    // The sign-in button asks at once; no autofill-style mediation.
    options.mediation = None;
    let ceremony_id = state.put(CeremonyKind::SignIn { state: auth_state })?;
    Ok(Challenge {
        ceremony_id,
        options,
    })
}

/// Verify a passkey assertion for `user_id` inside `tx`: the user's
/// passkeys are locked, the signature and user verification checked
/// (by `verify`), the counter moved forward. Returns the passkey used.
async fn verify_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    credential: &PublicKeyCredential,
    verify: impl FnOnce(&[Passkey]) -> Result<webauthn_rs::prelude::AuthenticationResult, String>,
) -> Result<(Uuid, String), AppError> {
    let key = credential_key(credential.get_credential_id());
    let row = db::passkeys::lock_by_credential_in_tx(tx, user_id, &key)
        .await?
        .ok_or_else(invalid_passkey)?;
    let mut passkey = parse_passkey(&row).ok_or_else(invalid_passkey)?;
    let result = verify(std::slice::from_ref(&passkey)).map_err(|e| {
        tracing::info!(passkey_id = %row.id, "passkey assertion refused: {e}");
        invalid_passkey()
    })?;
    if !result.user_verified() {
        return Err(invalid_passkey());
    }
    passkey.update_credential(&result);
    let json =
        serde_json::to_value(&passkey).map_err(|e| AppError::internal("serialize passkey", e))?;
    db::passkeys::record_use_in_tx(tx, row.id, &json, i64::from(result.counter())).await?;
    Ok((row.id, row.name))
}

/// Sign in with a passkey: whoever's credential signed the challenge
/// gets a session, on any device, without approval (a YubiKey plugged
/// into a new computer, a synced passkey).
pub async fn finish_sign_in(
    pool: &PgPool,
    hmac_key: &[u8],
    state: &PasskeyState,
    ceremony_id: &str,
    credential: &PublicKeyCredential,
) -> Result<(LoginOutput, String), AppError> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin tx", e))?;
    let (user_id, passkey_name) =
        verify_sign_in_in_tx(&mut tx, state, ceremony_id, credential).await?;
    let login = login_in_tx(&mut tx, hmac_key, user_id).await?;
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit tx", e))?;
    Ok((login, passkey_name))
}

/// The sign-in ceremony `ceremony_id` answered by `credential`: whose
/// passkey signed it, and its name.
async fn verify_sign_in_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    state: &PasskeyState,
    ceremony_id: &str,
    credential: &PublicKeyCredential,
) -> Result<(Uuid, String), AppError> {
    let webauthn = state.webauthn()?;
    let auth_state = match state.take(ceremony_id) {
        Some(CeremonyKind::SignIn { state }) => state,
        _ => return Err(invalid_passkey()),
    };
    let (user_id, _) = webauthn
        .identify_discoverable_authentication(credential)
        .map_err(|_| invalid_passkey())?;
    let (_, passkey_name) = verify_in_tx(tx, user_id, credential, |keys| {
        let keys: Vec<DiscoverableKey> = keys.iter().map(DiscoverableKey::from).collect();
        webauthn
            .finish_discoverable_authentication(credential, auth_state, &keys)
            .map_err(|e| e.to_string())
    })
    .await?;
    Ok((user_id, passkey_name))
}

/// A new session for `user_id`, as every sign-in gives.
async fn login_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    hmac_key: &[u8],
    user_id: Uuid,
) -> Result<LoginOutput, AppError> {
    let (access_token, refresh_token, access_expires_at, refresh_expires_at) =
        auth::issue_session(tx, hmac_key, user_id, None).await?;
    let user = auth::user_public(tx, user_id)
        .await?
        .ok_or_else(|| AppError::InternalError("user lookup: no such user".into()))?;
    Ok(LoginOutput {
        user,
        access_token,
        refresh_token,
        access_expires_at,
        refresh_expires_at,
    })
}

// -------------------------------------------------------- app sign-in

/// access/sign-in-from-app — the installed iPhone app cannot run
/// WebAuthn itself: its page is not on the server's domain, so the
/// system refuses the passkeys bound to it. It opens the system sheet
/// on `/app-sign-in` instead, where the person signs in with a passkey,
/// and gets a code back, never a session:
/// - bound to the SHA-256 of a secret only the app holds (PKCE, S256),
///   so a code caught by another app is useless without it;
/// - single use and short-lived, kept in memory like a ceremony; a
///   wrong secret spends it too.
const APP_CODE_TTL: Duration = Duration::from_secs(60);

/// base64url (no padding) of a SHA-256: 43 characters.
fn is_challenge(s: &str) -> bool {
    s.len() == 43
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// RFC 7636 code verifier: 43 to 128 unreserved characters.
fn is_verifier(s: &str) -> bool {
    (43..=128).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
}

fn challenge_of(verifier: &str) -> String {
    use sha2::Digest;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier))
}

fn invalid_app_code() -> AppError {
    AppError::Unauthorized("INVALID_APP_SIGN_IN".into())
}

/// A passkey sign-in for the installed app: verified like any sign-in,
/// answered with a one-time code bound to `challenge`.
pub async fn finish_app_sign_in(
    pool: &PgPool,
    state: &PasskeyState,
    ceremony_id: &str,
    credential: &PublicKeyCredential,
    challenge: &str,
) -> Result<String, AppError> {
    if !is_challenge(challenge) {
        return Err(AppError::refused(
            "VALIDATION_ERROR_APP_CHALLENGE",
            "The app's challenge must be a base64url SHA-256",
        ));
    }
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin tx", e))?;
    let (user_id, passkey_name) =
        verify_sign_in_in_tx(&mut tx, state, ceremony_id, credential).await?;
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit tx", e))?;
    state.put_for(
        CeremonyKind::AppCode {
            user_id,
            passkey_name,
            challenge: challenge.to_string(),
        },
        APP_CODE_TTL,
    )
}

/// The app's code and secret for a session (and the passkey's name, for
/// the journal). Unknown, spent, expired or with the wrong secret: 401
/// `INVALID_APP_SIGN_IN`, and the code is gone either way.
pub async fn exchange_app_code(
    pool: &PgPool,
    hmac_key: &[u8],
    state: &PasskeyState,
    code: &str,
    verifier: &str,
) -> Result<(LoginOutput, String), AppError> {
    let taken = state.take(code);
    let Some(CeremonyKind::AppCode {
        user_id,
        passkey_name,
        challenge,
    }) = taken
    else {
        return Err(invalid_app_code());
    };
    // A plain comparison: the challenge is no secret (it travelled in
    // the sheet's address); only the verifier's preimage would help.
    let matches = is_verifier(verifier) && challenge_of(verifier) == challenge;
    if !matches {
        tracing::info!("app sign-in code refused: wrong secret");
        return Err(invalid_app_code());
    }
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin tx", e))?;
    let login = login_in_tx(&mut tx, hmac_key, user_id).await?;
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit tx", e))?;
    Ok((login, passkey_name))
}

// ------------------------------------------------------------ step-up

/// A fresh assertion challenge for a signed-in user, for one purpose.
/// Forbidden `PASSKEY_REQUIRED` when the account has no passkey yet.
pub async fn begin_step_up(
    pool: &PgPool,
    state: &PasskeyState,
    user_id: Uuid,
    purpose: StepUpPurpose,
) -> Result<Challenge<RequestChallengeResponse>, AppError> {
    let webauthn = state.webauthn()?;
    let keys: Vec<Passkey> = user_passkeys(pool, user_id)
        .await?
        .into_iter()
        .map(|(_, p)| p)
        .collect();
    if keys.is_empty() {
        return Err(AppError::Forbidden("PASSKEY_REQUIRED".into()));
    }
    let (options, auth_state) = webauthn
        .start_passkey_authentication(&keys)
        .map_err(|e| AppError::internal("start step-up", e))?;
    let ceremony_id = state.put(CeremonyKind::StepUp {
        user_id,
        purpose,
        state: auth_state,
    })?;
    Ok(Challenge {
        ceremony_id,
        options,
    })
}

/// Check a step-up answer: it must come from a ceremony issued to this
/// user for this very purpose, and be signed by one of their passkeys
/// with user verification. Single use. Returns the id of the passkey
/// that signed.
pub async fn verify_step_up(
    pool: &PgPool,
    state: &PasskeyState,
    user_id: Uuid,
    purpose: StepUpPurpose,
    proof: StepUpProof,
) -> Result<Uuid, AppError> {
    Ok(verify_step_up_signer(pool, state, user_id, purpose, proof)
        .await?
        .0)
}

/// `verify_step_up`, also returning the signing passkey's name (for the
/// audit log).
pub async fn verify_step_up_signer(
    pool: &PgPool,
    state: &PasskeyState,
    user_id: Uuid,
    purpose: StepUpPurpose,
    proof: StepUpProof,
) -> Result<(Uuid, String), AppError> {
    let webauthn = state.webauthn()?;
    let auth_state = match state.take(&proof.ceremony_id) {
        Some(CeremonyKind::StepUp {
            user_id: owner,
            purpose: p,
            state,
        }) if owner == user_id && p == purpose => state,
        _ => return Err(AppError::Forbidden("STEP_UP_FAILED".into())),
    };
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal("begin tx", e))?;
    let signer = verify_in_tx(&mut tx, user_id, &proof.credential, |_| {
        webauthn
            .finish_passkey_authentication(&proof.credential, &auth_state)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|_| AppError::Forbidden("STEP_UP_FAILED".into()))?;
    tx.commit()
        .await
        .map_err(|e| AppError::internal("commit tx", e))?;
    Ok(signer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_apps_challenge_is_the_s256_of_its_secret() {
        // RFC 7636, appendix B.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            challenge_of(verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert!(is_verifier(verifier) && is_challenge(&challenge_of(verifier)));
        assert!(!is_verifier(&"a".repeat(42)) && !is_verifier(&"a".repeat(129)));
        assert!(!is_verifier(&format!("{}+", "a".repeat(43))));
        assert!(!is_challenge("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-c="));
    }

    fn connection(
        attachment: Option<&str>,
        transports: &[&str],
        synced: Option<bool>,
    ) -> Connection {
        Connection {
            attachment: attachment.map(String::from),
            transports: (!transports.is_empty())
                .then(|| transports.iter().map(|t| t.to_string()).collect()),
            aaguid: None,
            backup_eligible: synced,
        }
    }

    #[test]
    fn only_what_was_reported_rules_a_passkey_out() {
        // Never reported (every passkey registered before migration 044):
        // accepted, as before.
        assert_eq!(Connection::default().not_a_security_key(), None);
        // A YubiKey as browsers report it.
        let yubikey = connection(Some("cross-platform"), &["usb", "nfc"], Some(false));
        assert_eq!(yubikey.not_a_security_key(), None);
        // Face ID / Touch ID / Windows Hello.
        assert!(
            connection(Some("platform"), &[], None)
                .not_a_security_key()
                .is_some()
        );
        assert!(
            connection(None, &["internal"], None)
                .not_a_security_key()
                .is_some()
        );
        // A phone reached by QR code reports `cross-platform`: its
        // transports or its synced flag give it away.
        assert!(
            connection(Some("cross-platform"), &["hybrid", "internal"], None)
                .not_a_security_key()
                .is_some()
        );
        assert!(
            connection(Some("cross-platform"), &[], Some(true))
                .not_a_security_key()
                .is_some()
        );
    }

    /// A CBOR attestation object `{ "fmt": "none", "attStmt": {},
    /// "authData": <bytes> }` around `auth_data`.
    fn attestation_object(auth_data: &[u8]) -> Vec<u8> {
        use serde_cbor_2::Value;
        let mut map = std::collections::BTreeMap::new();
        map.insert(Value::Text("fmt".into()), Value::Text("none".into()));
        map.insert(
            Value::Text("attStmt".into()),
            Value::Map(Default::default()),
        );
        map.insert(
            Value::Text("authData".into()),
            Value::Bytes(auth_data.to_vec()),
        );
        serde_cbor_2::to_vec(&Value::Map(map)).unwrap()
    }

    #[test]
    fn the_aaguid_and_the_synced_flag_come_from_the_authenticator_data() {
        let aaguid = Uuid::parse_str("11111111-2222-4333-8444-555555555555").unwrap();
        let mut auth_data = vec![0u8; 32];
        auth_data.push(0x45 | FLAG_BACKUP_ELIGIBLE); // UP, UV, AT, BE
        auth_data.extend_from_slice(&[0, 0, 0, 0]);
        auth_data.extend_from_slice(aaguid.as_bytes());
        auth_data.extend_from_slice(&[0, 2, 7, 7]);
        let facts = authenticator_data_facts(&attestation_object(&auth_data)).unwrap();
        assert_eq!(facts.1, Some(aaguid));
        assert_ne!(facts.0 & FLAG_BACKUP_ELIGIBLE, 0);

        // A blanked AAGUID is no AAGUID.
        auth_data[37..53].fill(0);
        auth_data[32] = 0x45;
        let facts = authenticator_data_facts(&attestation_object(&auth_data)).unwrap();
        assert_eq!(facts, (0x45, None));

        assert_eq!(authenticator_data_facts(b"not cbor"), None);
        assert_eq!(
            authenticator_data_facts(&attestation_object(&[1, 2, 3])),
            None
        );
    }
}
