//! global-query/rebuild-index — start a full rebuild of the semantic
//! index and follow its progress. Signed-in users only (no guest share
//! link, no device): the index is derived data, so a rebuild can never
//! lose anything, and it exposes no content — only a progress fraction.

use axum::Extension;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use sqlx::PgPool;

use crate::api::rest::access::Access;
use crate::api::rest::response::ok;
use crate::error::AppError;
use crate::services::semantic_index_service::RebuildTrackerExt;

/// `GET /api/semantic-index/status`
pub async fn status(
    access: Access,
    Extension(tracker): Extension<RebuildTrackerExt>,
) -> Result<Response, AppError> {
    access.user_id()?;
    Ok(ok(tracker.status().await).into_response())
}

/// `POST /api/semantic-index/rebuild` — 202 with the status; a second
/// call while a rebuild runs joins it instead of starting another.
pub async fn rebuild(
    State(pool): State<PgPool>,
    access: Access,
    Extension(tracker): Extension<RebuildTrackerExt>,
) -> Result<Response, AppError> {
    access.user_id()?;
    let status = tracker.start(pool).await;
    Ok((StatusCode::ACCEPTED, ok(status)).into_response())
}
