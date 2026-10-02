//! The copy of one mailbox: inbox and sent folder, UIDs in ascending
//! order, by batches.
//!
//! - **First copy**: the messages received in the last twelve months
//!   (`UID SEARCH SINCE`). Each stored batch moves the folder's mark
//!   (`last_uid`) in the same transaction, so an interrupted copy
//!   resumes after the last stored message.
//! - **Then**: only UIDs above the mark. A UID already stored is never
//!   stored again (unique key, and the search starts above the mark).
//! - **UIDVALIDITY changed** (or the sent folder is another one): the
//!   UIDs no longer name the same messages, the folder is emptied and
//!   copied again.
//! - **Bodies**: a message under `FULL_FETCH_MAX` is fetched whole; a
//!   larger one gives its header, its MIME tree and the first bytes of
//!   its text part only. Attachments are never downloaded.
//! - **One copy at a time per mailbox** (`db::claim`, a lease taken over
//!   after `LEASE_SECS`), a time budget per copy; what is left resumes
//!   at the next tick.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use sqlx::PgPool;
use tokio::time::Instant;
use uuid::Uuid;

use super::imap::{Meta, ReadOnlySession, RemoteFolder};
use super::{ErrorCode, MailConfig, content, utf7};
use crate::db::mailboxes::{self as db, NewMail};
use crate::error::AppError;

/// A copy older than this is presumed dead and its claim taken over.
const LEASE_SECS: i64 = 15 * 60;
/// Messages per fetch and per stored transaction.
const BATCH: usize = 25;
/// Largest message fetched whole.
pub(crate) const FULL_FETCH_MAX: u32 = 256 * 1024;
/// How far back the first copy reaches.
const FIRST_COPY_DAYS: i64 = 365;
/// After a refused password, wait at least this long before trying again
/// (a provider locks an account that keeps failing).
const AUTH_FAILED_BACKOFF: Duration = Duration::from_secs(60 * 60);
const SCHEDULER_TICK: Duration = Duration::from_secs(60);
const DUE_PER_TICK: i64 = 20;
const CONCURRENT_COPIES: usize = 3;
/// Unread mails whose flags each pass reads again, newest first.
const SEEN_REFRESH_MAX: i64 = 500;

enum Progress {
    Done,
    OutOfTime,
}

enum Stop {
    Imap(ErrorCode),
    Db(AppError),
    /// The mailbox was removed meanwhile.
    Gone,
}

impl From<ErrorCode> for Stop {
    fn from(e: ErrorCode) -> Self {
        Stop::Imap(e)
    }
}

impl From<AppError> for Stop {
    fn from(e: AppError) -> Self {
        Stop::Db(e)
    }
}

/// Folder names a sent folder goes by when the server does not mark it
/// `\Sent` (RFC 6154), compared lowercase with the last segment of the
/// decoded name (`[Gmail]/Messages envoyés`, `INBOX.Sent`).
const SENT_NAMES: &[&str] = &[
    "sent",
    "sent messages",
    "sent items",
    "sent mail",
    "envoyés",
    "envoyes",
    "messages envoyés",
    "éléments envoyés",
    "elements envoyes",
    "gesendet",
    "gesendete elemente",
    "gesendete objekte",
    "enviados",
    "elementos enviados",
    "posta inviata",
    "inviati",
    "verzonden",
    "verzonden items",
];

pub(crate) fn pick_sent(folders: &[RemoteFolder]) -> Option<&RemoteFolder> {
    if let Some(f) = folders.iter().find(|f| f.sent && f.selectable) {
        return Some(f);
    }
    let last_segment = |f: &RemoteFolder| {
        let decoded = utf7::decode(&f.name);
        let segment = match f.delimiter.as_deref().filter(|d| !d.is_empty()) {
            Some(d) => decoded.rsplit(d).next().unwrap_or("").to_string(),
            None => decoded,
        };
        segment.trim().to_lowercase()
    };
    SENT_NAMES.iter().find_map(|wanted| {
        folders
            .iter()
            .find(|f| f.selectable && last_segment(f) == *wanted)
    })
}

/// One copy of a mailbox, if no other copy holds it. Its outcome lands
/// on the mailbox row (status, last error, next copy).
pub(crate) async fn sync_mailbox(
    pool: &PgPool,
    cfg: &MailConfig,
    id: Uuid,
    budget: Duration,
) -> Result<(), AppError> {
    if !db::claim(pool, id, LEASE_SECS).await? {
        return Ok(());
    }
    let deadline = Instant::now() + budget;
    let outcome = copy(pool, cfg, id, deadline).await;
    let now = Utc::now();
    let later = now + chrono::Duration::from_std(cfg.refresh_every).unwrap_or_default();
    match outcome {
        Ok(Progress::Done) => db::finish(pool, id, None, later).await,
        // More to copy: stay due now and keep the mailbox marked still to
        // finish ('pending'), so the screen keeps watching and does not
        // read a partial pass as a finished copy. Resume at the next tick.
        Ok(Progress::OutOfTime) => {
            db::defer(pool, id, now).await?;
            cfg.wake.notify_one();
            Ok(())
        }
        Err(Stop::Gone) => Ok(()),
        Err(Stop::Imap(code)) => {
            tracing::warn!(mailbox_id = %id, code = code.as_str(), "mailbox copy failed");
            let next = if code == ErrorCode::AuthFailed {
                now + chrono::Duration::from_std(cfg.refresh_every.max(AUTH_FAILED_BACKOFF))
                    .unwrap_or_default()
            } else {
                later
            };
            db::finish(pool, id, Some(code.as_str()), next).await
        }
        Err(Stop::Db(e)) => {
            tracing::error!(mailbox_id = %id, "mailbox copy failed: {e:?}");
            db::finish(pool, id, Some(ErrorCode::Other.as_str()), later).await
        }
    }
}

async fn copy(
    pool: &PgPool,
    cfg: &MailConfig,
    id: Uuid,
    deadline: Instant,
) -> Result<Progress, Stop> {
    let Some(target) = db::sync_target(pool, id).await? else {
        return Err(Stop::Gone);
    };
    let sealing = cfg.sealing.as_ref().ok_or(ErrorCode::Other)?;
    // Unreadable: sealed under another HMAC key (a restore elsewhere
    // without the key) — the person adds the mailbox again.
    let password = sealing
        .open(id.as_bytes(), &target.password_sealed)
        .ok_or(ErrorCode::Other)?;
    let port = u16::try_from(target.port).map_err(|_| ErrorCode::InvalidAddress)?;
    let mut session = ReadOnlySession::open(
        &target.host,
        port,
        &target.username,
        &password,
        cfg,
        super::imap::COPY_RESPONSE_MAX,
    )
    .await?;
    drop(password);
    let result = copy_folders(&mut session, pool, id, deadline).await;
    session.logout().await;
    result
}

async fn copy_folders(
    session: &mut ReadOnlySession,
    pool: &PgPool,
    id: Uuid,
    deadline: Instant,
) -> Result<Progress, Stop> {
    let folders = session.folders().await?;
    let inbox = folders
        .iter()
        .find(|f| f.name.eq_ignore_ascii_case("INBOX"))
        .map_or_else(|| "INBOX".to_string(), |f| f.name.clone());
    let mut plan = vec![("inbox", inbox)];
    if let Some(sent) = pick_sent(&folders) {
        plan.push(("sent", sent.name.clone()));
    }
    for (folder, remote) in plan {
        if let Progress::OutOfTime =
            copy_folder(session, pool, id, folder, &remote, deadline).await?
        {
            return Ok(Progress::OutOfTime);
        }
    }
    Ok(Progress::Done)
}

async fn copy_folder(
    session: &mut ReadOnlySession,
    pool: &PgPool,
    id: Uuid,
    folder: &'static str,
    remote: &str,
    deadline: Instant,
) -> Result<Progress, Stop> {
    let uidvalidity = i64::from(session.examine(remote).await?);
    let since = (Utc::now() - chrono::Duration::days(FIRST_COPY_DAYS)).date_naive();
    let (last_uid, copy_since) = match db::folder_state(pool, id, folder).await? {
        Some(s) if s.uidvalidity == uidvalidity && s.remote_name == remote => {
            (s.last_uid, s.copy_since)
        }
        _ => {
            if !db::reset_folder(pool, id, folder, remote, uidvalidity, since).await? {
                return Err(Stop::Gone);
            }
            (0, since)
        }
    };
    // Before the batches: mails copied by earlier passes (or before the
    // read state existed) get their state from the mailbox even when this
    // pass runs out of time, newest first.
    refresh_seen(session, pool, id, folder, uidvalidity).await?;
    let last = u32::try_from(last_uid).unwrap_or(u32::MAX);
    let uids = session.search_uids(last, copy_since).await?;
    for chunk in uids.chunks(BATCH) {
        let batch = fetch_batch(session, id, folder, chunk).await?;
        let top = chunk.iter().copied().max().unwrap_or(last);
        // A skipped message sets the mark to itself, so the next pass
        // resumes just after it instead of re-reading the same bad
        // message forever; otherwise the mark is the batch's highest UID.
        let mark = batch.skip_at.unwrap_or(top);
        if !db::store_batch(pool, id, folder, uidvalidity, &batch.mails, i64::from(mark)).await? {
            return Err(Stop::Gone);
        }
        // Checking the deadline after a stored batch guarantees each pass
        // makes progress (one full batch at least). A skipped message
        // left the connection unusable, so end the pass to reconnect.
        if batch.skip_at.is_some() || Instant::now() >= deadline {
            return Ok(Progress::OutOfTime);
        }
    }
    Ok(Progress::Done)
}

/// Mails read elsewhere (a phone, a webmail) since the last look become
/// read: among the most recent ones still unread in the mailbox, at the
/// start of each pass. Mails copied in this pass carry their flag already.
/// A mail the person marked unread in Devotion stays so. Flags are only
/// read; Devotion never writes `\Seen`.
async fn refresh_seen(
    session: &mut ReadOnlySession,
    pool: &PgPool,
    id: Uuid,
    folder: &'static str,
    uidvalidity: i64,
) -> Result<(), Stop> {
    let unseen = db::server_unseen_uids(pool, id, folder, uidvalidity, SEEN_REFRESH_MAX).await?;
    let uids: Vec<u32> = unseen
        .iter()
        .filter_map(|u| u32::try_from(*u).ok())
        .collect();
    if uids.is_empty() {
        return Ok(());
    }
    let seen: Vec<i64> = session
        .fetch_seen(&uids)
        .await?
        .into_iter()
        .map(i64::from)
        .collect();
    db::mark_seen_uids(pool, id, folder, uidvalidity, &seen).await?;
    Ok(())
}

/// What one batch yielded, and — when a message could not be read — the
/// UID to resume *after*.
struct Batch {
    mails: Vec<NewMail>,
    /// `Some(uid)`: this message's structure or text could not be parsed
    /// (the connection is now unusable); store what came before it, step
    /// the mark past it, and reconnect on the next pass.
    skip_at: Option<u32>,
}

async fn fetch_batch(
    session: &mut ReadOnlySession,
    id: Uuid,
    folder: &'static str,
    uids: &[u32],
) -> Result<Batch, Stop> {
    let metas = session.fetch_meta(uids).await?;
    let arrival: HashMap<u32, _> = metas.iter().map(|m| (m.uid, m.internal_date)).collect();
    let (small, large): (Vec<Meta>, Vec<Meta>) = metas
        .iter()
        .partition(|m| m.size.is_some_and(|s| s <= FULL_FETCH_MAX));
    let small: Vec<u32> = small.iter().map(|m| m.uid).collect();

    let mut out = Vec::with_capacity(metas.len());
    for (uid, raw) in session.fetch_full(&small).await? {
        out.push(content::from_full(
            &raw,
            uid,
            arrival.get(&uid).copied().flatten(),
        ));
    }
    let mut skip_at = None;
    for m in large {
        let (header, parts) = match session.fetch_structure(m.uid).await {
            Ok(Some(found)) => found,
            // The server did not return this message's structure: step
            // over it rather than stall the folder on it.
            Ok(None) => {
                tracing::warn!(
                    mailbox_id = %id, folder, uid = m.uid,
                    "mail skipped: the server returned no structure for it"
                );
                continue;
            }
            // The structure could not be parsed (a non-UTF-8 field, say),
            // or the guard refused it: skip this one message instead of
            // freezing the whole folder.
            Err(ErrorCode::Protocol) => {
                tracing::warn!(
                    mailbox_id = %id, folder, uid = m.uid,
                    "mail skipped: its structure could not be read"
                );
                skip_at = Some(m.uid);
                break;
            }
            Err(e) => return Err(e.into()),
        };
        let text = match content::text_part(&parts) {
            Some(part) => match session
                .fetch_part(m.uid, &part.path, content::TEXT_PART_MAX)
                .await
            {
                Ok(bytes) => bytes.map(|b| (part, b)),
                Err(ErrorCode::Protocol) => {
                    tracing::warn!(
                        mailbox_id = %id, folder, uid = m.uid,
                        "mail skipped: its text part could not be read"
                    );
                    skip_at = Some(m.uid);
                    break;
                }
                Err(e) => return Err(e.into()),
            },
            None => None,
        };
        let html = match content::html_part(&parts) {
            Some(part) => match session
                .fetch_part(m.uid, &part.path, content::HTML_PART_MAX)
                .await
            {
                Ok(bytes) => bytes.map(|b| (part, b)),
                Err(ErrorCode::Protocol) => {
                    tracing::warn!(
                        mailbox_id = %id, folder, uid = m.uid,
                        "mail skipped: its HTML part could not be read"
                    );
                    skip_at = Some(m.uid);
                    break;
                }
                Err(e) => return Err(e.into()),
            },
            None => None,
        };
        out.push(content::from_parts(
            &header,
            text.as_ref().map(|(p, b)| (*p, b.as_slice())),
            html.as_ref().map(|(p, b)| (*p, b.as_slice())),
            &parts,
            m.uid,
            m.internal_date,
        ));
    }
    let seen: std::collections::HashSet<u32> =
        metas.iter().filter(|m| m.seen).map(|m| m.uid).collect();
    for mail in &mut out {
        mail.seen = u32::try_from(mail.uid).is_ok_and(|u| seen.contains(&u));
    }
    out.sort_by_key(|m| m.uid);
    Ok(Batch {
        mails: out,
        skip_at,
    })
}

/// Background copies: every minute (or as soon as a mailbox is added),
/// the mailboxes whose next copy is due, a few at a time. The server is
/// one process: at start, claims left by a stopped one are released
/// rather than waited out.
pub fn spawn_scheduler(pool: PgPool, cfg: MailConfig) {
    tokio::spawn(async move {
        match db::release_claims(&pool).await {
            Ok(0) => {}
            Ok(n) => tracing::info!("released {n} mailbox copies interrupted by the last stop"),
            Err(e) => tracing::warn!("mailbox claims not released: {e:?}"),
        }
        let permits = Arc::new(tokio::sync::Semaphore::new(CONCURRENT_COPIES));
        let start = Instant::now() + Duration::from_secs(20);
        let mut tick = tokio::time::interval_at(start, SCHEDULER_TICK);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = tick.tick() => {}
                () = cfg.wake.notified() => {}
            }
            let due = match db::list_due(&pool, LEASE_SECS, DUE_PER_TICK).await {
                Ok(due) => due,
                Err(e) => {
                    tracing::warn!("mailbox schedule: {e:?}");
                    continue;
                }
            };
            for id in due {
                let Ok(permit) = permits.clone().acquire_owned().await else {
                    return;
                };
                let (pool, cfg) = (pool.clone(), cfg.clone());
                tokio::spawn(async move {
                    let _permit = permit;
                    let budget = cfg.pass_budget;
                    if let Err(e) = sync_mailbox(&pool, &cfg, id, budget).await {
                        tracing::warn!(mailbox_id = %id, "mailbox copy not recorded: {e:?}");
                    }
                });
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, sent: bool) -> RemoteFolder {
        RemoteFolder {
            name: name.into(),
            delimiter: Some("/".into()),
            sent,
            selectable: true,
        }
    }

    #[test]
    fn the_sent_folder_is_the_special_use_one_else_a_usual_name() {
        let marked = [
            folder("INBOX", false),
            folder("Envoi", true),
            folder("Sent", false),
        ];
        assert_eq!(pick_sent(&marked).unwrap().name, "Envoi");
        let gmail_fr = [
            folder("INBOX", false),
            folder("[Gmail]/Messages envoy&AOk-s", false),
        ];
        assert_eq!(
            pick_sent(&gmail_fr).unwrap().name,
            "[Gmail]/Messages envoy&AOk-s"
        );
        let dotted = [
            folder("INBOX", false),
            RemoteFolder {
                delimiter: Some(".".into()),
                ..folder("INBOX.Sent", false)
            },
        ];
        assert_eq!(pick_sent(&dotted).unwrap().name, "INBOX.Sent");
        assert!(pick_sent(&[folder("INBOX", false), folder("Archive", false)]).is_none());
        let unselectable = [RemoteFolder {
            selectable: false,
            ..folder("Sent", true)
        }];
        assert!(pick_sent(&unselectable).is_none());
    }
}
