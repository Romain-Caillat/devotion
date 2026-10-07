//! intelligence/answer-questions — `POST /api/questions`.
//!
//! Signed-in people only (guests and devices: 401; not on the
//! restricted-device list). Body `{ question, history? }`
//! (`services::questions::Question`). Refusals before the stream are
//! plain JSON errors (`LLM_NOT_CONFIGURED`, `VALIDATION_ERROR_QUESTION_LENGTH`).
//!
//! The answer is SSE, in the shared framing of `api::rest::llm`:
//! `model` first, then `token` `{text}` and `step` `{tool}` (a tool the
//! model is using), then one `citation` `{id, title, kind, databaseId?}`
//! per cited block (or one `task` `{request}` when the person asked for
//! an action: the screen then starts that task, `done` stop `task`),
//! and exactly one final `done` `{stop}` or `error`
//! `{code}`. Unlike `chat_frames`, rounds of the tool loop never end the
//! stream: only the very last frame is `done`.

use axum::Extension;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::response::IntoResponse;
use axum::response::sse::{KeepAlive, Sse};
use futures_util::StreamExt;
use serde_json::json;
use sqlx::PgPool;

use super::access::Access;
use super::llm::frame;
use crate::error::AppError;
use crate::services::llm::{LlmEngine, Purpose};
use crate::services::questions::{self, Event, Question};

/// Ten earlier turns of up to 4000 characters, in any script.
pub const BODY_LIMIT: usize = 256 * 1024;

pub async fn ask(
    State(pool): State<PgPool>,
    Extension(engine): Extension<LlmEngine>,
    access: Access,
    body: Result<axum::Json<Question>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let user_id = access.user_id()?;
    let axum::Json(q) = body.map_err(|e| AppError::ValidationError(e.body_text()))?;
    q.validate()?;
    let session = engine.open(&pool, user_id, Purpose::Questions).await?;
    let head = frame(
        "model",
        serde_json::to_value(&session.model).unwrap_or_default(),
    );
    let events = questions::ask(pool, access.viewer(), session, q).map(|e| {
        Ok::<_, std::convert::Infallible>(match e {
            Event::Token(text) => frame("token", json!({ "text": text })),
            Event::Step { tool } => frame("step", json!({ "tool": tool })),
            Event::Citation(c) => frame("citation", serde_json::to_value(&c).unwrap_or_default()),
            Event::Sources { block_ids } => frame("sources", json!({ "blockIds": block_ids })),
            Event::Task { request } => frame("task", json!({ "request": request })),
            Event::Done { stop } => frame("done", json!({ "stop": stop })),
            Event::Error { code } => frame("error", json!({ "code": code })),
        })
    });
    let stream = futures_util::stream::once(async move { Ok(head) }).chain(events);
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}
