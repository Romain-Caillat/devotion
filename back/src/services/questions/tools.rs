//! The read-only tools a model may call while answering a question.
//!
//! Every tool reads **as the person who asked**, through the chokepoints
//! the REST routes use for that person:
//! - databases: `semantic_index_service::readable_collections`;
//! - cross-database search: `semantic_index_service::answer` (readable
//!   collections, then every entry checked again);
//! - title search: `block_service::search_pages`, filtered by read role;
//! - a database's entries: read role on the database, then
//!   `view_service::list_filtered_entries` (hidden relations stripped,
//!   computed columns for this reader);
//! - one block: the linked-view gate, the read role, then
//!   `hide_unreadable_relations_one` and `with_computed_values`.
//!
//! What cannot be read answers exactly like what does not exist
//! (`NOT_FOUND`, one string for both). Every value goes through
//! `llm::redact` before it is written into a result: a protected value
//! becomes its preview or nothing, never its ciphertext.
//!
//! Model arguments are untrusted input: parsed, validated and capped
//! here; a bad argument comes back to the model as an error result.

use std::collections::HashMap;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use devotion_shared::models::block::BlockType;
use devotion_shared::models::property::SemanticTag;
use devotion_shared::models::view::{Filter, Sort, ViewConfig};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::blocks::{self, BlockRow};
use crate::db::semantic_index::{self as index_db, CmpOp, Condition, TextOp};
use crate::error::AppError;
use crate::services::compute_service::{self, Viewer};
use crate::services::export_markdown::{self, LinkResolver};
use crate::services::llm::redact;
use crate::services::llm::types::{ToolCall, ToolSpec};
use crate::services::permission_service::{self, Relation};
use crate::services::protected_value;
use crate::services::semantic_index_service::{self, SemanticQuery};
use crate::services::{
    block_service, collection_service, linked_view_service, view_service, visibility_service,
    widget_service,
};

/// Most matches one search returns to the model.
pub const MAX_MATCHES: usize = 30;
/// Most title hits one title search returns.
pub const MAX_TITLE_HITS: usize = 20;
/// Most entries one read of a database returns.
pub const MAX_ENTRIES: usize = 25;
/// Most databases the list returns.
pub const MAX_DATABASES: usize = 100;
/// Longest text value, in characters, inside a result.
const MAX_VALUE_CHARS: usize = 400;
/// Longest page body, in characters.
const MAX_BODY_CHARS: usize = 6000;
/// Longest tool result, in characters: past it the result is cut and
/// says so.
pub const MAX_RESULT_CHARS: usize = 16_000;

/// The one answer for "does not exist" and "cannot be read".
pub const NOT_FOUND: &str = r#"{"error":"not_found"}"#;

/// A block the answer may cite: something a tool returned during this
/// question, so the asking person can read it.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Citation {
    pub id: Uuid,
    pub title: String,
    /// `entry`, `page` or `database`.
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub database_id: Option<Uuid>,
}

/// intelligence/work-in-my-space — the hand-off from a question to a
/// task. Only offered to questions; the loop stops at it. It carries no
/// request: the task starts from the person's own words, never from
/// text the model wrote (a page it read could have written it).
pub const START_TASK: &str = "start_task";

pub fn start_task_spec() -> ToolSpec {
    ToolSpec {
        name: START_TASK.into(),
        description: "Call this alone, instead of answering, when the person asks you to create, change, sort, fill in or write something in their space rather than asking a question about it.".into(),
        parameters: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
    }
}

pub fn specs() -> Vec<ToolSpec> {
    vec![
        ToolSpec {
            name: "list_databases".into(),
            description: "List the databases the person can read, with their columns (name, type, semantic tags, select options). Start here to know what exists.".into(),
            parameters: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        },
        ToolSpec {
            name: "search".into(),
            description: "Search every database at once by the meaning of a column. kind=date (deadlines and events; use from/to, ISO dates), amount (use min/max), place, person or status (use contains). Returns matching entries with the matched value.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["date", "amount", "place", "person", "status"] },
                    "from": { "type": "string", "description": "date kind: on or after this ISO date" },
                    "to": { "type": "string", "description": "date kind: on or before this ISO date" },
                    "min": { "type": "number", "description": "amount kind: at least" },
                    "max": { "type": "number", "description": "amount kind: at most" },
                    "contains": { "type": "string", "description": "place, person or status kind: text contained" }
                },
                "required": ["kind"],
                "additionalProperties": false
            }),
        },
        ToolSpec {
            name: "search_titles".into(),
            description: "Find pages and database entries whose title contains a text. Use it first when a subject comes up, and before creating anything, to find what already exists.".into(),
            parameters: json!({
                "type": "object",
                "properties": { "text": { "type": "string" } },
                "required": ["text"],
                "additionalProperties": false
            }),
        },
        ToolSpec {
            name: "read_entries".into(),
            description: format!(
                "Read the entries of one database (at most {MAX_ENTRIES}), optionally filtered and sorted. filters: [{{property, operator, value}}] with operator one of equals, not_equals, contains, not_contains, starts_with, ends_with, gt, gte, lt, lte, before, after, on_or_before, on_or_after, is_empty, is_not_empty, contains_any, contains_all. sorts: [{{property, direction: asc|desc}}]."
            ),
            parameters: json!({
                "type": "object",
                "properties": {
                    "databaseId": { "type": "string" },
                    "filters": { "type": "array", "items": { "type": "object" } },
                    "sorts": { "type": "array", "items": { "type": "object" } },
                    "limit": { "type": "integer", "minimum": 1, "maximum": MAX_ENTRIES }
                },
                "required": ["databaseId"],
                "additionalProperties": false
            }),
        },
        ToolSpec {
            name: "read_block".into(),
            description: "Read one page, database entry, database or dashboard by id: its title, its values and its text, or the widgets of a dashboard (never the live data they show).".into(),
            parameters: json!({
                "type": "object",
                "properties": { "id": { "type": "string" } },
                "required": ["id"],
                "additionalProperties": false
            }),
        },
    ]
}

/// One question's tool runner: who asks, and what they were shown.
pub struct Tools<'a> {
    pool: &'a PgPool,
    viewer: &'a Viewer,
    /// Blocks returned to the model so far: the only ones the answer may
    /// cite.
    pub seen: HashMap<Uuid, Citation>,
}

fn error(code: &str) -> String {
    json!({ "error": code }).to_string()
}

fn invalid(detail: impl std::fmt::Display) -> String {
    json!({ "error": "invalid_arguments", "detail": detail.to_string() }).to_string()
}

/// A title as a model may see it. Titles are clear text; should one ever
/// hold a protected envelope, only its preview goes out.
fn safe_title(raw: Option<&Value>) -> String {
    match raw {
        Some(Value::String(s)) => {
            if s.trim_start().starts_with('{')
                && let Ok(v) = serde_json::from_str::<Value>(s)
                && (protected_value::is_envelope(&v) || v.get("redacted").is_some())
            {
                return redact::prompt_value(&v)
                    .and_then(|p| p.as_str().map(str::to_string))
                    .unwrap_or_default();
            }
            s.clone()
        }
        Some(v) => redact::prompt_value(v)
            .and_then(|p| p.as_str().map(str::to_string))
            .unwrap_or_default(),
        None => String::new(),
    }
}

fn title_of(row: &BlockRow) -> String {
    safe_title(row.properties.get("title"))
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push('…');
    out
}

/// Long strings cut, recursively.
fn shorten(v: Value) -> Value {
    match v {
        Value::String(s) => Value::String(truncate_chars(&s, MAX_VALUE_CHARS)),
        Value::Array(items) => Value::Array(items.into_iter().map(shorten).collect()),
        Value::Object(obj) => {
            Value::Object(obj.into_iter().map(|(k, v)| (k, shorten(v))).collect())
        }
        other => other,
    }
}

/// A result as the model receives it, cut to `MAX_RESULT_CHARS`.
fn finish(v: Value) -> String {
    let text = v.to_string();
    if text.chars().count() <= MAX_RESULT_CHARS {
        return text;
    }
    let cut: String = text.chars().take(MAX_RESULT_CHARS).collect();
    format!("{cut}… [result cut: ask for fewer items]")
}

fn parse_id(v: Option<&Value>) -> Option<Uuid> {
    v.and_then(Value::as_str)
        .and_then(|s| Uuid::parse_str(s.trim()).ok())
}

/// `YYYY-MM-DD` or RFC 3339. A bare day as an upper bound covers the
/// whole day.
fn parse_date(s: &str, upper: bool) -> Option<(CmpOp, DateTime<Utc>)> {
    let s = s.trim();
    if let Ok(d) = DateTime::parse_from_rfc3339(s) {
        return Some((
            if upper { CmpOp::Lte } else { CmpOp::Gte },
            d.with_timezone(&Utc),
        ));
    }
    let day = NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()?;
    let start = day.and_hms_opt(0, 0, 0)?.and_utc();
    Some(if upper {
        (CmpOp::Lt, start + Duration::days(1))
    } else {
        (CmpOp::Gte, start)
    })
}

fn number_bound(v: &Value) -> Option<String> {
    match v {
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) => s
            .trim()
            .parse::<rust_decimal::Decimal>()
            .ok()
            .map(|d| d.to_string()),
        _ => None,
    }
}

struct NoLinks;

impl LinkResolver for NoLinks {
    fn file(&self, _: Uuid) -> Option<String> {
        None
    }
    fn block(&self, _: Uuid) -> Option<(String, String)> {
        None
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchArgs {
    kind: String,
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    min: Option<Value>,
    #[serde(default)]
    max: Option<Value>,
    #[serde(default)]
    contains: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReadEntriesArgs {
    database_id: String,
    #[serde(default)]
    filters: Vec<Filter>,
    #[serde(default)]
    sorts: Vec<Sort>,
    #[serde(default)]
    limit: Option<usize>,
}

impl<'a> Tools<'a> {
    pub fn new(pool: &'a PgPool, viewer: &'a Viewer) -> Self {
        Self {
            pool,
            viewer,
            seen: HashMap::new(),
        }
    }

    /// Run one call. Never fails: every problem is a result the model
    /// reads.
    pub async fn run(&mut self, call: &ToolCall) -> String {
        let outcome = match call.name.as_str() {
            "list_databases" => self.list_databases().await,
            "search" => match serde_json::from_value::<SearchArgs>(call.arguments.clone()) {
                Ok(a) => self.search(a).await,
                Err(e) => Ok(invalid(e)),
            },
            "search_titles" => match call.arguments.get("text").and_then(Value::as_str) {
                Some(text) => self.search_titles(text).await,
                None => Ok(invalid("text is required")),
            },
            "read_entries" => {
                match serde_json::from_value::<ReadEntriesArgs>(call.arguments.clone()) {
                    Ok(a) => self.read_entries(a).await,
                    Err(e) => Ok(invalid(e)),
                }
            }
            "read_block" => match parse_id(call.arguments.get("id")) {
                Some(id) => self.read_block(id).await,
                None => Ok(NOT_FOUND.to_string()),
            },
            _ => Ok(error("unknown_tool")),
        };
        outcome.unwrap_or_else(|e| {
            tracing::warn!(tool = %call.name, "question tool failed: {e:?}");
            error("unavailable")
        })
    }

    async fn can_read(&self, id: Uuid) -> bool {
        permission_service::ensure_role(
            &self.viewer.graph,
            &self.viewer.caller,
            id,
            Relation::Viewer,
        )
        .await
        .is_ok()
    }

    fn remember(&mut self, id: Uuid, title: &str, kind: &'static str, database_id: Option<Uuid>) {
        self.seen.entry(id).or_insert_with(|| Citation {
            id,
            title: title.to_string(),
            kind,
            database_id,
        });
    }

    fn describe_database(&mut self, id: Uuid, properties: &Value) -> Value {
        let title = safe_title(properties.get("title"));
        self.remember(id, &title, "database", None);
        let columns: Vec<Value> = collection_service::parse_schema(properties)
            .map(|schema| {
                schema
                    .into_iter()
                    .map(|p| {
                        let mut c = Map::new();
                        c.insert("name".into(), json!(p.name));
                        c.insert("type".into(), json!(p.property_type));
                        if !p.semantic_tags.is_empty() {
                            c.insert("tags".into(), json!(p.semantic_tags));
                        }
                        if !p.options.is_empty() {
                            let labels: Vec<&str> =
                                p.options.iter().map(|o| o.name.as_str()).collect();
                            c.insert("options".into(), json!(labels));
                        }
                        if p.protection.is_some() {
                            // Its values never leave the person's devices.
                            c.insert("protected".into(), json!(true));
                        }
                        Value::Object(c)
                    })
                    .collect()
            })
            .unwrap_or_default();
        json!({ "id": id, "title": title, "columns": columns })
    }

    async fn list_databases(&mut self) -> Result<String, AppError> {
        let readable = semantic_index_service::readable_collections(self.pool, self.viewer).await?;
        let total = readable.len();
        let rows = index_db::alive_collection_properties(self.pool, &readable).await?;
        let databases: Vec<Value> = rows
            .iter()
            .take(MAX_DATABASES)
            .map(|(id, props)| self.describe_database(*id, props))
            .collect();
        Ok(finish(
            json!({ "databases": databases, "truncated": total > MAX_DATABASES }),
        ))
    }

    async fn search(&mut self, a: SearchArgs) -> Result<String, AppError> {
        let (tags, text_kind) = match a.kind.as_str() {
            "date" => (vec![SemanticTag::IsDeadline, SemanticTag::IsEvent], false),
            "amount" => (vec![SemanticTag::IsAmount], false),
            "place" => (vec![SemanticTag::IsLocation], true),
            "person" => (vec![SemanticTag::IsPerson], true),
            "status" => (vec![SemanticTag::IsStatus], true),
            other => return Ok(invalid(format!("unknown kind '{other}'"))),
        };
        let mut conditions = Vec::new();
        for (bound, upper) in [(&a.from, false), (&a.to, true)] {
            let Some(s) = bound else { continue };
            if a.kind != "date" {
                return Ok(invalid("from/to apply to kind=date"));
            }
            let Some((op, d)) = parse_date(s, upper) else {
                return Ok(invalid(format!("invalid date '{s}'")));
            };
            conditions.push(Condition::Date(op, d));
        }
        for (bound, op) in [(&a.min, CmpOp::Gte), (&a.max, CmpOp::Lte)] {
            let Some(v) = bound else { continue };
            if a.kind != "amount" {
                return Ok(invalid("min/max apply to kind=amount"));
            }
            let Some(n) = number_bound(v) else {
                return Ok(invalid(format!("invalid number {v}")));
            };
            conditions.push(Condition::Number(op, n));
        }
        if let Some(text) = a
            .contains
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            if !text_kind {
                return Ok(invalid("contains applies to kind=place, person or status"));
            }
            conditions.push(Condition::Text(TextOp::Contains, truncate_chars(text, 200)));
        }
        let q = SemanticQuery {
            tags,
            conditions,
            limit: MAX_MATCHES as i64,
        };
        let result = match semantic_index_service::answer(self.pool, self.viewer, &q).await {
            Ok(r) => r,
            Err(e) if e.as_refusal().is_some() || matches!(e, AppError::ValidationError(_)) => {
                return Ok(invalid("invalid search"));
            }
            Err(e) => return Err(e),
        };
        let db_titles: HashMap<Uuid, String> = result
            .databases
            .iter()
            .map(|d| (d.id, safe_title(Some(&Value::String(d.title.clone())))))
            .collect();
        let mut matches = Vec::new();
        for m in &result.matches {
            let title = safe_title(Some(&Value::String(m.entry_title.clone())));
            let database = db_titles.get(&m.database_id).cloned().unwrap_or_default();
            self.remember(m.entry_id, &title, "entry", Some(m.database_id));
            self.remember(m.database_id, &database, "database", None);
            let value = m
                .value_date
                .map(|d| json!(d.to_rfc3339()))
                .or_else(|| m.value_number.clone().map(Value::String))
                .or_else(|| {
                    m.value_text
                        .as_deref()
                        .map(|t| json!(truncate_chars(t, MAX_VALUE_CHARS)))
                })
                .unwrap_or(Value::Null);
            matches.push(json!({
                "entryId": m.entry_id,
                "title": title,
                "databaseId": m.database_id,
                "database": database,
                "column": m.property,
                "tag": m.tag,
                "value": value,
            }));
        }
        Ok(finish(
            json!({ "matches": matches, "truncated": result.truncated }),
        ))
    }

    async fn search_titles(&mut self, text: &str) -> Result<String, AppError> {
        let text = truncate_chars(text.trim(), 200);
        if text.is_empty() {
            return Ok(invalid("text is required"));
        }
        let rows = block_service::search_titles(self.pool, &text, &["page", "dashboard"]).await?;
        let mut hits = Vec::new();
        for row in rows {
            if hits.len() >= MAX_TITLE_HITS {
                break;
            }
            if self.can_read(row.id).await {
                hits.push(row);
            }
        }
        let parents: Vec<Uuid> = hits.iter().filter_map(|r| r.parent_id).collect();
        let collections: std::collections::HashSet<Uuid> =
            blocks::list_block_properties_by_ids(self.pool, &parents)
                .await?
                .into_iter()
                .filter(|(_, ty, _)| *ty == BlockType::Collection.to_string())
                .map(|(id, _, _)| id)
                .collect();
        let mut results = Vec::new();
        for row in &hits {
            let title = title_of(row);
            let database = row.parent_id.filter(|p| collections.contains(p));
            let kind = match row.block_type {
                BlockType::Dashboard => "dashboard",
                _ if database.is_some() => "entry",
                _ => "page",
            };
            self.remember(row.id, &title, kind, database);
            let mut r = json!({ "id": row.id, "title": title, "kind": kind });
            if let Some(d) = database {
                r["databaseId"] = json!(d);
            }
            results.push(r);
        }
        Ok(finish(json!({ "results": results })))
    }

    /// An entry's values for a prompt: redacted, long texts cut, the
    /// `dav` key and anything that is not a value left out.
    fn entry_values(row: &BlockRow) -> Value {
        let values = row
            .properties
            .get("values")
            .cloned()
            .unwrap_or_else(|| json!({}));
        shorten(redact::prompt_properties(&values))
    }

    async fn read_entries(&mut self, a: ReadEntriesArgs) -> Result<String, AppError> {
        let Some(id) = Uuid::parse_str(a.database_id.trim()).ok() else {
            return Ok(NOT_FOUND.to_string());
        };
        if !self.can_read(id).await {
            return Ok(NOT_FOUND.to_string());
        }
        let collection = match blocks::get_block(self.pool, id).await {
            Ok(c) if c.block_type == BlockType::Collection => c,
            Ok(_) | Err(AppError::NotFound(_)) => return Ok(NOT_FOUND.to_string()),
            Err(e) => return Err(e),
        };
        if a.filters.len() > semantic_index_service::MAX_CONDITIONS || a.sorts.len() > 4 {
            return Ok(invalid("too many filters or sorts"));
        }
        let config = ViewConfig {
            filters: a.filters,
            sorts: a.sorts,
            ..ViewConfig::default()
        };
        let rows =
            match view_service::list_filtered_entries(self.pool, self.viewer, id, &config).await {
                Ok(rows) => rows,
                Err(AppError::NotFound(_)) => return Ok(NOT_FOUND.to_string()),
                Err(e @ (AppError::ValidationError(_) | AppError::Refused(_))) => {
                    let detail = match &e {
                        AppError::ValidationError(m) => m.clone(),
                        other => other
                            .as_refusal()
                            .map(|r| r.code.to_string())
                            .unwrap_or_default(),
                    };
                    return Ok(invalid(detail));
                }
                Err(e) => return Err(e),
            };
        let database = self.describe_database(id, &collection.properties);
        let limit = a.limit.unwrap_or(MAX_ENTRIES).clamp(1, MAX_ENTRIES);
        let total = rows.len();
        let mut entries = Vec::new();
        for row in rows.iter().take(limit) {
            let title = title_of(row);
            self.remember(row.id, &title, "entry", Some(id));
            entries
                .push(json!({ "id": row.id, "title": title, "values": Self::entry_values(row) }));
        }
        Ok(finish(json!({
            "database": { "id": id, "title": database["title"], "columns": database["columns"] },
            "total": total,
            "entries": entries,
            "truncated": total > limit,
        })))
    }

    fn body_text(row: &BlockRow) -> Option<String> {
        let content =
            redact::prompt_properties(&json!({ "content": row.properties.get("content")? }));
        let text = export_markdown::to_markdown(&content["content"], &NoLinks);
        let text = text.trim();
        (!text.is_empty()).then(|| truncate_chars(text, MAX_BODY_CHARS))
    }

    async fn read_block(&mut self, id: Uuid) -> Result<String, AppError> {
        // Same order as the REST block routes: the linked-view gate
        // before the role, so an unreadable linked view is not found.
        if linked_view_service::ensure_readable_id(
            self.pool,
            &self.viewer.graph,
            &self.viewer.caller,
            id,
        )
        .await
        .is_err()
            || !self.can_read(id).await
        {
            return Ok(NOT_FOUND.to_string());
        }
        let row = match blocks::get_block(self.pool, id).await {
            Ok(r) => r,
            Err(AppError::NotFound(_)) => return Ok(NOT_FOUND.to_string()),
            Err(e) => return Err(e),
        };
        match row.block_type {
            BlockType::Collection => {
                let d = self.describe_database(id, &row.properties);
                Ok(finish(
                    json!({ "kind": "database", "id": id, "title": d["title"], "columns": d["columns"] }),
                ))
            }
            BlockType::Page => {
                let parent = match row.parent_id {
                    Some(p) => match blocks::get_block(self.pool, p).await {
                        Ok(b) if b.block_type == BlockType::Collection => Some(b),
                        _ => None,
                    },
                    None => None,
                };
                let row = visibility_service::hide_unreadable_relations_one(
                    self.pool,
                    &self.viewer.graph,
                    &self.viewer.caller,
                    row,
                )
                .await?;
                let title = title_of(&row);
                let body = Self::body_text(&row);
                match parent {
                    Some(db) => {
                        let row =
                            compute_service::with_computed_values(self.pool, self.viewer, row)
                                .await?;
                        let database = safe_title(db.properties.get("title"));
                        self.remember(id, &title, "entry", Some(db.id));
                        self.remember(db.id, &database, "database", None);
                        Ok(finish(json!({
                            "kind": "entry",
                            "id": id,
                            "title": title,
                            "database": { "id": db.id, "title": database },
                            "values": Self::entry_values(&row),
                            "text": body,
                        })))
                    }
                    None => {
                        self.remember(id, &title, "page", None);
                        Ok(finish(
                            json!({ "kind": "page", "id": id, "title": title, "text": body }),
                        ))
                    }
                }
            }
            BlockType::Dashboard => {
                let title = title_of(&row);
                self.remember(id, &title, "dashboard", None);
                let layout = widget_service::read_layout(&row);
                let widgets =
                    widget_service::describe_widgets(self.pool, self.viewer, &layout).await?;
                Ok(finish(
                    json!({ "kind": "dashboard", "id": id, "title": title, "widgets": widgets }),
                ))
            }
            _ => Ok(error("unsupported_kind")),
        }
    }
}
