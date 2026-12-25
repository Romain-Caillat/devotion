//! intelligence/work-in-my-space — the assistant's tasks.
//!
//! Signed-in people only, on a trusted device (guests and restricted
//! devices: 401 / hidden, these routes are not on the device list). A
//! task is its owner's: anyone else gets 404.
//!
//! - `POST /api/assistant/tasks` multipart `request` + `file`* → 201, the
//!   task (it starts at once and runs on the server)
//! - `GET  /api/assistant/tasks` → the person's tasks, newest first
//! - `DELETE /api/assistant/tasks` → erase every finished task
//! - `GET  /api/assistant/tasks/waiting` → `{ count }` (the badge)
//! - `GET  /api/assistant/tasks/{id}` → the task (plan, steps, pending…)
//! - `DELETE /api/assistant/tasks/{id}` → erase it (not while it runs)
//! - `POST /api/assistant/tasks/{id}/decide` `{ callId, answer, rows? }`
//! - `POST /api/assistant/tasks/{id}/retry` · `/stop` · `/undo`

use axum::extract::rejection::JsonRejection;
use axum::extract::{Multipart, Path, State};
use axum::response::IntoResponse;
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use super::access::Access;
use super::response::{created, ok};
use crate::error::AppError;
use crate::services::assistant::{self, Decision, Upload};
use crate::services::llm::LlmEngine;

/// Five files of up to 20 MB would be 100 MB: a request carries 60 at
/// most, multipart framing included.
pub const BODY_LIMIT: usize = 60 * 1024 * 1024;
pub const DECIDE_BODY_LIMIT: usize = 1024 * 1024;

pub async fn start(
    State(pool): State<PgPool>,
    Extension(engine): Extension<LlmEngine>,
    access: Access,
    mut multipart: Multipart,
) -> Result<impl IntoResponse, AppError> {
    access.user_id()?;
    let mut request: Option<String> = None;
    let mut uploads = Vec::new();
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::bad_request_hidden("Invalid multipart upload", e))?
    {
        match field.name() {
            Some("request") => {
                request = Some(
                    field
                        .text()
                        .await
                        .map_err(|e| AppError::bad_request_hidden("Unreadable request", e))?,
                );
            }
            Some("file") => {
                if uploads.len() >= assistant::MAX_FILES {
                    return Err(
                        AppError::refused("VALIDATION_ERROR_TASK_FILES", "too many files")
                            .with("max", assistant::MAX_FILES),
                    );
                }
                let name = field.file_name().unwrap_or("file").to_string();
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|e| AppError::bad_request_hidden("Failed to read upload body", e))?;
                uploads.push(Upload {
                    name,
                    bytes: bytes.to_vec(),
                });
            }
            _ => {}
        }
    }
    let request = request.unwrap_or_default();
    let task = assistant::start(&pool, &engine, access.viewer(), &request, uploads).await?;
    Ok(created(task))
}

pub async fn list(
    State(pool): State<PgPool>,
    access: Access,
) -> Result<impl IntoResponse, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(assistant::list(&pool, user_id).await?))
}

pub async fn waiting(
    State(pool): State<PgPool>,
    access: Access,
) -> Result<impl IntoResponse, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(
        json!({ "count": assistant::waiting_count(&pool, user_id).await? }),
    ))
}

pub async fn get(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(assistant::get(&pool, user_id, id).await?))
}

pub async fn erase_one(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    let user_id = access.user_id()?;
    assistant::erase(&pool, user_id, Some(id)).await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

pub async fn erase_all(
    State(pool): State<PgPool>,
    access: Access,
) -> Result<impl IntoResponse, AppError> {
    let user_id = access.user_id()?;
    let erased = assistant::erase(&pool, user_id, None).await?;
    Ok(ok(json!({ "erased": erased })))
}

pub async fn decide(
    State(pool): State<PgPool>,
    Extension(engine): Extension<LlmEngine>,
    access: Access,
    Path(id): Path<Uuid>,
    body: Result<axum::Json<Decision>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    access.user_id()?;
    let axum::Json(decision) = body.map_err(|e| AppError::ValidationError(e.body_text()))?;
    // In its own task: a person who reloads or closes the page while a
    // slow server writes drops this request, and with it whatever it was
    // doing. The answer is claimed by then, so the question would be gone
    // and the work left half done, for good.
    let viewer = access.viewer();
    let done =
        tokio::spawn(async move { assistant::decide(&pool, &engine, viewer, id, decision).await })
            .await
            .map_err(|e| AppError::internal("assistant decision", e))?;
    Ok(ok(done?))
}

pub async fn retry(
    State(pool): State<PgPool>,
    Extension(engine): Extension<LlmEngine>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    access.user_id()?;
    Ok(ok(
        assistant::retry(&pool, &engine, access.viewer(), id).await?
    ))
}

pub async fn stop(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(assistant::stop(&pool, user_id, id).await?))
}

pub async fn undo(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    access.user_id()?;
    Ok(ok(assistant::undo(&pool, access.viewer(), id).await?))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UndoChangeBody {
    pub op_key: String,
}

/// intelligence/show-agent-activity — `POST /api/assistant/tasks/{id}/undo-change`.
pub async fn undo_change(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<UndoChangeBody>,
) -> Result<impl IntoResponse, AppError> {
    access.user_id()?;
    Ok(ok(assistant::undo_change(
        &pool,
        access.viewer(),
        id,
        &body.op_key,
    )
    .await?))
}
