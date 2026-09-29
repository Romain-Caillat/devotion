//! global-query/save-global-views — a cross-database query saved under
//! a name, shown in the sidebar and reopened later.
//!
//! A saved view is a block of type `global-view` whose properties hold
//! a `title` and the `query`, in the exact shape `POST /api/global-query`
//! takes. It is **computed on open**: nothing but the question is
//! stored, and every open re-asks it through the semantic index. So a
//! view is never stale, costs nothing while closed, and needs no
//! background job. Its result is computed **for whoever opens it**,
//! with that reader's access, never with its owner's: sharing a view
//! shares the question, not the owner's answers.
//!
//! A view is a top-level block owned by its creator (an `owner` tuple),
//! so it is private until shared, and every route goes through
//! `Access` like any other block. Title and trash use the generic block
//! routes; the query is written only through `set_query`, which
//! validates it (the generic PATCH refuses the `query` key).

use chrono::{DateTime, Utc};
use devotion_shared::DEFAULT_ENCRYPTION_TIER;
use devotion_shared::models::block::BlockType;
use devotion_shared::models::property::SemanticTag;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::blocks::{self, BlockRow};
use crate::db::semantic_index::{CmpOp, Condition, TextOp};
use crate::error::AppError;
use crate::services::permission_service::{self, PermissionGraph};
use crate::services::semantic_index_service::{self, MAX_QUERY_LIMIT, SemanticQuery};

/// Longest view title, as for any block title.
const MAX_TITLE_CHARS: usize = 512;

/// The wire shape of a cross-database query, shared by
/// `POST /api/global-query` and the `query` property of a saved view.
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
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct QuerySpec {
    pub tags: Vec<String>,
    #[serde(default)]
    pub conditions: Vec<ConditionSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ConditionSpec {
    pub kind: String,
    pub op: String,
    pub value: String,
}

/// Tags, trimmed; at least one, each known.
pub fn parse_tags<'a>(tags: impl Iterator<Item = &'a str>) -> Result<Vec<SemanticTag>, AppError> {
    let tags = tags
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .map(|t| t.parse::<SemanticTag>().map_err(AppError::ValidationError))
        .collect::<Result<Vec<_>, _>>()?;
    if tags.is_empty() {
        return Err(AppError::refused(
            "VALIDATION_ERROR_TAG_REQUIRED",
            "At least one semantic tag is required",
        ));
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

fn parse_condition(c: &ConditionSpec) -> Result<Condition, AppError> {
    let bad_op = || {
        AppError::ValidationError(format!(
            "Invalid operator '{}' for a {} condition",
            c.op, c.kind
        ))
    };
    match c.kind.as_str() {
        "date" => {
            let op = parse_cmp(&c.op).ok_or_else(bad_op)?;
            let v = DateTime::parse_from_rfc3339(&c.value)
                .map_err(|_| AppError::ValidationError(format!("Invalid date '{}'", c.value)))?
                .with_timezone(&Utc);
            Ok(Condition::Date(op, v))
        }
        // The decimal itself is checked by `semantic_index_service::validate`.
        "number" => Ok(Condition::Number(
            parse_cmp(&c.op).ok_or_else(bad_op)?,
            c.value.clone(),
        )),
        "text" => {
            let op = match c.op.as_str() {
                "eq" => TextOp::Eq,
                "ne" => TextOp::Ne,
                "contains" => TextOp::Contains,
                _ => return Err(bad_op()),
            };
            Ok(Condition::Text(op, c.value.clone()))
        }
        other => Err(AppError::ValidationError(format!(
            "Invalid condition kind '{other}' (expected date, number or text)"
        ))),
    }
}

impl QuerySpec {
    /// The validated query this spec asks: every tag known, every
    /// operator valid for its kind, every value well formed, and the
    /// condition cap respected.
    pub fn to_query(&self) -> Result<SemanticQuery, AppError> {
        let q = SemanticQuery {
            tags: parse_tags(self.tags.iter().map(String::as_str))?,
            conditions: self
                .conditions
                .iter()
                .map(parse_condition)
                .collect::<Result<Vec<_>, _>>()?,
            limit: self.limit.unwrap_or(MAX_QUERY_LIMIT),
        };
        semantic_index_service::validate(&q)?;
        Ok(q)
    }
}

fn check_title(title: &str) -> Result<(), AppError> {
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err(AppError::refused(
            "VALIDATION_ERROR_TITLE_TOO_LONG",
            "Title exceeds 512 characters",
        )
        .with("max", MAX_TITLE_CHARS));
    }
    Ok(())
}

fn spec_value(spec: &QuerySpec) -> Result<serde_json::Value, AppError> {
    spec.to_query()?;
    serde_json::to_value(spec)
        .map_err(|e| AppError::InternalError(format!("query serialization: {e}")))
}

/// Create a top-level view owned by `created_by`. Without a query it
/// starts with the global calendar's question (deadlines and events).
pub async fn create_view(
    pool: &PgPool,
    graph: &PermissionGraph,
    created_by: Uuid,
    title: Option<&str>,
    spec: Option<&QuerySpec>,
) -> Result<BlockRow, AppError> {
    let mut properties = BlockType::GlobalView.default_properties();
    if let Some(title) = title {
        check_title(title)?;
        properties["title"] = serde_json::Value::String(title.to_string());
    }
    if let Some(spec) = spec {
        properties["query"] = spec_value(spec)?;
    }
    let block = blocks::create_block(
        pool,
        "global-view",
        None,
        properties,
        DEFAULT_ENCRYPTION_TIER,
    )
    .await?;
    // Same posture as every other kind: a tuple failure leaves an
    // ownerless block, recoverable by the orphan backfill.
    if let Err(e) =
        permission_service::set_owner_on_create(pool, graph, block.id, block.parent_id, created_by)
            .await
    {
        tracing::error!("set_owner_on_create failed for view {}: {e:?}", block.id);
    }
    Ok(block)
}

/// The alive view `id`, or `NotFound` for any other kind of block.
pub async fn get_view(pool: &PgPool, id: Uuid) -> Result<BlockRow, AppError> {
    let block = blocks::get_block(pool, id).await?;
    if block.block_type != BlockType::GlobalView {
        return Err(AppError::NotFound(format!("Block {id} not found")));
    }
    Ok(block)
}

/// Replace the view's query. Only the `query` key is written: the
/// merge keeps the title and every other key.
pub async fn set_query(pool: &PgPool, id: Uuid, spec: &QuerySpec) -> Result<BlockRow, AppError> {
    get_view(pool, id).await?;
    let value = spec_value(spec)?;
    blocks::merge_block_properties(pool, id, serde_json::json!({ "query": value })).await
}

/// The query stored on a view, re-validated: a row written before a
/// rule tightened fails loudly instead of running half-understood.
pub fn stored_query(view: &BlockRow) -> Result<SemanticQuery, AppError> {
    let raw = view
        .properties
        .get("query")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let spec: QuerySpec = serde_json::from_value(raw)
        .map_err(|e| AppError::ValidationError(format!("Invalid saved query: {e}")))?;
    spec.to_query()
}
