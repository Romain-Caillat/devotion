//! capture/sync-mailboxes — `/api/mailboxes` and `/api/mails`.
//!
//! Private routes (not on the middleware allowlist), hidden from
//! restricted devices (`device_route` → 404), user-only (a share link or
//! a device gets 401 before any lookup), and owner-only: another
//! person's mailbox or mail answers 404 like an unknown one. The
//! password travels in a request body only, never in an address (request
//! URIs reach the trace log), and no response carries it; the mailbox
//! address is never in a query string either.

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::api::rest::access::Access;
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::mail::{self, ConnectInput, MailConfig, MailQuery};

use super::response::{created, ok};

/// The rejection text may quote the body (the password): keep it out.
fn bad_body() -> AppError {
    AppError::ValidationError(
        "Expected a JSON body with an address, a server and a password".into(),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectBody {
    pub address: String,
    #[serde(default)]
    pub username: Option<String>,
    pub password: String,
    pub host: String,
    pub port: i64,
}

// Not derived: the password stays out of every log.
impl std::fmt::Debug for ConnectBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectBody")
            .field("host", &self.host)
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

impl From<ConnectBody> for ConnectInput {
    fn from(b: ConnectBody) -> Self {
        ConnectInput {
            address: b.address,
            username: b.username,
            password: b.password,
            host: b.host,
            port: b.port,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuessBody {
    pub address: String,
}

/// `POST /api/mailboxes/guess`
pub async fn guess(
    access: Access,
    body: Result<Json<GuessBody>, JsonRejection>,
) -> Result<Response, AppError> {
    access.user_id()?;
    let Json(body) = body.map_err(|_| AppError::ValidationError("Expected an address".into()))?;
    Ok(ok(mail::guess(&body.address).await?).into_response())
}

/// `POST /api/mailboxes/test` — tries the connection, stores nothing.
pub async fn test(
    Extension(cfg): Extension<MailConfig>,
    access: Access,
    body: Result<Json<ConnectBody>, JsonRejection>,
) -> Result<Response, AppError> {
    access.user_id()?;
    let Json(body) = body.map_err(|_| bad_body())?;
    Ok(ok(mail::test(&cfg, body.into()).await).into_response())
}

/// `POST /api/mailboxes`
pub async fn create(
    State(pool): State<PgPool>,
    Extension(cfg): Extension<MailConfig>,
    access: Access,
    body: Result<Json<ConnectBody>, JsonRejection>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    let Json(body) = body.map_err(|_| bad_body())?;
    let mailbox = mail::create(&pool, &cfg, user_id, body.into()).await?;
    // Who and which mailbox (by id): never its address — another member's
    // address must not surface in the owner-read journal — nor the
    // password.
    audit_service::record(
        &pool,
        AuditEvent::MailboxAdded,
        Actor::caller(&access.caller),
        Some(mailbox.id),
        json!({}),
    )
    .await;
    Ok(created(mailbox).into_response())
}

/// `GET /api/mailboxes`
pub async fn list(State(pool): State<PgPool>, access: Access) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(mail::list(&pool, user_id).await?).into_response())
}

/// `DELETE /api/mailboxes/{id}` — the mailbox and its copied mails; the
/// real mailbox is not touched.
pub async fn delete(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    mail::delete(&pool, user_id, id).await?;
    // The mailbox id only, never its address (see `create`).
    audit_service::record(
        &pool,
        AuditEvent::MailboxRemoved,
        Actor::caller(&access.caller),
        Some(id),
        json!({}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `POST /api/mailboxes/{id}/sync`
pub async fn sync(
    State(pool): State<PgPool>,
    Extension(cfg): Extension<MailConfig>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(mail::sync_now(&pool, &cfg, user_id, id).await?).into_response())
}

/// Read as text: an empty value (`?mailbox_id=&limit=`) means "not
/// given", as the contract writes it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MailsParams {
    pub mailbox_id: Option<String>,
    pub folder: Option<String>,
    pub before: Option<String>,
    pub limit: Option<String>,
    /// capture/search-mails — words that must all appear.
    pub q: Option<String>,
}

fn given(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// `GET /api/mails?mailbox_id=&folder=&before=&limit=&q=`
pub async fn list_mails(
    State(pool): State<PgPool>,
    access: Access,
    params: Result<Query<MailsParams>, QueryRejection>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    let Query(p) = params.map_err(|e| AppError::ValidationError(e.body_text()))?;
    let mailbox_id = given(p.mailbox_id)
        .map(|s| s.parse::<Uuid>())
        .transpose()
        .map_err(|_| AppError::ValidationError("mailbox_id must be a UUID".into()))?;
    let limit = given(p.limit)
        .map(|s| s.parse::<i64>())
        .transpose()
        .map_err(|_| AppError::ValidationError("limit must be a number".into()))?;
    let page = mail::list_mails(
        &pool,
        user_id,
        MailQuery {
            mailbox_id,
            folder: given(p.folder),
            before: given(p.before),
            limit,
            q: given(p.q),
        },
    )
    .await?;
    Ok(ok(page).into_response())
}

/// `GET /api/mails/{id}`
pub async fn get_mail(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(mail::get_mail(&pool, user_id, id).await?).into_response())
}

// ------------------------------------------- capture/read-mails-as-sent

/// Headers of every part served: never sniffed, never framed, never
/// shared, and run as nothing if opened on its own.
fn part_headers(content_type: &str) -> [(header::HeaderName, String); 5] {
    [
        (header::CONTENT_TYPE, content_type.to_string()),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
        (header::X_FRAME_OPTIONS, "DENY".to_string()),
        (
            header::CONTENT_SECURITY_POLICY,
            "sandbox; default-src 'none'".to_string(),
        ),
        (header::CACHE_CONTROL, "private, no-store".to_string()),
    ]
}

/// `GET /api/mails/{id}/inline-images` — the images the layout embeds,
/// read from the mailbox in one login: `[{cid, mime, data}]` (base64).
pub async fn inline_images(
    State(pool): State<PgPool>,
    Extension(cfg): Extension<MailConfig>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(mail::parts::inline_images(&pool, &cfg, user_id, id).await?).into_response())
}

/// `GET /api/mails/{id}/remote-images/{n}` — the mail's `n`-th remote
/// image, fetched by the server. Only an address of that mail.
pub async fn remote_image(
    State(pool): State<PgPool>,
    Extension(cfg): Extension<MailConfig>,
    access: Access,
    Path((id, n)): Path<(Uuid, usize)>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    let (mime, bytes) = mail::parts::remote_image(&pool, &cfg, user_id, id, n).await?;
    Ok((StatusCode::OK, part_headers(mime), bytes).into_response())
}

/// `GET /api/mails/{id}/attachments/{index}` — one attachment, read from
/// the mailbox now. Always `attachment`: the screen decides whether a PDF
/// or an image opens; anything else is only ever saved.
pub async fn attachment(
    State(pool): State<PgPool>,
    Extension(cfg): Extension<MailConfig>,
    access: Access,
    Path((id, index)): Path<(Uuid, usize)>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    let d = mail::parts::attachment(&pool, &cfg, user_id, id, index).await?;
    let name = d.name.as_deref().unwrap_or("piece-jointe");
    let disposition = format!(
        "attachment; filename=\"{}\"; filename*=UTF-8''{}",
        super::files::sanitize_filename_for_header(name),
        super::files::percent_encode_for_header(name)
    );
    let mut headers = part_headers(d.preview.unwrap_or("application/octet-stream")).to_vec();
    headers.push((header::CONTENT_DISPOSITION, disposition));
    let mut response = (StatusCode::OK, d.bytes).into_response();
    for (k, v) in headers {
        if let Ok(v) = v.parse() {
            response.headers_mut().insert(k, v);
        }
    }
    Ok(response)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeenBody {
    pub seen: bool,
}

/// `PUT /api/mails/{id}/seen` `{seen}` — capture/mark-mails-read: read or
/// unread, in Devotion only.
pub async fn set_seen(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
    body: Result<Json<SeenBody>, JsonRejection>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    let Json(body) = body.map_err(|e| AppError::ValidationError(e.body_text()))?;
    let seen = mail::set_seen(&pool, user_id, id, body.seen).await?;
    Ok(ok(json!({ "seen": seen })).into_response())
}

/// `GET /api/mails/unread-count` — unread mails in the person's inboxes.
pub async fn unread_count(
    State(pool): State<PgPool>,
    access: Access,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(json!({ "count": mail::unread_count(&pool, user_id).await? })).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SenderImagesBody {
    pub allowed: bool,
}

/// `PUT /api/mails/{id}/sender-images` `{allowed}` — show (or stop
/// showing) this mail's sender's remote images without asking.
pub async fn sender_images(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
    body: Result<Json<SenderImagesBody>, JsonRejection>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    let Json(body) = body.map_err(|e| AppError::ValidationError(e.body_text()))?;
    let allowed = mail::parts::set_sender_images(&pool, user_id, id, body.allowed).await?;
    Ok(ok(json!({ "allowed": allowed })).into_response())
}

// ------------------------------------------------ capture/send-mails

use crate::services::mail::send::{
    self as sending, DraftInput, NewDraftInput, PersonInput, SmtpInput,
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewDraftBody {
    pub kind: String,
    #[serde(default)]
    pub source_mail_id: Option<Uuid>,
    #[serde(default)]
    pub mailbox_id: Option<Uuid>,
    #[serde(default)]
    pub subject: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
}

/// `POST /api/mail-drafts` — a new mail, or a reply, reply-all or forward
/// of one of the person's mails (recipients and thread prepared here).
pub async fn create_draft(
    State(pool): State<PgPool>,
    access: Access,
    body: Result<Json<NewDraftBody>, JsonRejection>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    let Json(b) = body.map_err(|e| AppError::ValidationError(e.body_text()))?;
    let draft = sending::create_draft(
        &pool,
        user_id,
        NewDraftInput {
            kind: b.kind,
            source_mail_id: b.source_mail_id,
            mailbox_id: b.mailbox_id,
            subject: b.subject,
            body: b.body,
        },
    )
    .await?;
    Ok(created(draft).into_response())
}

/// `GET /api/mail-drafts/{id}`
pub async fn get_draft(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(sending::get_draft(&pool, user_id, id).await?).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftBody {
    pub mailbox_id: Uuid,
    #[serde(default)]
    pub to: Vec<PersonInput>,
    #[serde(default)]
    pub cc: Vec<PersonInput>,
    #[serde(default)]
    pub bcc: Vec<PersonInput>,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub body: String,
    /// The forwarded attachments kept, by `index`.
    #[serde(default)]
    pub forward: Vec<usize>,
}

/// `PUT /api/mail-drafts/{id}` — save; refused while waiting or sending.
pub async fn update_draft(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
    body: Result<Json<DraftBody>, JsonRejection>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    let Json(b) = body.map_err(|e| AppError::ValidationError(e.body_text()))?;
    let draft = sending::update_draft(
        &pool,
        user_id,
        id,
        DraftInput {
            mailbox_id: b.mailbox_id,
            to: b.to,
            cc: b.cc,
            bcc: b.bcc,
            subject: b.subject,
            body: b.body,
            forward: b.forward,
        },
    )
    .await?;
    Ok(ok(draft).into_response())
}

/// `DELETE /api/mail-drafts/{id}` — throw the draft away (in Devotion;
/// nothing is ever deleted in the mailbox).
pub async fn delete_draft(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    sending::delete_draft(&pool, user_id, id).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `POST /api/mail-drafts/{id}/files` — a file from the device, as the
/// body; its name in `x-file-name` (percent-encoded), its type in
/// `content-type`.
pub async fn add_draft_file(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    let name = headers
        .get("x-file-name")
        .and_then(|v| v.to_str().ok())
        .map(|v| {
            url::form_urlencoded::parse(format!("n={v}").as_bytes())
                .next()
                .map(|(_, n)| n.into_owned())
                .unwrap_or_default()
        })
        .unwrap_or_default();
    let mime = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream");
    let file = sending::add_file(&pool, user_id, id, &name, mime, &body).await?;
    Ok(created(file).into_response())
}

/// `DELETE /api/mail-drafts/{id}/files/{file_id}`
pub async fn remove_draft_file(
    State(pool): State<PgPool>,
    access: Access,
    Path((id, file_id)): Path<(Uuid, Uuid)>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    sending::remove_file(&pool, user_id, id, file_id).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `POST /api/mail-drafts/{id}/send` — leaves in ten seconds unless
/// undone.
pub async fn send_draft(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(sending::send_draft(&pool, user_id, id).await?).into_response())
}

/// `POST /api/mail-drafts/{id}/cancel` — undo, within the ten seconds.
pub async fn cancel_send(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(sending::cancel_send(&pool, user_id, id).await?).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeopleParams {
    #[serde(default)]
    pub q: String,
}

/// `GET /api/mail-recipients?q=` — people the person exchanged mail with.
pub async fn known_people(
    State(pool): State<PgPool>,
    access: Access,
    params: Result<Query<PeopleParams>, QueryRejection>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    let Query(p) = params.map_err(|e| AppError::ValidationError(e.body_text()))?;
    Ok(ok(sending::known_people(&pool, user_id, &p.q).await?).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SmtpBody {
    pub host: String,
    pub port: i64,
    pub security: String,
    /// Absent: keep; empty: the reading password; else a sending password.
    #[serde(default)]
    pub password: Option<String>,
}

// Not derived: it may carry a password.
impl std::fmt::Debug for SmtpBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmtpBody")
            .field("host", &self.host)
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

/// `PUT /api/mailboxes/{id}/smtp` — where the mailbox sends; tested
/// (connect and sign in, nothing sent) before it is stored.
pub async fn set_smtp(
    State(pool): State<PgPool>,
    Extension(cfg): Extension<MailConfig>,
    access: Access,
    Path(id): Path<Uuid>,
    body: Result<Json<SmtpBody>, JsonRejection>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    let Json(b) = body.map_err(|_| bad_body())?;
    sending::set_smtp(
        &pool,
        &cfg,
        user_id,
        id,
        SmtpInput {
            host: b.host,
            port: b.port,
            security: b.security,
            password: b.password,
        },
    )
    .await?;
    let mailbox = mail::list(&pool, user_id)
        .await?
        .into_iter()
        .find(|m| m.id == id)
        .ok_or_else(|| AppError::NotFound("Mailbox not found".into()))?;
    Ok(ok(mailbox).into_response())
}
