//! capture/send-mails — `mail_sent_filings` SQL adapter: the messages
//! Devotion sent from a mailbox whose provider files nothing in Sent
//! (iCloud), kept until Devotion has filed them there.
//!
//! A filing is claimed by pushing its next attempt past a lease, in one
//! statement (`FOR UPDATE SKIP LOCKED`), so two filers never work on the
//! same one at once.

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::error::AppError;

fn db_err(context: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |e| AppError::InternalError(format!("{context}: {e}"))
}

#[derive(sqlx::FromRow)]
pub(crate) struct FilingRow {
    pub id: Uuid,
    pub mailbox_id: Uuid,
    pub message_id: String,
    pub message: Vec<u8>,
    pub sent_at: DateTime<Utc>,
}

// Not derived: the message stays out of logs.
impl std::fmt::Debug for FilingRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FilingRow")
            .field("id", &self.id)
            .field("mailbox_id", &self.mailbox_id)
            .finish_non_exhaustive()
    }
}

pub(crate) async fn insert(
    tx: &mut Transaction<'_, Postgres>,
    mailbox_id: Uuid,
    message_id: &str,
    message: &[u8],
    sent_at: DateTime<Utc>,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO mail_sent_filings (mailbox_id, message_id, message, sent_at)
         VALUES ($1, $2, $3, $4)",
    )
    .bind(mailbox_id)
    .bind(message_id)
    .bind(message)
    .bind(sent_at)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(db_err("keep sent message for filing"))
}

/// The next filing due, its next attempt pushed `lease_secs` ahead.
pub(crate) async fn claim_due(
    pool: &PgPool,
    lease_secs: i64,
) -> Result<Option<FilingRow>, AppError> {
    sqlx::query_as::<_, FilingRow>(
        "UPDATE mail_sent_filings
            SET next_attempt_at = now() + make_interval(secs => $1), attempts = attempts + 1
          WHERE id = (SELECT id FROM mail_sent_filings WHERE next_attempt_at <= now()
                      ORDER BY next_attempt_at FOR UPDATE SKIP LOCKED LIMIT 1)
          RETURNING id, mailbox_id, message_id, message, sent_at",
    )
    .bind(lease_secs as f64)
    .fetch_optional(pool)
    .await
    .map_err(db_err("claim filing"))
}

pub(crate) async fn done(pool: &PgPool, id: Uuid) -> Result<(), AppError> {
    sqlx::query("DELETE FROM mail_sent_filings WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(db_err("drop filed message"))
}

/// Try again in `after_secs`; `code` says why it failed (never the
/// server's text).
pub(crate) async fn retry(
    pool: &PgPool,
    id: Uuid,
    after_secs: i64,
    code: &str,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE mail_sent_filings
            SET next_attempt_at = now() + make_interval(secs => $2), last_error = $3
          WHERE id = $1",
    )
    .bind(id)
    .bind(after_secs as f64)
    .bind(code)
    .execute(pool)
    .await
    .map(|_| ())
    .map_err(db_err("postpone filing"))
}

/// Give up on filings older than `days`; how many.
pub(crate) async fn expire(pool: &PgPool, days: i64) -> Result<u64, AppError> {
    sqlx::query(
        "DELETE FROM mail_sent_filings WHERE created_at < now() - make_interval(days => $1)",
    )
    .bind(i32::try_from(days).unwrap_or(i32::MAX))
    .execute(pool)
    .await
    .map(|r| r.rows_affected())
    .map_err(db_err("expire filings"))
}

#[derive(sqlx::FromRow)]
pub(crate) struct FilingTargetRow {
    pub id: Uuid,
    pub host: String,
    pub port: i32,
    pub username: String,
    pub password_sealed: String,
    /// The Sent folder's name on the server, once a copy has found it.
    pub sent_folder: Option<String>,
}

// Not derived: even sealed, the password stays out of logs.
impl std::fmt::Debug for FilingTargetRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FilingTargetRow")
            .field("id", &self.id)
            .field("host", &self.host)
            .finish_non_exhaustive()
    }
}

/// Where to file: the mailbox's server and its Sent folder.
pub(crate) async fn target(
    pool: &PgPool,
    mailbox_id: Uuid,
) -> Result<Option<FilingTargetRow>, AppError> {
    sqlx::query_as::<_, FilingTargetRow>(
        "SELECT m.id, m.host, m.port, m.username, m.password_sealed, f.remote_name AS sent_folder
           FROM mailboxes m
           LEFT JOIN mailbox_folders f ON f.mailbox_id = m.id AND f.folder = 'sent'
          WHERE m.id = $1",
    )
    .bind(mailbox_id)
    .fetch_optional(pool)
    .await
    .map_err(db_err("read filing target"))
}
