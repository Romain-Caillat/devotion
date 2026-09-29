//! global-query/save-global-views — saved cross-database queries.
//!
//! Private routes (identity required), deliberately outside
//! `/api/blocks/` so a restricted device (wall) falls on `Hidden` in
//! `middleware::auth::device_route`, like `/api/global-query`. The view
//! itself is a block: reading its definition, renaming it and trashing
//! it use the generic block routes. Only the signed-in user creates
//! one; reads and writes go through `Access` on the view (404 on deny).

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::api::rest::access::Access;
use crate::api::rest::response::{created, ok};
use crate::error::AppError;
use crate::services::global_view_service::{self, QuerySpec};

/// `POST /api/global-views` body. Both fields are optional: a bare
/// create starts with the default title and the calendar's question.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateViewBody {
    pub title: Option<String>,
    pub query: Option<QuerySpec>,
}

/// `POST /api/global-views` — a new view, owned by the caller and
/// visible to nobody else until shared.
pub async fn create(
    State(pool): State<PgPool>,
    access: Access,
    body: Result<Json<CreateViewBody>, JsonRejection>,
) -> Result<Response, AppError> {
    let created_by = access.user_id()?;
    let Json(body) = body.map_err(|e| AppError::ValidationError(e.body_text()))?;
    let view = global_view_service::create_view(
        &pool,
        &access.graph,
        created_by,
        body.title.as_deref(),
        body.query.as_ref(),
    )
    .await?;
    Ok(created(view).into_response())
}

/// `GET /api/global-views/{id}/results` — the saved query, asked now,
/// answered with the caller's access (not the owner's).
pub async fn results(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
) -> Result<Response, AppError> {
    access.linked_view_gate(&pool, id).await?;
    access.read(id).await?;
    let view = global_view_service::get_view(&pool, id).await?;
    let q = global_view_service::stored_query(&view)?;
    let result =
        crate::services::semantic_index_service::answer(&pool, &access.viewer(), &q).await?;
    Ok(ok(result).into_response())
}

/// `PUT /api/global-views/{id}/query` — replace the saved query.
/// Returns the updated view.
pub async fn set_query(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
    body: Result<Json<QuerySpec>, JsonRejection>,
) -> Result<Response, AppError> {
    access.linked_view_gate(&pool, id).await?;
    access.write(id).await?;
    let Json(spec) = body.map_err(|e| AppError::ValidationError(e.body_text()))?;
    let view = global_view_service::set_query(&pool, id, &spec).await?;
    Ok(ok(view).into_response())
}
