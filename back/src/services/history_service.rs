//! editor/restore-page-history — a page keeps its successive states.
//!
//! Every write that changes a page's title, body or (for a database
//! entry) its values records the page's new state, inside the write's
//! own transaction and under the page's row lock. Saves arrive every
//! half-second while someone types, so they are grouped: one revision
//! per editing window, updated in place until the window closes, and
//! crediting everyone whose saves went into it.
//!
//! Restoring is deliberately NOT a server operation of its own. The
//! client restores through the editor: the change is an ordinary edit
//! of the page's live document, reaches every peer and is saved like
//! typing. A body sent over REST instead lands in that same document
//! (`live_doc_service`), so either way no open editor puts the old
//! body back.

use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::db::blocks::{self, BlockRow};
use crate::db::revisions;
use crate::error::AppError;
use crate::services::pagination::{Page, Pagination, page_of};
use devotion_shared::models::block::BlockType;

/// Saves within this span of a revision's start extend it instead of
/// opening a new one, whoever makes them: two people editing together
/// share one version rather than splitting it at every turn. Measured
/// from the start, not the last save: three hours of steady typing
/// still yields a version every ten minutes to go back to.
pub const GROUPING_WINDOW: chrono::Duration = chrono::Duration::minutes(10);

/// The part of a page a version holds and a restore brings back.
const TRACKED_KEYS: [&str; 3] = ["title", "content", "values"];

/// True when a properties patch touches something the history keeps.
/// Favouriting a page or changing its width is not a new version.
pub fn touches_history(patch: &serde_json::Value) -> bool {
    patch
        .as_object()
        .is_some_and(|obj| TRACKED_KEYS.iter().any(|k| obj.contains_key(*k)))
}

fn restorable(properties: &serde_json::Value) -> serde_json::Value {
    let mut out = serde_json::Map::new();
    if let Some(obj) = properties.as_object() {
        for key in TRACKED_KEYS {
            if let Some(v) = obj.get(key) {
                out.insert(key.to_string(), v.clone());
            }
        }
    }
    serde_json::Value::Object(out)
}

/// Record `after` as the page's latest state. `before` is the row as it
/// was when the caller locked it, before its write.
///
/// - First tracked write ever (a page older than this feature, or whose
///   history was purged): the prior state is kept first, unattributed,
///   so the edit that is being made can still be undone.
/// - Nothing restorable changed: no revision. Every open editor saves
///   the body it receives from its peers, so the same content arrives
///   once per connected device; without this check each echo would
///   open a version credited to whoever echoed last.
/// - Window still open: that revision is updated and the author added
///   to it. The kept prior state (no authors) is never extended.
/// - Otherwise a new revision starts.
pub async fn record_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    before: &BlockRow,
    after: &serde_json::Value,
    author: Uuid,
) -> Result<(), AppError> {
    let author = Some(author);
    let after = restorable(after);
    let Some(latest) = revisions::latest_in_tx(tx, before.id).await? else {
        let prior = restorable(&before.properties);
        revisions::insert_in_tx(tx, before.id, None, &prior, Some(before.updated_at)).await?;
        if prior != after {
            revisions::insert_in_tx(tx, before.id, author, &after, None).await?;
        }
        return Ok(());
    };
    if latest.properties == after {
        return Ok(());
    }
    let window_open =
        !latest.authors.is_empty() && Utc::now() - latest.created_at < GROUPING_WINDOW;
    if window_open {
        revisions::update_in_tx(tx, latest.id, &after, author).await
    } else {
        revisions::insert_in_tx(tx, before.id, author, &after, None).await
    }
}

/// platform/work-offline — `record_in_tx` for a write that overwrote a
/// value it was not made on (last writer wins, `superseded`). The
/// overwritten state must stay recoverable, so the editing window is
/// never extended here: extending it would rewrite, in place, the very
/// version that holds the loser. The prior state is kept as its own
/// version when the history does not already end on it, then the new
/// state opens a version of its own.
pub async fn record_superseding_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    before: &BlockRow,
    after: &serde_json::Value,
    author: Uuid,
) -> Result<(), AppError> {
    let prior = restorable(&before.properties);
    let after = restorable(after);
    let latest = revisions::latest_in_tx(tx, before.id).await?;
    if latest.as_ref().is_none_or(|l| l.properties != prior) {
        revisions::insert_in_tx(tx, before.id, None, &prior, Some(before.updated_at)).await?;
    }
    if prior != after {
        // Strictly after the kept prior state, whatever the clocks say:
        // the newest version is the one later saves compare with.
        let at = Utc::now().max(before.updated_at + chrono::Duration::milliseconds(1));
        revisions::insert_in_tx(tx, before.id, Some(author), &after, Some(at)).await?;
    }
    Ok(())
}

/// `record_in_tx` for a write several people contributed to (a live
/// editing save window): the revision is credited to each of them.
/// A second `record_in_tx` would not do it — it sees the state already
/// recorded and returns early, crediting nobody.
pub async fn record_by_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    before: &BlockRow,
    after: &serde_json::Value,
    authors: &[Uuid],
) -> Result<(), AppError> {
    let Some((first, others)) = authors.split_first() else {
        return Ok(());
    };
    record_in_tx(tx, before, after, *first).await?;
    if others.is_empty() {
        return Ok(());
    }
    let after = restorable(after);
    if let Some(latest) = revisions::latest_in_tx(tx, before.id).await?
        && latest.properties == after
        && !latest.authors.is_empty()
    {
        for author in others {
            revisions::update_in_tx(tx, latest.id, &after, Some(*author)).await?;
        }
    }
    Ok(())
}

/// A Select option of `collection_id`'s column `key` was renamed
/// (`renames`: old name → new name). Every stored version of its entries
/// follows, so restoring one sends a name the column still accepts.
/// Versions keep their dates: a relabel is not an edit.
pub async fn rename_option_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    collection_id: Uuid,
    key: &str,
    renames: &serde_json::Value,
) -> Result<(), AppError> {
    revisions::rename_values_of_children_in_tx(tx, collection_id, key, renames).await?;
    Ok(())
}

/// Column `key` of `collection_id` was deleted: its values leave every
/// stored version of the entries too. A restore never sends back a
/// column that no longer exists, and a new column of the same name
/// never inherits old values.
pub async fn remove_column_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    collection_id: Uuid,
    key: &str,
) -> Result<(), AppError> {
    revisions::remove_value_key_of_children_in_tx(tx, collection_id, key).await?;
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RevisionSummary {
    pub id: Uuid,
    /// `[{id, email}]`; empty for the state recorded before history
    /// was kept.
    pub authors: serde_json::Value,
    pub title: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RevisionDetail {
    pub id: Uuid,
    pub authors: Vec<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// Title, body and entry values as they were.
    pub properties: serde_json::Value,
    /// The version just before, so the client can show what changed.
    pub previous_properties: Option<serde_json::Value>,
}

/// History exists for pages and database entries only. Anything else
/// answers like a missing page.
async fn ensure_page(pool: &PgPool, block_id: Uuid) -> Result<(), AppError> {
    let block = blocks::get_block(pool, block_id).await?;
    if block.block_type != BlockType::Page {
        return Err(AppError::NotFound(format!("Block {block_id} not found")));
    }
    Ok(())
}

/// Sort key of a page's history (newest first).
pub type HistoryKey = (DateTime<Utc>, Uuid);

/// One page of a page's versions, newest first.
pub async fn list(
    pool: &PgPool,
    block_id: Uuid,
    page: &Pagination<HistoryKey>,
) -> Result<Page<RevisionSummary>, AppError> {
    ensure_page(pool, block_id).await?;
    let rows = revisions::list(pool, block_id, page.after, page.limit + 1).await?;
    let rows = rows
        .into_iter()
        .map(|r| RevisionSummary {
            id: r.id,
            authors: r.authors,
            title: r.title,
            created_at: r.created_at,
            updated_at: r.updated_at,
        })
        .collect();
    Ok(page_of(rows, page.limit, |r: &RevisionSummary| {
        (r.created_at, r.id)
    }))
}

pub async fn get(
    pool: &PgPool,
    block_id: Uuid,
    revision_id: Uuid,
) -> Result<RevisionDetail, AppError> {
    ensure_page(pool, block_id).await?;
    let revision = revisions::get(pool, block_id, revision_id).await?;
    let previous = revisions::previous(pool, block_id, &revision).await?;
    Ok(RevisionDetail {
        id: revision.id,
        authors: revision.authors,
        created_at: revision.created_at,
        updated_at: revision.updated_at,
        properties: revision.properties,
        previous_properties: previous.map(|p| p.properties),
    })
}

/// How long superseded versions are kept.
#[derive(Debug, Clone)]
pub struct HistoryConfig {
    /// `None` = forever.
    pub retention_days: Option<u32>,
}

pub const DEFAULT_RETENTION_DAYS: u32 = 90;

impl HistoryConfig {
    /// `DEVOTION_HISTORY_RETENTION_DAYS`: days a version is kept after
    /// being superseded. `0` keeps everything. Default 90.
    pub fn from_env() -> Self {
        let raw = std::env::var("DEVOTION_HISTORY_RETENTION_DAYS").ok();
        let days = match raw.as_deref().map(str::trim) {
            None | Some("") => DEFAULT_RETENTION_DAYS,
            Some(v) => v.parse().unwrap_or_else(|_| {
                tracing::warn!(
                    value = v,
                    "DEVOTION_HISTORY_RETENTION_DAYS is not a whole number of days — using {DEFAULT_RETENTION_DAYS}"
                );
                DEFAULT_RETENTION_DAYS
            }),
        };
        Self {
            retention_days: (days > 0).then_some(days),
        }
    }
}

/// Drop versions superseded more than `retention_days` before `now`.
/// Each page's current version always stays.
pub async fn purge(
    pool: &PgPool,
    cfg: &HistoryConfig,
    now: DateTime<Utc>,
) -> Result<u64, AppError> {
    let Some(days) = cfg.retention_days else {
        return Ok(0);
    };
    revisions::delete_superseded_before(pool, now - chrono::Duration::days(i64::from(days))).await
}

/// Purge once shortly after boot, then every hour.
pub fn spawn_purge(pool: PgPool, cfg: HistoryConfig) {
    match cfg.retention_days {
        None => {
            tracing::info!("page history kept forever (DEVOTION_HISTORY_RETENTION_DAYS=0)");
            return;
        }
        Some(days) => tracing::info!(days, "page history retention"),
    }
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(60)).await;
        loop {
            match purge(&pool, &cfg, Utc::now()).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(deleted = n, "purged old page versions"),
                Err(e) => tracing::warn!(error = ?e, "page history purge failed"),
            }
            tokio::time::sleep(Duration::from_secs(3600)).await;
        }
    });
}
