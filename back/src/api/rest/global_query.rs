//! global-query/query-across-databases — one question asked of every
//! database the caller can read, through the semantic index.
//!
//! Private routes (identity required). Not on the restricted-device
//! list (`middleware::auth::device_route`): a wall reaches neither. A
//! guest share link gets only what its scope covers. Every match is
//! filtered by the caller's access twice: the service only looks
//! inside readable collections, and the handler passes the final list
//! through `Access::visible` by entry.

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
use crate::services::semantic_index_service::{self, GlobalQueryResult, SemanticQuery};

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
    let result = answer(&pool, &access, &spec.to_query()?).await?;
    Ok(ok(result).into_response())
}

/// The query answered for the caller: only readable collections are
/// searched, then every match goes through `Access::visible` by entry.
/// Shared by the ad-hoc query and saved views, so both filter alike.
pub async fn answer(
    pool: &PgPool,
    access: &Access,
    q: &SemanticQuery,
) -> Result<GlobalQueryResult, AppError> {
    let mut result =
        semantic_index_service::query_across_databases(pool, &access.viewer(), q).await?;
    result.matches = access.visible(result.matches, |m| m.entry_id).await;
    result.retain_referenced_databases();
    Ok(result)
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
