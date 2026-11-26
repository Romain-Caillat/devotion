//! intelligence/open-to-external-agents — tasks driven by an external
//! agent over MCP instead of Devotion's own loop.
//!
//! The agent is the model: it opens a task with the person's request,
//! then sends each write as a call. Everything that makes a task safe is
//! shared with the loop, unchanged:
//! - every write goes through `actions::run`, so the **risk rule** holds:
//!   creating runs alone, a batch waits for the review table, changing
//!   what exists waits for "Approve" — in Devotion's Tasks screen, where
//!   only the person can answer;
//! - every write is recorded before it is made (`actions`), so "Undo
//!   everything" and the journal cover the agent's work;
//! - the task is its owner's (404 otherwise), and only a task an agent
//!   opened can be driven by one: an agent never acts inside a task of
//!   the household's model.
//!
//! What differs: no loop runs on the server. A call holds the task's run
//! slot only while it executes (`runner::hold`), so two calls of one task
//! never interleave and undo or erase wait for it. Between calls an open
//! task stays `running` (the agent is working); a restart leaves it so,
//! and "Retry" never applies (`assistant::retry`). An answer the person
//! gives puts it back to `running`, and the agent reads that answer with
//! `status`.

use serde::Serialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use super::actions::{self, Outcome};
use super::runner::{self, parse, set_step, status_of, tool_step};
use super::{
    DRIVER_AGENT, MAX_REQUEST_CHARS, Pending, Status, Step, StoredMessage, TaskView, conflict,
    not_found,
};
use crate::db::assistant::{self as store, TaskRow};
use crate::error::AppError;
use crate::services::agent_token_service::AgentAuth;
use crate::services::compute_service::Viewer;
use crate::services::llm::types::ToolCall;

/// Longest closing summary kept on the timeline, in characters.
pub const MAX_SUMMARY_CHARS: usize = 2000;
/// Calls `status` reports, newest last.
pub const MAX_REPORTED_CALLS: usize = 20;

/// What one agent call came to.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallOutcome {
    pub task_id: Uuid,
    pub call_id: String,
    /// `done`, `failed`, or `waiting` (for the person, in Devotion).
    pub status: String,
    /// The tool's result; for `waiting`, what the person is asked.
    pub result: Value,
    /// intelligence/guide-agents-to-devotion — what the call created or
    /// changed, so the agent can hand the person a link.
    pub links: Vec<super::Link>,
}

/// Open a task for `agent`, from the person's request as the agent
/// relays it, with an optional plan shown on the timeline.
pub async fn open(
    pool: &PgPool,
    viewer: &Viewer,
    agent: &AgentAuth,
    request: &str,
    plan: &[String],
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
    let plan: Vec<String> = plan
        .iter()
        .map(|s| s.trim().chars().take(300).collect::<String>())
        .filter(|s| !s.is_empty())
        .take(actions::MAX_PLAN_STEPS)
        .collect();
    let id = Uuid::new_v4();
    let model = json!({
        "label": agent.name,
        "egress": DRIVER_AGENT,
        "modelId": format!("agent:{}", agent.token_id),
    });
    store::insert(pool, id, user_id, request, &model, DRIVER_AGENT).await?;
    if !plan.is_empty() {
        store::save_progress(pool, id, &json!(plan), &json!([]), &json!([])).await?;
    }
    super::get(pool, user_id, id).await
}

/// A task left without a call this long is closed on its own.
pub const IDLE_MINUTES: i32 = 30;

/// Close `user_id`'s idle agent tasks now (`None`: everyone's), so what
/// the person sees is not an agent "working" long after it left.
pub async fn close_idle(pool: &PgPool, user_id: Option<Uuid>) -> Result<u64, AppError> {
    store::close_idle_agent_tasks(pool, user_id, IDLE_MINUTES).await
}

/// Sweep idle agent tasks shortly after boot, then every five minutes.
pub fn spawn_close_idle(pool: PgPool) {
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        loop {
            match close_idle(&pool, None).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(closed = n, "closed idle agent tasks"),
                Err(e) => tracing::warn!(error = ?e, "closing idle agent tasks failed"),
            }
            tokio::time::sleep(std::time::Duration::from_secs(300)).await;
        }
    });
}

/// intelligence/let-agents-continue-their-work — the task a write goes
/// into when the agent names none: its running one, or a new one. Idle
/// ones are closed first, so a conversation that simply ended leaves a
/// finished task, not an open one.
pub async fn current(pool: &PgPool, viewer: &Viewer, agent: &AgentAuth) -> Result<Uuid, AppError> {
    let model_id = format!("agent:{}", agent.token_id);
    if let Some(id) =
        store::current_agent_task(pool, viewer.caller.subject_id, &model_id, IDLE_MINUTES).await?
    {
        return Ok(id);
    }
    let request = format!("Travail de {}", agent.name);
    Ok(open(pool, viewer, agent, &request, &[]).await?.id)
}

/// An agent task its owner can still act in. An interrupted one (a
/// restart while an answer was being saved) is taken back to `running`.
async fn open_task(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<TaskRow, AppError> {
    let row = agent_task(pool, user_id, id).await?;
    match row.status.as_str() {
        "running" => Ok(row),
        "interrupted" => {
            store::transition(
                pool,
                user_id,
                id,
                &["interrupted"],
                Status::Running.as_wire_str(),
                None,
                None,
            )
            .await?;
            agent_task(pool, user_id, id).await
        }
        "waiting" => Err(conflict(
            "TASK_WAITING",
            "this task waits for the person's answer",
        )),
        _ => Err(conflict("TASK_CLOSED", "this task is closed")),
    }
}

/// A task of `user_id` that an agent drives; anything else is missing.
async fn agent_task(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<TaskRow, AppError> {
    match store::get(pool, user_id, id).await? {
        Some(row) if row.driver == DRIVER_AGENT => Ok(row),
        _ => Err(not_found()),
    }
}

fn busy() -> AppError {
    conflict(
        "TASK_ALREADY_RUNNING",
        "another call of this task is running",
    )
}

/// Run one write call (`actions::is_write_tool`, plan excluded) in task
/// `id`, as the loop would: saved as an assistant turn, run through the
/// risk rule, its result and step saved; a call that needs the person
/// leaves the task `waiting`.
pub async fn act(
    pool: &PgPool,
    viewer: &Viewer,
    id: Uuid,
    tool: &str,
    arguments: Value,
) -> Result<CallOutcome, AppError> {
    if !actions::is_write_tool(tool) || tool == actions::SHARE_PLAN {
        return Err(AppError::ValidationError(format!("unknown tool '{tool}'")));
    }
    let user_id = viewer.caller.subject_id;
    let _hold = runner::hold(id).ok_or_else(busy)?;
    let row = open_task(pool, user_id, id).await?;
    let plan: Value = row.plan.clone();
    let mut messages: Vec<StoredMessage> = parse(&row.messages);
    let mut steps: Vec<Step> = parse(&row.steps);
    // The call's key is the server's (`runner::call_key` for the loop):
    // it keys the change log and the risk rule.
    let turn = messages
        .iter()
        .filter(|m| matches!(m, StoredMessage::Assistant { .. }))
        .count();
    let call = ToolCall {
        id: format!("a{turn}"),
        name: tool.to_string(),
        arguments,
    };
    messages.push(StoredMessage::Assistant {
        text: String::new(),
        tool_calls: vec![call.clone()],
    });
    store::save_progress(pool, id, &plan, &json!(messages), &json!(steps)).await?;

    let model_id = row
        .model
        .as_ref()
        .and_then(|m| m.get("modelId"))
        .and_then(Value::as_str)
        .unwrap_or(DRIVER_AGENT)
        .to_string();
    let ctx = actions::Ctx {
        pool,
        viewer,
        user_id,
        task_id: id,
        model_id: &model_id,
    };
    match actions::run(&ctx, &call, false).await {
        Outcome::Done { result, links } => {
            let status = status_of(&result);
            set_step(&mut steps, tool_step(&call, status, links.clone()));
            messages.push(StoredMessage::Tool {
                call_id: call.id.clone(),
                content: result.clone(),
            });
            store::save_progress(pool, id, &plan, &json!(messages), &json!(steps)).await?;
            Ok(CallOutcome {
                task_id: id,
                call_id: call.id,
                status: status.to_string(),
                result: serde_json::from_str(&result).unwrap_or(Value::String(result)),
                links,
            })
        }
        Outcome::Ask(pending) => {
            set_step(&mut steps, tool_step(&call, "waiting", vec![]));
            store::save_progress(pool, id, &plan, &json!(messages), &json!(steps)).await?;
            store::transition(
                pool,
                user_id,
                id,
                &["running"],
                Status::Waiting.as_wire_str(),
                Some(&json!(pending)),
                None,
            )
            .await?;
            Ok(CallOutcome {
                task_id: id,
                call_id: call.id,
                status: "waiting".into(),
                result: waiting_for(&pending),
                links: vec![],
            })
        }
    }
}

/// What the agent is told while the person decides.
fn waiting_for(pending: &Pending) -> Value {
    let asked = match pending {
        Pending::Validation { .. } => "approve or decline this change",
        Pending::Review { .. } => "check, correct and create these entries, or decline them",
    };
    json!({
        "waiting": true,
        "detail": format!(
            "Nothing is written yet: the person must {asked} in Devotion's Tasks screen. \
             Read the outcome later with task_status; do not send the call again."
        ),
    })
}

/// The task as the agent follows it: its status, what it waits for, and
/// the outcome of its last calls (results as the tools returned them).
pub async fn status(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<Value, AppError> {
    let row = agent_task(pool, user_id, id).await?;
    let messages: Vec<StoredMessage> = parse(&row.messages);
    let steps: Vec<Step> = parse(&row.steps);
    let mut calls: Vec<Value> = Vec::new();
    for m in &messages {
        let StoredMessage::Assistant { tool_calls, .. } = m else {
            continue;
        };
        for call in tool_calls {
            let result = messages.iter().find_map(|r| match r {
                StoredMessage::Tool { call_id, content } if *call_id == call.id => {
                    Some(serde_json::from_str(content).unwrap_or(Value::String(content.clone())))
                }
                _ => None,
            });
            let step_status = steps.iter().find_map(|s| match s {
                Step::Tool {
                    call_id, status, ..
                } if *call_id == call.id => Some(status.clone()),
                _ => None,
            });
            calls.push(json!({
                "callId": call.id,
                "tool": call.name,
                "status": step_status,
                "result": result,
            }));
        }
    }
    let skip = calls.len().saturating_sub(MAX_REPORTED_CALLS);
    let pending = row.pending.as_ref().map(|p| {
        json!({
            "kind": p.get("kind"),
            "callId": p.get("callId"),
        })
    });
    Ok(json!({
        "taskId": row.id,
        "status": row.status,
        "pending": pending,
        "calls": calls.split_off(skip),
    }))
}

/// Close the task: `done`, with the agent's summary on the timeline. A
/// task waiting for the person cannot be closed under them.
pub async fn finish(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
    summary: Option<&str>,
) -> Result<TaskView, AppError> {
    let _hold = runner::hold(id).ok_or_else(busy)?;
    let row = open_task(pool, user_id, id).await?;
    let summary: String = summary
        .unwrap_or_default()
        .trim()
        .chars()
        .take(MAX_SUMMARY_CHARS)
        .collect();
    if !summary.is_empty() {
        let mut steps: Vec<Step> = parse(&row.steps);
        steps.push(Step::Text { text: summary });
        store::save_progress(pool, id, &row.plan, &row.messages, &json!(steps)).await?;
    }
    store::transition(
        pool,
        user_id,
        id,
        &["running"],
        Status::Done.as_wire_str(),
        None,
        None,
    )
    .await?;
    super::get(pool, user_id, id).await
}
