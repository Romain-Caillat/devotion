//! capture/photograph-documents — REST surface (signed-in people only;
//! guests 401, restricted devices hidden like any route outside the
//! device list).
//!
//! - `POST /api/documents` (multipart `file`) → 201 `{captureId, file, model}`:
//!   the document is kept only when the person's documents model can
//!   read it and they may write at least one database.
//! - `POST /api/documents/{id}/read` → `{proposal, databases, model, entry}`:
//!   the model's proposal; `entry` is set when the database files
//!   documents alone and everything was sure.
//! - `POST /api/documents/{id}/confirm` `{databaseId, title?, values, id?}`
//!   → 201 (200 on a replay) with the entry. 404 when the capture is not
//!   the caller's or the database is not one they may write (read-only
//!   included: it was never offered).

use axum::Extension;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Multipart, Path, State};
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::access::Access;
use super::response::{created, ok};
use crate::db::files::FileRow;
use crate::error::AppError;
use crate::services::auth::AuthState;
use crate::services::llm::{LlmEngine, ResolvedModel};
use crate::services::{compute_service, document_service, file_url_service};

/// A document plus the multipart framing.
pub const BODY_LIMIT: usize = document_service::MAX_DOCUMENT_BYTES + 64 * 1024;
pub const CONFIRM_BODY_LIMIT: usize = 256 * 1024;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReceivedFile {
    #[serde(flatten)]
    row: FileRow,
    signed_url: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReceivedBody {
    capture_id: Uuid,
    file: ReceivedFile,
    model: ResolvedModel,
}

pub async fn receive(
    State(pool): State<PgPool>,
    Extension(auth): Extension<AuthState>,
    Extension(engine): Extension<LlmEngine>,
    access: Access,
    mut multipart: Multipart,
) -> Result<impl IntoResponse, AppError> {
    access.user_id()?;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::bad_request_hidden("Invalid multipart upload", e))?
    {
        if field.name() != Some("file") {
            continue;
        }
        let filename = field
            .file_name()
            .map(str::to_string)
            .ok_or_else(|| AppError::ValidationError("Missing filename".into()))?;
        let bytes = field
            .bytes()
            .await
            .map_err(|e| AppError::bad_request_hidden("Failed to read upload body", e))?;
        let got = document_service::receive(
            &pool,
            &engine,
            &access.graph,
            &access.caller,
            &filename,
            &bytes,
        )
        .await?;
        let exp = file_url_service::expiry_from_now();
        return Ok(created(ReceivedBody {
            capture_id: got.capture_id,
            file: ReceivedFile {
                signed_url: file_url_service::signed_url(&auth.hmac_key, got.file.id, exp),
                row: got.file,
            },
            model: got.model,
        }));
    }
    Err(AppError::ValidationError("No file field in upload".into()))
}

pub async fn read(
    State(pool): State<PgPool>,
    Extension(engine): Extension<LlmEngine>,
    access: Access,
    Path(capture_id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    access.user_id()?;
    // The client going away drops this future and the model call with it.
    let mut outcome = document_service::read(
        &pool,
        &engine,
        &access.graph,
        &access.caller,
        capture_id,
        CancellationToken::new(),
    )
    .await?;
    if let Some(entry) = outcome.entry.take() {
        let entry = access.hide_one(&pool, entry).await?;
        outcome.entry =
            Some(compute_service::with_computed_values(&pool, &access.viewer(), entry).await?);
    }
    Ok(ok(outcome))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfirmBody {
    pub database_id: Uuid,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub values: serde_json::Map<String, serde_json::Value>,
    /// A client-chosen entry id: sending the same confirm again returns
    /// the entry it made.
    #[serde(default)]
    pub id: Option<Uuid>,
}

pub async fn confirm(
    State(pool): State<PgPool>,
    access: Access,
    Path(capture_id): Path<Uuid>,
    body: Result<axum::Json<ConfirmBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let user_id = access.user_id()?;
    let axum::Json(body) = body.map_err(|e| AppError::ValidationError(e.body_text()))?;
    // A database the person may not write was never offered: from here
    // it does not exist (404, not the 403 a readable one gives elsewhere).
    access.linked_view_gate(&pool, body.database_id).await?;
    access
        .write(body.database_id)
        .await
        .map_err(|_| AppError::NotFound(format!("Collection {} not found", body.database_id)))?;
    let (entry, fresh) = document_service::confirm(
        &pool,
        &access.graph,
        user_id,
        capture_id,
        body.database_id,
        body.title,
        body.values,
        body.id,
    )
    .await?;
    let entry = access.hide_one(&pool, entry).await?;
    let entry = compute_service::with_computed_values(&pool, &access.viewer(), entry).await?;
    Ok(if fresh {
        created(entry).into_response()
    } else {
        ok(entry).into_response()
    })
}
