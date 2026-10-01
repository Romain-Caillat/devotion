//! intelligence/configure-models — REST surface of the model engine.
//!
//! Owner only (404 for anyone else, checked before the body is read):
//! - `GET  /api/llm/providers`            providers, key as its last 4 chars
//! - `POST /api/llm/providers`            add one
//! - `PATCH /api/llm/providers/{id}`      change one (`apiKey: null` removes the key)
//! - `DELETE /api/llm/providers/{id}`     remove one (choices on it go too)
//! - `POST /api/llm/providers/{id}/test`  `{ ok, code? }`
//! - `GET|PUT /api/llm/spending`          the household's month and cap
//!   (`{ monthlyCapEuros }`), intelligence/cap-model-spending
//!
//! Any signed-in person (guests and devices: 401 / hidden):
//! - `GET  /api/llm/models`               what can be chosen (no address, no key)
//! - `GET|PUT /api/me/models`             their own `{ questionsModel, documentsModel }`
//! - `POST /api/llm/try`                  a test question, answered as SSE
//! - `GET  /api/me/spending`              their share of the month, cap reached
//!
//! SSE framing shared by every streamed model answer (`sse_response`):
//! `event: model` `{providerId, modelId, label, capabilities, egress}` first,
//! then `event: token` `{text}` / `event: tool_call` `{id, name, arguments}`,
//! and exactly one of `event: done` `{stop}` or `event: error` `{code}`.
//! A refusal before the stream starts (no model chosen) is an ordinary
//! JSON error (400 `LLM_NOT_CONFIGURED`).

use std::convert::Infallible;

use axum::Extension;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::response::IntoResponse;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::{Stream, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::access::Access;
use super::response::{created, ok};
use crate::error::AppError;
use crate::services::llm::providers::{self, MyModelsPatch, NewProvider, ProviderPatch};
use crate::services::llm::spending::{self, CapPatch};
use crate::services::llm::types::{ChatEvent, ChatMessage, ChatRequest, EventStream};
use crate::services::llm::{LlmEngine, Purpose, ResolvedModel};

pub const BODY_LIMIT: usize = 64 * 1024;
pub const MAX_TRY_PROMPT_CHARS: usize = 2000;

fn body<T>(b: Result<axum::Json<T>, JsonRejection>) -> Result<T, AppError> {
    b.map(|axum::Json(v)| v)
        .map_err(|e| AppError::ValidationError(e.body_text()))
}

pub async fn list_providers(
    State(pool): State<PgPool>,
    access: Access,
) -> Result<impl IntoResponse, AppError> {
    providers::ensure_owner(&pool, access.user_id()?).await?;
    Ok(ok(providers::list_providers(&pool).await?))
}

pub async fn create_provider(
    State(pool): State<PgPool>,
    Extension(engine): Extension<LlmEngine>,
    access: Access,
    b: Result<axum::Json<NewProvider>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    providers::ensure_owner(&pool, access.user_id()?).await?;
    Ok(created(
        providers::create_provider(&pool, engine.secret(), body(b)?).await?,
    ))
}

pub async fn update_provider(
    State(pool): State<PgPool>,
    Extension(engine): Extension<LlmEngine>,
    access: Access,
    Path(id): Path<Uuid>,
    b: Result<axum::Json<ProviderPatch>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    providers::ensure_owner(&pool, access.user_id()?).await?;
    Ok(ok(providers::update_provider(
        &pool,
        engine.secret(),
        id,
        body(b)?,
    )
    .await?))
}

pub async fn delete_provider(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    providers::ensure_owner(&pool, access.user_id()?).await?;
    providers::delete_provider(&pool, id).await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

pub async fn test_provider(
    State(pool): State<PgPool>,
    Extension(engine): Extension<LlmEngine>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    providers::ensure_owner(&pool, access.user_id()?).await?;
    Ok(ok(providers::test_provider(&pool, &engine, id).await?))
}

pub async fn available_models(
    State(pool): State<PgPool>,
    access: Access,
) -> Result<impl IntoResponse, AppError> {
    access.user_id()?;
    Ok(ok(providers::available_models(&pool).await?))
}

pub async fn my_models(
    State(pool): State<PgPool>,
    access: Access,
) -> Result<impl IntoResponse, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(providers::my_models(&pool, user_id).await?))
}

pub async fn set_my_models(
    State(pool): State<PgPool>,
    access: Access,
    b: Result<axum::Json<MyModelsPatch>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(providers::set_my_models(&pool, user_id, body(b)?).await?))
}

pub async fn household_spending(
    State(pool): State<PgPool>,
    access: Access,
) -> Result<impl IntoResponse, AppError> {
    providers::ensure_owner(&pool, access.user_id()?).await?;
    Ok(ok(spending::household(&pool).await?))
}

pub async fn set_spending_cap(
    State(pool): State<PgPool>,
    access: Access,
    b: Result<axum::Json<CapPatch>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let user_id = access.user_id()?;
    providers::ensure_owner(&pool, user_id).await?;
    Ok(ok(spending::set_cap(&pool, user_id, body(b)?).await?))
}

pub async fn my_spending(
    State(pool): State<PgPool>,
    access: Access,
) -> Result<impl IntoResponse, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(spending::mine(&pool, user_id).await?))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TryBody {
    pub purpose: String,
    pub prompt: String,
}

/// A test question to the person's model, with none of their data: the
/// owner's and each person's check that the model answers.
pub async fn try_model(
    State(pool): State<PgPool>,
    Extension(engine): Extension<LlmEngine>,
    access: Access,
    b: Result<axum::Json<TryBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let user_id = access.user_id()?;
    let b = body(b)?;
    let purpose = Purpose::from_wire_str(&b.purpose)
        .ok_or_else(|| AppError::ValidationError(format!("unknown purpose '{}'", b.purpose)))?;
    let prompt = b.prompt.trim();
    if prompt.is_empty() || prompt.chars().count() > MAX_TRY_PROMPT_CHARS {
        return Err(AppError::refused(
            "VALIDATION_ERROR_LLM_PROMPT",
            "prompt must be 1-2000 characters",
        )
        .with("max", MAX_TRY_PROMPT_CHARS));
    }
    let session = engine.open(&pool, user_id, purpose).await?;
    let req = ChatRequest {
        messages: vec![ChatMessage::user_text(prompt)],
        max_tokens: Some(512),
        ..Default::default()
    };
    // The client going away drops the response stream, which drops the
    // upstream request with it; the token covers explicit stops.
    let events = session.stream(req, CancellationToken::new()).await?;
    Ok(sse_response(session.model.clone(), events))
}

/// One SSE frame.
pub fn frame(event: &str, data: Value) -> Event {
    Event::default().event(event).data(data.to_string())
}

/// A model's answer in the shared framing (see the module doc). Later
/// lots add their own frames (`frame`) around the same stream.
pub fn chat_frames(
    model: ResolvedModel,
    events: EventStream,
) -> impl Stream<Item = Event> + Send + 'static {
    let head = frame("model", serde_json::to_value(&model).unwrap_or(Value::Null));
    let frames = events.filter_map(|item| {
        futures_util::future::ready(match item {
            Ok(ChatEvent::Text(text)) => Some(frame("token", json!({ "text": text }))),
            Ok(ChatEvent::ToolCall(c)) => Some(frame(
                "tool_call",
                json!({ "id": c.id, "name": c.name, "arguments": c.arguments }),
            )),
            // Counted by the engine, never sent to a screen.
            Ok(ChatEvent::Usage(_)) => None,
            Ok(ChatEvent::Done { stop }) => Some(frame("done", json!({ "stop": stop }))),
            Err(e) => {
                tracing::warn!(code = e.wire_code(), detail = %e.detail, "model stream failed");
                Some(frame("error", json!({ "code": e.wire_code() })))
            }
        })
    });
    futures_util::stream::once(async move { head }).chain(frames)
}

pub fn sse_response(
    model: ResolvedModel,
    events: EventStream,
) -> Sse<impl Stream<Item = Result<Event, Infallible>> + Send + 'static> {
    Sse::new(chat_frames(model, events).map(Ok)).keep_alive(KeepAlive::default())
}
