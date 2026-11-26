//! intelligence/show-agent-activity — what one agent read, did and waits
//! for, in one place: the Activity panel of Settings › Agents.
//!
//! - **Reads** are journaled per call of a read tool (`record_reads`, from
//!   `api::mcp`): which blocks went out, never their content.
//! - **Writes** are the change log the tasks already keep
//!   (`assistant_task_changes`), grouped by task, each line undoable on
//!   its own (`assistant::undo_change`).
//! - **Alerts** are computed when the panel opens: a call from an address
//!   never seen before (in 30 days, beside others), or many reads in the
//!   last hour.
//!
//! Only the token's owner sees its activity (404 otherwise, like a token
//! that does not exist).

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::agent_activity as store;
use crate::error::AppError;

/// Tasks shown, newest first.
pub const MAX_TASKS: i64 = 30;
/// Reads listed (the count covers them all).
pub const MAX_READS: i64 = 100;
/// The window the read count and list cover.
pub const READS_WINDOW_DAYS: i64 = 7;
/// Distinct blocks read within an hour past which the panel warns.
pub const MANY_READS_PER_HOUR: i64 = 150;
/// An address first seen this recently, beside older ones, is new.
pub const NEW_ADDRESS_HOURS: i64 = 48;
/// Most block ids journaled for one read call.
const MAX_IDS_PER_READ: usize = 500;

/// Journal one read call of an agent: the blocks named in what the tool
/// returned (`id`, `…Id` keys holding a UUID). Never fails the call.
pub async fn record_reads(
    pool: &PgPool,
    token_id: Uuid,
    user_id: Uuid,
    tool: &str,
    result: &Value,
) {
    let mut ids = Vec::new();
    collect_ids(result, &mut ids);
    ids.sort();
    ids.dedup();
    ids.truncate(MAX_IDS_PER_READ);
    if ids.is_empty() {
        return;
    }
    if let Err(e) = store::record_reads(pool, token_id, user_id, tool, &ids).await {
        tracing::warn!("agent read journal failed: {e:?}");
    }
}

fn collect_ids(v: &Value, out: &mut Vec<Uuid>) {
    match v {
        Value::Object(map) => {
            for (k, v) in map {
                let named = k == "id" || k.ends_with("Id");
                match v {
                    Value::String(s) if named => {
                        if let Ok(id) = Uuid::parse_str(s) {
                            out.push(id);
                        }
                    }
                    _ => collect_ids(v, out),
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|v| collect_ids(v, out)),
        _ => {}
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentFacts {
    pub id: Uuid,
    pub name: String,
    /// A connector (OAuth grant) rather than a pasted token.
    pub connector: bool,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub revoked: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    /// Tasks waiting for the person.
    pub waiting: usize,
    /// Changes made and still in place.
    pub done: usize,
    /// Distinct blocks read in the last `READS_WINDOW_DAYS`.
    pub reads: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Alert {
    /// A call from an address never seen before, beside others.
    NewAddress {
        address: String,
        since: DateTime<Utc>,
    },
    /// Many blocks read in the last hour.
    ManyReads { count: i64 },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockRef {
    pub id: Uuid,
    /// `page`, `collection`, `entry`… as now; `None` once erased for good.
    pub block_type: Option<String>,
    pub title: String,
    /// In the space (not in the trash, not erased).
    pub alive: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeView {
    pub op_key: String,
    /// `created_page`, `created_database`, `created_entry`,
    /// `modified_entry`, `added_columns`, `created_view`, `set_cover`.
    pub kind: String,
    pub block: BlockRef,
    pub before: Option<Value>,
    pub after: Option<Value>,
    pub at: DateTime<Utc>,
    pub undone_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskActivity {
    pub id: Uuid,
    pub request: String,
    pub status: String,
    /// What the person is asked (`validation` or `review`) and the call;
    /// for `validation`, the change too (`tool`, `items`).
    pub pending: Option<Value>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub changes: Vec<ChangeView>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadView {
    pub block: BlockRef,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub agent: AgentFacts,
    pub counts: Counts,
    pub alerts: Vec<Alert>,
    pub tasks: Vec<TaskActivity>,
    pub reads: Vec<ReadView>,
}

/// A title as the person reads it: the text, or nothing when it is not
/// plain text (a protected title shows as untitled here too).
fn title(v: Option<Value>) -> String {
    match v {
        Some(Value::String(s)) => s,
        _ => String::new(),
    }
}

fn block_ref(
    id: Uuid,
    block_type: Option<String>,
    raw_title: Option<Value>,
    alive: Option<bool>,
) -> BlockRef {
    BlockRef {
        id,
        block_type,
        title: title(raw_title),
        alive: alive.unwrap_or(false),
    }
}

/// What the panel shows of a pending question: for an approval, the
/// change itself (tool and items, as the Tasks screen shows them), so
/// the person never approves blind; for a review, only its kind (the
/// table lives in the Tasks screen).
fn pending_view(p: &Value) -> Value {
    let mut out = serde_json::json!({ "kind": p.get("kind"), "callId": p.get("callId") });
    if p.get("kind").and_then(Value::as_str) == Some("validation") {
        out["tool"] = p.get("tool").cloned().unwrap_or(Value::Null);
        out["items"] = p.get("items").cloned().unwrap_or_else(|| Value::Array(vec![]));
    }
    out
}

pub async fn activity(pool: &PgPool, user_id: Uuid, token_id: Uuid) -> Result<Activity, AppError> {
    let Some((name, connector, created_at, expires_at, last_used_at, revoked_at)) =
        store::token(pool, user_id, token_id).await?
    else {
        return Err(AppError::NotFound("Agent token not found".into()));
    };
    // An agent that left without a word leaves a task `running`: close it
    // before showing it as still working.
    if let Err(e) = crate::services::assistant::agent::close_idle(pool, Some(user_id)).await {
        tracing::warn!("closing idle agent tasks failed: {e:?}");
    }
    if let Err(e) = store::prune_reads(pool).await {
        tracing::warn!("agent read journal prune failed: {e:?}");
    }
    let now = Utc::now();

    let task_rows = store::tasks(pool, user_id, token_id, MAX_TASKS).await?;
    let ids: Vec<Uuid> = task_rows.iter().map(|t| t.id).collect();
    let mut changes = store::changes(pool, &ids).await?;
    let mut tasks = Vec::with_capacity(task_rows.len());
    let mut done = 0usize;
    for t in task_rows {
        let (mine, rest): (Vec<_>, Vec<_>) = changes.into_iter().partition(|c| c.task_id == t.id);
        changes = rest;
        let lines: Vec<ChangeView> = mine
            .into_iter()
            .map(|c| ChangeView {
                op_key: c.op_key,
                kind: c.kind,
                block: block_ref(c.block_id, c.block_type, c.title, c.alive),
                before: c.before,
                after: c.after,
                at: c.created_at,
                undone_at: c.undone_at,
            })
            .collect();
        if t.status != "undone" {
            done += lines.iter().filter(|c| c.undone_at.is_none()).count();
        }
        tasks.push(TaskActivity {
            id: t.id,
            request: t.request,
            status: t.status,
            pending: t.pending.map(|p| pending_view(&p)),
            created_at: t.created_at,
            updated_at: t.updated_at,
            changes: lines,
        });
    }
    let waiting = tasks.iter().filter(|t| t.status == "waiting").count();

    let since = now - Duration::days(READS_WINDOW_DAYS);
    let reads = store::reads(pool, token_id, since, MAX_READS)
        .await?
        .into_iter()
        .map(|r| ReadView {
            block: block_ref(r.block_id, r.block_type, r.title, r.alive),
            at: r.at,
        })
        .collect();
    let read_count = store::read_count(pool, token_id, since).await?;

    let mut alerts = Vec::new();
    let addresses = store::addresses(pool, token_id, now - Duration::days(30)).await?;
    if addresses.len() > 1 {
        for (address, first) in &addresses[1..] {
            if *first >= now - Duration::hours(NEW_ADDRESS_HOURS) {
                alerts.push(Alert::NewAddress {
                    address: address.clone(),
                    since: *first,
                });
            }
        }
    }
    let last_hour = store::read_count(pool, token_id, now - Duration::hours(1)).await?;
    if last_hour > MANY_READS_PER_HOUR {
        alerts.push(Alert::ManyReads { count: last_hour });
    }

    Ok(Activity {
        agent: AgentFacts {
            id: token_id,
            name,
            connector,
            created_at,
            expires_at,
            last_used_at,
            revoked: revoked_at.is_some(),
        },
        counts: Counts {
            waiting,
            done,
            reads: read_count,
        },
        alerts,
        tasks,
        reads,
    })
}

/// What an agent of the person last did to a block, for its "by Claude"
/// mark: which agent, which task, created or changed, when.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Touch {
    pub token_id: Uuid,
    pub agent: String,
    pub task_id: Uuid,
    /// `created` or `modified`.
    pub kind: &'static str,
    pub at: DateTime<Utc>,
}

pub async fn touch(
    pool: &PgPool,
    user_id: Uuid,
    block_id: Uuid,
) -> Result<Option<Touch>, AppError> {
    let Some((model_id, task_id, kind, at)) = store::last_touch(pool, user_id, block_id).await?
    else {
        return Ok(None);
    };
    let Some(token_id) = model_id
        .strip_prefix("agent:")
        .and_then(|s| Uuid::parse_str(s).ok())
    else {
        return Ok(None);
    };
    let agent = store::token(pool, user_id, token_id)
        .await?
        .map(|t| t.0)
        .unwrap_or_default();
    Ok(Some(Touch {
        token_id,
        agent,
        task_id,
        kind: if kind.starts_with("created") {
            "created"
        } else {
            "modified"
        },
        at,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_name_the_blocks_not_their_content() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let c = Uuid::new_v4();
        let mut ids = Vec::new();
        collect_ids(
            &json!({ "databaseId": a.to_string(), "entries": [
                { "id": b.to_string(), "title": c.to_string(), "values": { "Lien": "x" } }
            ], "id": "not-a-uuid" }),
            &mut ids,
        );
        ids.sort();
        let mut want = vec![a, b];
        want.sort();
        assert_eq!(
            ids, want,
            "a UUID under `title` is content, not a reference"
        );
    }
}
