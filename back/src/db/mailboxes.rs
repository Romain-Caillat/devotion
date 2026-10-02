//! capture/sync-mailboxes — `mailboxes`, `mailbox_folders` and `mails`
//! SQL adapter.
//!
//! Pure SQL: address checks, IMAP and ownership rules live in
//! `services::mail`. Every read a person makes takes their id, so
//! another person's mailbox and an unknown one look the same. The
//! sealed password is read only by `sync_target`, for the copy.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;

fn db_err(context: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |e| AppError::InternalError(format!("{context}: {e}"))
}

/// A mailbox as its owner sees it. No password in here.
#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct MailboxRow {
    pub id: Uuid,
    pub address: String,
    pub username: String,
    pub host: String,
    pub port: i32,
    pub status: String,
    pub message_count: i64,
    pub last_synced_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub created_at: DateTime<Utc>,
    /// capture/send-mails — where to send; `None`: not set.
    pub smtp_host: Option<String>,
    pub smtp_port: Option<i32>,
    pub smtp_security: Option<String>,
    /// Sending has its own password (the sealed value is never read here).
    pub smtp_own_password: bool,
}

const MAILBOX_COLUMNS: &str = "m.id, m.address, m.username, m.host, m.port, m.status,
    (SELECT count(*) FROM mails x WHERE x.mailbox_id = m.id) AS message_count,
    m.last_synced_at, m.last_error, m.created_at, m.smtp_host, m.smtp_port, m.smtp_security,
    m.smtp_password_sealed IS NOT NULL AS smtp_own_password";

pub(crate) struct NewMailbox<'a> {
    pub id: Uuid,
    pub user_id: Uuid,
    pub address: &'a str,
    pub username: &'a str,
    pub host: &'a str,
    pub port: i32,
    pub password_sealed: &'a str,
}

/// What a copy needs to connect.
#[derive(Clone, sqlx::FromRow)]
pub(crate) struct SyncTarget {
    pub id: Uuid,
    pub username: String,
    pub host: String,
    pub port: i32,
    pub password_sealed: String,
}

// Not derived: even sealed, the password stays out of logs.
impl std::fmt::Debug for SyncTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncTarget")
            .field("id", &self.id)
            .field("host", &self.host)
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct FolderState {
    pub remote_name: String,
    pub uidvalidity: i64,
    pub last_uid: i64,
    pub copy_since: NaiveDate,
}

/// One copied message, ready to store.
#[derive(Debug, Clone)]
pub(crate) struct NewMail {
    pub uid: i64,
    pub message_id: Option<String>,
    pub from_name: Option<String>,
    pub from_address: Option<String>,
    pub to: serde_json::Value,
    pub cc: serde_json::Value,
    pub subject: Option<String>,
    pub sent_at: Option<DateTime<Utc>>,
    pub sort_at: DateTime<Utc>,
    pub snippet: String,
    pub body_text: String,
    pub text_truncated: bool,
    /// The cleaned layout (`services::mail::html`), when the mail has one.
    pub body_html: Option<String>,
    pub html_truncated: bool,
    /// Remote image addresses, by `cid:devotion-remote-<n>`.
    pub remote_images: serde_json::Value,
    pub attachments: serde_json::Value,
    /// capture/mark-mails-read — `\Seen` in the real mailbox at copy time.
    pub seen: bool,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct MailRow {
    pub id: Uuid,
    pub mailbox_id: Uuid,
    pub folder: String,
    pub from_name: Option<String>,
    pub from_address: Option<String>,
    pub to_addrs: serde_json::Value,
    pub cc_addrs: serde_json::Value,
    pub subject: Option<String>,
    pub sent_at: Option<DateTime<Utc>>,
    pub sort_at: DateTime<Utc>,
    pub snippet: String,
    pub body_text: String,
    pub text_truncated: bool,
    pub body_html: Option<String>,
    pub html_truncated: bool,
    pub remote_images: serde_json::Value,
    pub attachments: serde_json::Value,
    pub seen: bool,
}

/// A listing reads everything but the text and the layout.
const SUMMARY_COLUMNS: &str = "x.id, x.mailbox_id, x.folder, x.from_name, x.from_address,
    x.to_addrs, x.cc_addrs, x.subject, x.sent_at, x.sort_at, x.snippet,
    '' AS body_text, false AS text_truncated, NULL::text AS body_html,
    false AS html_truncated, '[]'::jsonb AS remote_images, x.attachments, x.seen";

const MAIL_COLUMNS: &str = "x.id, x.mailbox_id, x.folder, x.from_name, x.from_address,
    x.to_addrs, x.cc_addrs, x.subject, x.sent_at, x.sort_at, x.snippet,
    x.body_text, x.text_truncated, x.body_html, x.html_truncated, x.remote_images,
    x.attachments, x.seen";

// ---------------------------------------------------------------- owner

pub(crate) async fn count_for_user(pool: &PgPool, user_id: Uuid) -> Result<i64, AppError> {
    sqlx::query_scalar("SELECT count(*) FROM mailboxes WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(pool)
        .await
        .map_err(db_err("count mailboxes"))
}

pub(crate) async fn address_taken(
    pool: &PgPool,
    user_id: Uuid,
    address: &str,
) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM mailboxes WHERE user_id = $1 AND lower(address) = lower($2))",
    )
    .bind(user_id)
    .bind(address)
    .fetch_one(pool)
    .await
    .map_err(db_err("check mailbox address"))
}

/// `None` when the person already has this address (a concurrent add).
pub(crate) async fn insert(
    pool: &PgPool,
    m: NewMailbox<'_>,
) -> Result<Option<MailboxRow>, AppError> {
    let inserted = sqlx::query(
        "INSERT INTO mailboxes (id, user_id, address, username, host, port, password_sealed)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(m.id)
    .bind(m.user_id)
    .bind(m.address)
    .bind(m.username)
    .bind(m.host)
    .bind(m.port)
    .bind(m.password_sealed)
    .execute(pool)
    .await;
    match inserted {
        Ok(_) => get_for_user(pool, m.user_id, m.id).await,
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => Ok(None),
        Err(e) => Err(db_err("insert mailbox")(e)),
    }
}

pub(crate) async fn list_for_user(
    pool: &PgPool,
    user_id: Uuid,
) -> Result<Vec<MailboxRow>, AppError> {
    sqlx::query_as::<_, MailboxRow>(&format!(
        "SELECT {MAILBOX_COLUMNS} FROM mailboxes m WHERE m.user_id = $1
         ORDER BY m.created_at, m.id"
    ))
    .bind(user_id)
    .fetch_all(pool)
    .await
    .map_err(db_err("list mailboxes"))
}

pub(crate) async fn get_for_user(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<MailboxRow>, AppError> {
    sqlx::query_as::<_, MailboxRow>(&format!(
        "SELECT {MAILBOX_COLUMNS} FROM mailboxes m WHERE m.id = $1 AND m.user_id = $2"
    ))
    .bind(id)
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .map_err(db_err("get mailbox"))
}

/// Delete a mailbox and, by cascade, its folders and mails. Returns its
/// address when it was the person's.
pub(crate) async fn delete_for_user(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<String>, AppError> {
    sqlx::query_scalar("DELETE FROM mailboxes WHERE id = $1 AND user_id = $2 RETURNING address")
        .bind(id)
        .bind(user_id)
        .fetch_optional(pool)
        .await
        .map_err(db_err("delete mailbox"))
}

// ----------------------------------------------------------------- copy

/// The connection details, for the server only.
pub(crate) async fn sync_target(pool: &PgPool, id: Uuid) -> Result<Option<SyncTarget>, AppError> {
    sqlx::query_as::<_, SyncTarget>(
        "SELECT id, username, host, port, password_sealed FROM mailboxes WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(db_err("read mailbox connection"))
}

/// Take the mailbox for one copy: refused while another copy holds it,
/// unless that claim is older than `lease_secs` (a copy that died).
pub(crate) async fn claim(pool: &PgPool, id: Uuid, lease_secs: i64) -> Result<bool, AppError> {
    let row: Option<(Uuid,)> = sqlx::query_as(
        "UPDATE mailboxes
         SET status = 'syncing', sync_started_at = now(), last_attempt_at = now()
         WHERE id = $1
           AND (status <> 'syncing' OR sync_started_at IS NULL
                OR sync_started_at < now() - make_interval(secs => $2))
         RETURNING id",
    )
    .bind(id)
    .bind(lease_secs as f64)
    .fetch_optional(pool)
    .await
    .map_err(db_err("claim mailbox"))?;
    Ok(row.is_some())
}

/// The copy ended: `error` is `None` after a success.
pub(crate) async fn finish(
    pool: &PgPool,
    id: Uuid,
    error: Option<&str>,
    next_sync_at: DateTime<Utc>,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE mailboxes
         SET status = CASE WHEN $2::text IS NULL THEN 'ok' ELSE 'error' END,
             last_error = $2,
             last_synced_at = CASE WHEN $2::text IS NULL THEN now() ELSE last_synced_at END,
             sync_started_at = NULL,
             next_sync_at = $3
         WHERE id = $1",
    )
    .bind(id)
    .bind(error)
    .bind(next_sync_at)
    .execute(pool)
    .await
    .map_err(db_err("finish mailbox copy"))?;
    Ok(())
}

/// A pass ran out of time with work still to copy: release the claim,
/// keep it due now and mark it still to finish ('pending', which the
/// screen reads as a copy in progress), leaving the last-copy time
/// untouched so a partial pass is never shown as a finished copy.
pub(crate) async fn defer(
    pool: &PgPool,
    id: Uuid,
    next_sync_at: DateTime<Utc>,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE mailboxes
         SET status = 'pending', last_error = NULL, sync_started_at = NULL, next_sync_at = $2
         WHERE id = $1",
    )
    .bind(id)
    .bind(next_sync_at)
    .execute(pool)
    .await
    .map_err(db_err("defer mailbox copy"))?;
    Ok(())
}

/// At start: no copy runs yet, so every claim is a leftover of the
/// previous process. Each mailbox gets back the state its last outcome
/// gave it, and is due at once.
pub(crate) async fn release_claims(pool: &PgPool) -> Result<u64, AppError> {
    let done = sqlx::query(
        "UPDATE mailboxes
         SET status = CASE WHEN last_error IS NOT NULL THEN 'error'
                           WHEN last_synced_at IS NULL THEN 'pending'
                           ELSE 'ok' END,
             sync_started_at = NULL,
             next_sync_at = now()
         WHERE status = 'syncing'",
    )
    .execute(pool)
    .await
    .map_err(db_err("release mailbox claims"))?;
    Ok(done.rows_affected())
}

/// Mailboxes the scheduler should copy now, longest waiting first.
pub(crate) async fn list_due(
    pool: &PgPool,
    lease_secs: i64,
    limit: i64,
) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT id FROM mailboxes
         WHERE next_sync_at <= now()
           AND (status <> 'syncing' OR sync_started_at IS NULL
                OR sync_started_at < now() - make_interval(secs => $1))
         ORDER BY next_sync_at, id
         LIMIT $2",
    )
    .bind(lease_secs as f64)
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(db_err("list due mailboxes"))
}

pub(crate) async fn folder_state(
    pool: &PgPool,
    mailbox_id: Uuid,
    folder: &str,
) -> Result<Option<FolderState>, AppError> {
    sqlx::query_as::<_, FolderState>(
        "SELECT remote_name, uidvalidity, last_uid, copy_since FROM mailbox_folders
         WHERE mailbox_id = $1 AND folder = $2",
    )
    .bind(mailbox_id)
    .bind(folder)
    .fetch_optional(pool)
    .await
    .map_err(db_err("read mailbox folder"))
}

/// Start a folder over: its mails go, its state restarts at UID 0. One
/// transaction, so a reader never sees old and new UIDs mixed. `false`
/// when the mailbox no longer exists.
pub(crate) async fn reset_folder(
    pool: &PgPool,
    mailbox_id: Uuid,
    folder: &str,
    remote_name: &str,
    uidvalidity: i64,
    copy_since: NaiveDate,
) -> Result<bool, AppError> {
    let mut tx = pool.begin().await.map_err(db_err("begin folder reset"))?;
    let exists: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM mailboxes WHERE id = $1 FOR UPDATE")
            .bind(mailbox_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err("lock mailbox"))?;
    if exists.is_none() {
        return Ok(false);
    }
    // Devotion's own copies of what it sent are not the folder's: they
    // stay until the provider's copy replaces them.
    sqlx::query("DELETE FROM mails WHERE mailbox_id = $1 AND folder = $2 AND NOT sent_by_devotion")
        .bind(mailbox_id)
        .bind(folder)
        .execute(&mut *tx)
        .await
        .map_err(db_err("clear folder mails"))?;
    sqlx::query(
        "INSERT INTO mailbox_folders (mailbox_id, folder, remote_name, uidvalidity, last_uid, copy_since)
         VALUES ($1, $2, $3, $4, 0, $5)
         ON CONFLICT (mailbox_id, folder) DO UPDATE
         SET remote_name = EXCLUDED.remote_name, uidvalidity = EXCLUDED.uidvalidity,
             last_uid = 0, copy_since = EXCLUDED.copy_since",
    )
    .bind(mailbox_id)
    .bind(folder)
    .bind(remote_name)
    .bind(uidvalidity)
    .bind(copy_since)
    .execute(&mut *tx)
    .await
    .map_err(db_err("reset folder state"))?;
    tx.commit().await.map_err(db_err("commit folder reset"))?;
    Ok(true)
}

/// Store one batch and move the folder's mark to `last_uid`, in one
/// transaction under the folder row's lock. `false` when the folder was
/// reset or the mailbox removed meanwhile (nothing is stored then).
///
/// A message copied again (its folder's mark set back to 0 by a
/// migration, after a change to what is kept of a message) replaces its
/// row in place: same id, so a link to it still opens it.
pub(crate) async fn store_batch(
    pool: &PgPool,
    mailbox_id: Uuid,
    folder: &str,
    uidvalidity: i64,
    mails: &[NewMail],
    last_uid: i64,
) -> Result<bool, AppError> {
    let mut tx = pool.begin().await.map_err(db_err("begin mail batch"))?;
    let locked: Option<(i64,)> = sqlx::query_as(
        "SELECT last_uid FROM mailbox_folders
         WHERE mailbox_id = $1 AND folder = $2 AND uidvalidity = $3 FOR UPDATE",
    )
    .bind(mailbox_id)
    .bind(folder)
    .bind(uidvalidity)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err("lock mailbox folder"))?;
    if locked.is_none() {
        return Ok(false);
    }
    for m in mails {
        sqlx::query(
            "INSERT INTO mails (mailbox_id, folder, uidvalidity, uid, message_id, from_name,
                 from_address, to_addrs, cc_addrs, subject, sent_at, sort_at, snippet, body_text,
                 text_truncated, attachments, body_html, html_truncated, remote_images, seen,
                 server_seen)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16,
                 $17, $18, $19, $20, $20)
             ON CONFLICT (mailbox_id, folder, uidvalidity, uid) DO UPDATE SET
                 message_id = EXCLUDED.message_id, from_name = EXCLUDED.from_name,
                 from_address = EXCLUDED.from_address, to_addrs = EXCLUDED.to_addrs,
                 cc_addrs = EXCLUDED.cc_addrs, subject = EXCLUDED.subject,
                 sent_at = EXCLUDED.sent_at, sort_at = EXCLUDED.sort_at,
                 snippet = EXCLUDED.snippet, body_text = EXCLUDED.body_text,
                 text_truncated = EXCLUDED.text_truncated, attachments = EXCLUDED.attachments,
                 body_html = EXCLUDED.body_html, html_truncated = EXCLUDED.html_truncated,
                 remote_images = EXCLUDED.remote_images,
                 -- Read state is the person's: a copy turns a mail read
                 -- only when the mailbox's flag went from unread to read,
                 -- and never makes it unread.
                 seen = mails.seen OR (EXCLUDED.server_seen AND NOT mails.server_seen),
                 server_seen = mails.server_seen OR EXCLUDED.server_seen",
        )
        .bind(mailbox_id)
        .bind(folder)
        .bind(uidvalidity)
        .bind(m.uid)
        .bind(&m.message_id)
        .bind(&m.from_name)
        .bind(&m.from_address)
        .bind(&m.to)
        .bind(&m.cc)
        .bind(&m.subject)
        .bind(m.sent_at)
        .bind(m.sort_at)
        .bind(&m.snippet)
        .bind(&m.body_text)
        .bind(m.text_truncated)
        .bind(&m.attachments)
        .bind(&m.body_html)
        .bind(m.html_truncated)
        .bind(&m.remote_images)
        .bind(m.seen)
        .execute(&mut *tx)
        .await
        .map_err(db_err("insert mail"))?;
    }
    // capture/send-mails — the provider filed a mail Devotion sent: its
    // copy replaces Devotion's own (same Message-ID).
    if folder == "sent" {
        let ids: Vec<&str> = mails
            .iter()
            .filter_map(|m| m.message_id.as_deref())
            .collect();
        if !ids.is_empty() {
            sqlx::query(
                "DELETE FROM mails WHERE mailbox_id = $1 AND sent_by_devotion AND message_id = ANY($2)",
            )
            .bind(mailbox_id)
            .bind(&ids)
            .execute(&mut *tx)
            .await
            .map_err(db_err("replace sent copies"))?;
        }
    }
    sqlx::query(
        "UPDATE mailbox_folders SET last_uid = GREATEST(last_uid, $3)
         WHERE mailbox_id = $1 AND folder = $2",
    )
    .bind(mailbox_id)
    .bind(folder)
    .bind(last_uid)
    .execute(&mut *tx)
    .await
    .map_err(db_err("advance mailbox folder"))?;
    tx.commit().await.map_err(db_err("commit mail batch"))?;
    Ok(true)
}

// ---------------------------------------------------------------- mails

pub(crate) struct MailFilter {
    pub mailbox_id: Option<Uuid>,
    pub folder: Option<&'static str>,
    pub before: Option<DateTime<Utc>>,
    /// Breaks a tie at the page boundary: with it, the next page keeps
    /// rows with the same `sort_at` but a smaller id (newest-first order).
    pub before_id: Option<Uuid>,
    /// capture/search-mails — every word must appear (case and accents
    /// aside); LIKE wildcards in them are taken literally.
    pub words: Vec<String>,
    pub limit: i64,
}

/// The person's mails, newest first, without their text.
pub(crate) async fn list_mails(
    pool: &PgPool,
    user_id: Uuid,
    f: &MailFilter,
) -> Result<Vec<MailRow>, AppError> {
    // One clause per word, each its own parameter, so the trigram index
    // serves every one of them.
    let words: String = (0..f.words.len())
        .map(|i| {
            format!(
                " AND x.search_text LIKE '%' || devotion_fold(${}) || '%' ESCAPE '\\'",
                i + 7
            )
        })
        .collect();
    let sql = format!(
        "SELECT {SUMMARY_COLUMNS} FROM mails x
         JOIN mailboxes m ON m.id = x.mailbox_id
         WHERE m.user_id = $1
           AND ($2::uuid IS NULL OR x.mailbox_id = $2)
           AND ($3::text IS NULL OR x.folder = $3)
           AND ($4::timestamptz IS NULL OR x.sort_at < $4
                OR ($5::uuid IS NOT NULL AND x.sort_at = $4 AND x.id < $5)){words}
         ORDER BY x.sort_at DESC, x.id DESC
         LIMIT $6"
    );
    let mut query = sqlx::query_as::<_, MailRow>(&sql)
        .bind(user_id)
        .bind(f.mailbox_id)
        .bind(f.folder)
        .bind(f.before)
        .bind(f.before_id)
        .bind(f.limit);
    for word in &f.words {
        let escaped = word
            .replace('\\', r"\\")
            .replace('%', r"\%")
            .replace('_', r"\_");
        query = query.bind(escaped);
    }
    query.fetch_all(pool).await.map_err(db_err("list mails"))
}

// ------------------------------------------- capture/send-mails

/// What sending needs: where, as whom, and the sealed passwords (the
/// reading one, and the sending one when it differs).
#[derive(Clone, sqlx::FromRow)]
pub(crate) struct SmtpTargetRow {
    pub id: Uuid,
    pub address: String,
    pub username: String,
    pub smtp_host: Option<String>,
    pub smtp_port: Option<i32>,
    pub smtp_security: Option<String>,
    pub password_sealed: String,
    pub smtp_password_sealed: Option<String>,
    /// Devotion files what it sends in the mailbox's Sent (iCloud).
    pub files_sent: bool,
}

// Not derived: even sealed, the passwords stay out of logs.
impl std::fmt::Debug for SmtpTargetRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmtpTargetRow")
            .field("id", &self.id)
            .field("smtp_host", &self.smtp_host)
            .finish_non_exhaustive()
    }
}

pub(crate) async fn smtp_target(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<SmtpTargetRow>, AppError> {
    sqlx::query_as::<_, SmtpTargetRow>(
        "SELECT id, address, username, smtp_host, smtp_port, smtp_security,
                password_sealed, smtp_password_sealed, files_sent
         FROM mailboxes WHERE id = $1 AND user_id = $2",
    )
    .bind(id)
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .map_err(db_err("read sending target"))
}

/// Whether Devotion files the mailbox's sent mails in its Sent folder.
pub(crate) async fn set_files_sent(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
    files_sent: bool,
) -> Result<(), AppError> {
    sqlx::query("UPDATE mailboxes SET files_sent = $3 WHERE id = $1 AND user_id = $2")
        .bind(id)
        .bind(user_id)
        .bind(files_sent)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(db_err("set files_sent"))
}

/// Set where a mailbox sends. `password`: `None` keeps the current one,
/// `Some(None)` drops it (the reading password serves), `Some(Some)`
/// stores this sealed value. `false`: no such mailbox of the person.
pub(crate) async fn set_smtp(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
    host: &str,
    port: i32,
    security: &str,
    password: Option<Option<&str>>,
) -> Result<bool, AppError> {
    let done = sqlx::query(
        "UPDATE mailboxes SET smtp_host = $3, smtp_port = $4, smtp_security = $5,
             smtp_password_sealed = CASE WHEN $6 THEN $7 ELSE smtp_password_sealed END
         WHERE id = $1 AND user_id = $2",
    )
    .bind(id)
    .bind(user_id)
    .bind(host)
    .bind(port)
    .bind(security)
    .bind(password.is_some())
    .bind(password.flatten())
    .execute(pool)
    .await
    .map_err(db_err("set sending server"))?;
    Ok(done.rows_affected() == 1)
}

/// The addresses of all the person's mailboxes, lowercase.
pub(crate) async fn own_addresses(pool: &PgPool, user_id: Uuid) -> Result<Vec<String>, AppError> {
    sqlx::query_scalar("SELECT lower(address) FROM mailboxes WHERE user_id = $1")
        .bind(user_id)
        .fetch_all(pool)
        .await
        .map_err(db_err("list own addresses"))
}

/// People the person has exchanged mail with, matching `q` (case and
/// accents aside), most frequent first. Never their own addresses.
#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct KnownPerson {
    pub address: String,
    pub name: Option<String>,
}

pub(crate) async fn known_people(
    pool: &PgPool,
    user_id: Uuid,
    q: &str,
    own: &[String],
    limit: i64,
) -> Result<Vec<KnownPerson>, AppError> {
    let escaped = q
        .replace('\\', r"\\")
        .replace('%', r"\%")
        .replace('_', r"\_");
    sqlx::query_as::<_, KnownPerson>(
        "WITH people AS (
           SELECT lower(x.from_address) AS address, x.from_name AS name, x.sort_at
           FROM mails x JOIN mailboxes m ON m.id = x.mailbox_id
           WHERE m.user_id = $1 AND x.from_address IS NOT NULL
           UNION ALL
           SELECT lower(p->>'address'), p->>'name', x.sort_at
           FROM mails x JOIN mailboxes m ON m.id = x.mailbox_id,
                jsonb_array_elements(x.to_addrs || x.cc_addrs) p
           WHERE m.user_id = $1 AND p->>'address' IS NOT NULL
         )
         SELECT address,
                (array_agg(name ORDER BY sort_at DESC) FILTER (WHERE name IS NOT NULL AND name <> ''))[1] AS name
         FROM people
         WHERE address <> ALL($3)
           AND devotion_fold(address || ' ' || coalesce(name, '')) LIKE '%' || devotion_fold($2) || '%' ESCAPE '\\'
         GROUP BY address
         ORDER BY count(*) DESC, max(sort_at) DESC
         LIMIT $4",
    )
    .bind(user_id)
    .bind(escaped)
    .bind(own)
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(db_err("list known people"))
}

/// Devotion's own copy of a mail it sent, in the mailbox's Sent folder.
/// Skipped when the provider's copy is already there (same Message-ID).
pub(crate) async fn insert_sent_copy(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    mailbox_id: Uuid,
    m: &NewMail,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO mails (mailbox_id, folder, uidvalidity, uid, message_id, from_name,
             from_address, to_addrs, cc_addrs, subject, sent_at, sort_at, snippet, body_text,
             text_truncated, attachments, seen, server_seen, sent_by_devotion)
         SELECT $1, 'sent', 0, nextval('mail_local_uid'), $2, $3, $4, $5, $6, $7, $8, $9, $10,
             $11, false, $12, true, true, true
         WHERE NOT EXISTS (
           SELECT 1 FROM mails WHERE mailbox_id = $1 AND folder = 'sent' AND message_id = $2
         )",
    )
    .bind(mailbox_id)
    .bind(&m.message_id)
    .bind(&m.from_name)
    .bind(&m.from_address)
    .bind(&m.to)
    .bind(&m.cc)
    .bind(&m.subject)
    .bind(m.sent_at)
    .bind(m.sort_at)
    .bind(&m.snippet)
    .bind(&m.body_text)
    .bind(&m.attachments)
    .execute(&mut **tx)
    .await
    .map_err(db_err("store sent copy"))?;
    Ok(())
}

// ------------------------------------------- capture/mark-mails-read

/// The most recent UIDs of a folder last read as unread in the mailbox.
pub(crate) async fn server_unseen_uids(
    pool: &PgPool,
    mailbox_id: Uuid,
    folder: &str,
    uidvalidity: i64,
    limit: i64,
) -> Result<Vec<i64>, AppError> {
    sqlx::query_scalar(
        "SELECT uid FROM mails
         WHERE mailbox_id = $1 AND folder = $2 AND uidvalidity = $3 AND NOT server_seen
         ORDER BY uid DESC LIMIT $4",
    )
    .bind(mailbox_id)
    .bind(folder)
    .bind(uidvalidity)
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(db_err("list unread mails"))
}

/// Read elsewhere since the last look: these mails become read. Never
/// the other way.
pub(crate) async fn mark_seen_uids(
    pool: &PgPool,
    mailbox_id: Uuid,
    folder: &str,
    uidvalidity: i64,
    uids: &[i64],
) -> Result<(), AppError> {
    if uids.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "UPDATE mails SET seen = true, server_seen = true
         WHERE mailbox_id = $1 AND folder = $2 AND uidvalidity = $3 AND uid = ANY($4)
           AND NOT server_seen",
    )
    .bind(mailbox_id)
    .bind(folder)
    .bind(uidvalidity)
    .bind(uids)
    .execute(pool)
    .await
    .map_err(db_err("mark mails read"))?;
    Ok(())
}

/// The person marks one of their mails read or unread. `false`: no such
/// mail of theirs.
pub(crate) async fn set_seen(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
    seen: bool,
) -> Result<bool, AppError> {
    let done = sqlx::query(
        "UPDATE mails x SET seen = $3
         FROM mailboxes m
         WHERE x.id = $1 AND m.id = x.mailbox_id AND m.user_id = $2",
    )
    .bind(id)
    .bind(user_id)
    .bind(seen)
    .execute(pool)
    .await
    .map_err(db_err("mark mail"))?;
    Ok(done.rows_affected() == 1)
}

/// Unread mails in the person's inboxes.
pub(crate) async fn unread_count(pool: &PgPool, user_id: Uuid) -> Result<i64, AppError> {
    sqlx::query_scalar(
        "SELECT count(*) FROM mails x JOIN mailboxes m ON m.id = x.mailbox_id
         WHERE m.user_id = $1 AND x.folder = 'inbox' AND NOT x.seen",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
    .map_err(db_err("count unread mails"))
}

/// Where a mail comes from, to read its parts from the mailbox: the
/// owner's only.
#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct MailSource {
    pub mailbox_id: Uuid,
    pub uid: i64,
    pub uidvalidity: i64,
    /// The folder's name on the server, when its state is known.
    pub remote_name: Option<String>,
    pub from_address: Option<String>,
    pub attachments: serde_json::Value,
    pub remote_images: serde_json::Value,
    /// The Message-ID (no angle brackets): what a reply refers to.
    pub message_id: Option<String>,
}

pub(crate) async fn mail_source(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<MailSource>, AppError> {
    sqlx::query_as::<_, MailSource>(
        "SELECT x.mailbox_id, x.uid, x.uidvalidity, f.remote_name, x.from_address,
                x.attachments, x.remote_images, x.message_id
         FROM mails x
         JOIN mailboxes m ON m.id = x.mailbox_id
         LEFT JOIN mailbox_folders f ON f.mailbox_id = x.mailbox_id AND f.folder = x.folder
         WHERE x.id = $1 AND m.user_id = $2",
    )
    .bind(id)
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .map_err(db_err("read mail source"))
}

/// Whether the person shows this sender's remote images without asking.
pub(crate) async fn images_allowed(
    pool: &PgPool,
    user_id: Uuid,
    address: &str,
) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM mail_image_senders WHERE user_id = $1 AND address = $2)",
    )
    .bind(user_id)
    .bind(address)
    .fetch_one(pool)
    .await
    .map_err(db_err("read image senders"))
}

pub(crate) async fn set_images_allowed(
    pool: &PgPool,
    user_id: Uuid,
    address: &str,
    allowed: bool,
) -> Result<(), AppError> {
    let query = if allowed {
        "INSERT INTO mail_image_senders (user_id, address) VALUES ($1, $2) ON CONFLICT DO NOTHING"
    } else {
        "DELETE FROM mail_image_senders WHERE user_id = $1 AND address = $2"
    };
    sqlx::query(query)
        .bind(user_id)
        .bind(address)
        .execute(pool)
        .await
        .map_err(db_err("write image senders"))?;
    Ok(())
}

pub(crate) async fn get_mail(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<MailRow>, AppError> {
    sqlx::query_as::<_, MailRow>(&format!(
        "SELECT {MAIL_COLUMNS} FROM mails x
         JOIN mailboxes m ON m.id = x.mailbox_id
         WHERE x.id = $1 AND m.user_id = $2"
    ))
    .bind(id)
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .map_err(db_err("get mail"))
}
