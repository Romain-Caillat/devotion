//! capture/send-mails — filing in Sent what Devotion sent, for a mailbox
//! whose provider files nothing there (iCloud; the owner's exception of
//! 2 Oct 2026 to "nothing written through IMAP").
//!
//! - **Never two copies.** Each attempt first searches the Sent folder
//!   for the message's Message-ID; only when it is absent is the message
//!   appended. An answer lost after the append is found by the next
//!   attempt's search.
//! - **Only an append.** `imap::SentFiler` can add a message to the one
//!   folder it opened, nothing else: no flag change, no delete, no move.
//! - **Patient, then quiet.** A failed attempt is tried again five
//!   minutes later, for seven days; the person's mail stays in Devotion's
//!   Sent whatever happens.

use std::time::Duration;

use sqlx::PgPool;

use super::imap::SentFiler;
use super::{ErrorCode, MailConfig};
use crate::db::mail_filings::{self as db, FilingRow};

/// Between two looks for due filings.
const FILER_TICK: Duration = Duration::from_secs(5);
/// A claimed filing is not taken again before this (the append itself is
/// bounded well below).
const FILING_LEASE_SECS: i64 = 600;
/// After a failed attempt.
const RETRY_AFTER_SECS: i64 = 300;
/// Past this, the filing is dropped.
const FILING_DAYS_MAX: i64 = 7;

pub(super) fn spawn_filer(pool: PgPool, cfg: MailConfig) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(FILER_TICK);
        loop {
            tick.tick().await;
            run_filings_once(&pool, &cfg).await;
        }
    });
}

/// One round of filing (the tests call it directly).
pub async fn run_filings_once(pool: &PgPool, cfg: &MailConfig) {
    match db::expire(pool, FILING_DAYS_MAX).await {
        Ok(0) => {}
        Ok(n) => tracing::warn!(
            count = n,
            "sent mails left unfiled after {FILING_DAYS_MAX} days"
        ),
        Err(e) => tracing::error!("filer: {e:?}"),
    }
    loop {
        match db::claim_due(pool, FILING_LEASE_SECS).await {
            Ok(Some(filing)) => {
                let (id, mailbox_id) = (filing.id, filing.mailbox_id);
                let recorded = match file(pool, cfg, &filing).await {
                    Ok(()) => db::done(pool, id).await,
                    Err(code) => {
                        tracing::warn!(%mailbox_id, code = code.as_str(), "sent mail not filed yet");
                        db::retry(pool, id, RETRY_AFTER_SECS, code.as_str()).await
                    }
                };
                if let Err(e) = recorded {
                    tracing::error!(%mailbox_id, "filer: {e:?}");
                }
            }
            Ok(None) => break,
            Err(e) => {
                tracing::error!("filer: {e:?}");
                break;
            }
        }
    }
}

async fn file(pool: &PgPool, cfg: &MailConfig, f: &FilingRow) -> Result<(), ErrorCode> {
    let t = db::target(pool, f.mailbox_id)
        .await
        .map_err(|e| {
            tracing::error!("filer: {e:?}");
            ErrorCode::Other
        })?
        .ok_or(ErrorCode::Gone)?;
    // The first copy finds the Sent folder; until then, wait.
    let folder = t.sent_folder.as_deref().ok_or(ErrorCode::Unreachable)?;
    let port = u16::try_from(t.port).map_err(|_| ErrorCode::Other)?;
    let password = cfg
        .sealing
        .as_ref()
        .and_then(|k| k.open(t.id.as_bytes(), &t.password_sealed))
        .ok_or(ErrorCode::Other)?;
    let mut filer = SentFiler::open(&t.host, port, &t.username, &password, cfg, folder).await?;
    drop(password);
    let filed = match filer.holds(&f.message_id).await {
        Ok(true) => Ok(()),
        Ok(false) => filer.append(&f.message, f.sent_at).await,
        Err(code) => Err(code),
    };
    filer.logout().await;
    filed
}
