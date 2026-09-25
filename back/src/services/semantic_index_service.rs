//! global-query/maintain-semantic-index + global-query/rebuild-index.
//!
//! The semantic index is DERIVED data: a trigger on `blocks` keeps it
//! in step with every write, in the write's own transaction (migration
//! 016 holds the extraction rule and says why it is a trigger). This
//! service owns the two things around it:
//!
//! - `query` — the only read path. It never returns anything from a
//!   collection the reader cannot read: the permission graph picks the
//!   readable collections first, and SQL only looks inside those.
//! - `rebuild` — recompute everything from `blocks`, without ever
//!   emptying the table, so queries stay correct while it runs.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use devotion_shared::models::property::SemanticTag;
use serde::Serialize;
use sqlx::PgPool;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::db::semantic_index::{self as db, IndexRow, ValueBounds};
use crate::error::AppError;
use crate::services::compute_service::Viewer;
use crate::services::permission_service::{self, Relation};

/// Entries refreshed per rebuild transaction: short enough that a
/// write to the same collection waits milliseconds, not seconds.
const REBUILD_BATCH: usize = 1000;

/// Passes over entries skipped because a writer held them (about 30 s
/// in total, backing off) before the rebuild gives up on them.
pub const SKIPPED_RETRIES: u32 = 160;

/// Hard cap on the rows one query returns.
#[allow(dead_code)] // read path: see db::semantic_index
pub const MAX_QUERY_LIMIT: i64 = 1000;

/// The wire string of a tag, as stored in schemas and in the index.
#[allow(dead_code)] // read path: see db::semantic_index
pub fn tag_wire_str(tag: SemanticTag) -> &'static str {
    match tag {
        SemanticTag::IsDeadline => "is-deadline",
        SemanticTag::IsEvent => "is-event",
        SemanticTag::IsLocation => "is-location",
        SemanticTag::IsAmount => "is-amount",
        SemanticTag::IsPerson => "is-person",
        SemanticTag::IsStatus => "is-status",
    }
}

/// What to look for across every database.
#[allow(dead_code)] // read path: see db::semantic_index
#[derive(Debug, Clone)]
pub struct SemanticQuery {
    pub tag: SemanticTag,
    pub bounds: ValueBounds,
    pub limit: i64,
}

/// Index rows for the query, restricted to the collections `viewer`
/// may read. Returns entry ids and raw values only: a caller that
/// shows entries loads them through the usual per-reader path (hidden
/// relations stripped, computed columns computed).
#[allow(dead_code)] // read path: see db::semantic_index
pub async fn query(
    pool: &PgPool,
    viewer: &Viewer,
    q: &SemanticQuery,
) -> Result<Vec<IndexRow>, AppError> {
    if let Some(min) = &q.bounds.number_min {
        parse_decimal(min)?;
    }
    if let Some(max) = &q.bounds.number_max {
        parse_decimal(max)?;
    }
    let limit = q.limit.clamp(1, MAX_QUERY_LIMIT);

    // Entries inherit their collection's access and carry no tuple of
    // their own, so "readable collection" is exactly "readable entry".
    // A grant made on a single entry is not honoured here: the query
    // under-returns, it never over-returns.
    let mut readable = Vec::new();
    for id in db::list_alive_collection_ids(pool).await? {
        if permission_service::ensure_role(&viewer.graph, &viewer.caller, id, Relation::Viewer)
            .await
            .is_ok()
        {
            readable.push(id);
        }
    }
    if readable.is_empty() {
        return Ok(Vec::new());
    }
    db::query(pool, tag_wire_str(q.tag), &readable, &q.bounds, limit).await
}

#[allow(dead_code)] // read path: see db::semantic_index
fn parse_decimal(s: &str) -> Result<rust_decimal::Decimal, AppError> {
    s.parse::<rust_decimal::Decimal>()
        .map_err(|_| AppError::ValidationError(format!("Invalid number bound '{s}'")))
}

// =====================================================================
// Rebuild
// =====================================================================

/// What the UI shows about the last or current rebuild. Deliberately a
/// fraction, not entry counts: any signed-in user may read it, and the
/// number of entries in other people's databases is not theirs to see.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RebuildStatus {
    pub running: bool,
    /// 0.0 to 1.0.
    pub progress: f64,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    /// Set when the last run failed; the details are in the server log.
    pub failed: bool,
}

/// Process-wide rebuild state, shared by the HTTP routes (Extension).
#[derive(Default)]
pub struct RebuildTracker {
    status: Mutex<RebuildStatus>,
}

pub type RebuildTrackerExt = Arc<RebuildTracker>;

impl RebuildTracker {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub async fn status(&self) -> RebuildStatus {
        self.status.lock().await.clone()
    }

    /// Start a rebuild in the background unless one is already running.
    /// Returns the status right after the decision.
    pub async fn start(self: &Arc<Self>, pool: PgPool) -> RebuildStatus {
        {
            let mut s = self.status.lock().await;
            if s.running {
                return s.clone();
            }
            *s = RebuildStatus {
                running: true,
                progress: 0.0,
                started_at: Some(Utc::now()),
                finished_at: None,
                failed: false,
            };
        }
        let tracker = self.clone();
        tokio::spawn(async move {
            let progress_tracker = tracker.clone();
            // Run in its own task so a panic still ends the run as
            // failed instead of leaving it "running" forever.
            let outcome = tokio::spawn(async move {
                rebuild(&pool, move |p| {
                    let t = progress_tracker.clone();
                    async move {
                        t.status.lock().await.progress = p;
                    }
                })
                .await
            })
            .await
            .unwrap_or_else(|e| Err(AppError::internal("semantic index rebuild panicked", e)));
            let mut s = tracker.status.lock().await;
            s.running = false;
            s.finished_at = Some(Utc::now());
            match outcome {
                Ok(report) => {
                    s.progress = 1.0;
                    tracing::info!(
                        "Semantic index rebuilt: {} entries, {} stale rows removed",
                        report.entries,
                        report.removed
                    );
                }
                Err(e) => {
                    s.failed = true;
                    tracing::error!("Semantic index rebuild failed: {e:?}");
                }
            }
        });
        self.status().await
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RebuildReport {
    /// Entries recomputed.
    pub entries: usize,
    /// Rows deleted by the final sweep (entries that no longer qualify).
    pub removed: u64,
}

/// Recompute the whole index from `blocks`.
///
/// Never empties the table: each batch of entries is recomputed in its
/// own short transaction, under each entry's row lock and the
/// collection's shared index lock (so never across a schema change),
/// then one sweep drops the rows of entries that no longer qualify. At every
/// moment each entry's rows are either its previous correct rows or
/// its new correct rows, so queries run during a rebuild stay right.
/// Idempotent, and safe to run while the server serves writes.
pub async fn rebuild<F, Fut>(pool: &PgPool, on_progress: F) -> Result<RebuildReport, AppError>
where
    F: FnMut(f64) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    rebuild_with_retries(pool, SKIPPED_RETRIES, on_progress).await
}

/// `rebuild`, giving up on an entry a writer holds after `retries`
/// passes. The run still covers every other entry and sweeps, then
/// fails: an entry it could not recompute may carry stale rows (its
/// writer only rewrites them if it commits a change), so the run must
/// not claim the index is whole.
pub async fn rebuild_with_retries<F, Fut>(
    pool: &PgPool,
    retries: u32,
    mut on_progress: F,
) -> Result<RebuildReport, AppError>
where
    F: FnMut(f64) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let total = db::count_entries(pool).await?.max(1) as f64;
    let mut done = 0usize;
    let mut locked = 0usize;
    for collection in db::list_alive_collection_ids(pool).await? {
        let entries = db::list_entry_ids(pool, collection).await?;
        for batch in entries.chunks(REBUILD_BATCH) {
            // An entry a writer holds is skipped by the batch (see
            // db::refresh_entries): come back for it once the writer is
            // done.
            let mut pending = db::refresh_entries(pool, collection, batch).await?;
            let mut attempt = 0u32;
            while !pending.is_empty() {
                if attempt >= retries {
                    tracing::warn!(
                        "Semantic index rebuild: {} entries of {collection} stayed locked",
                        pending.len()
                    );
                    locked += pending.len();
                    break;
                }
                attempt += 1;
                tokio::time::sleep(std::time::Duration::from_millis(20 * u64::from(attempt.min(10)))).await;
                pending = db::refresh_entries(pool, collection, &pending).await?;
            }
            done += batch.len();
            // Entries created during the run can push `done` past the
            // initial total: never report more than 99% before the end.
            on_progress((done as f64 / total).min(0.99)).await;
        }
    }
    let removed = db::sweep_orphans(pool).await?;
    if locked > 0 {
        return Err(AppError::InternalError(format!(
            "semantic index rebuild incomplete: {locked} entries stayed locked by a writer; run it again"
        )));
    }
    on_progress(1.0).await;
    Ok(RebuildReport { entries: done, removed })
}

/// The stored rows of these entries (tests and diagnostics).
#[allow(dead_code)] // read path: see db::semantic_index
pub async fn rows_for_entries(pool: &PgPool, ids: &[Uuid]) -> Result<Vec<IndexRow>, AppError> {
    db::rows_for_blocks(pool, ids).await
}
