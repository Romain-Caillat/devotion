//! editor/restore-page-history — read side of a page's versions.
//! There is no restore route: the client restores through the live
//! editor and the ordinary save path (see `history_service`).

use axum::extract::rejection::QueryRejection;
use axum::extract::{Path, Query, State};
use axum::response::IntoResponse;
use sqlx::PgPool;
use uuid::Uuid;

use super::access::Access;
use super::blocks::PageParams;
use super::response::{ok, ok_page};
use crate::error::AppError;
use crate::services::history_service;
use crate::services::pagination::Pagination;

/// Versions of a page, newest first, without their content.
///
/// Signed-in users only: a share link shows a page as it is now, and
/// its history may hold what the owner removed before sharing it.
pub async fn list(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
    params: Result<Query<PageParams>, QueryRejection>,
) -> Result<impl IntoResponse, AppError> {
    access.user_id()?;
    access.linked_view_gate(&pool, id).await?;
    access.read(id).await?;
    // Validated after the gate: an unreadable page 404s whatever the
    // query string holds.
    let Query(p) = params.map_err(|e| AppError::ValidationError(e.body_text()))?;
    let page = Pagination::parse(p.cursor.as_deref(), p.limit)?;
    Ok(ok_page(history_service::list(&pool, id, &page).await?))
}

/// One version of a page, with the one before it for comparison.
pub async fn get(
    State(pool): State<PgPool>,
    Path((id, revision_id)): Path<(Uuid, Uuid)>,
    access: Access,
) -> Result<impl IntoResponse, AppError> {
    access.user_id()?;
    access.linked_view_gate(&pool, id).await?;
    access.read(id).await?;
    let mut revision = history_service::get(&pool, id, revision_id).await?;
    // access/hide-inaccessible-objects: an old version is still this
    // entry, read by this caller — its links to entries they cannot
    // read are stripped exactly like the live row's, or the history
    // would reveal them.
    let page = crate::db::blocks::get_block(&pool, id).await?;
    let as_row = |properties: serde_json::Value| {
        let mut row = page.clone();
        row.properties = properties;
        row
    };
    let mut rows = vec![as_row(std::mem::take(&mut revision.properties))];
    if let Some(previous) = revision.previous_properties.take() {
        rows.push(as_row(previous));
    }
    let mut rows = access.hide(&pool, rows).await?.into_iter();
    revision.properties = rows.next().map(|r| r.properties).unwrap_or_default();
    revision.previous_properties = rows.next().map(|r| r.properties);
    Ok(ok(revision))
}
