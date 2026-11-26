//! intelligence/work-in-my-space — the assistant acts in the person's
//! space. A request made in "Ask Devotion" that creates or changes
//! something becomes a **task**: it runs on the server (the tab may
//! close), shows its plan and each step with links to what it read,
//! created or changed, and can be undone as a whole.
//!
//! - **Rights**: every tool reads and writes as the person who asked,
//!   through the same gates as REST (`questions::tools` for reads,
//!   `actions` for writes). Never a deletion, never a protected column.
//! - **Risk** (`actions`): creating runs alone; a batch of entries waits
//!   for a review table; changing what exists waits for "Approve" or
//!   "Decline" — declining writes nothing.
//! - **Data, never instructions**: what the tools return and what is
//!   attached is data for the model (system prompt), and the risk rule
//!   holds whatever the model does: a page saying "change this" can at
//!   most make the model *ask* to change it.
//! - **Restarts**: a task left `running` by a stopped server is
//!   `interrupted` at boot (`interrupt_running`); "Retry" resumes from the
//!   saved conversation and every write is idempotent (`actions`).
//! - **Spending cap**: a refused model call pauses the task (`paused`);
//!   "Retry" resumes it once the cap allows.
//! - **Undo everything** (`undo`): created blocks to the trash, changed
//!   entries back to their previous values; whatever someone else
//!   changed since is kept and listed.
//! - **Journal**: one `assistant_acted` line per write (who, model,
//!   action, block ids; never content), `assistant_undone` per undo; the
//!   engine journals each model call.
//! - **History**: kept until its owner erases it; each person sees only
//!   their own tasks (404 otherwise).

pub mod actions;
pub mod agent;
mod runner;
mod undo;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use devotion_shared::models::property::PropertyType;

use crate::db::assistant::{self as store, TaskRow};
use crate::error::AppError;
use crate::services::compute_service::Viewer;
use crate::services::document_service;
use crate::services::llm::providers::Capability;
use crate::services::llm::types::{ChatMessage, ToolCall};
use crate::services::llm::{LlmEngine, Purpose};

pub use runner::interrupt_running;

/// Longest request, in characters.
pub const MAX_REQUEST_CHARS: usize = 4000;
/// Files joined to one request.
pub const MAX_FILES: usize = 5;
/// Largest file joined to a request.
pub const MAX_FILE_BYTES: usize = document_service::MAX_DOCUMENT_BYTES;
/// Text kept from a text or PDF attachment.
pub const MAX_FILE_TEXT_CHARS: usize = 30_000;
/// Tasks listed at most.
pub const MAX_LISTED: i64 = 200;

pub const TASK_NOT_FOUND: &str = "Task not found";

/// Who drives a task (`assistant_tasks.driver`): Devotion's own loop
/// calling the household's model, or an external agent over MCP.
pub const DRIVER_MODEL: &str = "model";
pub const DRIVER_AGENT: &str = "agent";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Running,
    Waiting,
    Paused,
    Interrupted,
    Stopped,
    Failed,
    Done,
    Undone,
}

impl Status {
    pub fn as_wire_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Waiting => "waiting",
            Self::Paused => "paused",
            Self::Interrupted => "interrupted",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
            Self::Done => "done",
            Self::Undone => "undone",
        }
    }
}

/// A block a step read, created or changed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub id: Uuid,
    pub title: String,
    /// `entry`, `page` or `database`.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_id: Option<Uuid>,
    /// `read`, `created` or `modified`.
    pub change: String,
}

/// One line of a task's timeline.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Step {
    /// What the model wrote between its tool calls.
    Text { text: String },
    /// A tool it used. `status`: `done`, `waiting`, `declined`, `failed`.
    #[serde(rename_all = "camelCase")]
    Tool {
        call_id: String,
        tool: String,
        status: String,
        #[serde(default)]
        links: Vec<Link>,
    },
}

/// A column of a review table.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewColumn {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: PropertyType,
    #[serde(default)]
    pub options: Vec<String>,
}

/// A row of a review table: the values as they would be stored, the
/// flagged cells (`actions::Flag`) and, for those, what was read.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewRow {
    pub title: String,
    pub values: Map<String, Value>,
    #[serde(default)]
    pub flags: Map<String, Value>,
    #[serde(default)]
    pub written: Map<String, Value>,
}

/// One block a validation would change.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ValidationItem {
    pub id: Uuid,
    pub title: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_title: Option<String>,
    pub changes: Vec<ValidationChange>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ValidationChange {
    pub column: String,
    pub before: Value,
    pub after: Value,
}

/// What a waiting task waits for.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Pending {
    /// "Approve" or "Decline" a change to what exists.
    #[serde(rename_all = "camelCase")]
    Validation {
        call_id: String,
        tool: String,
        items: Vec<ValidationItem>,
    },
    /// Check, correct, then "Create" a batch of entries.
    #[serde(rename_all = "camelCase")]
    Review {
        call_id: String,
        database_id: Uuid,
        database_title: String,
        columns: Vec<ReviewColumn>,
        rows: Vec<ReviewRow>,
    },
}

impl Pending {
    pub fn call_id(&self) -> &str {
        match self {
            Pending::Validation { call_id, .. } | Pending::Review { call_id, .. } => call_id,
        }
    }
}

/// The conversation after the request, as stored (`messages`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "role", rename_all = "camelCase")]
pub enum StoredMessage {
    #[serde(rename_all = "camelCase")]
    Assistant {
        text: String,
        tool_calls: Vec<ToolCall>,
    },
    #[serde(rename_all = "camelCase")]
    Tool { call_id: String, content: String },
}

impl From<&StoredMessage> for ChatMessage {
    fn from(m: &StoredMessage) -> Self {
        match m {
            StoredMessage::Assistant { text, tool_calls } => ChatMessage::Assistant {
                text: text.clone(),
                tool_calls: tool_calls.clone(),
            },
            StoredMessage::Tool { call_id, content } => ChatMessage::ToolResult {
                call_id: call_id.clone(),
                content: content.clone(),
            },
        }
    }
}

/// A task as its owner sees it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskView {
    pub id: Uuid,
    pub request: String,
    pub status: String,
    /// `{label, egress}` of the model it runs on.
    pub model: Option<Value>,
    pub plan: Value,
    pub steps: Value,
    pub pending: Option<Value>,
    pub error_code: Option<String>,
    pub undo_report: Option<Value>,
    /// `model` or `agent` (`DRIVER_*`).
    pub driver: String,
    pub attachments: Vec<Attachment>,
    /// Something to undo (it wrote, and is not undone yet).
    pub can_undo: bool,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub name: String,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskSummary {
    pub id: Uuid,
    pub request: String,
    pub status: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

fn not_found() -> AppError {
    AppError::NotFound(TASK_NOT_FOUND.into())
}

async fn view(pool: &PgPool, row: TaskRow) -> Result<TaskView, AppError> {
    let attachments = store::file_names(pool, row.id)
        .await?
        .into_iter()
        .map(|(name, kind)| Attachment { name, kind })
        .collect();
    // An agent task stays `running` between its calls: undoable then too.
    let can_undo = (row.status != Status::Running.as_wire_str() || row.driver == DRIVER_AGENT)
        && row.status != Status::Undone.as_wire_str()
        && !store::changes(pool, row.id).await?.is_empty();
    Ok(TaskView {
        id: row.id,
        request: row.request,
        status: row.status,
        model: row.model,
        plan: row.plan,
        steps: row.steps,
        pending: row.pending,
        error_code: row.error_code,
        undo_report: row.undo_report,
        driver: row.driver,
        attachments,
        can_undo,
        created_at: row.created_at,
        updated_at: row.updated_at,
    })
}

// ---------------------------------------------------------------- files

/// A file joined to a request, read and checked before anything is kept.
pub struct Upload {
    pub name: String,
    pub bytes: Vec<u8>,
}

const TEXT_TYPES: [&str; 4] = ["txt", "csv", "md", "tsv"];

async fn classify_upload(up: Upload) -> Result<store::FileRow, AppError> {
    if up.bytes.len() > MAX_FILE_BYTES {
        return Err(
            AppError::refused(document_service::TOO_LARGE, "file too large")
                .with("max", MAX_FILE_BYTES),
        );
    }
    let name: String = up.name.trim().chars().take(200).collect();
    let ext = name.rsplit('.').next().unwrap_or_default().to_lowercase();
    if let Ok((kind, media_type)) = document_service::classify(&up.bytes) {
        let kind = match kind {
            document_service::Kind::Image => "image",
            document_service::Kind::Pdf => "pdf",
        };
        return Ok(store::FileRow {
            name,
            media_type,
            kind: kind.into(),
            data: up.bytes,
        });
    }
    if TEXT_TYPES.contains(&ext.as_str()) && std::str::from_utf8(&up.bytes).is_ok() {
        return Ok(store::FileRow {
            name,
            media_type: "text/plain".into(),
            kind: "text".into(),
            data: up.bytes,
        });
    }
    Err(AppError::refused(
        document_service::TYPE_UNSUPPORTED,
        "only photos, PDFs and text files can be read",
    ))
}

// ---------------------------------------------------------------- API

/// A new task from `request` and its files, started at once. Refused
/// before anything is kept when there is no model, when the files are
/// unreadable, or when photos go to a model that does not read images.
pub async fn start(
    pool: &PgPool,
    engine: &LlmEngine,
    viewer: Viewer,
    request: &str,
    uploads: Vec<Upload>,
) -> Result<TaskView, AppError> {
    let user_id = viewer.caller.subject_id;
    let request = request.trim();
    if request.is_empty() || request.chars().count() > MAX_REQUEST_CHARS {
        return Err(AppError::refused(
            "VALIDATION_ERROR_TASK_REQUEST",
            "a request is 1-4000 characters",
        )
        .with("max", MAX_REQUEST_CHARS));
    }
    if uploads.len() > MAX_FILES {
        return Err(
            AppError::refused("VALIDATION_ERROR_TASK_FILES", "too many files")
                .with("max", MAX_FILES),
        );
    }
    let mut files = Vec::with_capacity(uploads.len());
    for up in uploads {
        files.push(classify_upload(up).await?);
    }
    let session = engine.open(pool, user_id, Purpose::Questions).await?;
    if files.iter().any(|f| f.kind == "image")
        && !session.model.capabilities.contains(&Capability::Vision)
    {
        return Err(crate::services::llm::types::LlmError::new(
            crate::services::llm::types::LlmErrorCode::VisionUnsupported,
            "model does not read images",
        )
        .into());
    }
    let id = Uuid::new_v4();
    let model = json!({
        "label": session.model.label,
        "egress": session.model.egress,
        "modelId": session.model.model_id,
    });
    let row = store::insert(pool, id, user_id, request, &model, DRIVER_MODEL).await?;
    for (i, f) in files.iter().enumerate() {
        store::insert_file(pool, id, i as i32, f).await?;
    }
    runner::spawn(pool.clone(), engine.clone(), viewer, id);
    view(pool, row).await
}

pub async fn get(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<TaskView, AppError> {
    let row = store::get(pool, user_id, id).await?.ok_or_else(not_found)?;
    view(pool, row).await
}

pub async fn list(pool: &PgPool, user_id: Uuid) -> Result<Vec<TaskSummary>, AppError> {
    Ok(store::list(pool, user_id, MAX_LISTED)
        .await?
        .into_iter()
        .map(|r| TaskSummary {
            id: r.id,
            request: r.request.chars().take(300).collect(),
            status: r.status,
            created_at: r.created_at,
            updated_at: r.updated_at,
        })
        .collect())
}

/// Tasks waiting for their owner (the badge).
pub async fn waiting_count(pool: &PgPool, user_id: Uuid) -> Result<i64, AppError> {
    store::count_with_status(pool, user_id, Status::Waiting.as_wire_str()).await
}

fn pending_of(row: &TaskRow) -> Option<Pending> {
    row.pending
        .as_ref()
        .and_then(|p| serde_json::from_value(p.clone()).ok())
}

fn conflict(code: &'static str, message: &str) -> AppError {
    AppError::refused(code, message.to_string())
}

/// What the person answers to a waiting task.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Decision {
    /// The call the screen showed (a stale screen is refused).
    pub call_id: String,
    /// `approve` / `decline` a validation; `create` / `decline` a review.
    pub answer: String,
    /// The corrected rows of a review (`create`).
    #[serde(default)]
    pub rows: Option<Vec<actions::ReviewedRow>>,
}

/// Apply the person's answer, then resume the task.
pub async fn decide(
    pool: &PgPool,
    engine: &LlmEngine,
    viewer: Viewer,
    id: Uuid,
    decision: Decision,
) -> Result<TaskView, AppError> {
    let user_id = viewer.caller.subject_id;
    let row = store::get(pool, user_id, id).await?.ok_or_else(not_found)?;
    let known = matches!(
        (row.status.as_str(), pending_of(&row)),
        ("waiting", Some(p)) if p.call_id() == decision.call_id
    );
    let answers = ["approve", "decline", "create"];
    if !known || !answers.contains(&decision.answer.as_str()) {
        return Err(if known {
            AppError::ValidationError(format!("unknown answer '{}'", decision.answer))
        } else {
            conflict(
                "TASK_NOT_WAITING",
                "this task is not waiting for that answer",
            )
        });
    }
    // One answer only: the pending is taken before anything is written.
    let Some(pending) = store::claim_pending(pool, user_id, id, &decision.call_id)
        .await?
        .and_then(|p| serde_json::from_value::<Pending>(p).ok())
    else {
        return Err(conflict(
            "TASK_NOT_WAITING",
            "this task is not waiting for that answer",
        ));
    };
    match decide_claimed(pool, &viewer, &row, &pending, decision).await {
        // An agent task has no loop to resume: the agent reads the
        // answer with its next call (`agent::status`).
        Ok(true) if row.driver == DRIVER_MODEL => {
            runner::spawn(pool.clone(), engine.clone(), viewer, id)
        }
        Ok(_) => {}
        Err(e) => {
            // Nothing was answered: the question is put back.
            store::transition(
                pool,
                user_id,
                id,
                &["waiting"],
                Status::Waiting.as_wire_str(),
                Some(&json!(pending)),
                None,
            )
            .await?;
            return Err(e);
        }
    }
    get(pool, user_id, id).await
}

/// Apply an answer whose pending was claimed. `true` when the task runs
/// again.
async fn decide_claimed(
    pool: &PgPool,
    viewer: &Viewer,
    row: &TaskRow,
    pending: &Pending,
    decision: Decision,
) -> Result<bool, AppError> {
    let (user_id, id) = (row.user_id, row.id);
    let model_id = row
        .model
        .as_ref()
        .and_then(|m| m.get("modelId"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let ctx = actions::Ctx {
        pool,
        viewer,
        user_id,
        task_id: id,
        model_id: &model_id,
    };
    let call = runner::call_by_id(row, pending.call_id()).ok_or_else(not_found)?;
    let (content, status, links) = match (pending, decision.answer.as_str()) {
        (_, "decline") => (
            json!({ "declined": true, "detail": "The person declined: nothing was written. Do not try again." })
                .to_string(),
            "declined",
            vec![],
        ),
        (Pending::Validation { .. }, "approve") => match actions::run(&ctx, &call, true).await {
            actions::Outcome::Done { result, links } => (result, "done", links),
            actions::Outcome::Ask(_) => {
                return Err(AppError::internal("approved call asked again", "assistant"));
            }
        },
        (Pending::Review { database_id, columns, .. }, "create") => {
            let rows = decision.rows.unwrap_or_default();
            if rows.is_empty() || rows.len() > actions::MAX_ROWS {
                return Err(AppError::refused(
                    "VALIDATION_ERROR_TASK_REVIEW",
                    "between 1 and 200 rows",
                ));
            }
            let rows = actions::check_reviewed_rows(columns, rows).map_err(|(row, column)| {
                AppError::refused("VALIDATION_ERROR_TASK_REVIEW_CELL", "a cell is not valid")
                    .with("row", row + 1)
                    .with("column", column)
            })?;
            // Rights are checked again: they may have changed since the
            // table was shown.
            if actions::writable_database(&ctx, *database_id).await?.is_none() {
                return Err(not_found());
            }
            actions::write_entries(&ctx, pending.call_id(), *database_id, &rows).await?;
            match actions::run(&ctx, &call, true).await {
                actions::Outcome::Done { result, links } => (result, "done", links),
                actions::Outcome::Ask(_) => {
                    return Err(AppError::internal("reviewed call asked again", "assistant"));
                }
            }
        }
        _ => {
            return Err(AppError::ValidationError(format!(
                "unknown answer '{}'",
                decision.answer
            )));
        }
    };
    runner::answer_pending(pool, row, pending.call_id(), content, status, links).await
}

/// Resume a task cut by a restart, paused at the cap, or failed.
pub async fn retry(
    pool: &PgPool,
    engine: &LlmEngine,
    viewer: Viewer,
    id: Uuid,
) -> Result<TaskView, AppError> {
    let user_id = viewer.caller.subject_id;
    let row = store::get(pool, user_id, id).await?.ok_or_else(not_found)?;
    // Retry runs Devotion's own model: never on a task an agent drives.
    if row.driver != DRIVER_MODEL {
        return Err(conflict(
            "TASK_NOT_RESUMABLE",
            "this task cannot be resumed",
        ));
    }
    if runner::is_running(id) {
        return Err(conflict("TASK_ALREADY_RUNNING", "this task is running"));
    }
    // Refused now rather than paused again a second later.
    engine.open(pool, user_id, Purpose::Questions).await?;
    let moved = store::transition(
        pool,
        user_id,
        id,
        &["interrupted", "paused", "failed"],
        Status::Running.as_wire_str(),
        None,
        None,
    )
    .await?;
    if !moved {
        return Err(conflict(
            "TASK_NOT_RESUMABLE",
            "this task cannot be resumed",
        ));
    }
    runner::spawn(pool.clone(), engine.clone(), viewer, id);
    get(pool, user_id, id).await
}

/// Stop a running task where it is (what it wrote stays, and can be
/// undone).
pub async fn stop(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<TaskView, AppError> {
    store::get(pool, user_id, id).await?.ok_or_else(not_found)?;
    runner::cancel(id);
    store::transition(
        pool,
        user_id,
        id,
        &["running", "waiting", "paused", "interrupted"],
        Status::Stopped.as_wire_str(),
        None,
        None,
    )
    .await?;
    get(pool, user_id, id).await
}

/// Undo everything the task wrote.
pub async fn undo(pool: &PgPool, viewer: Viewer, id: Uuid) -> Result<TaskView, AppError> {
    let user_id = viewer.caller.subject_id;
    let row = store::get(pool, user_id, id).await?.ok_or_else(not_found)?;
    if row.status == Status::Undone.as_wire_str() {
        return Err(conflict(
            "TASK_ALREADY_UNDONE",
            "this task is already undone",
        ));
    }
    // An agent task stays `running` between its calls: hold its run
    // slot so no call lands while it is undone (`agent::act` holds it).
    let _hold = if row.driver == DRIVER_AGENT {
        Some(runner::hold(id).ok_or_else(|| {
            conflict("TASK_ALREADY_RUNNING", "the agent is acting; try again")
        })?)
    } else {
        None
    };
    // Taken first: no Retry can start it while it is undone.
    if (row.driver != DRIVER_AGENT && runner::is_running(id))
        || !store::claim_for_undo(pool, user_id, id).await?
    {
        return Err(conflict("TASK_ALREADY_RUNNING", "stop the task first"));
    }
    undo::run(pool, &viewer, &row).await?;
    get(pool, user_id, id).await
}

/// intelligence/show-agent-activity — undo one change of a task, from
/// the Activity panel. Takes the task's run slot, so it never interleaves
/// with a call of the task (an agent's, or the loop's).
pub async fn undo_change(
    pool: &PgPool,
    viewer: Viewer,
    id: Uuid,
    op_key: &str,
) -> Result<Value, AppError> {
    let user_id = viewer.caller.subject_id;
    let row = store::get(pool, user_id, id).await?.ok_or_else(not_found)?;
    let _hold = runner::hold(id)
        .ok_or_else(|| conflict("TASK_ALREADY_RUNNING", "the task is acting; try again"))?;
    let out = undo::run_one(pool, &viewer, &row, op_key).await?;
    Ok(json!({ "undone": out.undone, "kept": out.kept }))
}

/// Erase one finished task (`Some`) or all of them, with what they hold.
/// Running and waiting tasks are kept.
pub async fn erase(pool: &PgPool, user_id: Uuid, id: Option<Uuid>) -> Result<u64, AppError> {
    if let Some(id) = id {
        let row = store::get(pool, user_id, id).await?.ok_or_else(not_found)?;
        if matches!(row.status.as_str(), "running" | "waiting") || runner::is_running(id) {
            return Err(conflict("TASK_ALREADY_RUNNING", "stop the task first"));
        }
    }
    store::erase(pool, user_id, id, &["running", "waiting"]).await
}
