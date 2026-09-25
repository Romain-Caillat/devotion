//! editor/restore-page-history — read side of a page's versions.
//! There is no restore route: the client restores through the live
//! editor and the ordinary save path (see `history_service`).

use axum::extract::{Path, State};
use axum::response::IntoResponse;
use sqlx::PgPool;
use uuid::Uuid;

use super::access::Access;
use super::response::ok;
use crate::error::AppError;
use crate::services::history_service;

/// Versions of a page, newest first, without their content.
///
/// Signed-in users only: a share link shows a page as it is now, and
/// its history may hold what the owner removed before sharing it.
pub async fn list(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
) -> Result<impl IntoResponse, AppError> {
    access.user_id()?;
    access.read(id).await?;
    let revisions = history_service::list(&pool, id).await?;
    Ok(ok(revisions))
}

/// One version of a page, with the one before it for comparison.
pub async fn get(
    State(pool): State<PgPool>,
    Path((id, revision_id)): Path<(Uuid, Uuid)>,
    access: Access,
) -> Result<impl IntoResponse, AppError> {
    access.user_id()?;
    access.read(id).await?;
    let revision = history_service::get(&pool, id, revision_id).await?;
    Ok(ok(revision))
}
