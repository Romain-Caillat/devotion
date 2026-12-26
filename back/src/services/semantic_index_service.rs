//! global-query/maintain-semantic-index + global-query/rebuild-index +
//! global-query/query-across-databases.
//!
//! The semantic index is DERIVED data: a trigger on `blocks` keeps it
//! in step with every write, in the write's own transaction (migration
//! 016 holds the extraction rule and says why it is a trigger). This
//! service owns the things around it:
//!
//! - `query` / `query_across_databases` — the only read path. It never
//!   returns anything from a collection the reader cannot read: the
//!   permission graph picks the readable collections first, and SQL
//!   only looks inside those.
//! - `list_sources` — the readable databases that carry a tag, so a
//!   cross-database view knows where it could create an entry.
//! - `rebuild` — recompute everything from `blocks`, without ever
//!   emptying the table, so queries stay correct while it runs.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use devotion_shared::models::property::{Decorator, PropertyType, SemanticTag};
use serde::Serialize;
use sqlx::PgPool;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::db::semantic_index::{self as db, Condition, IndexRow};
use crate::error::AppError;
use crate::services::collection_service;
use crate::services::compute_service::Viewer;
use crate::services::permission_service::{self, Relation};

/// Entries refreshed per rebuild transaction: short enough that a
/// write to the same collection waits milliseconds, not seconds.
const REBUILD_BATCH: usize = 1000;

/// Passes over entries skipped because a writer held them (about 30 s
/// in total, backing off) before the rebuild gives up on them.
pub const SKIPPED_RETRIES: u32 = 160;

/// Hard cap on the rows one query returns.
pub const MAX_QUERY_LIMIT: i64 = 1000;

/// Hard cap on the conditions of one query.
pub const MAX_CONDITIONS: usize = 16;

/// The wire string of a tag, as stored in schemas and in the index.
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

// =====================================================================
// Automatic tags
// =====================================================================

/// Name stems (unaccented, lower case) that make a date column a
/// deadline rather than a plain event. A stem matches at the start of a
/// word ("expir" → "expiration"); `EXACT_*` words must match whole.
const DEADLINE_STEMS: &[&str] = &["echeance", "deadline", "limite", "expir", "peremption"];
const DEADLINE_EXACT: &[&str] = &["due"];
const AMOUNT_STEMS: &[&str] = &[
    "montant", "prix", "cout", "total", "somme", "amount", "price", "cost", "tarif", "salaire",
    "loyer", "solde", "budget", "paiement", "depense", "recette", "frais", "euro",
];
const AMOUNT_EXACT: &[&str] = &["ht", "ttc", "eur"];
const PLACE_STEMS: &[&str] = &[
    "lieu",
    "adresse",
    "address",
    "location",
    "localisation",
    "ville",
    "city",
    "endroit",
    "emplacement",
];
const PLACE_EXACT: &[&str] = &["place"];

fn unaccent(c: char) -> char {
    match c {
        'à' | 'â' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' => 'i',
        'ô' | 'ö' => 'o',
        'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        other => other,
    }
}

fn name_matches(name: &str, stems: &[&str], exact: &[&str]) -> bool {
    let folded: String = name.to_lowercase().chars().map(unaccent).collect();
    folded
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .any(|w| exact.contains(&w) || stems.iter().any(|s| w.starts_with(s)))
}

/// intelligence/answer-questions — the tags a column obviously deserves,
/// so cross-database search finds it without anyone tagging it:
///
/// - a **date** column is an event (`is-event`), or a deadline
///   (`is-deadline`) when its name says so ("Échéance", "Date limite",
///   "Expiration", "Due");
/// - a **number** column named like money ("Montant", "Prix", "Total
///   TTC", "Loyer", a `€` sign…) is an amount (`is-amount`);
/// - a **text** column named like a place ("Lieu", "Adresse", "Ville")
///   is a place (`is-location`).
///
/// Only for a column with no tag at all, and never for a protected or
/// encrypted column. Applied when a column is created and once, by
/// migration 042, to existing columns: a tag someone removes stays
/// removed. The SQL copy of this rule lives in that migration only.
pub fn auto_tags(p: &devotion_shared::models::property::Property) -> Vec<SemanticTag> {
    if !p.semantic_tags.is_empty()
        || p.protection.is_some()
        || p.decorators.iter().any(|d| {
            matches!(
                d,
                Decorator::ZeroKnowledge | Decorator::EncryptedServer | Decorator::EncryptedRest
            )
        })
    {
        return Vec::new();
    }
    match p.property_type {
        PropertyType::Date if name_matches(&p.name, DEADLINE_STEMS, DEADLINE_EXACT) => {
            vec![SemanticTag::IsDeadline]
        }
        PropertyType::Date => vec![SemanticTag::IsEvent],
        PropertyType::Number
            if p.name.contains('€') || name_matches(&p.name, AMOUNT_STEMS, AMOUNT_EXACT) =>
        {
            vec![SemanticTag::IsAmount]
        }
        PropertyType::Text if name_matches(&p.name, PLACE_STEMS, PLACE_EXACT) => {
            vec![SemanticTag::IsLocation]
        }
        _ => Vec::new(),
    }
}

/// What to look for across every database: values carrying any of
/// `tags` that satisfy every condition.
#[derive(Debug, Clone)]
pub struct SemanticQuery {
    pub tags: Vec<SemanticTag>,
    pub conditions: Vec<Condition>,
    pub limit: i64,
}

/// Alive collections `viewer` may read, in id order.
///
/// Entries inherit their collection's access and carry no tuple of
/// their own, so "readable collection" is exactly "readable entry".
/// A grant made on a single entry is not honoured here: the query
/// under-returns, it never over-returns.
pub async fn readable_collections(pool: &PgPool, viewer: &Viewer) -> Result<Vec<Uuid>, AppError> {
    let mut readable = Vec::new();
    for id in db::list_alive_collection_ids(pool).await? {
        if permission_service::ensure_role(&viewer.graph, &viewer.caller, id, Relation::Viewer)
            .await
            .is_ok()
        {
            readable.push(id);
        }
    }
    Ok(readable)
}

pub fn validate(q: &SemanticQuery) -> Result<(), AppError> {
    if q.tags.is_empty() {
        return Err(AppError::refused(
            "VALIDATION_ERROR_TAG_REQUIRED",
            "At least one semantic tag is required",
        ));
    }
    if q.conditions.len() > MAX_CONDITIONS {
        return Err(AppError::refused(
            "VALIDATION_ERROR_TOO_MANY_CONDITIONS",
            format!("At most {MAX_CONDITIONS} conditions per query"),
        )
        .with("max", MAX_CONDITIONS));
    }
    for c in &q.conditions {
        if let Condition::Number(_, n) = c {
            parse_decimal(n)?;
        }
    }
    Ok(())
}

async fn query_rows(
    pool: &PgPool,
    viewer: &Viewer,
    q: &SemanticQuery,
    limit: i64,
) -> Result<Vec<IndexRow>, AppError> {
    validate(q)?;
    let readable = readable_collections(pool, viewer).await?;
    if readable.is_empty() {
        return Ok(Vec::new());
    }
    let mut tags: Vec<&str> = q.tags.iter().map(|t| tag_wire_str(*t)).collect();
    tags.sort_unstable();
    tags.dedup();
    db::query(pool, &tags, &readable, &q.conditions, limit).await
}

/// Index rows for the query, restricted to the collections `viewer`
/// may read. Returns entry ids and raw values only.
#[allow(dead_code)] // row-level read: tests and diagnostics
pub async fn query(
    pool: &PgPool,
    viewer: &Viewer,
    q: &SemanticQuery,
) -> Result<Vec<IndexRow>, AppError> {
    query_rows(pool, viewer, q, q.limit.clamp(1, MAX_QUERY_LIMIT)).await
}

/// One value of one entry that answered a cross-database query.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalMatch {
    pub entry_id: Uuid,
    pub entry_title: String,
    pub database_id: Uuid,
    pub property: String,
    pub tag: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_date: Option<DateTime<Utc>>,
    /// Decimal string: no float ever touches an amount.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_number: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_text: Option<String>,
    /// The cell is encrypted: the value above is its clear hint only, and
    /// must never be written back.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub protected: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseRef {
    pub id: Uuid,
    pub title: String,
}

/// One answer across every database: the matching values in query
/// order, and the databases they come from.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalQueryResult {
    pub matches: Vec<GlobalMatch>,
    pub databases: Vec<DatabaseRef>,
    /// More values matched than `limit`: narrow the query to see them.
    pub truncated: bool,
}

impl GlobalQueryResult {
    /// Keep only the databases some match still comes from (after the
    /// caller filtered the matches further).
    pub fn retain_referenced_databases(&mut self) {
        let used: HashSet<Uuid> = self.matches.iter().map(|m| m.database_id).collect();
        self.databases.retain(|d| used.contains(&d.id));
    }
}

/// global-query/query-across-databases — the query, answered with what
/// a list of results shows: each entry's title and its database's.
///
/// Carries no entry properties beyond the matched value (itself one
/// the reader may see, from a readable collection), so no hidden
/// relation or computed column can leak through it. An entry that
/// moved or was trashed between the index read and the title read is
/// dropped.
pub async fn query_across_databases(
    pool: &PgPool,
    viewer: &Viewer,
    q: &SemanticQuery,
) -> Result<GlobalQueryResult, AppError> {
    let limit = q.limit.clamp(1, MAX_QUERY_LIMIT);
    let mut rows = query_rows(pool, viewer, q, limit + 1).await?;
    let truncated = rows.len() as i64 > limit;
    rows.truncate(limit as usize);

    let entry_ids: Vec<Uuid> = unique(rows.iter().map(|r| r.block_id));
    let entries: HashMap<Uuid, (Option<Uuid>, Option<String>)> = db::alive_titles(pool, &entry_ids)
        .await?
        .into_iter()
        .map(|(id, parent, title)| (id, (parent, title)))
        .collect();
    let database_ids: Vec<Uuid> = unique(rows.iter().map(|r| r.collection_id));
    let titles: HashMap<Uuid, Option<String>> = db::alive_titles(pool, &database_ids)
        .await?
        .into_iter()
        .map(|(id, _, title)| (id, title))
        .collect();

    let protected: HashSet<(Uuid, String)> = db::protected_cells(pool, &entry_ids)
        .await?
        .into_iter()
        .collect();

    let matches: Vec<GlobalMatch> = rows
        .into_iter()
        .filter_map(|r| {
            let (parent, title) = entries.get(&r.block_id)?;
            if *parent != Some(r.collection_id) || !titles.contains_key(&r.collection_id) {
                return None;
            }
            Some(GlobalMatch {
                entry_id: r.block_id,
                entry_title: title.clone().unwrap_or_default(),
                database_id: r.collection_id,
                protected: protected.contains(&(r.block_id, r.property.clone())),
                property: r.property,
                tag: r.tag,
                value_date: r.value_date,
                value_number: r.value_number,
                value_text: r.value_text,
            })
        })
        .collect();
    let mut result = GlobalQueryResult {
        matches,
        databases: database_ids
            .into_iter()
            .filter_map(|id| {
                let title = titles.get(&id)?;
                Some(DatabaseRef {
                    id,
                    title: title.clone().unwrap_or_default(),
                })
            })
            .collect(),
        truncated,
    };
    result.retain_referenced_databases();
    Ok(result)
}

/// `query_across_databases` answered for `viewer`: only readable
/// collections are searched, then every match is checked again by entry
/// (`ensure_role` Viewer), and databases no match comes from are dropped.
/// The one read path of the cross-database query: the REST query, saved
/// views and the questions tools all go through it.
pub async fn answer(
    pool: &PgPool,
    viewer: &Viewer,
    q: &SemanticQuery,
) -> Result<GlobalQueryResult, AppError> {
    let mut result = query_across_databases(pool, viewer, q).await?;
    let mut kept = Vec::with_capacity(result.matches.len());
    for m in result.matches {
        if permission_service::ensure_role(
            &viewer.graph,
            &viewer.caller,
            m.entry_id,
            Relation::Viewer,
        )
        .await
        .is_ok()
        {
            kept.push(m);
        }
    }
    result.matches = kept;
    result.retain_referenced_databases();
    Ok(result)
}

/// A property of a source database that the index covers.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceProperty {
    pub name: String,
    #[serde(rename = "type")]
    pub property_type: PropertyType,
    pub tags: Vec<SemanticTag>,
}

/// A readable database with at least one indexed property carrying
/// one of the requested tags.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuerySource {
    pub id: Uuid,
    pub title: String,
    /// The caller may add entries here.
    pub can_write: bool,
    pub properties: Vec<SourceProperty>,
}

/// Whether the index holds this property's values (migration 016,
/// "What is indexed"): same types, same decorator exclusion.
fn is_indexed(p: &devotion_shared::models::property::Property) -> bool {
    matches!(
        p.property_type,
        PropertyType::Date
            | PropertyType::Number
            | PropertyType::Text
            | PropertyType::Select
            | PropertyType::MultiSelect
            | PropertyType::Boolean
    ) && !p.decorators.iter().any(|d| {
        matches!(
            d,
            Decorator::ZeroKnowledge | Decorator::EncryptedServer | Decorator::EncryptedRest
        )
    })
}

/// The readable databases whose indexed properties carry any of `tags`,
/// in id order, each with those properties.
pub async fn list_sources(
    pool: &PgPool,
    viewer: &Viewer,
    tags: &[SemanticTag],
) -> Result<Vec<QuerySource>, AppError> {
    if tags.is_empty() {
        return Err(AppError::refused(
            "VALIDATION_ERROR_TAG_REQUIRED",
            "At least one semantic tag is required",
        ));
    }
    let readable = readable_collections(pool, viewer).await?;
    let mut out = Vec::new();
    for (id, properties) in db::alive_collection_properties(pool, &readable).await? {
        // A malformed schema is that database's problem, not the
        // whole list's: skip it.
        let Ok(schema) = collection_service::parse_schema(&properties) else {
            continue;
        };
        let props: Vec<SourceProperty> = schema
            .into_iter()
            .filter(|p| is_indexed(p) && p.semantic_tags.iter().any(|t| tags.contains(t)))
            .map(|p| SourceProperty {
                name: p.name,
                property_type: p.property_type,
                tags: p.semantic_tags,
            })
            .collect();
        if props.is_empty() {
            continue;
        }
        let can_write =
            permission_service::ensure_role(&viewer.graph, &viewer.caller, id, Relation::Editor)
                .await
                .is_ok();
        out.push(QuerySource {
            id,
            title: properties
                .get("title")
                .and_then(|t| t.as_str())
                .unwrap_or_default()
                .to_string(),
            can_write,
            properties: props,
        });
    }
    Ok(out)
}

fn unique(ids: impl Iterator<Item = Uuid>) -> Vec<Uuid> {
    let mut seen = HashSet::new();
    ids.filter(|id| seen.insert(*id)).collect()
}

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
                tokio::time::sleep(std::time::Duration::from_millis(
                    20 * u64::from(attempt.min(10)),
                ))
                .await;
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
    Ok(RebuildReport {
        entries: done,
        removed,
    })
}

/// The stored rows of these entries (tests and diagnostics).
#[allow(dead_code)] // no caller in the server binary
pub async fn rows_for_entries(pool: &PgPool, ids: &[Uuid]) -> Result<Vec<IndexRow>, AppError> {
    db::rows_for_blocks(pool, ids).await
}

#[cfg(test)]
mod auto_tag_tests {
    use super::*;
    use devotion_shared::models::property::Property;

    fn prop(name: &str, ty: &str) -> Property {
        serde_json::from_value(serde_json::json!({ "name": name, "type": ty })).unwrap()
    }

    #[test]
    fn obvious_columns_get_their_tag_and_nothing_else_does() {
        let cases = [
            ("Échéance", "date", vec![SemanticTag::IsDeadline]),
            ("Date limite", "date", vec![SemanticTag::IsDeadline]),
            ("Due date", "date", vec![SemanticTag::IsDeadline]),
            ("Date de naissance", "date", vec![SemanticTag::IsEvent]),
            ("Durée résiduelle", "date", vec![SemanticTag::IsEvent]),
            ("Montant TTC", "number", vec![SemanticTag::IsAmount]),
            ("Prix (€)", "number", vec![SemanticTag::IsAmount]),
            ("Coût", "number", vec![SemanticTag::IsAmount]),
            ("Quantité", "number", vec![]),
            ("Photos", "number", vec![]),
            ("Adresse", "text", vec![SemanticTag::IsLocation]),
            ("Lieu du rendez-vous", "text", vec![SemanticTag::IsLocation]),
            ("Placement", "text", vec![]),
            ("Notes", "text", vec![]),
            ("Montant", "text", vec![]),
            ("Lieu", "select", vec![]),
        ];
        for (name, ty, expected) in cases {
            assert_eq!(auto_tags(&prop(name, ty)), expected, "{name} ({ty})");
        }
    }

    #[test]
    fn a_tagged_or_protected_column_is_left_alone() {
        let mut tagged = prop("Échéance", "date");
        tagged.semantic_tags = vec![SemanticTag::IsEvent];
        assert!(auto_tags(&tagged).is_empty());
        let mut secret = prop("Montant", "number");
        secret.protection = Some(devotion_shared::models::property::ProtectionLevel::Secret);
        assert!(auto_tags(&secret).is_empty());
    }
}
