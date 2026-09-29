//! global-query/query-across-databases — one question asked of every
//! database the caller can read, through the semantic index.
//!
//! Private routes (identity required). Not on the restricted-device
//! list (`middleware::auth::device_route`): a wall reaches neither. A
//! guest share link gets only what its scope covers. Every match is
//! filtered by the caller's access twice: the service only looks
//! inside readable collections, then checks every match again by entry
//! (`semantic_index_service::answer`).

use axum::Json;
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use sqlx::PgPool;

use crate::api::rest::access::Access;
use crate::api::rest::response::ok;
use crate::error::AppError;
use crate::services::global_view_service::{QuerySpec, parse_tags};
use crate::services::semantic_index_service;

/// `POST /api/global-query` — the matching values across every readable
/// database, in value order, with each entry's and database's title.
///
/// The body is a `global_view_service::QuerySpec`.
pub async fn query(
    State(pool): State<PgPool>,
    access: Access,
    body: Result<Json<QuerySpec>, JsonRejection>,
) -> Result<Response, AppError> {
    let Json(spec) = body.map_err(|e| AppError::ValidationError(e.body_text()))?;
    let result = semantic_index_service::answer(&pool, &access.viewer(), &spec.to_query()?).await?;
    Ok(ok(result).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourcesParams {
    /// Comma-separated tags.
    pub tags: String,
}

/// `GET /api/global-query/sources?tags=is-deadline,is-event` — the
/// readable databases whose indexed properties carry one of the tags,
/// and whether the caller may add entries to each.
pub async fn sources(
    State(pool): State<PgPool>,
    access: Access,
    params: Result<Query<SourcesParams>, QueryRejection>,
) -> Result<Response, AppError> {
    let Query(p) = params.map_err(|e| AppError::ValidationError(e.body_text()))?;
    let tags = parse_tags(p.tags.split(','))?;
    let list = semantic_index_service::list_sources(&pool, &access.viewer(), &tags).await?;
    let list = access.visible(list, |s| s.id).await;
    Ok(ok(list).into_response())
}
