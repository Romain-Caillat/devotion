//! capture/send-mails — writing, waiting ten seconds, sending.
//!
//! - **Never twice.** A draft is taken for sending by one statement
//!   (`claim_due`), marked `sending` before any connection. A send that
//!   lost its answer after the message was handed over, or a server that
//!   stopped mid-send, leaves the draft `unknown`: it is never sent again
//!   on its own; the person decides.
//! - **Undo** works while the draft is `queued` (ten seconds), in the
//!   same guarded style; a draft waiting or sending cannot be edited.
//! - **Sent.** Devotion keeps its own copy, replaced by the provider's
//!   when it comes (same Message-ID). The provider files the mail in its
//!   Sent folder (Gmail); for a mailbox that files nothing (iCloud),
//!   Devotion appends the message there itself (`filing`), never more.
//! - **Who**: the mailbox's owner only, from a trusted device (routes
//!   hidden otherwise); at most `DAILY_SENDS_MAX` a day, counted when a
//!   draft is taken for sending.

use std::str::FromStr;
use std::time::Duration;

use chrono::{DateTime, Utc};
use lettre::message::header::{self, ContentType};
use lettre::message::{Attachment, Mailbox as Address, MultiPart, SinglePart};
use lettre::{Address as Bare, Message};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use super::smtp::{self, Outgoing, Security, SmtpTarget};
use super::{ErrorCode, MailConfig, Person, content, parts};
use crate::db::mail_drafts::{self as drafts, DraftEdit, DraftRow, NewDraft};
use crate::db::mailboxes::{self as db, NewMail};
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};

/// The undo window.
pub const SEND_DELAY_SECS: i64 = 10;
/// Mails one person may hand to providers in 24 hours.
pub const DAILY_SENDS_MAX: i64 = 100;
/// Files added and forwarded attachments, together (the usual provider
/// limit).
pub const ATTACHMENTS_MAX: i64 = 25 * 1024 * 1024;
const RECIPIENTS_MAX: usize = 100;
const SUBJECT_MAX: usize = 998;
const BODY_MAX: usize = 1_000_000;
const NAME_MAX: usize = 300;
const FILE_NAME_MAX: usize = 255;
/// A draft `sending` longer than this was cut by a stop: outcome unknown.
const SENDING_LEASE_SECS: i64 = 300;
const OUTBOX_TICK: Duration = Duration::from_secs(2);

fn not_found() -> AppError {
    AppError::NotFound("Draft not found".into())
}

fn busy() -> AppError {
    AppError::refused(
        "MAIL_DRAFT_BUSY",
        "This mail is being sent: it cannot be changed now",
    )
}

// --------------------------------------------------------------- views

#[derive(Debug, Clone, Serialize)]
pub struct DraftFileInfo {
    pub id: Uuid,
    pub name: String,
    pub size: i64,
    pub mime: String,
}

/// An attachment of the source mail that a forward carries.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForwardPart {
    pub index: usize,
    pub name: Option<String>,
    pub size: Option<i64>,
    pub mime: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Draft {
    pub id: Uuid,
    pub mailbox_id: Uuid,
    pub kind: String,
    pub source_mail_id: Option<Uuid>,
    pub to: Vec<Person>,
    pub cc: Vec<Person>,
    pub bcc: Vec<Person>,
    pub subject: String,
    pub body: String,
    pub files: Vec<DraftFileInfo>,
    pub forward: Vec<ForwardPart>,
    /// `draft`, `queued` (waiting `send_after`), `sending`, `failed`,
    /// `unknown` (may have left: check before sending again).
    pub status: String,
    pub send_after: Option<DateTime<Utc>>,
    pub last_error: Option<ErrorCode>,
    pub updated_at: DateTime<Utc>,
}

fn people(v: &Value) -> Vec<Person> {
    super::people(v)
}

fn forward_parts(v: &Value) -> Vec<ForwardPart> {
    serde_json::from_value(v.clone()).unwrap_or_default()
}

async fn view(pool: &PgPool, r: DraftRow) -> Result<Draft, AppError> {
    let files = drafts::files(pool, r.id)
        .await?
        .into_iter()
        .map(|f| DraftFileInfo {
            id: f.id,
            name: f.name,
            size: f.size,
            mime: f.mime,
        })
        .collect();
    Ok(Draft {
        id: r.id,
        mailbox_id: r.mailbox_id,
        kind: r.kind,
        source_mail_id: r.source_mail_id,
        to: people(&r.to_addrs),
        cc: people(&r.cc_addrs),
        bcc: people(&r.bcc_addrs),
        subject: r.subject,
        body: r.body,
        files,
        forward: forward_parts(&r.forward_parts),
        status: r.status,
        send_after: r.send_after,
        last_error: r.last_error.as_deref().map(ErrorCode::from_wire),
        updated_at: r.updated_at,
    })
}

// --------------------------------------------------------------- input

#[derive(Debug, Clone, Deserialize)]
pub struct PersonInput {
    #[serde(default)]
    pub name: Option<String>,
    pub address: String,
}

/// A name for a header: one line, no control character, capped.
fn clean_name(name: Option<&str>) -> Option<String> {
    let n: String = name?
        .chars()
        .filter(|c| !c.is_control())
        .take(NAME_MAX)
        .collect();
    let n = n.trim().to_string();
    (!n.is_empty()).then_some(n)
}

/// Checked people, duplicates dropped (by address, case aside), never
/// one of `skip`.
fn checked_people(list: &[PersonInput], skip: &mut Vec<String>) -> Result<Vec<Value>, AppError> {
    let mut out = Vec::new();
    for p in list {
        let address = p.address.trim();
        let parsed = Bare::from_str(address).map_err(|_| {
            AppError::refused("MAIL_INVALID_RECIPIENT", "This address is not valid")
                .with("address", address.chars().take(320).collect::<String>())
        })?;
        let key = parsed.to_string().to_lowercase();
        if skip.contains(&key) {
            continue;
        }
        skip.push(key);
        out.push(json!({ "name": clean_name(p.name.as_deref()), "address": parsed.to_string() }));
    }
    Ok(out)
}

fn person_inputs(v: &Value) -> Vec<PersonInput> {
    people(v)
        .into_iter()
        .map(|p| PersonInput {
            name: p.name,
            address: p.address,
        })
        .collect()
}

fn capped(s: &str, max: usize) -> String {
    s.chars().filter(|c| *c != '\0').take(max).collect()
}

// --------------------------------------------------------------- drafts

pub struct NewDraftInput {
    /// `new`, `reply`, `reply_all`, `forward`.
    pub kind: String,
    pub source_mail_id: Option<Uuid>,
    /// For `new`: the mailbox to send from (default: the first one).
    pub mailbox_id: Option<Uuid>,
    /// Prepared by the screen, in the person's language: "RE: …", the
    /// quoted text.
    pub subject: Option<String>,
    pub body: Option<String>,
}

/// A new draft. A reply goes to the sender (to the original recipients
/// when replying from Sent); reply-all adds every recipient but the
/// person's own addresses; a forward carries the source's attachments.
pub async fn create_draft(
    pool: &PgPool,
    user_id: Uuid,
    input: NewDraftInput,
) -> Result<Draft, AppError> {
    let kind = match input.kind.as_str() {
        k @ ("new" | "reply" | "reply_all" | "forward") => k,
        _ => {
            return Err(AppError::ValidationError(
                "kind must be new, reply, reply_all or forward".into(),
            ));
        }
    };
    let own = db::own_addresses(pool, user_id).await?;
    let subject = capped(input.subject.as_deref().unwrap_or(""), SUBJECT_MAX);
    let body = capped(input.body.as_deref().unwrap_or(""), BODY_MAX);
    let mut skip = own.clone();
    let (mailbox_id, to, cc, in_reply_to, forward, source) = if kind == "new" {
        let mailbox_id = match input.mailbox_id {
            Some(id) => db::get_for_user(pool, user_id, id)
                .await?
                .map(|m| m.id)
                .ok_or_else(|| AppError::NotFound("Mailbox not found".into()))?,
            None => db::list_for_user(pool, user_id)
                .await?
                .first()
                .map(|m| m.id)
                .ok_or_else(|| AppError::NotFound("Mailbox not found".into()))?,
        };
        (mailbox_id, Vec::new(), Vec::new(), None, Vec::new(), None)
    } else {
        let source_id = input
            .source_mail_id
            .ok_or_else(|| AppError::ValidationError("source_mail_id is required".into()))?;
        let mail = db::get_mail(pool, user_id, source_id)
            .await?
            .ok_or_else(|| AppError::NotFound("Mail not found".into()))?;
        let src = db::mail_source(pool, user_id, source_id)
            .await?
            .ok_or_else(|| AppError::NotFound("Mail not found".into()))?;
        let from = mail.from_address.clone().map(|address| PersonInput {
            name: mail.from_name.clone(),
            address,
        });
        let sent = mail.folder == "sent";
        let (to, cc) = match kind {
            "reply" if sent => (person_inputs(&mail.to_addrs), Vec::new()),
            "reply" => (from.into_iter().collect(), Vec::new()),
            "reply_all" => {
                let mut to: Vec<PersonInput> = if sent {
                    Vec::new()
                } else {
                    from.into_iter().collect()
                };
                to.extend(person_inputs(&mail.to_addrs));
                (to, person_inputs(&mail.cc_addrs))
            }
            _ => (Vec::new(), Vec::new()),
        };
        let to = checked_people(&to, &mut skip).unwrap_or_default();
        let cc = checked_people(&cc, &mut skip).unwrap_or_default();
        let forward: Vec<ForwardPart> = if kind == "forward" {
            super::attachments(&mail.attachments)
                .into_iter()
                .filter(|a| a.readable)
                .map(|a| ForwardPart {
                    index: a.index,
                    name: a.name,
                    size: a.size,
                    mime: a.mime,
                })
                .collect()
        } else {
            Vec::new()
        };
        let in_reply_to = (kind != "forward")
            .then(|| src.message_id.clone())
            .flatten();
        (
            mail.mailbox_id,
            to,
            cc,
            in_reply_to,
            forward,
            Some(source_id),
        )
    };
    let row = drafts::create(
        pool,
        &NewDraft {
            id: Uuid::new_v4(),
            user_id,
            mailbox_id,
            kind,
            source_mail_id: source,
            to: Value::Array(to),
            cc: Value::Array(cc),
            subject: &subject,
            body: &body,
            in_reply_to: in_reply_to.as_deref(),
            thread_references: in_reply_to.as_deref(),
            forward_parts: serde_json::to_value(&forward).unwrap_or(Value::Array(Vec::new())),
        },
    )
    .await?;
    view(pool, row).await
}

pub async fn get_draft(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<Draft, AppError> {
    let row = drafts::get(pool, user_id, id)
        .await?
        .ok_or_else(not_found)?;
    view(pool, row).await
}

pub struct DraftInput {
    pub mailbox_id: Uuid,
    pub to: Vec<PersonInput>,
    pub cc: Vec<PersonInput>,
    pub bcc: Vec<PersonInput>,
    pub subject: String,
    pub body: String,
    /// The forwarded attachments kept (their `index`); others dropped.
    pub forward: Vec<usize>,
}

/// Save what the person wrote. A draft waiting or sending refuses.
pub async fn update_draft(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
    input: DraftInput,
) -> Result<Draft, AppError> {
    let current = drafts::get(pool, user_id, id)
        .await?
        .ok_or_else(not_found)?;
    if db::get_for_user(pool, user_id, input.mailbox_id)
        .await?
        .is_none()
    {
        return Err(AppError::NotFound("Mailbox not found".into()));
    }
    if input.to.len() + input.cc.len() + input.bcc.len() > RECIPIENTS_MAX {
        return Err(
            AppError::refused("MAIL_TOO_MANY_RECIPIENTS", "Too many recipients")
                .with("max", RECIPIENTS_MAX as u64),
        );
    }
    let mut skip = Vec::new();
    let to = checked_people(&input.to, &mut skip)?;
    let cc = checked_people(&input.cc, &mut skip)?;
    let bcc = checked_people(&input.bcc, &mut skip)?;
    let forward: Vec<ForwardPart> = forward_parts(&current.forward_parts)
        .into_iter()
        .filter(|p| input.forward.contains(&p.index))
        .collect();
    let subject = capped(&input.subject, SUBJECT_MAX).replace(['\r', '\n'], " ");
    let body = capped(&input.body, BODY_MAX);
    let row = drafts::update(
        pool,
        user_id,
        id,
        &DraftEdit {
            mailbox_id: input.mailbox_id,
            to: Value::Array(to),
            cc: Value::Array(cc),
            bcc: Value::Array(bcc),
            subject: &subject,
            body: &body,
            forward_parts: serde_json::to_value(&forward).unwrap_or(Value::Array(Vec::new())),
        },
    )
    .await?
    .ok_or_else(busy)?;
    view(pool, row).await
}

pub async fn delete_draft(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<(), AppError> {
    if drafts::delete(pool, user_id, id).await? {
        Ok(())
    } else if drafts::get(pool, user_id, id).await?.is_some() {
        Err(busy())
    } else {
        Err(not_found())
    }
}

fn attachment_total(files: &[drafts::DraftFile], forward: &[ForwardPart]) -> i64 {
    files.iter().map(|f| f.size).sum::<i64>() + forward.iter().filter_map(|p| p.size).sum::<i64>()
}

fn too_large() -> AppError {
    AppError::refused(
        "MAIL_ATTACHMENTS_TOO_LARGE",
        "Attachments are limited to 25 MB in all",
    )
    .with("max", ATTACHMENTS_MAX)
}

/// A file from the device, joined to the draft.
pub async fn add_file(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
    name: &str,
    mime: &str,
    content: &[u8],
) -> Result<DraftFileInfo, AppError> {
    let draft = drafts::get(pool, user_id, id)
        .await?
        .ok_or_else(not_found)?;
    let files = drafts::files(pool, id).await?;
    if attachment_total(&files, &forward_parts(&draft.forward_parts)) + content.len() as i64
        > ATTACHMENTS_MAX
    {
        return Err(too_large());
    }
    let name: String = name
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\'))
        .take(FILE_NAME_MAX)
        .collect();
    let name = if name.trim().is_empty() {
        "piece-jointe".to_string()
    } else {
        name.trim().to_string()
    };
    let mime = match ContentType::parse(mime) {
        Ok(_) if mime.len() <= 100 => mime.to_ascii_lowercase(),
        _ => "application/octet-stream".to_string(),
    };
    let f = drafts::add_file(pool, user_id, id, &name, &mime, content)
        .await?
        .ok_or_else(busy)?;
    Ok(DraftFileInfo {
        id: f.id,
        name: f.name,
        size: f.size,
        mime: f.mime,
    })
}

pub async fn remove_file(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
    file_id: Uuid,
) -> Result<(), AppError> {
    if drafts::remove_file(pool, user_id, id, file_id).await? {
        Ok(())
    } else {
        Err(not_found())
    }
}

/// Wait `SEND_DELAY_SECS`, then send (unless undone).
pub async fn send_draft(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<Draft, AppError> {
    let draft = drafts::get(pool, user_id, id)
        .await?
        .ok_or_else(not_found)?;
    let recipients = people(&draft.to_addrs).len()
        + people(&draft.cc_addrs).len()
        + people(&draft.bcc_addrs).len();
    if recipients == 0 {
        return Err(AppError::refused(
            "MAIL_NO_RECIPIENT",
            "Add at least one recipient",
        ));
    }
    let target = db::smtp_target(pool, user_id, draft.mailbox_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Mailbox not found".into()))?;
    if target.smtp_host.is_none() || target.smtp_port.is_none() || target.smtp_security.is_none() {
        return Err(ErrorCode::SendNotConfigured.refusal());
    }
    let files = drafts::files(pool, id).await?;
    if attachment_total(&files, &forward_parts(&draft.forward_parts)) > ATTACHMENTS_MAX {
        return Err(too_large());
    }
    let row = drafts::queue(pool, user_id, id, SEND_DELAY_SECS)
        .await?
        .ok_or_else(busy)?;
    view(pool, row).await
}

/// Undo, within the ten seconds.
pub async fn cancel_send(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<Draft, AppError> {
    match drafts::cancel(pool, user_id, id).await? {
        Some(row) => view(pool, row).await,
        None if drafts::get(pool, user_id, id).await?.is_some() => Err(AppError::refused(
            "MAIL_SEND_TOO_LATE",
            "This mail has already left",
        )),
        None => Err(not_found()),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct KnownPerson {
    pub name: Option<String>,
    pub address: String,
}

/// People the person has exchanged mail with, for the recipient fields.
pub async fn known_people(
    pool: &PgPool,
    user_id: Uuid,
    q: &str,
) -> Result<Vec<KnownPerson>, AppError> {
    let q: String = q.trim().chars().take(100).collect();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let own = db::own_addresses(pool, user_id).await?;
    Ok(db::known_people(pool, user_id, &q, &own, 8)
        .await?
        .into_iter()
        .map(|p| KnownPerson {
            name: p.name,
            address: p.address,
        })
        .collect())
}

// --------------------------------------------------------------- outbox

/// Every couple of seconds: drafts whose ten seconds are over are sent,
/// one at a time; drafts left `sending` by a stop become `unknown`.
pub fn spawn_outbox(pool: PgPool, cfg: MailConfig) {
    super::filing::spawn_filer(pool.clone(), cfg.clone());
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(OUTBOX_TICK);
        loop {
            tick.tick().await;
            run_outbox_once(&pool, &cfg).await;
        }
    });
}

/// Held shared while a mail is claimed and handed over; taken alone, and
/// for good, by the stop.
static SENDING: tokio::sync::RwLock<()> = tokio::sync::RwLock::const_new(());

/// Wait for the mail being sent, at most `wait`, and send no other: cut
/// in the middle, nobody knows whether it left.
pub async fn stop_sending(wait: Duration) {
    match tokio::time::timeout(wait, SENDING.write()).await {
        Ok(guard) => std::mem::forget(guard),
        Err(_) => tracing::warn!("stopping while a mail is still being sent"),
    }
}

/// One round of the outbox (the tests call it directly).
pub async fn run_outbox_once(pool: &PgPool, cfg: &MailConfig) {
    if let Err(e) = drafts::expire_sending(pool, SENDING_LEASE_SECS).await {
        tracing::error!("outbox: {e:?}");
    }
    loop {
        let _sending = SENDING.read().await;
        match drafts::claim_due(pool).await {
            Ok(Some(draft)) => deliver_one(pool, cfg, draft).await,
            Ok(None) => break,
            Err(e) => {
                tracing::error!("outbox: {e:?}");
                break;
            }
        }
    }
}

async fn deliver_one(pool: &PgPool, cfg: &MailConfig, draft: DraftRow) {
    let outcome = deliver(pool, cfg, &draft).await;
    let recorded = match outcome {
        Ok(Sent { copy, to_file }) => {
            let done = drafts::finish_sent(pool, &draft, &copy, to_file.as_deref()).await;
            if done.is_ok() {
                audit_service::record(
                    pool,
                    AuditEvent::MailSent,
                    Actor::user(draft.user_id),
                    Some(draft.mailbox_id),
                    json!({}),
                )
                .await;
            }
            done
        }
        Err(code) => {
            tracing::warn!(draft_id = %draft.id, code = code.as_str(), "mail not sent");
            let status = if code == ErrorCode::OutcomeUnknown {
                "unknown"
            } else {
                "failed"
            };
            drafts::fail(pool, draft.id, status, code.as_str()).await
        }
    };
    if let Err(e) = recorded {
        // The message may be gone while the row says `sending`: the lease
        // turns it `unknown`, never `queued` again.
        tracing::error!(draft_id = %draft.id, "outbox: could not record the outcome: {e:?}");
    }
}

fn internal(e: AppError) -> ErrorCode {
    tracing::error!("outbox: {e:?}");
    ErrorCode::Other
}

fn mailbox_of(p: &Person) -> Result<Address, ErrorCode> {
    let address = Bare::from_str(&p.address).map_err(|_| ErrorCode::RecipientRefused)?;
    Ok(Address::new(clean_name(p.name.as_deref()), address))
}

/// What a send leaves: Devotion's copy, and the message as it left
/// (Bcc kept) when Devotion files it in the mailbox's Sent.
struct Sent {
    copy: NewMail,
    to_file: Option<Vec<u8>>,
}

/// Build and hand over one message.
async fn deliver(pool: &PgPool, cfg: &MailConfig, d: &DraftRow) -> Result<Sent, ErrorCode> {
    let since = Utc::now() - chrono::Duration::hours(24);
    if drafts::sends_since(pool, d.user_id, since)
        .await
        .map_err(internal)?
        >= DAILY_SENDS_MAX
    {
        return Err(ErrorCode::TooManySends);
    }
    let t = db::smtp_target(pool, d.user_id, d.mailbox_id)
        .await
        .map_err(internal)?
        .ok_or(ErrorCode::Gone)?;
    let (Some(host), Some(port), Some(security)) = (
        t.smtp_host.as_deref(),
        t.smtp_port.and_then(|p| u16::try_from(p).ok()),
        t.smtp_security.as_deref().and_then(Security::parse),
    ) else {
        return Err(ErrorCode::SendNotConfigured);
    };
    let password = match t.smtp_password_sealed.as_deref() {
        Some(sealed) => cfg
            .smtp_sealing
            .as_ref()
            .and_then(|k| k.open(t.id.as_bytes(), sealed)),
        None => cfg
            .sealing
            .as_ref()
            .and_then(|k| k.open(t.id.as_bytes(), &t.password_sealed)),
    }
    .ok_or(ErrorCode::Other)?;

    let name = drafts::user_name(pool, d.user_id).await.map_err(internal)?;
    let from = Address::new(
        clean_name(name.as_deref()),
        Bare::from_str(&t.address).map_err(|_| ErrorCode::InvalidAddress)?,
    );
    let domain = t
        .address
        .rsplit('@')
        .next()
        .unwrap_or("devotion.local")
        .to_string();
    let message_id = format!("{}@{domain}", Uuid::new_v4().simple());
    let (to, cc, bcc) = (
        people(&d.to_addrs),
        people(&d.cc_addrs),
        people(&d.bcc_addrs),
    );
    // Bcc stays in the built message for the filed copy (the sender's own
    // record); it is removed before the message leaves.
    let mut b = Message::builder()
        .keep_bcc()
        .from(from)
        .subject(d.subject.clone())
        .date_now()
        .message_id(Some(format!("<{message_id}>")));
    for p in &to {
        b = b.to(mailbox_of(p)?);
    }
    for p in &cc {
        b = b.cc(mailbox_of(p)?);
    }
    for p in &bcc {
        b = b.bcc(mailbox_of(p)?);
    }
    if let Some(id) = d.in_reply_to.as_deref().filter(|i| !i.is_empty()) {
        b = b.in_reply_to(format!("<{id}>"));
    }
    if let Some(r) = d.thread_references.as_deref().filter(|r| !r.is_empty()) {
        b = b.references(format!("<{r}>"));
    }

    let mut attachments = drafts::file_contents(pool, d.id).await.map_err(internal)?;
    let forward = forward_parts(&d.forward_parts);
    if !forward.is_empty() {
        let source = d.source_mail_id.ok_or(ErrorCode::Gone)?;
        let indices: Vec<usize> = forward.iter().map(|p| p.index).collect();
        for (name, mime, bytes) in parts::read_parts(pool, cfg, d.user_id, source, &indices).await?
        {
            attachments.push((
                name.unwrap_or_else(|| "piece-jointe".into()),
                mime.unwrap_or_else(|| "application/octet-stream".into()),
                bytes,
            ));
        }
    }
    let listed: Vec<Value> = attachments
        .iter()
        .map(|(name, mime, bytes)| {
            json!({ "name": name, "size": bytes.len(), "mime": mime, "part": "", "enc": "", "cid": null, "inline": false })
        })
        .collect();
    let mut message = if attachments.is_empty() {
        b.header(ContentType::TEXT_PLAIN).body(d.body.clone())
    } else {
        let mut mixed = MultiPart::mixed().singlepart(SinglePart::plain(d.body.clone()));
        for (name, mime, bytes) in attachments {
            let ct = ContentType::parse(&mime).unwrap_or_else(|_| {
                ContentType::parse("application/octet-stream").expect("static type")
            });
            mixed = mixed.singlepart(Attachment::new(name).body(bytes, ct));
        }
        b.multipart(mixed)
    }
    .map_err(|_| ErrorCode::MessageRefused)?;

    let envelope = message.envelope();
    let from_bare = envelope
        .from()
        .map(ToString::to_string)
        .ok_or(ErrorCode::InvalidAddress)?;
    let rcpts: Vec<String> = envelope.to().iter().map(ToString::to_string).collect();
    let to_file = t.files_sent.then(|| message.formatted());
    message.headers_mut().remove::<header::Bcc>();
    let data = message.formatted();
    smtp::send(
        cfg,
        &SmtpTarget {
            host,
            port,
            security,
            username: &t.username,
            password: &password,
        },
        &Outgoing {
            from: &from_bare,
            to: &rcpts,
            data: &data,
        },
    )
    .await?;
    drop(password);

    let now = Utc::now();
    let people_json = |list: &[Person]| {
        Value::Array(
            list.iter()
                .map(|p| json!({ "name": p.name, "address": p.address }))
                .collect(),
        )
    };
    let copy = NewMail {
        uid: 0,
        message_id: Some(message_id),
        from_name: clean_name(name.as_deref()),
        from_address: Some(t.address.clone()),
        to: people_json(&to),
        cc: people_json(&cc),
        subject: Some(d.subject.clone()).filter(|s| !s.is_empty()),
        sent_at: Some(now),
        sort_at: now,
        snippet: content::snippet(&d.body),
        body_text: d.body.clone(),
        text_truncated: false,
        body_html: None,
        html_truncated: false,
        remote_images: Value::Array(Vec::new()),
        attachments: Value::Array(listed),
        seen: true,
    };
    Ok(Sent { copy, to_file })
}

// ------------------------------------------------------- settings

/// Where a mailbox sends, as its owner sets it.
pub struct SmtpInput {
    pub host: String,
    pub port: i64,
    pub security: String,
    /// `None`: keep; `Some("")`: back to the reading password; else this
    /// one (sealed under its own purpose).
    pub password: Option<String>,
}

fn checked_smtp(input: &SmtpInput) -> Result<(String, u16, Security), ErrorCode> {
    let host = input.host.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() || host.len() > 253 || host.contains(['/', ':', ' ', '@']) {
        return Err(ErrorCode::InvalidAddress);
    }
    let port = u16::try_from(input.port)
        .ok()
        .filter(|p| *p > 0)
        .ok_or(ErrorCode::InvalidAddress)?;
    let security = Security::parse(&input.security).ok_or(ErrorCode::InvalidAddress)?;
    Ok((host, port, security))
}

/// Test, then store, where a mailbox sends.
pub async fn set_smtp(
    pool: &PgPool,
    cfg: &MailConfig,
    user_id: Uuid,
    id: Uuid,
    input: SmtpInput,
) -> Result<(), AppError> {
    let (host, port, security) = checked_smtp(&input).map_err(ErrorCode::refusal)?;
    let target = db::smtp_target(pool, user_id, id)
        .await?
        .ok_or_else(|| AppError::NotFound("Mailbox not found".into()))?;
    let reading = cfg
        .sealing
        .as_ref()
        .and_then(|k| k.open(id.as_bytes(), &target.password_sealed));
    let current_own = target.smtp_password_sealed.as_deref().and_then(|s| {
        cfg.smtp_sealing
            .as_ref()
            .and_then(|k| k.open(id.as_bytes(), s))
    });
    let password = match input.password.as_deref().map(str::trim) {
        Some("") => reading.clone(),
        Some(p) => Some(p.to_string()),
        None => current_own.or(reading),
    }
    .ok_or_else(|| ErrorCode::Other.refusal())?;
    smtp::test(
        cfg,
        &SmtpTarget {
            host: &host,
            port,
            security,
            username: &target.username,
            password: &password,
        },
    )
    .await
    .map_err(ErrorCode::refusal)?;
    let sealed = match input.password.as_deref().map(str::trim) {
        Some("") => Some(None),
        Some(p) => {
            let key = cfg
                .smtp_sealing
                .as_ref()
                .ok_or_else(|| ErrorCode::Other.refusal())?;
            Some(Some(key.seal(id.as_bytes(), p)))
        }
        None => None,
    };
    db::set_smtp(
        pool,
        user_id,
        id,
        &host,
        i32::from(port),
        security.as_str(),
        sealed.as_ref().map(|s| s.as_deref()),
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipients_are_checked_deduplicated_and_never_the_person() {
        let mut skip = vec!["me@gmail.com".to_string()];
        let list = vec![
            PersonInput {
                name: Some("Marie\r\nBcc: x@evil.example".into()),
                address: "Marie@Notaire.fr".into(),
            },
            PersonInput {
                name: None,
                address: "marie@notaire.fr".into(),
            },
            PersonInput {
                name: None,
                address: "ME@gmail.com".into(),
            },
        ];
        let out = checked_people(&list, &mut skip).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["address"], "Marie@Notaire.fr");
        assert!(!out[0]["name"].as_str().unwrap().contains('\n'));
        let bad = vec![PersonInput {
            name: None,
            address: "x@y.fr>\r\nRCPT TO:<z@w.fr".into(),
        }];
        assert!(checked_people(&bad, &mut Vec::new()).is_err());
    }

    #[test]
    fn a_sending_server_is_checked_before_any_network() {
        let input = |host: &str, port: i64, security: &str| SmtpInput {
            host: host.into(),
            port,
            security: security.into(),
            password: None,
        };
        assert_eq!(
            checked_smtp(&input("SMTP.Mail.Me.Com.", 587, "starttls")).unwrap(),
            ("smtp.mail.me.com".to_string(), 587, Security::StartTls)
        );
        for (h, p, s) in [
            ("", 465, "tls"),
            ("smtp.x.fr/a", 465, "tls"),
            ("smtp.x.fr", 0, "tls"),
            ("smtp.x.fr", 465, "ssl"),
        ] {
            assert_eq!(
                checked_smtp(&input(h, p, s)).err(),
                Some(ErrorCode::InvalidAddress),
                "{h} {p} {s}"
            );
        }
    }
}
