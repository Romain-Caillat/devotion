//! intelligence/work-in-my-space — SQL adapter for `assistant_tasks`,
//! `assistant_task_files` and `assistant_task_changes`. Every read and
//! write of a task takes its owner's id: another person's task does not
//! exist here. What a task may do is decided in `services::assistant`.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct TaskRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub request: String,
    pub status: String,
    pub model: Option<Value>,
    pub plan: Value,
    pub messages: Value,
    pub steps: Value,
    pub pending: Option<Value>,
    pub error_code: Option<String>,
    pub undo_report: Option<Value>,
    /// `model` (Devotion's loop) or `agent` (an MCP client drives it).
    pub driver: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

const COLUMNS: &str = "id, user_id, request, status, model, plan, messages, steps, pending, \
                       error_code, undo_report, driver, created_at, updated_at";

pub async fn insert(
    pool: &PgPool,
    id: Uuid,
    user_id: Uuid,
    request: &str,
    model: &Value,
    driver: &str,
) -> Result<TaskRow, AppError> {
    let row = sqlx::query_as::<_, TaskRow>(&format!(
        "INSERT INTO assistant_tasks (id, user_id, request, status, model, driver)
         VALUES ($1, $2, $3, 'running', $4, $5)
         RETURNING {COLUMNS}"
    ))
    .bind(id)
    .bind(user_id)
    .bind(request)
    .bind(model)
    .bind(driver)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn get(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<Option<TaskRow>, AppError> {
    let row = sqlx::query_as::<_, TaskRow>(&format!(
        "SELECT {COLUMNS} FROM assistant_tasks WHERE id = $1 AND user_id = $2"
    ))
    .bind(id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct TaskSummaryRow {
    pub id: Uuid,
    pub request: String,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// The owner's tasks, newest first, `limit` at most.
pub async fn list(
    pool: &PgPool,
    user_id: Uuid,
    limit: i64,
) -> Result<Vec<TaskSummaryRow>, AppError> {
    let rows = sqlx::query_as::<_, TaskSummaryRow>(
        "SELECT id, request, status, created_at, updated_at FROM assistant_tasks
         WHERE user_id = $1 ORDER BY created_at DESC, id LIMIT $2",
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn count_with_status(
    pool: &PgPool,
    user_id: Uuid,
    status: &str,
) -> Result<i64, AppError> {
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM assistant_tasks WHERE user_id = $1 AND status = $2",
    )
    .bind(user_id)
    .bind(status)
    .fetch_one(pool)
    .await?;
    Ok(n)
}

/// Move a task from one of `from` to `to`, setting what the transition
/// carries. `false` when the task was not in one of `from` (another
/// request moved it first): transitions never race.
#[allow(clippy::too_many_arguments)]
pub async fn transition(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
    from: &[&str],
    to: &str,
    pending: Option<&Value>,
    error_code: Option<&str>,
) -> Result<bool, AppError> {
    let from: Vec<String> = from.iter().map(|s| s.to_string()).collect();
    let res = sqlx::query(
        "UPDATE assistant_tasks
         SET status = $4, pending = $5, error_code = $6, updated_at = now()
         WHERE id = $1 AND user_id = $2 AND status = ANY($3)",
    )
    .bind(id)
    .bind(user_id)
    .bind(&from)
    .bind(to)
    .bind(pending)
    .bind(error_code)
    .execute(pool)
    .await?;
    Ok(res.rows_affected() > 0)
}

/// Save the conversation and the timeline of a running task.
pub async fn save_progress(
    pool: &PgPool,
    id: Uuid,
    plan: &Value,
    messages: &Value,
    steps: &Value,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE assistant_tasks SET plan = $2, messages = $3, steps = $4, updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(plan)
    .bind(messages)
    .bind(steps)
    .execute(pool)
    .await?;
    Ok(())
}

/// Take the pending question of a waiting task to answer it: only one
/// answer gets it (two tabs, Approve against Decline). The task stays
/// `waiting` with no pending until `answer_pending`; a process stopping
/// in between leaves it to `interrupt_running`.
pub async fn claim_pending(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
    call_id: &str,
) -> Result<Option<Value>, AppError> {
    let claimed: Option<Option<Value>> = sqlx::query_scalar(
        "UPDATE assistant_tasks t SET pending = NULL, updated_at = now()
         FROM (SELECT id, pending FROM assistant_tasks WHERE id = $1 AND user_id = $2 FOR UPDATE) old
         WHERE t.id = old.id AND t.status = 'waiting' AND old.pending->>'callId' = $3
         RETURNING old.pending",
    )
    .bind(id)
    .bind(user_id)
    .bind(call_id)
    .fetch_optional(pool)
    .await?;
    Ok(claimed.flatten())
}

/// The answer to a claimed pending: the conversation and timeline saved
/// and, while the task still waits, running again. A task stopped
/// meanwhile keeps its new conversation and stays stopped. `true` when
/// it runs again.
pub async fn answer_pending(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
    messages: &Value,
    steps: &Value,
) -> Result<bool, AppError> {
    let status: Option<String> = sqlx::query_scalar(
        "UPDATE assistant_tasks
         SET messages = $3, steps = $4, updated_at = now(),
             status = CASE WHEN status = 'waiting' THEN 'running' ELSE status END
         WHERE id = $1 AND user_id = $2 AND pending IS NULL AND status IN ('waiting', 'stopped')
         RETURNING status",
    )
    .bind(id)
    .bind(user_id)
    .bind(messages)
    .bind(steps)
    .fetch_optional(pool)
    .await?;
    Ok(status.as_deref() == Some("running"))
}

/// Take a task for undo: from any state but running, to `undone`, so no
/// Retry can start it while it is undone. `false` when it runs (or is
/// already undone).
pub async fn claim_for_undo(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<bool, AppError> {
    // A `running` agent task has no loop behind it, only calls that come
    // and go (the caller holds its run slot): it can be undone between
    // two calls. A running loop task cannot.
    let res = sqlx::query(
        "UPDATE assistant_tasks SET status = 'undone', pending = NULL, updated_at = now()
         WHERE id = $1 AND user_id = $2 AND status <> 'undone'
           AND (status <> 'running' OR driver = 'agent')",
    )
    .bind(id)
    .bind(user_id)
    .execute(pool)
    .await?;
    Ok(res.rows_affected() > 0)
}

/// True when an alive entry of `collection` has a value in `column`.
pub async fn column_in_use(
    pool: &PgPool,
    collection: Uuid,
    column: &str,
) -> Result<bool, AppError> {
    let used: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM blocks
                        WHERE parent_id = $1 AND alive AND type = 'page'
                          AND properties->'values' ? $2)",
    )
    .bind(collection)
    .bind(column)
    .fetch_one(pool)
    .await?;
    Ok(used)
}

/// Alive entries of `collection` (its views are not entries).
pub async fn alive_entries(pool: &PgPool, collection: Uuid) -> Result<i64, AppError> {
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM blocks WHERE parent_id = $1 AND alive AND type = 'page'",
    )
    .bind(collection)
    .fetch_one(pool)
    .await?;
    Ok(n)
}

pub async fn set_undo_report(pool: &PgPool, id: Uuid, report: &Value) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE assistant_tasks SET undo_report = $2, updated_at = now()
         WHERE id = $1 AND status = 'undone'",
    )
    .bind(id)
    .bind(report)
    .execute(pool)
    .await?;
    Ok(())
}

/// Every task a stopped process left running, or left waiting with its
/// answer claimed but not saved (`claim_pending`). An open agent task is
/// `running` without any loop in a process: a restart leaves it as it is. `owner`: only that
/// person's (tests); `None`: all of them (boot).
pub async fn interrupt_running(pool: &PgPool, owner: Option<Uuid>) -> Result<u64, AppError> {
    let res = sqlx::query(
        "UPDATE assistant_tasks SET status = 'interrupted', updated_at = now()
         WHERE ((status = 'running' AND driver = 'model') OR (status = 'waiting' AND pending IS NULL))
           AND ($1::uuid IS NULL OR user_id = $1)",
    )
    .bind(owner)
    .execute(pool)
    .await?;
    Ok(res.rows_affected())
}

/// Erase finished tasks of the owner: one (`Some(id)`) or all. Running
/// and waiting tasks are kept. Returns how many went.
pub async fn erase(
    pool: &PgPool,
    user_id: Uuid,
    id: Option<Uuid>,
    keep: &[&str],
) -> Result<u64, AppError> {
    let keep: Vec<String> = keep.iter().map(|s| s.to_string()).collect();
    let res = sqlx::query(
        "DELETE FROM assistant_tasks
         WHERE user_id = $1 AND ($2::uuid IS NULL OR id = $2) AND NOT (status = ANY($3))",
    )
    .bind(user_id)
    .bind(id)
    .bind(&keep)
    .execute(pool)
    .await?;
    Ok(res.rows_affected())
}

// ---------------------------------------------------------------- files

#[derive(Clone, sqlx::FromRow)]
pub struct FileRow {
    pub name: String,
    pub media_type: String,
    pub kind: String,
    pub data: Vec<u8>,
}

impl std::fmt::Debug for FileRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileRow")
            .field("name", &self.name)
            .field("kind", &self.kind)
            .field("bytes", &self.data.len())
            .finish()
    }
}

pub async fn insert_file(
    pool: &PgPool,
    task_id: Uuid,
    position: i32,
    file: &FileRow,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO assistant_task_files (task_id, position, name, media_type, kind, data)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(task_id)
    .bind(position)
    .bind(&file.name)
    .bind(&file.media_type)
    .bind(&file.kind)
    .bind(&file.data)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn files(pool: &PgPool, task_id: Uuid) -> Result<Vec<FileRow>, AppError> {
    let rows = sqlx::query_as::<_, FileRow>(
        "SELECT name, media_type, kind, data FROM assistant_task_files
         WHERE task_id = $1 ORDER BY position",
    )
    .bind(task_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Names and kinds only (the screen's list of attachments).
pub async fn file_names(pool: &PgPool, task_id: Uuid) -> Result<Vec<(String, String)>, AppError> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT name, kind FROM assistant_task_files WHERE task_id = $1 ORDER BY position",
    )
    .bind(task_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

// ---------------------------------------------------------------- changes

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ChangeRow {
    pub op_key: String,
    pub block_id: Uuid,
    pub kind: String,
    pub before: Option<Value>,
    pub after: Option<Value>,
    pub created_at: DateTime<Utc>,
    /// intelligence/show-agent-activity — undone on its own, from the
    /// Activity panel; "Undo everything" skips it.
    pub undone_at: Option<DateTime<Utc>>,
}

/// Record a write before it happens. An existing row (a replay) is kept
/// as it is and returned.
pub async fn record_change(
    pool: &PgPool,
    task_id: Uuid,
    op_key: &str,
    block_id: Uuid,
    kind: &str,
    before: Option<&Value>,
    after: Option<&Value>,
) -> Result<ChangeRow, AppError> {
    sqlx::query(
        "INSERT INTO assistant_task_changes (task_id, op_key, block_id, kind, before, after)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (task_id, op_key) DO NOTHING",
    )
    .bind(task_id)
    .bind(op_key)
    .bind(block_id)
    .bind(kind)
    .bind(before)
    .bind(after)
    .execute(pool)
    .await?;
    let row = sqlx::query_as::<_, ChangeRow>(
        "SELECT op_key, block_id, kind, before, after, created_at, undone_at
         FROM assistant_task_changes WHERE task_id = $1 AND op_key = $2",
    )
    .bind(task_id)
    .bind(op_key)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// The task's writes, newest first (the order undo walks them).
pub async fn changes(pool: &PgPool, task_id: Uuid) -> Result<Vec<ChangeRow>, AppError> {
    let rows = sqlx::query_as::<_, ChangeRow>(
        "SELECT op_key, block_id, kind, before, after, created_at, undone_at
         FROM assistant_task_changes WHERE task_id = $1 ORDER BY seq DESC",
    )
    .bind(task_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// intelligence/show-agent-activity — one change of the task, by its key.
pub async fn change(
    pool: &PgPool,
    task_id: Uuid,
    op_key: &str,
) -> Result<Option<ChangeRow>, AppError> {
    let row = sqlx::query_as::<_, ChangeRow>(
        "SELECT op_key, block_id, kind, before, after, created_at, undone_at
         FROM assistant_task_changes WHERE task_id = $1 AND op_key = $2",
    )
    .bind(task_id)
    .bind(op_key)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

/// Mark a change undone, once. `false` when it already was.
pub async fn mark_undone(pool: &PgPool, task_id: Uuid, op_key: &str) -> Result<bool, AppError> {
    let done = sqlx::query(
        "UPDATE assistant_task_changes SET undone_at = now()
         WHERE task_id = $1 AND op_key = $2 AND undone_at IS NULL",
    )
    .bind(task_id)
    .bind(op_key)
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Blocks this task created (its own work, which it may change freely).
pub async fn created_ids(pool: &PgPool, task_id: Uuid) -> Result<Vec<Uuid>, AppError> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT block_id FROM assistant_task_changes
         WHERE task_id = $1 AND kind LIKE 'created_%'",
    )
    .bind(task_id)
    .fetch_all(pool)
    .await?;
    Ok(ids)
}

/// intelligence/let-agents-continue-their-work — implicit tasks. Closes
/// (`done`) the agent's running tasks idle for `idle_minutes`, then
/// returns its most recent running one, if any.
/// intelligence/let-agents-continue-their-work — close the agent tasks
/// left `running` with no call for `idle_minutes`: of one person, or of
/// everyone (`None`, the periodic sweep). An agent never says its
/// conversation ended, so without this its last task would stay open
/// for good. Returns how many were closed.
pub async fn close_idle_agent_tasks(
    pool: &PgPool,
    user_id: Option<Uuid>,
    idle_minutes: i32,
) -> Result<u64, AppError> {
    let res = sqlx::query(
        "UPDATE assistant_tasks SET status = 'done', updated_at = now()
         WHERE driver = 'agent' AND status = 'running'
           AND ($1::uuid IS NULL OR user_id = $1)
           AND updated_at < now() - make_interval(mins => $2)",
    )
    .bind(user_id)
    .bind(idle_minutes)
    .execute(pool)
    .await?;
    Ok(res.rows_affected())
}

pub async fn current_agent_task(
    pool: &PgPool,
    user_id: Uuid,
    model_id: &str,
    idle_minutes: i32,
) -> Result<Option<Uuid>, AppError> {
    sqlx::query(
        "UPDATE assistant_tasks SET status = 'done', updated_at = now()
         WHERE user_id = $1 AND driver = 'agent' AND status = 'running'
           AND model->>'modelId' = $2
           AND updated_at < now() - make_interval(mins => $3)",
    )
    .bind(user_id)
    .bind(model_id)
    .bind(idle_minutes)
    .execute(pool)
    .await?;
    let id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM assistant_tasks
         WHERE user_id = $1 AND driver = 'agent' AND status = 'running'
           AND model->>'modelId' = $2
         ORDER BY updated_at DESC LIMIT 1",
    )
    .bind(user_id)
    .bind(model_id)
    .fetch_optional(pool)
    .await?;
    Ok(id)
}

/// intelligence/let-agents-continue-their-work — of `ids`, the blocks an
/// agent of `user_id` created in any of their agent tasks and that were
/// not touched since an agent last wrote them: what the person's agents
/// may go on changing freely, from any conversation or device. Only for
/// an agent task (`current`): Devotion's own assistant keeps its rule.
/// Agent changes are recorded just before they are written, hence the
/// few seconds of slack; anything later is the person's (or someone
/// else's) hand, and the block is "existing" again.
pub async fn agent_owned(
    pool: &PgPool,
    user_id: Uuid,
    current: Uuid,
    ids: &[Uuid],
) -> Result<Vec<Uuid>, AppError> {
    let owned: Vec<Uuid> = sqlx::query_scalar(
        "SELECT c.block_id
         FROM assistant_task_changes c
         JOIN assistant_tasks t ON t.id = c.task_id
         JOIN blocks b ON b.id = c.block_id
         WHERE t.user_id = $1 AND t.driver = 'agent' AND c.block_id = ANY($3) AND b.alive
           AND EXISTS (SELECT 1 FROM assistant_tasks cur
                       WHERE cur.id = $2 AND cur.user_id = $1 AND cur.driver = 'agent')
         GROUP BY c.block_id, b.updated_at
         HAVING bool_or(c.kind LIKE 'created_%')
            AND b.updated_at <= max(c.created_at) + interval '10 seconds'",
    )
    .bind(user_id)
    .bind(current)
    .bind(ids)
    .fetch_all(pool)
    .await?;
    Ok(owned)
}

/// Who changed `block_id`'s title, body or values after `since`, other
/// than `except` (page history authors), with a name to show.
pub async fn edited_since_by_others(
    pool: &PgPool,
    block_id: Uuid,
    since: DateTime<Utc>,
    except: Uuid,
) -> Result<Vec<String>, AppError> {
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT COALESCE(NULLIF(u.name, ''), u.email)
         FROM block_revisions r
         CROSS JOIN LATERAL unnest(r.authors) AS a(id)
         JOIN users u ON u.id = a.id
         WHERE r.block_id = $1 AND r.updated_at > $2 AND a.id <> $3
         ORDER BY 1",
    )
    .bind(block_id)
    .bind(since)
    .bind(except)
    .fetch_all(pool)
    .await?;
    Ok(names)
}
