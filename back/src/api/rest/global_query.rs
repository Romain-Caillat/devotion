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
use chrono::{DateTime, Utc};
use devotion_shared::models::property::SemanticTag;
use serde::Deserialize;
use sqlx::PgPool;

use crate::api::rest::access::Access;
use crate::api::rest::response::ok;
use crate::db::semantic_index::{CmpOp, Condition, TextOp};
use crate::error::AppError;
use crate::services::semantic_index_service::{self, MAX_QUERY_LIMIT, SemanticQuery};

/// `POST /api/global-query` body.
///
/// ```json
/// { "tags": ["is-deadline", "is-event"],
///   "conditions": [
///     { "kind": "date", "op": "gte", "value": "2026-09-01T00:00:00Z" },
///     { "kind": "date", "op": "lt",  "value": "2026-10-01T00:00:00Z" } ],
///   "limit": 500 }
/// ```
///
/// `kind` is `date` (RFC 3339 value), `number` (decimal string) or
/// `text`. `op` is `eq`, `ne`, `lt`, `lte`, `gt`, `gte` on dates and
/// numbers; `eq`, `ne`, `contains` (case-insensitive) on text.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GlobalQueryBody {
    pub tags: Vec<String>,
    #[serde(default)]
    pub conditions: Vec<ConditionBody>,
    pub limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConditionBody {
    pub kind: String,
    pub op: String,
    pub value: String,
}

fn parse_tags<'a>(tags: impl Iterator<Item = &'a str>) -> Result<Vec<SemanticTag>, AppError> {
    let tags = tags
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .map(|t| t.parse::<SemanticTag>().map_err(AppError::ValidationError))
        .collect::<Result<Vec<_>, _>>()?;
    if tags.is_empty() {
        return Err(AppError::ValidationError("At least one semantic tag is required".into()));
    }
    Ok(tags)
}

fn parse_cmp(op: &str) -> Option<CmpOp> {
    Some(match op {
        "eq" => CmpOp::Eq,
        "ne" => CmpOp::Ne,
        "lt" => CmpOp::Lt,
        "lte" => CmpOp::Lte,
        "gt" => CmpOp::Gt,
        "gte" => CmpOp::Gte,
        _ => return None,
    })
}

fn parse_condition(c: ConditionBody) -> Result<Condition, AppError> {
    let bad_op = || {
        AppError::ValidationError(format!("Invalid operator '{}' for a {} condition", c.op, c.kind))
    };
    match c.kind.as_str() {
        "date" => {
            let op = parse_cmp(&c.op).ok_or_else(bad_op)?;
            let v = DateTime::parse_from_rfc3339(&c.value)
                .map_err(|_| AppError::ValidationError(format!("Invalid date '{}'", c.value)))?
                .with_timezone(&Utc);
            Ok(Condition::Date(op, v))
        }
        // The decimal itself is validated by the service.
        "number" => Ok(Condition::Number(parse_cmp(&c.op).ok_or_else(bad_op)?, c.value)),
        "text" => {
            let op = match c.op.as_str() {
                "eq" => TextOp::Eq,
                "ne" => TextOp::Ne,
                "contains" => TextOp::Contains,
                _ => return Err(bad_op()),
            };
            Ok(Condition::Text(op, c.value))
        }
        other => Err(AppError::ValidationError(format!(
            "Invalid condition kind '{other}' (expected date, number or text)"
        ))),
    }
}

/// `POST /api/global-query` — the matching values across every readable
/// database, in value order, with each entry's and database's title.
pub async fn query(
    State(pool): State<PgPool>,
    access: Access,
    body: Result<Json<GlobalQueryBody>, JsonRejection>,
) -> Result<Response, AppError> {
    let Json(body) = body.map_err(|e| AppError::ValidationError(e.body_text()))?;
    let q = SemanticQuery {
        tags: parse_tags(body.tags.iter().map(String::as_str))?,
        conditions: body
            .conditions
            .into_iter()
            .map(parse_condition)
            .collect::<Result<Vec<_>, _>>()?,
        limit: body.limit.unwrap_or(MAX_QUERY_LIMIT),
    };
    let mut result =
        semantic_index_service::query_across_databases(&pool, &access.viewer(), &q).await?;
    result.matches = access.visible(result.matches, |m| m.entry_id).await;
    result.retain_referenced_databases();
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
