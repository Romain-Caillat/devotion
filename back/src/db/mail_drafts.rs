//! capture/send-mails — `mail_drafts`, `mail_draft_files` and
//! `mail_sends` SQL adapter.
//!
//! Every read and write a person makes takes their id. Status moves are
//! single statements guarded by the expected status, so the screen, the
//! ten-second undo and the sender never act on the same draft at once:
//! `draft|failed|unknown -> queued -> sending -> (deleted: sent) | failed
//! | unknown`.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::mailboxes::NewMail;
use crate::error::AppError;

fn db_err(context: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |e| AppError::InternalError(format!("{context}: {e}"))
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct DraftRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub mailbox_id: Uuid,
    pub kind: String,
    pub source_mail_id: Option<Uuid>,
    pub to_addrs: serde_json::Value,
    pub cc_addrs: serde_json::Value,
    pub bcc_addrs: serde_json::Value,
    pub subject: String,
    pub body: String,
    pub in_reply_to: Option<String>,
    pub thread_references: Option<String>,
    pub forward_parts: serde_json::Value,
    pub status: String,
    pub send_after: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub updated_at: DateTime<Utc>,
}

const DRAFT_COLUMNS: &str = "id, user_id, mailbox_id, kind, source_mail_id, to_addrs, cc_addrs,
    bcc_addrs, subject, body, in_reply_to, thread_references, forward_parts, status, send_after,
    last_error, updated_at";

/// The statuses a person may edit, send or delete from.
const EDITABLE: &str = "('draft', 'failed', 'unknown')";

pub(crate) struct NewDraft<'a> {
    pub id: Uuid,
    pub user_id: Uuid,
    pub mailbox_id: Uuid,
    pub kind: &'a str,
    pub source_mail_id: Option<Uuid>,
    pub to: serde_json::Value,
    pub cc: serde_json::Value,
    pub subject: &'a str,
    pub body: &'a str,
    pub in_reply_to: Option<&'a str>,
    pub thread_references: Option<&'a str>,
    pub forward_parts: serde_json::Value,
}

pub(crate) async fn create(pool: &PgPool, d: &NewDraft<'_>) -> Result<DraftRow, AppError> {
    sqlx::query_as::<_, DraftRow>(&format!(
        "INSERT INTO mail_drafts (id, user_id, mailbox_id, kind, source_mail_id, to_addrs,
             cc_addrs, subject, body, in_reply_to, thread_references, forward_parts)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
         RETURNING {DRAFT_COLUMNS}"
    ))
    .bind(d.id)
    .bind(d.user_id)
    .bind(d.mailbox_id)
    .bind(d.kind)
    .bind(d.source_mail_id)
    .bind(&d.to)
    .bind(&d.cc)
    .bind(d.subject)
    .bind(d.body)
    .bind(d.in_reply_to)
    .bind(d.thread_references)
    .bind(&d.forward_parts)
    .fetch_one(pool)
    .await
    .map_err(db_err("create draft"))
}

pub(crate) async fn get(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<DraftRow>, AppError> {
    sqlx::query_as::<_, DraftRow>(&format!(
        "SELECT {DRAFT_COLUMNS} FROM mail_drafts WHERE id = $1 AND user_id = $2"
    ))
    .bind(id)
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .map_err(db_err("read draft"))
}

pub(crate) struct DraftEdit<'a> {
    pub mailbox_id: Uuid,
    pub to: serde_json::Value,
    pub cc: serde_json::Value,
    pub bcc: serde_json::Value,
    pub subject: &'a str,
    pub body: &'a str,
    pub forward_parts: serde_json::Value,
}

/// Edit a draft not waiting or sending; it becomes a plain draft again.
/// `None`: none such (unknown, someone else's, or busy).
pub(crate) async fn update(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
    e: &DraftEdit<'_>,
) -> Result<Option<DraftRow>, AppError> {
    sqlx::query_as::<_, DraftRow>(&format!(
        "UPDATE mail_drafts SET mailbox_id = $3, to_addrs = $4, cc_addrs = $5, bcc_addrs = $6,
             subject = $7, body = $8, forward_parts = $9, status = 'draft', last_error = NULL,
             updated_at = now()
         WHERE id = $1 AND user_id = $2 AND status IN {EDITABLE}
         RETURNING {DRAFT_COLUMNS}"
    ))
    .bind(id)
    .bind(user_id)
    .bind(e.mailbox_id)
    .bind(&e.to)
    .bind(&e.cc)
    .bind(&e.bcc)
    .bind(e.subject)
    .bind(e.body)
    .bind(&e.forward_parts)
    .fetch_optional(pool)
    .await
    .map_err(db_err("edit draft"))
}

/// Wait `delay` then send. `None`: none such, or busy.
pub(crate) async fn queue(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
    delay_secs: i64,
) -> Result<Option<DraftRow>, AppError> {
    sqlx::query_as::<_, DraftRow>(&format!(
        "UPDATE mail_drafts SET status = 'queued', last_error = NULL,
             send_after = now() + make_interval(secs => $3), updated_at = now()
         WHERE id = $1 AND user_id = $2 AND status IN {EDITABLE}
         RETURNING {DRAFT_COLUMNS}"
    ))
    .bind(id)
    .bind(user_id)
    .bind(delay_secs as f64)
    .fetch_optional(pool)
    .await
    .map_err(db_err("queue draft"))
}

/// Undo a send still waiting. `None`: too late (or none such).
pub(crate) async fn cancel(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<DraftRow>, AppError> {
    sqlx::query_as::<_, DraftRow>(&format!(
        "UPDATE mail_drafts SET status = 'draft', send_after = NULL, updated_at = now()
         WHERE id = $1 AND user_id = $2 AND status = 'queued'
         RETURNING {DRAFT_COLUMNS}"
    ))
    .bind(id)
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .map_err(db_err("cancel send"))
}

/// Throw a draft away (a waiting one too). `false`: none such, or sending.
pub(crate) async fn delete(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<bool, AppError> {
    let done = sqlx::query(
        "DELETE FROM mail_drafts WHERE id = $1 AND user_id = $2 AND status <> 'sending'",
    )
    .bind(id)
    .bind(user_id)
    .execute(pool)
    .await
    .map_err(db_err("delete draft"))?;
    Ok(done.rows_affected() == 1)
}

/// The next draft due, taken for sending in the same statement: no two
/// senders ever hold it.
pub(crate) async fn claim_due(pool: &PgPool) -> Result<Option<DraftRow>, AppError> {
    sqlx::query_as::<_, DraftRow>(&format!(
        "UPDATE mail_drafts SET status = 'sending', claimed_at = now()
         WHERE id = (
           SELECT id FROM mail_drafts
           WHERE status = 'queued' AND send_after <= now()
           ORDER BY send_after LIMIT 1
           FOR UPDATE SKIP LOCKED
         )
         RETURNING {DRAFT_COLUMNS}"
    ))
    .fetch_optional(pool)
    .await
    .map_err(db_err("claim draft"))
}

/// Drafts left `sending` longer than `lease_secs` (the server stopped
/// mid-send): their outcome is unknown, they are never sent again on
/// their own.
pub(crate) async fn expire_sending(pool: &PgPool, lease_secs: i64) -> Result<u64, AppError> {
    let done = sqlx::query(
        "UPDATE mail_drafts SET status = 'unknown', last_error = 'outcome_unknown', updated_at = now()
         WHERE status = 'sending' AND claimed_at < now() - make_interval(secs => $1)",
    )
    .bind(lease_secs as f64)
    .execute(pool)
    .await
    .map_err(db_err("expire sends"))?;
    Ok(done.rows_affected())
}

/// A send that did not happen (`failed`) or may have (`unknown`).
pub(crate) async fn fail(
    pool: &PgPool,
    id: Uuid,
    status: &str,
    code: &str,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE mail_drafts SET status = $2, last_error = $3, updated_at = now()
         WHERE id = $1 AND status = 'sending'",
    )
    .bind(id)
    .bind(status)
    .bind(code)
    .execute(pool)
    .await
    .map_err(db_err("record failed send"))?;
    Ok(())
}

/// Sent: Devotion keeps its own copy, the send is counted, the draft
/// and its files go. One transaction.
pub(crate) async fn finish_sent(
    pool: &PgPool,
    draft: &DraftRow,
    copy: &NewMail,
    to_file: Option<&[u8]>,
) -> Result<(), AppError> {
    let mut tx = pool.begin().await.map_err(db_err("begin sent"))?;
    crate::db::mailboxes::insert_sent_copy(&mut tx, draft.mailbox_id, copy).await?;
    if let (Some(message), Some(message_id), Some(sent_at)) =
        (to_file, copy.message_id.as_deref(), copy.sent_at)
    {
        crate::db::mail_filings::insert(&mut tx, draft.mailbox_id, message_id, message, sent_at)
            .await?;
    }
    sqlx::query("INSERT INTO mail_sends (user_id, mailbox_id) VALUES ($1, $2)")
        .bind(draft.user_id)
        .bind(draft.mailbox_id)
        .execute(&mut *tx)
        .await
        .map_err(db_err("count send"))?;
    sqlx::query("DELETE FROM mail_drafts WHERE id = $1")
        .bind(draft.id)
        .execute(&mut *tx)
        .await
        .map_err(db_err("drop sent draft"))?;
    tx.commit().await.map_err(db_err("commit sent"))
}

/// The person's display name, for the From header.
pub(crate) async fn user_name(pool: &PgPool, user_id: Uuid) -> Result<Option<String>, AppError> {
    sqlx::query_scalar::<_, Option<String>>("SELECT name FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(pool)
        .await
        .map(Option::flatten)
        .map_err(db_err("read user name"))
}

/// Mails handed to a provider by this person since `since`.
pub(crate) async fn sends_since(
    pool: &PgPool,
    user_id: Uuid,
    since: DateTime<Utc>,
) -> Result<i64, AppError> {
    sqlx::query_scalar("SELECT count(*) FROM mail_sends WHERE user_id = $1 AND sent_at >= $2")
        .bind(user_id)
        .bind(since)
        .fetch_one(pool)
        .await
        .map_err(db_err("count sends"))
}

// ------------------------------------------------------------- files

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct DraftFile {
    pub id: Uuid,
    pub name: String,
    pub mime: String,
    pub size: i64,
}

pub(crate) async fn files(pool: &PgPool, draft_id: Uuid) -> Result<Vec<DraftFile>, AppError> {
    sqlx::query_as::<_, DraftFile>(
        "SELECT id, name, mime, size FROM mail_draft_files WHERE draft_id = $1 ORDER BY created_at, id",
    )
    .bind(draft_id)
    .fetch_all(pool)
    .await
    .map_err(db_err("list draft files"))
}

/// The files with their content, to send.
pub(crate) async fn file_contents(
    pool: &PgPool,
    draft_id: Uuid,
) -> Result<Vec<(String, String, Vec<u8>)>, AppError> {
    sqlx::query_as::<_, (String, String, Vec<u8>)>(
        "SELECT name, mime, content FROM mail_draft_files WHERE draft_id = $1 ORDER BY created_at, id",
    )
    .bind(draft_id)
    .fetch_all(pool)
    .await
    .map_err(db_err("read draft files"))
}

/// Add a file to an editable draft. `None`: none such, or busy.
pub(crate) async fn add_file(
    pool: &PgPool,
    user_id: Uuid,
    draft_id: Uuid,
    name: &str,
    mime: &str,
    content: &[u8],
) -> Result<Option<DraftFile>, AppError> {
    sqlx::query_as::<_, DraftFile>(&format!(
        "INSERT INTO mail_draft_files (id, draft_id, name, mime, size, content)
         SELECT $1, d.id, $3, $4, $5, $6 FROM mail_drafts d
         WHERE d.id = $2 AND d.user_id = $7 AND d.status IN {EDITABLE}
         RETURNING id, name, mime, size"
    ))
    .bind(Uuid::new_v4())
    .bind(draft_id)
    .bind(name)
    .bind(mime)
    .bind(content.len() as i64)
    .bind(content)
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .map_err(db_err("add draft file"))
}

pub(crate) async fn remove_file(
    pool: &PgPool,
    user_id: Uuid,
    draft_id: Uuid,
    file_id: Uuid,
) -> Result<bool, AppError> {
    let done = sqlx::query(&format!(
        "DELETE FROM mail_draft_files f USING mail_drafts d
         WHERE f.id = $1 AND f.draft_id = $2 AND d.id = f.draft_id AND d.user_id = $3
           AND d.status IN {EDITABLE}"
    ))
    .bind(file_id)
    .bind(draft_id)
    .bind(user_id)
    .execute(pool)
    .await
    .map_err(db_err("remove draft file"))?;
    Ok(done.rows_affected() == 1)
}
