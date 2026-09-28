//! platform/work-offline — the reads a device uses to keep its local
//! copy of a database up to date: what changed since its last pass
//! (`changed_since`), and which entries still exist (`entry_ids`, for
//! the reconcile pass that catches hard deletes and lost access).
//!
//! The caller has passed the database's read gate (404 on deny). Rows
//! then take the same chokepoints as `collectionEntries`: hidden
//! relations and ciphertext stripped for this reader
//! (`hide_unreadable_relations`), computed columns evaluated after.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::blocks::{self, BlockRow};
use crate::error::AppError;
use crate::services::compute_service::{self, Viewer};
use crate::services::{collection_service, visibility_service};
use devotion_shared::models::block::BlockType;

/// What a database's delta carries: its entries and its views.
const CHANGE_TYPES: [&str; 2] = ["page", "collection-view"];

/// `updated_at` is the writing transaction's start time, so a write
/// still in flight when a pass runs can commit *behind* the last row
/// that pass returned. The resume point therefore never moves closer to
/// now than this: the next pass re-reads the last minute (rows are keyed
/// by id, re-reading is harmless) and picks such a write up.
pub const RESUME_OVERLAP: chrono::Duration = chrono::Duration::seconds(60);

pub type ChangeKey = (DateTime<Utc>, Uuid);

/// One page of a database's changes.
pub struct Changes {
    /// Entries and views changed after the cursor, oldest first; trashed
    /// ones come back with `alive = false`.
    pub blocks: Vec<BlockRow>,
    /// Where the next page starts; `None` on the last page.
    pub next: Option<ChangeKey>,
    /// What the device stores as its sync point for the next pass
    /// (`RESUME_OVERLAP` behind now at most). `None` only when nothing
    /// was ever returned and no cursor was given.
    pub resume_from: Option<ChangeKey>,
}

fn key_of(row: &BlockRow) -> ChangeKey {
    (row.updated_at, row.id)
}

/// The collection, or 404 for anything else.
async fn collection(pool: &PgPool, collection_id: Uuid) -> Result<BlockRow, AppError> {
    let block = blocks::get_block(pool, collection_id).await?;
    if block.block_type != BlockType::Collection {
        return Err(AppError::NotFound(format!("Collection {collection_id} not found")));
    }
    Ok(block)
}

/// The resume point for a page that started after `after` and read up
/// to `last`: the last row read (or `after` when the page was empty),
/// but never within `RESUME_OVERLAP` of `now`. A `nextCursor` handed to
/// the client is not clamped, so the clamp applies to `after` too.
pub fn resume_point(
    after: Option<ChangeKey>,
    last: Option<ChangeKey>,
    now: DateTime<Utc>,
) -> Option<ChangeKey> {
    let safe = (now - RESUME_OVERLAP, Uuid::nil());
    last.or(after).map(|k| k.min(safe))
}

pub async fn changed_since(
    pool: &PgPool,
    viewer: &Viewer,
    collection_id: Uuid,
    after: Option<ChangeKey>,
    limit: i64,
) -> Result<Changes, AppError> {
    let collection = collection(pool, collection_id).await?;
    let schema = collection_service::parse_schema(&collection.properties)?;
    let now = Utc::now();
    let mut rows =
        blocks::list_children_changed_after(pool, collection_id, &CHANGE_TYPES, after, limit + 1)
            .await?;
    let more = rows.len() as i64 > limit;
    rows.truncate(limit.max(0) as usize);
    let last = rows.last().map(key_of);
    let next = if more { last } else { None };

    let rows =
        visibility_service::hide_unreadable_relations(pool, &viewer.graph, &viewer.caller, rows)
            .await?;
    // Computed columns on the entries only, in place (views carry no
    // values and must not receive any).
    let (mut entries, mut others): (Vec<(usize, BlockRow)>, Vec<(usize, BlockRow)>) = rows
        .into_iter()
        .enumerate()
        .partition(|(_, r)| r.block_type == BlockType::Page);
    let mut entry_rows: Vec<BlockRow> = entries.iter().map(|(_, r)| r.clone()).collect();
    compute_service::compute_entries(pool, viewer, &schema, &mut entry_rows).await?;
    for ((_, slot), computed) in entries.iter_mut().zip(entry_rows) {
        *slot = computed;
    }
    entries.append(&mut others);
    entries.sort_by_key(|(i, _)| *i);
    Ok(Changes {
        blocks: entries.into_iter().map(|(_, r)| r).collect(),
        next,
        resume_from: resume_point(after, last, now),
    })
}

/// Ids of the database's alive entries (the reconcile pass drops every
/// local entry not in the list).
pub async fn entry_ids(pool: &PgPool, collection_id: Uuid) -> Result<Vec<Uuid>, AppError> {
    collection(pool, collection_id).await?;
    blocks::list_alive_child_ids(pool, collection_id, "page").await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(secs, 0).unwrap()
    }

    #[test]
    fn resume_point_stays_a_minute_behind_now() {
        let now = at(10_000);
        let id = Uuid::from_u128(5);
        let safe = (now - RESUME_OVERLAP, Uuid::nil());
        // A row older than the overlap: resume right after it.
        assert_eq!(resume_point(Some((at(10), id)), Some((at(100), id)), now), Some((at(100), id)));
        // A row within the last minute: resume at now - overlap.
        assert_eq!(resume_point(None, Some((at(9_990), id)), now), Some(safe));
        // An empty page keeps an old cursor, and pulls back a recent one
        // (a `nextCursor` of the previous page).
        assert_eq!(resume_point(Some((at(50), id)), None, now), Some((at(50), id)));
        assert_eq!(resume_point(Some((at(9_995), id)), None, now), Some(safe));
        assert_eq!(resume_point(None, None, now), None);
    }
}
