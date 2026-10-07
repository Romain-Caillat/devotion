//! intelligence/answer-questions — a question asked of one's own data.
//!
//! The model never reads the database wholesale: it runs a short tool
//! loop (`tools`) on the shared engine, each tool reading **strictly as
//! the person who asks** and read-only. The answer streams to the
//! screen as it is written.
//!
//! - Rounds are capped (`MAX_ROUNDS`); the last round is sent without
//!   tools, so the model has to answer with what it has.
//! - The answer cites blocks as `[[id]]`. Only ids a tool returned during
//!   this question become citations (`Citation`); an id the model made up
//!   is never looked up, so it can never reveal a title.
//! - Stopping: dropping the event stream cancels the loop (no further
//!   model call).
//! - One `question_asked` journal line per question (counts and outcome,
//!   never content), on top of the engine's `model_called` per round.

pub mod tools;

use std::collections::HashSet;

use futures_util::{Stream, StreamExt};
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::compute_service::Viewer;
use crate::services::llm::ModelSession;
use crate::services::llm::types::{ChatEvent, ChatMessage, ChatRequest, StopReason};
pub use tools::Citation;

/// Longest question, in characters.
pub const MAX_QUESTION_CHARS: usize = 2000;
/// Earlier turns sent back with a follow-up question (the last ones).
pub const MAX_HISTORY_TURNS: usize = 10;
/// Longest earlier turn sent back, in characters (longer ones are cut).
pub const MAX_TURN_CHARS: usize = 4000;
/// Model calls per question, the last one without tools.
pub const MAX_ROUNDS: usize = 6;
/// Tool calls honoured per round.
pub const MAX_CALLS_PER_ROUND: usize = 8;
const MAX_ANSWER_TOKENS: u32 = 1500;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Question {
    pub question: String,
    /// The conversation so far, oldest first (a follow-up question).
    #[serde(default)]
    pub history: Vec<Turn>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Turn {
    pub role: Role,
    pub text: String,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

impl Question {
    pub fn validate(&self) -> Result<(), AppError> {
        let q = self.question.trim();
        if q.is_empty() || q.chars().count() > MAX_QUESTION_CHARS {
            return Err(AppError::refused(
                "VALIDATION_ERROR_QUESTION_LENGTH",
                "question must be 1-2000 characters",
            )
            .with("max", MAX_QUESTION_CHARS));
        }
        Ok(())
    }
}

/// What the screen receives, in order: tokens (and a `Step` per tool
/// the model uses), then the citations, then exactly one `Done` or
/// `Error`.
#[derive(Debug, Clone)]
pub enum Event {
    Token(String),
    Step {
        tool: String,
    },
    Citation(Citation),
    /// intelligence/cache-model-calls — every block a tool returned
    /// during this question, cited or not, and the databases they sit in.
    /// Ids only, all readable by the asker: the screen uses them to keep
    /// an answer off a device where one of them must not be stored.
    /// Sent once, after the citations, before `Done`.
    Sources {
        block_ids: Vec<Uuid>,
    },
    /// intelligence/work-in-my-space — the person asked for an action:
    /// the screen starts a task with this request. Followed by
    /// `Done { stop: "task" }`.
    Task {
        request: String,
    },
    /// `end_turn`, `max_tokens`, `other`, `task`, or `round_cap` when the
    /// model still wanted tools after the last round.
    Done {
        stop: String,
    },
    Error {
        code: &'static str,
    },
}

fn system_prompt() -> String {
    let today = chrono::Utc::now().format("%Y-%m-%d");
    format!(
        "You are Devotion, the assistant of a person's private database (pages, databases and their entries). \
Answer their question using only what the tools return; the tools are read-only and see only what this person may read. \
Today is {today}. Start with list_databases or search when you do not know where the answer is. \
Right after each fact, cite the entry, page or database it comes from by writing its id in double brackets, like [[0f8fad5b-d9cb-469f-a165-70867728950e]]. \
Cite only ids returned by the tools. When a question spans several databases, cite each one you used. \
If the tools find nothing, say so plainly. Values marked protected are never available. \
Answer in the language of the question, briefly. \
When the person asks you to create, change, sort or write something in their space, call start_task instead of answering."
    )
}

/// The conversation for the model: the last `MAX_HISTORY_TURNS` turns,
/// each cut to `MAX_TURN_CHARS` (a long answer never blocks a follow-up),
/// then the question.
fn history_messages(q: &Question) -> Vec<ChatMessage> {
    let start = q.history.len().saturating_sub(MAX_HISTORY_TURNS);
    let mut out: Vec<ChatMessage> = q.history[start..]
        .iter()
        .filter(|t| !t.text.trim().is_empty())
        .map(|t| {
            let text: String = t.text.trim().chars().take(MAX_TURN_CHARS).collect();
            match t.role {
                Role::User => ChatMessage::user_text(text),
                Role::Assistant => ChatMessage::Assistant {
                    text,
                    tool_calls: vec![],
                },
            }
        })
        .collect();
    out.push(ChatMessage::user_text(q.question.trim()));
    out
}

/// The `[[uuid]]` markers of `text`, first occurrence order.
pub fn cited_ids(text: &str) -> Vec<Uuid> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]") else { break };
        if let Ok(id) = Uuid::parse_str(after[..end].trim())
            && seen.insert(id)
        {
            out.push(id);
        }
        rest = &after[end + 2..];
    }
    out
}

fn stop_str(stop: StopReason) -> &'static str {
    match stop {
        StopReason::EndTurn => "end_turn",
        StopReason::ToolUse => "tool_use",
        StopReason::MaxTokens => "max_tokens",
        StopReason::Other => "other",
    }
}

/// Answer `q` for `viewer` with `session` (the person's questions
/// model, already opened: refusals happen before any stream). Dropping
/// the returned stream stops the loop.
pub fn ask(
    pool: PgPool,
    viewer: Viewer,
    session: ModelSession,
    q: Question,
) -> impl Stream<Item = Event> + Send + 'static {
    let (tx, rx) = mpsc::channel::<Event>(64);
    let cancel = CancellationToken::new();
    let guard = cancel.clone().drop_guard();
    tokio::spawn(run(pool, viewer, session, q, tx, cancel));
    tokio_stream::wrappers::ReceiverStream::new(rx).map(move |e| {
        let _keep = &guard;
        e
    })
}

struct Tally {
    rounds: usize,
    tool_calls: usize,
    citations: usize,
}

async fn run(
    pool: PgPool,
    viewer: Viewer,
    session: ModelSession,
    q: Question,
    tx: mpsc::Sender<Event>,
    cancel: CancellationToken,
) {
    let mut tally = Tally {
        rounds: 0,
        tool_calls: 0,
        citations: 0,
    };
    let outcome = tool_loop(&pool, &viewer, &session, &q, &tx, &cancel, &mut tally).await;
    let (last, outcome_str) = match outcome {
        Ok(stop) => (
            Event::Done {
                stop: stop.to_string(),
            },
            stop.to_string(),
        ),
        Err(code) => (Event::Error { code }, code.to_string()),
    };
    let _ = tx.send(last).await;
    audit_service::record(
        &pool,
        AuditEvent::QuestionAsked,
        Actor::user(viewer.caller.subject_id),
        None,
        json!({
            "providerId": session.model.provider_id,
            "model": session.model.model_id,
            "egress": session.model.egress,
            "rounds": tally.rounds,
            "toolCalls": tally.tool_calls,
            "citations": tally.citations,
            "outcome": outcome_str,
        }),
    )
    .await;
}

const GONE: &str = "LLM_CANCELLED";

async fn tool_loop(
    pool: &PgPool,
    viewer: &Viewer,
    session: &ModelSession,
    q: &Question,
    tx: &mpsc::Sender<Event>,
    cancel: &CancellationToken,
    tally: &mut Tally,
) -> Result<&'static str, &'static str> {
    let mut tools = tools::Tools::new(pool, viewer);
    let mut specs = tools::specs();
    specs.push(tools::start_task_spec());
    let mut messages = history_messages(q);
    let mut answer = String::new();
    let mut stop = "end_turn";

    for round in 0..MAX_ROUNDS {
        let last = round + 1 == MAX_ROUNDS;
        let req = ChatRequest {
            system: Some(system_prompt()),
            messages: messages.clone(),
            tools: if last { vec![] } else { specs.clone() },
            max_tokens: Some(MAX_ANSWER_TOKENS),
            temperature: Some(0.2),
        };
        tally.rounds += 1;
        let mut events = session
            .stream(req, cancel.clone())
            .await
            .map_err(|e| e.wire_code())?;
        let mut text = String::new();
        let mut calls = Vec::new();
        let mut round_stop = StopReason::EndTurn;
        while let Some(item) = events.next().await {
            match item {
                Ok(ChatEvent::Text(t)) => {
                    text.push_str(&t);
                    tx.send(Event::Token(t)).await.map_err(|_| GONE)?;
                }
                Ok(ChatEvent::ToolCall(c)) => calls.push(c),
                Ok(ChatEvent::Usage(_)) => {} // counted by the engine
                Ok(ChatEvent::Done { stop }) => {
                    round_stop = stop;
                    break;
                }
                Err(e) => return Err(e.wire_code()),
            }
        }
        answer.push_str(&text);
        if calls.is_empty() {
            stop = stop_str(round_stop);
            break;
        }
        if last {
            // Tools were not offered this round: whatever it asked for
            // is ignored, and the answer is what it wrote.
            stop = "round_cap";
            break;
        }
        if calls.iter().any(|c| c.name == tools::START_TASK) {
            // The person's own words, never the model's restatement.
            let request = q
                .question
                .trim()
                .chars()
                .take(crate::services::assistant::MAX_REQUEST_CHARS)
                .collect();
            tx.send(Event::Task { request }).await.map_err(|_| GONE)?;
            return Ok("task");
        }
        calls.truncate(MAX_CALLS_PER_ROUND);
        messages.push(ChatMessage::Assistant {
            text,
            tool_calls: calls.clone(),
        });
        for call in &calls {
            if cancel.is_cancelled() {
                return Err(GONE);
            }
            tally.tool_calls += 1;
            tx.send(Event::Step {
                tool: call.name.clone(),
            })
            .await
            .map_err(|_| GONE)?;
            let content = tools.run(call).await;
            messages.push(ChatMessage::ToolResult {
                call_id: call.id.clone(),
                content,
            });
        }
    }

    for id in cited_ids(&answer) {
        if let Some(c) = tools.seen.get(&id) {
            tally.citations += 1;
            tx.send(Event::Citation(c.clone()))
                .await
                .map_err(|_| GONE)?;
        }
    }
    let mut block_ids: Vec<Uuid> = tools
        .seen
        .values()
        .flat_map(|c| std::iter::once(c.id).chain(c.database_id))
        .collect();
    block_ids.sort();
    block_ids.dedup();
    if !block_ids.is_empty() {
        tx.send(Event::Sources { block_ids })
            .await
            .map_err(|_| GONE)?;
    }
    Ok(stop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_conversation_is_trimmed_never_refused() {
        let long = "é".repeat(MAX_TURN_CHARS + 500);
        let q = Question {
            question: "Et ensuite ?".into(),
            history: (0..MAX_HISTORY_TURNS + 4)
                .map(|i| Turn {
                    role: if i % 2 == 0 {
                        Role::User
                    } else {
                        Role::Assistant
                    },
                    text: long.clone(),
                })
                .collect(),
        };
        assert!(q.validate().is_ok());
        let messages = history_messages(&q);
        assert_eq!(messages.len(), MAX_HISTORY_TURNS + 1);
        for m in &messages[..MAX_HISTORY_TURNS] {
            let text = match m {
                ChatMessage::User { content } => match &content[0] {
                    crate::services::llm::types::ContentPart::Text { text } => text.clone(),
                    _ => unreachable!(),
                },
                ChatMessage::Assistant { text, .. } => text.clone(),
                _ => unreachable!(),
            };
            assert_eq!(text.chars().count(), MAX_TURN_CHARS);
        }
        assert_eq!(
            messages.last(),
            Some(&ChatMessage::user_text("Et ensuite ?"))
        );
    }

    #[test]
    fn markers_are_read_in_order_once_and_junk_is_skipped() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let text = format!("x [[{a}]] y [[nope]] [[ {b} ]] [[{a}]] [[unclosed");
        assert_eq!(cited_ids(&text), vec![a, b]);
    }
}
