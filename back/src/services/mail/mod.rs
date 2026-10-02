//! capture/sync-mailboxes — a person's mailboxes, copied read-only.
//!
//! A person connects a mailbox with its IMAP server and an app password.
//! The server copies the inbox and the sent folder (the last twelve
//! months first, then each new message every few minutes) and never
//! changes anything in the real mailbox (`imap::ReadOnlySession`).
//!
//! Rules, each silent when broken:
//! - **One owner.** A mailbox and its mails are read by the person who
//!   connected it, only: every read takes their id, and another
//!   person's mailbox answers 404 like an unknown one. Not shared with
//!   the household, hidden from restricted devices and share links.
//! - **The password is sealed** (`services::sealing`, its own HKDF info,
//!   the mailbox id as associated data), opened only to log in, never in
//!   a response, a log line, an error or the journal. Without a
//!   configured `DEVOTION_TOKEN_HMAC_KEY` no mailbox can be added.
//! - **Errors are codes** (`ErrorCode`), never the server's text.
//! - **The address guard** (`net`): no private or loopback mail server
//!   unless `DEVOTION_MAILBOXES_ALLOW_PRIVATE=true`; implicit TLS with
//!   the certificate checked, always.
//! - **async-imap traces every command it sends, LOGIN included**: the
//!   server's log filter must keep it quiet (`quiet_imap_logs`).

pub mod content;
#[cfg(feature = "fake-imap")]
#[allow(dead_code)] // used by the tests and the example, never by the binary
pub mod fake;
pub mod filing;
mod guard;
pub mod guess;
pub mod html;
pub mod imap;
pub mod net;
pub mod parts;
pub mod send;
pub mod smtp;
pub mod sync;
pub mod utf7;

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use rustls::pki_types::CertificateDer;
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;
use tokio::sync::Notify;
use uuid::Uuid;

use crate::db::mailboxes::{self as db, MailFilter, MailRow, MailboxRow};
use crate::error::{AppError, Refusal};
use crate::services::sealing::{SealPurpose, SealingKey};

pub use guess::Guess;

/// Mailboxes per person.
pub const MAX_PER_USER: i64 = 10;
const MAX_ADDRESS_CHARS: usize = 254;
const MAX_USERNAME_CHARS: usize = 320;
const MAX_HOST_CHARS: usize = 253;
const MAX_PASSWORD_CHARS: usize = 1024;
const DEFAULT_PAGE: i64 = 50;
const MAX_PAGE: i64 = 100;

/// Why a connection or a copy failed. Stable wire strings: stored in
/// `mailboxes.last_error` and shown translated by the screens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    AuthFailed,
    Unreachable,
    Timeout,
    Tls,
    PrivateAddress,
    Protocol,
    TooManyMailboxes,
    InvalidAddress,
    /// The message is no longer where it was copied from (moved, deleted
    /// or the folder renumbered): its parts cannot be read any more.
    Gone,
    /// A part too large to be served.
    TooLarge,
    /// capture/send-mails — the sending server refused a recipient.
    RecipientRefused,
    /// The sending server refused the message.
    MessageRefused,
    /// The connection dropped after the message was handed over: it may
    /// have left. Never sent again on its own.
    OutcomeUnknown,
    /// The daily cap of sends is reached.
    TooManySends,
    /// No sending server is set for this mailbox.
    SendNotConfigured,
    Other,
}

impl ErrorCode {
    pub const ALL: [ErrorCode; 16] = [
        Self::AuthFailed,
        Self::Unreachable,
        Self::Timeout,
        Self::Tls,
        Self::PrivateAddress,
        Self::Protocol,
        Self::TooManyMailboxes,
        Self::InvalidAddress,
        Self::Gone,
        Self::TooLarge,
        Self::RecipientRefused,
        Self::MessageRefused,
        Self::OutcomeUnknown,
        Self::TooManySends,
        Self::SendNotConfigured,
        Self::Other,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::AuthFailed => "auth_failed",
            Self::Unreachable => "unreachable",
            Self::Timeout => "timeout",
            Self::Tls => "tls",
            Self::PrivateAddress => "private_address",
            Self::Protocol => "protocol",
            Self::TooManyMailboxes => "too_many_mailboxes",
            Self::InvalidAddress => "invalid_address",
            Self::Gone => "gone",
            Self::TooLarge => "too_large",
            Self::RecipientRefused => "recipient_refused",
            Self::MessageRefused => "message_refused",
            Self::OutcomeUnknown => "outcome_unknown",
            Self::TooManySends => "too_many_sends",
            Self::SendNotConfigured => "send_not_configured",
            Self::Other => "other",
        }
    }

    /// A stored code; an unknown one (a newer version wrote it) reads as
    /// `other`.
    pub fn from_wire(s: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|c| c.as_str() == s)
            .unwrap_or(Self::Other)
    }

    /// The code of a refused request (`error.code`); the `ErrorCode`
    /// itself goes in `error.details.params.error`.
    fn refusal_code(self) -> &'static str {
        match self {
            Self::AuthFailed => "MAILBOX_AUTH_FAILED",
            Self::Unreachable => "MAILBOX_UNREACHABLE",
            Self::Timeout => "MAILBOX_TIMEOUT",
            Self::Tls => "MAILBOX_TLS",
            Self::PrivateAddress => "MAILBOX_PRIVATE_ADDRESS",
            Self::Protocol => "MAILBOX_PROTOCOL",
            Self::TooManyMailboxes => "MAILBOX_TOO_MANY_MAILBOXES",
            Self::InvalidAddress => "MAILBOX_INVALID_ADDRESS",
            Self::Gone => "MAILBOX_GONE",
            Self::TooLarge => "MAILBOX_TOO_LARGE",
            Self::RecipientRefused => "MAILBOX_RECIPIENT_REFUSED",
            Self::MessageRefused => "MAILBOX_MESSAGE_REFUSED",
            Self::OutcomeUnknown => "MAILBOX_OUTCOME_UNKNOWN",
            Self::TooManySends => "MAILBOX_TOO_MANY_SENDS",
            Self::SendNotConfigured => "MAILBOX_SEND_NOT_CONFIGURED",
            Self::Other => "MAILBOX_OTHER",
        }
    }

    /// For logs: English, and never anything the server said.
    fn english(self) -> &'static str {
        match self {
            Self::AuthFailed => "The mail server refused the user name or password",
            Self::Unreachable => "The mail server could not be reached",
            Self::Timeout => "The mail server took too long to answer",
            Self::Tls => "The secure connection to the mail server failed",
            Self::PrivateAddress => {
                "This mail server is on a private network, which is not allowed"
            }
            Self::Protocol => "The mail server answered in an unexpected way",
            Self::TooManyMailboxes => "Too many mailboxes; remove one first",
            Self::InvalidAddress => "This address or server is not valid",
            Self::Gone => "This mail is no longer in the mailbox",
            Self::TooLarge => "This part is too large to open here",
            Self::RecipientRefused => "The mail server refused a recipient",
            Self::MessageRefused => "The mail server refused the message",
            Self::OutcomeUnknown => "The connection dropped while sending: the mail may have left",
            Self::TooManySends => "Too many mails sent today",
            Self::SendNotConfigured => "No sending server is set for this mailbox",
            Self::Other => "The mailbox could not be used",
        }
    }

    pub(crate) fn refusal(self) -> AppError {
        let mut r = Refusal::new(self.refusal_code(), self.english()).with("error", self.as_str());
        if self == Self::TooManyMailboxes {
            r = r.with("max", MAX_PER_USER);
        }
        AppError::Refused(r)
    }
}

/// Operator settings, read once at boot.
#[derive(Clone)]
pub struct MailConfig {
    /// `DEVOTION_MAILBOXES_ALLOW_PRIVATE=true`: mail servers on the local
    /// network or loopback are allowed.
    pub allow_private: bool,
    /// Extra certificate authorities, trusted only for a loopback server
    /// and only with `allow_private` (`DEVOTION_MAILBOXES_DEV_CA_FILE`,
    /// the fake mailbox of the tests).
    pub dev_roots: Vec<CertificateDer<'static>>,
    /// Between two copies of one mailbox.
    pub refresh_every: Duration,
    /// Time budget of one scheduled copy; what is left resumes next.
    pub pass_budget: Duration,
    /// Time budget of a copy asked from the screen.
    pub manual_budget: Duration,
    /// Under the configured HMAC key only; `None`: no mailbox can be
    /// added.
    pub sealing: Option<SealingKey>,
    /// capture/send-mails — a sending password that is not the reading
    /// one, under its own purpose.
    pub smtp_sealing: Option<SealingKey>,
    /// Wakes the scheduler (a mailbox was just added).
    pub wake: Arc<Notify>,
}

impl std::fmt::Debug for MailConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MailConfig")
            .field("allow_private", &self.allow_private)
            .field("dev_roots", &self.dev_roots.len())
            .field("refresh_every", &self.refresh_every)
            .field("sealing", &self.sealing.is_some())
            .finish_non_exhaustive()
    }
}

impl MailConfig {
    /// Defaults, with the sealing key derived from the configured HMAC
    /// key (`auth::configured_hmac_key`, never the per-process fallback).
    pub fn new(hmac_key: Option<&[u8]>) -> Self {
        Self {
            allow_private: false,
            dev_roots: Vec::new(),
            refresh_every: Duration::from_secs(5 * 60),
            pass_budget: Duration::from_secs(4 * 60),
            manual_budget: Duration::from_secs(25),
            sealing: hmac_key.map(|k| SealingKey::derive(k, SealPurpose::MailboxPassword)),
            smtp_sealing: hmac_key.map(|k| SealingKey::derive(k, SealPurpose::MailboxSmtpPassword)),
            wake: Arc::new(Notify::new()),
        }
    }

    /// - `DEVOTION_MAILBOXES_ALLOW_PRIVATE=true` — also connect to mail
    ///   servers on the local network or loopback.
    /// - `DEVOTION_MAILBOXES_DEV_CA_FILE` — a PEM certificate authority
    ///   trusted for a loopback server only, with the previous setting
    ///   (the development fake mailbox). Unreadable: ignored, with a
    ///   warning.
    /// - `DEVOTION_MAILBOXES_REFRESH_MINUTES` — default 5, at least 2.
    pub fn from_env(hmac_key: Option<&[u8]>) -> Self {
        let mut cfg = Self::new(hmac_key);
        cfg.allow_private =
            std::env::var("DEVOTION_MAILBOXES_ALLOW_PRIVATE").as_deref() == Ok("true");
        if let Ok(path) = std::env::var("DEVOTION_MAILBOXES_DEV_CA_FILE") {
            match read_pem_certs(&path) {
                Ok(certs) if !certs.is_empty() => {
                    tracing::warn!(
                        "DEVOTION_MAILBOXES_DEV_CA_FILE is set: its certificates are trusted for mail servers on loopback{}",
                        if cfg.allow_private {
                            ""
                        } else {
                            " (inactive: DEVOTION_MAILBOXES_ALLOW_PRIVATE is not true)"
                        }
                    );
                    cfg.dev_roots = certs;
                }
                _ => tracing::warn!(
                    "DEVOTION_MAILBOXES_DEV_CA_FILE holds no readable certificate; ignored"
                ),
            }
        }
        if let Some(minutes) = std::env::var("DEVOTION_MAILBOXES_REFRESH_MINUTES")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
        {
            cfg.refresh_every = Duration::from_secs(minutes.max(2) * 60);
        }
        cfg
    }
}

fn read_pem_certs(path: &str) -> Result<Vec<CertificateDer<'static>>, std::io::Error> {
    let data = std::fs::read(path)?;
    rustls_pemfile::certs(&mut data.as_slice()).collect()
}

/// Keep async-imap's and imap-proto's trace output out of every log:
/// async-imap traces each command it encodes, LOGIN and its password
/// included, and each server answer (mail content). Applied by the
/// server's subscriber whatever `RUST_LOG` says.
pub fn quiet_imap_logs()
-> tracing_subscriber::filter::FilterFn<impl Fn(&tracing::Metadata<'_>) -> bool + Clone> {
    tracing_subscriber::filter::filter_fn(|meta: &tracing::Metadata<'_>| {
        let target = meta.target();
        let imap = target.starts_with("async_imap") || target.starts_with("imap_proto");
        !imap || *meta.level() <= tracing::Level::WARN
    })
}

// ---------------------------------------------------------------- views

#[derive(Debug, Clone, Serialize)]
pub struct Mailbox {
    pub id: Uuid,
    pub address: String,
    pub username: String,
    pub host: String,
    pub port: i32,
    pub status: String,
    pub message_count: i64,
    pub last_synced_at: Option<DateTime<Utc>>,
    pub last_error: Option<ErrorCode>,
    pub created_at: DateTime<Utc>,
    /// capture/send-mails — where this mailbox sends (`None`: not set,
    /// sending refused until it is).
    pub smtp: Option<SmtpSettings>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SmtpSettings {
    pub host: String,
    pub port: i32,
    /// `tls` or `starttls`.
    pub security: String,
    /// Sending uses its own password, not the reading one.
    pub own_password: bool,
}

impl From<MailboxRow> for Mailbox {
    fn from(r: MailboxRow) -> Self {
        Self {
            id: r.id,
            address: r.address,
            username: r.username,
            host: r.host,
            port: r.port,
            status: r.status,
            message_count: r.message_count,
            last_synced_at: r.last_synced_at,
            last_error: r.last_error.as_deref().map(ErrorCode::from_wire),
            created_at: r.created_at,
            smtp: match (r.smtp_host, r.smtp_port, r.smtp_security) {
                (Some(host), Some(port), Some(security)) => Some(SmtpSettings {
                    host,
                    port,
                    security,
                    own_password: r.smtp_own_password,
                }),
                _ => None,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Person {
    pub name: Option<String>,
    pub address: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AttachmentInfo {
    /// Its place in the mail's parts: `GET /api/mails/{id}/attachments/{index}`.
    pub index: usize,
    pub name: Option<String>,
    pub size: Option<i64>,
    pub mime: Option<String>,
    /// Whether it may open in place (a PDF, a raster image); otherwise
    /// it is saved.
    pub previewable: bool,
    /// Whether its place in the message is known (copied since
    /// capture/read-mails-as-sent): until the next copy, it cannot be read.
    pub readable: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct MailSummary {
    pub id: Uuid,
    pub mailbox_id: Uuid,
    pub folder: String,
    pub from_name: Option<String>,
    pub from_address: Option<String>,
    pub to: Vec<Person>,
    pub subject: Option<String>,
    pub date: Option<DateTime<Utc>>,
    pub snippet: String,
    pub has_attachments: bool,
    /// capture/mark-mails-read — read, in Devotion.
    pub seen: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Mail {
    #[serde(flatten)]
    pub summary: MailSummary,
    pub cc: Vec<Person>,
    pub text: String,
    pub text_truncated: bool,
    /// The cleaned layout (`html`), when the mail has one. Its images are
    /// `cid:` references: embedded ones by Content-ID
    /// (`GET …/inline-images`), remote ones as `cid:devotion-remote-<n>`
    /// (`GET …/remote-images/{n}`).
    pub html: Option<String>,
    pub html_truncated: bool,
    /// How many remote images the layout holds.
    pub remote_images: usize,
    /// How many embedded images the layout shows.
    pub inline_images: usize,
    /// The person shows this sender's remote images without asking.
    pub images_allowed: bool,
    /// The attachments, embedded images left out.
    pub attachments: Vec<AttachmentInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MailPage {
    pub items: Vec<MailSummary>,
    /// Pass back as `before` for the next page; `None` on the last one.
    pub next_before: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TestResult {
    pub ok: bool,
    pub error: Option<ErrorCode>,
}

fn people(v: &Value) -> Vec<Person> {
    v.as_array()
        .map(|list| {
            list.iter()
                .filter_map(|p| {
                    Some(Person {
                        name: p.get("name").and_then(Value::as_str).map(str::to_string),
                        address: p.get("address")?.as_str()?.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// An entry of `mails.attachments` that is an image the layout shows.
fn is_inline(a: &Value) -> bool {
    a.get("inline").and_then(Value::as_bool).unwrap_or(false)
}

fn attachments(v: &Value) -> Vec<AttachmentInfo> {
    v.as_array()
        .map(|list| {
            list.iter()
                .enumerate()
                .filter(|(_, a)| !is_inline(a))
                .map(|(index, a)| {
                    let mime = a.get("mime").and_then(Value::as_str).map(str::to_string);
                    AttachmentInfo {
                        index,
                        name: a.get("name").and_then(Value::as_str).map(str::to_string),
                        size: a.get("size").and_then(Value::as_i64),
                        previewable: mime.as_deref().and_then(parts::previewable).is_some(),
                        readable: a
                            .get("part")
                            .and_then(Value::as_str)
                            .is_some_and(|p| !p.is_empty()),
                        mime,
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

fn summary(r: &MailRow) -> MailSummary {
    MailSummary {
        id: r.id,
        mailbox_id: r.mailbox_id,
        folder: r.folder.clone(),
        from_name: r.from_name.clone(),
        from_address: r.from_address.clone(),
        to: people(&r.to_addrs),
        subject: r.subject.clone(),
        date: r.sent_at,
        snippet: r.snippet.clone(),
        has_attachments: r
            .attachments
            .as_array()
            .is_some_and(|a| a.iter().any(|x| !is_inline(x))),
        seen: r.seen,
    }
}

// ---------------------------------------------------------------- input

/// What the screen sends to test or add a mailbox. Not `Debug`: it
/// carries the password.
pub struct ConnectInput {
    pub address: String,
    pub username: Option<String>,
    pub password: String,
    pub host: String,
    pub port: i64,
}

/// A checked connection request.
struct Checked {
    address: String,
    username: String,
    password: String,
    host: String,
    port: u16,
}

fn no_controls(s: &str) -> bool {
    !s.chars().any(char::is_control)
}

/// `local@domain.tld`, lowercase domain. `None` when it is not one.
fn check_address(raw: &str) -> Option<(String, String)> {
    let address = raw.trim();
    if address.is_empty()
        || address.chars().count() > MAX_ADDRESS_CHARS
        || address.chars().any(char::is_whitespace)
        || !no_controls(address)
    {
        return None;
    }
    let (local, domain) = address.rsplit_once('@')?;
    let domain = domain.to_ascii_lowercase();
    let label_ok = |l: &str| {
        !l.is_empty()
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.chars().all(|c| c.is_alphanumeric() || c == '-')
    };
    if local.is_empty() || local.contains('@') || !domain.contains('.') {
        return None;
    }
    if !domain.split('.').all(label_ok) {
        return None;
    }
    Some((format!("{local}@{domain}"), domain))
}

/// A host name or an IP address, lowercase, brackets dropped.
fn check_host(raw: &str) -> Option<String> {
    let host = raw.trim().trim_start_matches('[').trim_end_matches(']');
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() || host.len() > MAX_HOST_CHARS {
        return None;
    }
    if host.parse::<std::net::IpAddr>().is_ok() {
        return Some(host);
    }
    let label_ok = |l: &str| {
        !l.is_empty()
            && l.len() <= 63
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    host.split('.').all(label_ok).then_some(host)
}

fn check(input: ConnectInput) -> Result<Checked, ErrorCode> {
    let (address, _) = check_address(&input.address).ok_or(ErrorCode::InvalidAddress)?;
    let username = match input.username.as_deref().map(str::trim) {
        Some(u) if !u.is_empty() => u.to_string(),
        _ => address.clone(),
    };
    if username.chars().count() > MAX_USERNAME_CHARS || !no_controls(&username) {
        return Err(ErrorCode::InvalidAddress);
    }
    let host = check_host(&input.host).ok_or(ErrorCode::InvalidAddress)?;
    let port = u16::try_from(input.port)
        .ok()
        .filter(|p| *p > 0)
        .ok_or(ErrorCode::InvalidAddress)?;
    let password = input.password.trim().to_string();
    if password.is_empty()
        || password.chars().count() > MAX_PASSWORD_CHARS
        || !no_controls(&password)
    {
        return Err(ErrorCode::AuthFailed);
    }
    Ok(Checked {
        address,
        username,
        password,
        host,
        port,
    })
}

/// Log in and open the inbox read-only, then leave.
async fn try_connection(c: &Checked, cfg: &MailConfig) -> Result<(), ErrorCode> {
    let mut session = imap::ReadOnlySession::open(
        &c.host,
        c.port,
        &c.username,
        &c.password,
        cfg,
        imap::OPEN_RESPONSE_MAX,
    )
    .await?;
    let opened = session.examine("INBOX").await;
    session.logout().await;
    opened.map(|_| ())
}

// ---------------------------------------------------------------- owner

/// `POST /api/mailboxes/guess` — the server for an address.
pub async fn guess(address: &str) -> Result<Guess, AppError> {
    let (_, domain) = check_address(address).ok_or_else(|| ErrorCode::InvalidAddress.refusal())?;
    Ok(guess::guess(&domain).await)
}

/// `POST /api/mailboxes/test` — nothing is stored.
pub async fn test(cfg: &MailConfig, input: ConnectInput) -> TestResult {
    let outcome = match check(input) {
        Ok(c) => try_connection(&c, cfg).await,
        Err(e) => Err(e),
    };
    TestResult {
        ok: outcome.is_ok(),
        error: outcome.err(),
    }
}

/// Add a mailbox: the connection is tried first and the mailbox refused
/// when it fails. The first copy is left to the scheduler (woken now).
pub async fn create(
    pool: &PgPool,
    cfg: &MailConfig,
    user_id: Uuid,
    input: ConnectInput,
) -> Result<Mailbox, AppError> {
    let c = check(input).map_err(ErrorCode::refusal)?;
    if db::count_for_user(pool, user_id).await? >= MAX_PER_USER {
        return Err(ErrorCode::TooManyMailboxes.refusal());
    }
    let already = || {
        let AppError::Refused(r) = ErrorCode::InvalidAddress.refusal() else {
            unreachable!()
        };
        AppError::Refused(Refusal {
            message: "This mailbox is already connected".into(),
            ..r
        })
        .with("reason", "already_added")
    };
    if db::address_taken(pool, user_id, &c.address).await? {
        return Err(already());
    }
    let Some(sealing) = cfg.sealing.as_ref() else {
        tracing::warn!("DEVOTION_TOKEN_HMAC_KEY is not set: a mailbox password cannot be stored");
        return Err(ErrorCode::Other.refusal());
    };
    try_connection(&c, cfg).await.map_err(ErrorCode::refusal)?;
    let id = Uuid::new_v4();
    let sealed = sealing.seal(id.as_bytes(), &c.password);
    let row = db::insert(
        pool,
        db::NewMailbox {
            id,
            user_id,
            address: &c.address,
            username: &c.username,
            host: &c.host,
            port: i32::from(c.port),
            password_sealed: &sealed,
        },
    )
    .await?
    .ok_or_else(already)?;
    // capture/send-mails — a known provider: sending is set at once.
    if guess::files_sent_for(&c.host) {
        db::set_files_sent(pool, user_id, id, true).await?;
    }
    let row = match guess::smtp_for(&c.host) {
        Some((host, port, security)) => {
            db::set_smtp(pool, user_id, id, host, i32::from(port), security, None).await?;
            db::get_for_user(pool, user_id, id).await?.unwrap_or(row)
        }
        None => row,
    };
    cfg.wake.notify_one();
    Ok(row.into())
}

pub async fn list(pool: &PgPool, user_id: Uuid) -> Result<Vec<Mailbox>, AppError> {
    Ok(db::list_for_user(pool, user_id)
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
}

fn not_found() -> AppError {
    AppError::NotFound("Mailbox not found".into())
}

/// Remove a mailbox and every mail copied from it. The real mailbox is
/// not touched.
pub async fn delete(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<(), AppError> {
    db::delete_for_user(pool, user_id, id)
        .await?
        .map(|_| ())
        .ok_or_else(not_found)
}

/// `POST /api/mailboxes/{id}/sync` — one copy now, within the manual
/// time budget (the rest is resumed by the scheduler). A copy already
/// running is left alone; the mailbox is returned either way.
pub async fn sync_now(
    pool: &PgPool,
    cfg: &MailConfig,
    user_id: Uuid,
    id: Uuid,
) -> Result<Mailbox, AppError> {
    if db::get_for_user(pool, user_id, id).await?.is_none() {
        return Err(not_found());
    }
    // Its own task: a request dropped mid-copy (the page closed) must
    // not stop the copy between its claim and its outcome, which would
    // leave the mailbox "syncing" until the lease runs out.
    let (task_pool, task_cfg) = (pool.clone(), cfg.clone());
    tokio::spawn(async move {
        let budget = task_cfg.manual_budget;
        sync::sync_mailbox(&task_pool, &task_cfg, id, budget).await
    })
    .await
    .map_err(|e| AppError::internal("mailbox copy task", e))??;
    db::get_for_user(pool, user_id, id)
        .await?
        .map(Into::into)
        .ok_or_else(not_found)
}

// ---------------------------------------------------------------- mails

pub struct MailQuery {
    pub mailbox_id: Option<Uuid>,
    pub folder: Option<String>,
    pub before: Option<String>,
    pub limit: Option<i64>,
    /// capture/search-mails — words that must all appear.
    pub q: Option<String>,
}

/// Words searched at most, and characters kept per word.
const MAX_SEARCH_WORDS: usize = 8;
const MAX_SEARCH_WORD_CHARS: usize = 100;

fn search_words(q: Option<&str>) -> Vec<String> {
    q.unwrap_or("")
        .split_whitespace()
        .take(MAX_SEARCH_WORDS)
        .map(|w| {
            w.chars()
                .filter(|c| *c != '\0')
                .take(MAX_SEARCH_WORD_CHARS)
                .collect()
        })
        .filter(|w: &String| !w.is_empty())
        .collect()
}

/// A paging cursor: the sort instant, and — for a cursor we handed back —
/// the id that breaks a tie between two mails sharing that instant, so a
/// page boundary never falls between them and drops one. A bare date or
/// instant (what a caller may pass) carries no id.
fn parse_before(raw: &str) -> Option<(DateTime<Utc>, Option<Uuid>)> {
    if let Some((instant, id)) = raw.split_once('_')
        && let (Ok(d), Ok(id)) = (DateTime::parse_from_rfc3339(instant), id.parse::<Uuid>())
    {
        return Some((d.with_timezone(&Utc), Some(id)));
    }
    if let Ok(d) = DateTime::parse_from_rfc3339(raw) {
        return Some((d.with_timezone(&Utc), None));
    }
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .map(|d| (d.and_utc(), None))
}

/// The person's mails, newest first. Another person's mailbox id
/// answers 404, like an unknown one.
pub async fn list_mails(pool: &PgPool, user_id: Uuid, q: MailQuery) -> Result<MailPage, AppError> {
    if let Some(mailbox_id) = q.mailbox_id
        && db::get_for_user(pool, user_id, mailbox_id).await?.is_none()
    {
        return Err(not_found());
    }
    let folder = match q.folder.as_deref() {
        None | Some("") => None,
        Some("inbox") => Some("inbox"),
        Some("sent") => Some("sent"),
        Some(_) => {
            return Err(AppError::ValidationError(
                "folder must be 'inbox' or 'sent'".into(),
            ));
        }
    };
    let (before, before_id) = match q.before.as_deref().filter(|b| !b.is_empty()) {
        None => (None, None),
        Some(raw) => {
            let (instant, id) = parse_before(raw).ok_or_else(|| {
                AppError::ValidationError("before must be an ISO 8601 date".into())
            })?;
            (Some(instant), id)
        }
    };
    let limit = q.limit.unwrap_or(DEFAULT_PAGE);
    if !(1..=MAX_PAGE).contains(&limit) {
        return Err(AppError::refused(
            "VALIDATION_ERROR_LIMIT",
            format!("limit must be between 1 and {MAX_PAGE}"),
        )
        .with("max", MAX_PAGE));
    }
    let mut rows = db::list_mails(
        pool,
        user_id,
        &MailFilter {
            mailbox_id: q.mailbox_id,
            folder,
            before,
            before_id,
            words: search_words(q.q.as_deref()),
            limit: limit + 1,
        },
    )
    .await?;
    let more = rows.len() as i64 > limit;
    rows.truncate(limit as usize);
    // The cursor carries the last row's id as well, so the next page
    // resumes strictly after it even when the next mail shares its instant.
    let next_before = if more {
        rows.last().map(|r| {
            format!(
                "{}_{}",
                r.sort_at.to_rfc3339_opts(SecondsFormat::Micros, true),
                r.id
            )
        })
    } else {
        None
    };
    Ok(MailPage {
        items: rows.iter().map(summary).collect(),
        next_before,
    })
}

pub async fn get_mail(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<Mail, AppError> {
    let r = db::get_mail(pool, user_id, id)
        .await?
        .ok_or_else(|| AppError::NotFound("Mail not found".into()))?;
    let images_allowed = match r.from_address.as_deref() {
        Some(address) if r.body_html.is_some() => {
            db::images_allowed(pool, user_id, &address.to_lowercase()).await?
        }
        _ => false,
    };
    Ok(Mail {
        summary: summary(&r),
        cc: people(&r.cc_addrs),
        text: r.body_text.clone(),
        text_truncated: r.text_truncated,
        remote_images: r.remote_images.as_array().map_or(0, Vec::len),
        inline_images: r
            .attachments
            .as_array()
            .map_or(0, |a| a.iter().filter(|x| is_inline(x)).count()),
        html: r.body_html.clone(),
        html_truncated: r.html_truncated,
        images_allowed,
        attachments: attachments(&r.attachments),
    })
}

/// Mark one of the person's mails read or unread, in Devotion only: the
/// real mailbox is never told.
pub async fn set_seen(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
    seen: bool,
) -> Result<bool, AppError> {
    if db::set_seen(pool, user_id, id, seen).await? {
        Ok(seen)
    } else {
        Err(AppError::NotFound("Mail not found".into()))
    }
}

/// Unread mails in the person's inboxes.
pub async fn unread_count(pool: &PgPool, user_id: Uuid) -> Result<i64, AppError> {
    db::unread_count(pool, user_id).await
}

pub use sync::spawn_scheduler;

#[cfg(test)]
mod tests {
    use super::*;

    fn input(address: &str, host: &str, port: i64, password: &str) -> ConnectInput {
        ConnectInput {
            address: address.into(),
            username: None,
            password: password.into(),
            host: host.into(),
            port,
        }
    }

    #[test]
    fn connection_requests_are_checked_before_any_network() {
        let ok = check(input(
            " Romain@Example.ORG ",
            "IMAP.example.org.",
            993,
            " pw ",
        ))
        .unwrap();
        assert_eq!(ok.address, "Romain@example.org");
        assert_eq!(ok.username, "Romain@example.org");
        assert_eq!(ok.host, "imap.example.org");
        assert_eq!(ok.password, "pw");
        assert_eq!(
            check(input("a@b.co", "[::1]", 993, "x")).unwrap().host,
            "::1"
        );
        for (address, host, port) in [
            ("no-at-sign", "imap.example.org", 993),
            ("a@nodot", "imap.example.org", 993),
            ("a b@example.org", "imap.example.org", 993),
            ("a@example.org", "imap.example.org/x", 993),
            ("a@example.org", "imap.example.org:993", 993),
            ("a@example.org", "", 993),
            ("a@example.org", "imap.example.org", 0),
            ("a@example.org", "imap.example.org", 70000),
        ] {
            assert_eq!(
                check(input(address, host, port, "pw")).err(),
                Some(ErrorCode::InvalidAddress),
                "{address} {host} {port}"
            );
        }
        assert_eq!(
            check(input("a@example.org", "imap.example.org", 993, "  ")).err(),
            Some(ErrorCode::AuthFailed)
        );
        assert_eq!(
            check(input(
                "a@example.org",
                "imap.example.org",
                993,
                "pw\r\nA1 DELETE INBOX"
            ))
            .err(),
            Some(ErrorCode::AuthFailed)
        );
    }

    /// The development set-up: the example saves the fake's authority,
    /// the server reads it from `DEVOTION_MAILBOXES_DEV_CA_FILE` and
    /// trusts it for a loopback server only.
    #[cfg(feature = "fake-imap")]
    #[tokio::test]
    async fn the_dev_authority_file_opens_the_fake_mailbox_on_loopback() {
        let dir = std::env::temp_dir().join(format!("devotion-fake-ca-{}", Uuid::new_v4()));
        let identity = fake::Identity::generate();
        let path = identity.save(&dir).unwrap();
        let reloaded = fake::Identity::load(&dir).unwrap();
        assert_eq!(reloaded.ca_der, identity.ca_der);
        let fake = fake::FakeMailbox::start_with(
            "127.0.0.1:0".parse().unwrap(),
            "demo@devotion.test",
            "pw",
            &reloaded,
        )
        .await
        .unwrap();
        let mut cfg = MailConfig::new(Some(&[1u8; 32]));
        cfg.allow_private = true;
        cfg.dev_roots = read_pem_certs(path.to_str().unwrap()).unwrap();
        for host in ["127.0.0.1", "localhost"] {
            let mut i = input("demo@devotion.test", host, i64::from(fake.port()), "pw");
            i.username = Some("demo@devotion.test".into());
            assert_eq!(test(&cfg, i).await.error, None, "{host}");
        }
        // Without the private-address setting, the authority is unused
        // and the address refused anyway.
        cfg.allow_private = false;
        let i = input(
            "demo@devotion.test",
            "127.0.0.1",
            i64::from(fake.port()),
            "pw",
        );
        assert_eq!(test(&cfg, i).await.error, Some(ErrorCode::PrivateAddress));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_refusal_carries_its_code_never_a_secret() {
        let AppError::Refused(r) = ErrorCode::AuthFailed.refusal() else {
            panic!()
        };
        assert_eq!(r.code, "MAILBOX_AUTH_FAILED");
        assert_eq!(r.params["error"], "auth_failed");
        assert_eq!(ErrorCode::from_wire("tls"), ErrorCode::Tls);
        assert_eq!(ErrorCode::from_wire("something new"), ErrorCode::Other);
    }
}
