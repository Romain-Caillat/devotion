//! The assistant's write tools, and the risk rule that decides which run
//! alone and which wait for the person.
//!
//! - **Creating runs alone**: a database and its columns, a page with
//!   text, a single sure entry.
//! - **A batch of entries waits for a review** (`Pending::Review`): every
//!   row in a table, doubtful values and ambiguous dates flagged; the
//!   person corrects, then creates. A date the model was not sure of is
//!   never stored as a guess: it stays empty until the person types it.
//! - **Changing what exists waits for "Approve"** (`Pending::Validation`):
//!   values of existing entries, columns added to an existing database.
//!   What this task created itself it may change freely.
//! - Never a deletion, never a protected column, always with the rights
//!   of the person (Editor on the target, the linked-view gate first, so
//!   what they cannot write answers like what does not exist).
//!
//! Every write is idempotent, so a task resumed after a restart never
//! duplicates: blocks get ids derived from the task and the model's call
//! (`derived_id`), and the change is recorded (`assistant_task_changes`)
//! before it is made, keeping the first `before` on a replay.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use devotion_shared::models::block::BlockType;
use devotion_shared::models::property::{Property, PropertyType, SelectOption};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use super::{Link, Pending, ReviewColumn, ReviewRow, ValidationChange, ValidationItem};
use crate::db::assistant as store;
use crate::db::blocks::{self, BlockRow, NewBlockIdentity};
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::compute_service::Viewer;
use crate::services::import_markdown::{self, Links, Target};
use crate::services::llm::redact;
use crate::services::llm::types::{ToolCall, ToolSpec};
use crate::services::permission_service::{self, Relation};
use crate::services::{block_service, collection_service, linked_view_service};

pub const MAX_COLUMNS: usize = 30;
pub const MAX_OPTIONS: usize = 50;
pub const MAX_ROWS: usize = 200;
pub const MAX_UPDATES: usize = 100;
pub const MAX_TITLE_CHARS: usize = 200;
pub const MAX_PAGE_CHARS: usize = 50_000;
pub const MAX_PLAN_STEPS: usize = 12;

pub const SHARE_PLAN: &str = "share_plan";
pub const CREATE_DATABASE: &str = "create_database";
pub const ADD_COLUMNS: &str = "add_columns";
pub const CREATE_ENTRIES: &str = "create_entries";
pub const UPDATE_ENTRIES: &str = "update_entries";
pub const CREATE_PAGE: &str = "create_page";

pub fn is_write_tool(name: &str) -> bool {
    matches!(
        name,
        SHARE_PLAN | CREATE_DATABASE | ADD_COLUMNS | CREATE_ENTRIES | UPDATE_ENTRIES | CREATE_PAGE
    )
}

/// The column types the assistant may create.
const TYPES: &str = "text, number, date, boolean, select, multi-select";

fn column_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": { "type": "string" },
            "type": { "type": "string", "enum": ["text", "number", "date", "boolean", "select", "multi-select"] },
            "options": { "type": "array", "items": { "type": "string" }, "description": "select and multi-select: the choices" }
        },
        "required": ["name", "type"],
        "additionalProperties": false
    })
}

pub fn specs() -> Vec<ToolSpec> {
    vec![
        ToolSpec {
            name: SHARE_PLAN.into(),
            description: "Tell the person your plan before acting: a few short steps, in their language. Call it first, and again if the plan changes.".into(),
            parameters: json!({
                "type": "object",
                "properties": { "steps": { "type": "array", "items": { "type": "string" } } },
                "required": ["steps"],
                "additionalProperties": false
            }),
        },
        ToolSpec {
            name: CREATE_DATABASE.into(),
            description: format!(
                "Create a new database with its columns (types: {TYPES}). Every entry has a title, which is not a column. parentPageId: put it inside that page (optional)."
            ),
            parameters: json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "parentPageId": { "type": "string" },
                    "columns": { "type": "array", "items": column_schema() }
                },
                "required": ["title", "columns"],
                "additionalProperties": false
            }),
        },
        ToolSpec {
            name: ADD_COLUMNS.into(),
            description: "Add columns to a database. On a database this task did not create, the person approves first.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "databaseId": { "type": "string" },
                    "columns": { "type": "array", "items": column_schema() }
                },
                "required": ["databaseId", "columns"],
                "additionalProperties": false
            }),
        },
        ToolSpec {
            name: CREATE_ENTRIES.into(),
            description: format!(
                "Create entries in a database (at most {MAX_ROWS}). values: column name → value (date: YYYY-MM-DD only when day, month AND year are certain; otherwise the text exactly as written, and the column listed in uncertain). uncertain: columns whose value you are not sure of. Several rows, or any uncertain value, are shown to the person to check before anything is created."
            ),
            parameters: json!({
                "type": "object",
                "properties": {
                    "databaseId": { "type": "string" },
                    "rows": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "title": { "type": "string" },
                                "values": { "type": "object" },
                                "uncertain": { "type": "array", "items": { "type": "string" } }
                            },
                            "required": ["values"],
                            "additionalProperties": false
                        }
                    }
                },
                "required": ["databaseId", "rows"],
                "additionalProperties": false
            }),
        },
        ToolSpec {
            name: UPDATE_ENTRIES.into(),
            description: format!(
                "Change the title or values of existing entries (at most {MAX_UPDATES}). values: column name → new value (null empties it). The person approves before anything changes, except on entries this task created."
            ),
            parameters: json!({
                "type": "object",
                "properties": {
                    "updates": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "entryId": { "type": "string" },
                                "title": { "type": "string" },
                                "values": { "type": "object" }
                            },
                            "required": ["entryId"],
                            "additionalProperties": false
                        }
                    }
                },
                "required": ["updates"],
                "additionalProperties": false
            }),
        },
        ToolSpec {
            name: CREATE_PAGE.into(),
            description: "Create a new page with a title and a text written in Markdown. parentPageId: put it inside that page (optional).".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "markdown": { "type": "string" },
                    "parentPageId": { "type": "string" }
                },
                "required": ["title", "markdown"],
                "additionalProperties": false
            }),
        },
    ]
}

/// Who acts, in which task, with which model (for the journal).
pub struct Ctx<'a> {
    pub pool: &'a PgPool,
    pub viewer: &'a Viewer,
    pub user_id: Uuid,
    pub task_id: Uuid,
    pub model_id: &'a str,
}

/// What a write tool call came to.
pub enum Outcome {
    /// Done (or refused): this result goes back to the model, these
    /// links to the timeline.
    Done { result: String, links: Vec<Link> },
    /// Waits for the person.
    Ask(Pending),
}

fn result(v: Value) -> String {
    v.to_string()
}

fn invalid(detail: impl std::fmt::Display) -> Outcome {
    Outcome::Done {
        result: result(json!({ "error": "invalid_arguments", "detail": detail.to_string() })),
        links: vec![],
    }
}

fn not_found() -> Outcome {
    Outcome::Done {
        result: crate::services::questions::tools::NOT_FOUND.to_string(),
        links: vec![],
    }
}

fn failed(code: &str) -> Outcome {
    Outcome::Done {
        result: result(json!({ "error": code })),
        links: vec![],
    }
}

/// The id a block created by `key` in `task` gets: the same on every
/// replay of the same call.
pub fn derived_id(task: Uuid, key: &str) -> Uuid {
    Uuid::new_v5(&task, key.as_bytes())
}

fn title_of(row: &BlockRow) -> String {
    match row.properties.get("title") {
        Some(Value::String(s)) => s.clone(),
        Some(v) => redact::prompt_value(v)
            .and_then(|p| p.as_str().map(str::to_string))
            .unwrap_or_default(),
        None => String::new(),
    }
}

fn clean_title(raw: &str) -> Result<String, String> {
    let t = raw.trim();
    if t.chars().count() > MAX_TITLE_CHARS || t.chars().any(char::is_control) {
        return Err(format!(
            "title must be at most {MAX_TITLE_CHARS} characters"
        ));
    }
    Ok(t.to_string())
}

/// Editor rights on `id`, the linked-view gate first.
async fn can_write(ctx: &Ctx<'_>, id: Uuid) -> bool {
    linked_view_service::ensure_readable_id(ctx.pool, &ctx.viewer.graph, &ctx.viewer.caller, id)
        .await
        .is_ok()
        && permission_service::ensure_role(
            &ctx.viewer.graph,
            &ctx.viewer.caller,
            id,
            Relation::Editor,
        )
        .await
        .is_ok()
}

/// An alive database the person may write, or `None` (as if missing).
pub(super) async fn writable_database(
    ctx: &Ctx<'_>,
    id: Uuid,
) -> Result<Option<BlockRow>, AppError> {
    if !can_write(ctx, id).await {
        return Ok(None);
    }
    match blocks::get_block(ctx.pool, id).await {
        Ok(row) if row.block_type == BlockType::Collection => Ok(Some(row)),
        Ok(_) | Err(AppError::NotFound(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

async fn writable_page(ctx: &Ctx<'_>, id: Uuid) -> Result<bool, AppError> {
    if !can_write(ctx, id).await {
        return Ok(false);
    }
    match blocks::get_block(ctx.pool, id).await {
        Ok(row) => Ok(row.block_type == BlockType::Page),
        Err(AppError::NotFound(_)) => Ok(false),
        Err(e) => Err(e),
    }
}

async fn journal(ctx: &Ctx<'_>, action: &str, object: Option<Uuid>, blocks: &[Uuid]) {
    audit_service::record(
        ctx.pool,
        AuditEvent::AssistantActed,
        Actor::user(ctx.user_id),
        object,
        json!({
            "taskId": ctx.task_id,
            "model": ctx.model_id,
            "action": action,
            "count": blocks.len(),
            "blockIds": blocks.iter().take(20).collect::<Vec<_>>(),
        }),
    )
    .await;
}

fn link(
    id: Uuid,
    title: &str,
    kind: &'static str,
    database_id: Option<Uuid>,
    change: &'static str,
) -> Link {
    Link {
        id,
        title: title.to_string(),
        kind: kind.to_string(),
        database_id,
        change: change.to_string(),
    }
}

// ---------------------------------------------------------------- columns

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ColumnArg {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub options: Vec<String>,
}

/// A column as it will be created: type checked, name trimmed, options
/// deduplicated.
fn check_columns(cols: Vec<ColumnArg>) -> Result<Vec<(String, PropertyType, Vec<String>)>, String> {
    if cols.len() > MAX_COLUMNS {
        return Err(format!("at most {MAX_COLUMNS} columns"));
    }
    let mut out: Vec<(String, PropertyType, Vec<String>)> = Vec::new();
    for c in cols {
        let name = c.name.trim().to_string();
        if name.is_empty() || name.eq_ignore_ascii_case("title") {
            return Err("a column needs a name other than Title (every entry has a title)".into());
        }
        if out
            .iter()
            .any(|(n, _, _)| n.to_lowercase() == name.to_lowercase())
        {
            return Err(format!("column '{name}' twice"));
        }
        let kind = match c.kind.trim() {
            "text" => PropertyType::Text,
            "number" => PropertyType::Number,
            "date" => PropertyType::Date,
            "boolean" | "checkbox" => PropertyType::Boolean,
            "select" => PropertyType::Select,
            "multi-select" | "multi_select" | "multiselect" => PropertyType::MultiSelect,
            other => return Err(format!("unknown column type '{other}' (use {TYPES})")),
        };
        let mut options: Vec<String> = Vec::new();
        if matches!(kind, PropertyType::Select | PropertyType::MultiSelect) {
            for o in c.options {
                let o = o.trim().to_string();
                if !o.is_empty() && !options.contains(&o) {
                    options.push(o);
                }
            }
            options.truncate(MAX_OPTIONS);
        }
        out.push((name, kind, options));
    }
    Ok(out)
}

fn option_list(task: Uuid, column: &str, names: &[String]) -> Vec<SelectOption> {
    names
        .iter()
        .map(|n| SelectOption {
            id: derived_id(task, &format!("option/{column}/{n}")),
            name: n.clone(),
            color: None,
        })
        .collect()
}

/// Add the columns missing from `database` (a replay finds some there).
async fn add_missing_columns(
    ctx: &Ctx<'_>,
    database: Uuid,
    columns: &[(String, PropertyType, Vec<String>)],
) -> Result<(), AppError> {
    let row = blocks::get_block(ctx.pool, database).await?;
    let existing: HashSet<String> = collection_service::parse_schema(&row.properties)?
        .into_iter()
        .map(|p| p.name.to_lowercase())
        .collect();
    for (name, kind, options) in columns {
        if existing.contains(&name.to_lowercase()) {
            continue;
        }
        let wire = serde_json::to_value(kind)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "text".into());
        collection_service::add_property(
            ctx.pool,
            database,
            name,
            &wire,
            vec![],
            vec![],
            vec![],
            option_list(ctx.task_id, name, options),
            None,
            None,
            None,
        )
        .await?;
    }
    Ok(())
}

fn describe_columns(schema: &[Property]) -> Vec<Value> {
    schema
        .iter()
        .filter(|p| !p.name.eq_ignore_ascii_case("title"))
        .map(|p| {
            json!({
                "name": p.name,
                "type": p.property_type,
                "options": p.options.iter().map(|o| o.name.clone()).collect::<Vec<_>>(),
            })
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateDatabaseArgs {
    title: String,
    #[serde(default)]
    parent_page_id: Option<String>,
    #[serde(default)]
    columns: Vec<ColumnArg>,
}

async fn create_database(ctx: &Ctx<'_>, call: &ToolCall) -> Result<Outcome, AppError> {
    let a: CreateDatabaseArgs = match serde_json::from_value(call.arguments.clone()) {
        Ok(a) => a,
        Err(e) => return Ok(invalid(e)),
    };
    let title = match clean_title(&a.title) {
        Ok(t) if !t.is_empty() => t,
        Ok(_) => return Ok(invalid("a database needs a title")),
        Err(e) => return Ok(invalid(e)),
    };
    let columns = match check_columns(a.columns) {
        Ok(c) => c,
        Err(e) => return Ok(invalid(e)),
    };
    let parent = match a
        .parent_page_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(s) => match Uuid::parse_str(s) {
            Ok(id) if writable_page(ctx, id).await? => Some(id),
            _ => return Ok(not_found()),
        },
    };
    let id = derived_id(ctx.task_id, &format!("{}/database", call.id));
    store::record_change(
        ctx.pool,
        ctx.task_id,
        &call.id,
        id,
        "created_database",
        None,
        Some(&json!({ "title": title })),
    )
    .await?;
    let (row, _) = collection_service::create_database_as(
        ctx.pool,
        NewBlockIdentity {
            id: Some(id),
            created_by: Some(ctx.user_id),
        },
        &ctx.viewer.graph,
        parent,
    )
    .await?;
    block_service::update_block_properties(
        ctx.pool,
        row.id,
        json!({ "title": title }),
        ctx.user_id,
    )
    .await?;
    add_missing_columns(ctx, row.id, &columns).await?;
    journal(ctx, CREATE_DATABASE, Some(row.id), &[row.id]).await;
    let schema =
        collection_service::parse_schema(&blocks::get_block(ctx.pool, row.id).await?.properties)?;
    Ok(Outcome::Done {
        result: result(
            json!({ "databaseId": row.id, "title": title, "columns": describe_columns(&schema) }),
        ),
        links: vec![link(row.id, &title, "database", None, "created")],
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AddColumnsArgs {
    database_id: String,
    columns: Vec<ColumnArg>,
}

async fn add_columns(ctx: &Ctx<'_>, call: &ToolCall, approved: bool) -> Result<Outcome, AppError> {
    let a: AddColumnsArgs = match serde_json::from_value(call.arguments.clone()) {
        Ok(a) => a,
        Err(e) => return Ok(invalid(e)),
    };
    let Some(database_id) = Uuid::parse_str(a.database_id.trim()).ok() else {
        return Ok(not_found());
    };
    let Some(database) = writable_database(ctx, database_id).await? else {
        return Ok(not_found());
    };
    let columns = match check_columns(a.columns) {
        Ok(c) if !c.is_empty() => c,
        Ok(_) => return Ok(invalid("no column to add")),
        Err(e) => return Ok(invalid(e)),
    };
    let schema = collection_service::parse_schema(&database.properties)?;
    if let Some((name, _, _)) = columns.iter().find(|(n, _, _)| {
        schema
            .iter()
            .any(|p| p.name.to_lowercase() == n.to_lowercase())
    }) {
        // A replay of an approved call finds its own columns there.
        if !already_recorded(ctx, &call.id).await? {
            return Ok(invalid(format!("column '{name}' already exists")));
        }
    }
    let title = title_of(&database);
    let ours = store::created_ids(ctx.pool, ctx.task_id)
        .await?
        .contains(&database_id);
    if !ours && !approved && !already_recorded(ctx, &call.id).await? {
        return Ok(Outcome::Ask(Pending::Validation {
            call_id: call.id.clone(),
            tool: ADD_COLUMNS.into(),
            items: vec![ValidationItem {
                id: database_id,
                title,
                kind: "database".into(),
                database_id: None,
                database_title: None,
                changes: columns
                    .iter()
                    .map(|(name, kind, options)| ValidationChange {
                        column: name.clone(),
                        before: Value::Null,
                        after: json!({ "type": kind, "options": options }),
                    })
                    .collect(),
            }],
        }));
    }
    let names: Vec<&String> = columns.iter().map(|(n, _, _)| n).collect();
    if !ours {
        store::record_change(
            ctx.pool,
            ctx.task_id,
            &call.id,
            database_id,
            "added_columns",
            None,
            Some(&json!({ "columns": names })),
        )
        .await?;
    }
    add_missing_columns(ctx, database_id, &columns).await?;
    journal(ctx, ADD_COLUMNS, Some(database_id), &[database_id]).await;
    let schema = collection_service::parse_schema(
        &blocks::get_block(ctx.pool, database_id).await?.properties,
    )?;
    Ok(Outcome::Done {
        result: result(json!({ "databaseId": database_id, "columns": describe_columns(&schema) })),
        links: vec![link(database_id, &title, "database", None, "modified")],
    })
}

async fn already_recorded(ctx: &Ctx<'_>, op_prefix: &str) -> Result<bool, AppError> {
    Ok(store::changes(ctx.pool, ctx.task_id)
        .await?
        .iter()
        .any(|c| c.op_key == op_prefix || c.op_key.starts_with(&format!("{op_prefix}/"))))
}

// ---------------------------------------------------------------- values

/// Why a value of a row is shown highlighted in the review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Flag {
    /// The model said it was not sure.
    Doubtful,
    /// A date without a full day, month and year ("03/04", "mardi").
    AmbiguousDate,
    /// Not a number.
    InvalidNumber,
    /// Not one of the column's choices (it would be added).
    NewOption,
}

/// A column a value may go to: what the assistant may write.
fn writable_columns(schema: &[Property]) -> HashMap<String, &Property> {
    schema
        .iter()
        .filter(|p| {
            !p.name.eq_ignore_ascii_case("title")
                && p.protection.is_none()
                && matches!(
                    p.property_type,
                    PropertyType::Text
                        | PropertyType::Number
                        | PropertyType::Date
                        | PropertyType::Boolean
                        | PropertyType::Select
                        | PropertyType::MultiSelect
                )
        })
        .map(|p| (p.name.to_lowercase(), p))
        .collect()
}

/// A full ISO day (`2026-03-04`, or an RFC 3339 instant) as the stored
/// form; `None` for anything less certain.
pub fn iso_date(s: &str) -> Option<String> {
    let s = s.trim();
    if let Ok(d) = chrono::DateTime::parse_from_rfc3339(s) {
        return Some(
            d.with_timezone(&chrono::Utc)
                .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        );
    }
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .map(|dt| {
            dt.and_utc()
                .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
        })
}

fn number_of(v: &Value) -> Option<Value> {
    match v {
        Value::Number(_) => Some(v.clone()),
        Value::String(s) => {
            let t: String = s
                .trim()
                .trim_end_matches('€')
                .trim()
                .chars()
                .filter(|c| !c.is_whitespace() && *c != '\u{a0}' && *c != '\u{202f}')
                .collect::<String>()
                .replace(',', ".");
            t.parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .and_then(|n| serde_json::Number::from_f64(n).map(Value::Number))
        }
        _ => None,
    }
}

/// `raw` fitted to `col`: the value to store (or `None`), and a flag
/// when it cannot be stored as is or the model doubted it.
fn fit(col: &Property, raw: &Value) -> (Option<Value>, Option<Flag>) {
    if raw.is_null() {
        return (None, None);
    }
    let text = || match raw {
        Value::String(s) => s.trim().to_string(),
        other => other.to_string(),
    };
    match col.property_type {
        PropertyType::Date => match raw.as_str().and_then(iso_date) {
            Some(d) => (Some(Value::String(d)), None),
            None => (None, Some(Flag::AmbiguousDate)),
        },
        PropertyType::Number => match number_of(raw) {
            Some(n) => (Some(n), None),
            None => (None, Some(Flag::InvalidNumber)),
        },
        PropertyType::Boolean => match raw {
            Value::Bool(b) => (Some(Value::Bool(*b)), None),
            Value::String(s) => match s.trim().to_lowercase().as_str() {
                "true" | "oui" | "yes" | "x" | "1" => (Some(Value::Bool(true)), None),
                "false" | "non" | "no" | "" | "0" => (Some(Value::Bool(false)), None),
                _ => (None, Some(Flag::Doubtful)),
            },
            _ => (None, Some(Flag::Doubtful)),
        },
        PropertyType::Select => {
            let t = text();
            if t.is_empty() {
                return (None, None);
            }
            let known =
                col.options.iter().any(|o| o.canonical_name_equals(&t)) || col.options.is_empty();
            (Some(Value::String(t)), (!known).then_some(Flag::NewOption))
        }
        PropertyType::MultiSelect => {
            let items: Vec<String> = match raw {
                Value::Array(a) => a
                    .iter()
                    .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty())
                    .collect(),
                Value::String(s) => s
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect(),
                _ => vec![],
            };
            let new = !col.options.is_empty()
                && items
                    .iter()
                    .any(|i| !col.options.iter().any(|o| &o.name == i));
            (Some(json!(items)), new.then_some(Flag::NewOption))
        }
        _ => {
            let t = text();
            ((!t.is_empty()).then_some(Value::String(t)), None)
        }
    }
}

/// What the model wrote, shown back in the review next to a flagged
/// cell (a date as written in the notebook).
fn as_written(raw: &Value) -> String {
    match raw {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RowArg {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    values: Map<String, Value>,
    #[serde(default)]
    uncertain: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateEntriesArgs {
    database_id: String,
    rows: Vec<RowArg>,
}

async fn create_entries(ctx: &Ctx<'_>, call: &ToolCall) -> Result<Outcome, AppError> {
    let a: CreateEntriesArgs = match serde_json::from_value(call.arguments.clone()) {
        Ok(a) => a,
        Err(e) => return Ok(invalid(e)),
    };
    if a.rows.is_empty() || a.rows.len() > MAX_ROWS {
        return Ok(invalid(format!("between 1 and {MAX_ROWS} rows")));
    }
    let Some(database_id) = Uuid::parse_str(a.database_id.trim()).ok() else {
        return Ok(not_found());
    };
    let Some(database) = writable_database(ctx, database_id).await? else {
        return Ok(not_found());
    };
    // A replay of a reviewed batch: the entries exist under their
    // derived ids, never created twice.
    if already_recorded(ctx, &call.id).await? {
        return created_result(ctx, call, database_id, &title_of(&database)).await;
    }
    let schema = collection_service::parse_schema(&database.properties)?;
    let columns = writable_columns(&schema);
    let mut rows = Vec::with_capacity(a.rows.len());
    let mut flagged = false;
    for row in a.rows {
        let title = match row.title.as_deref().map(clean_title) {
            Some(Ok(t)) => t,
            Some(Err(e)) => return Ok(invalid(e)),
            None => String::new(),
        };
        let uncertain: HashSet<String> = row.uncertain.iter().map(|c| c.to_lowercase()).collect();
        let mut values = Map::new();
        let mut written = Map::new();
        let mut flags = Map::new();
        for (name, raw) in &row.values {
            let Some(col) = columns.get(&name.to_lowercase()) else {
                return Ok(invalid(format!(
                    "no writable column '{name}' (protected and computed columns cannot be written)"
                )));
            };
            let (value, mut flag) = fit(col, raw);
            if flag.is_none() && uncertain.contains(&name.to_lowercase()) {
                flag = Some(Flag::Doubtful);
            }
            if let Some(v) = value {
                values.insert(col.name.clone(), v);
            }
            if let Some(f) = flag {
                flagged = true;
                flags.insert(col.name.clone(), json!(f));
                written.insert(col.name.clone(), json!(as_written(raw)));
            }
        }
        rows.push(ReviewRow {
            title,
            values,
            flags,
            written,
        });
    }
    if rows.len() > 1 || flagged {
        return Ok(Outcome::Ask(Pending::Review {
            call_id: call.id.clone(),
            database_id,
            database_title: title_of(&database),
            columns: schema
                .iter()
                .filter_map(|p| {
                    columns.get(&p.name.to_lowercase()).map(|c| ReviewColumn {
                        name: c.name.clone(),
                        kind: c.property_type,
                        options: c.options.iter().map(|o| o.name.clone()).collect(),
                    })
                })
                .collect(),
            rows,
        }));
    }
    write_entries(ctx, &call.id, database_id, &rows).await?;
    created_result(ctx, call, database_id, &title_of(&database)).await
}

/// The entries a `create_entries` call made, for the model and the
/// timeline.
async fn created_result(
    ctx: &Ctx<'_>,
    call: &ToolCall,
    database_id: Uuid,
    database_title: &str,
) -> Result<Outcome, AppError> {
    let prefix = format!("{}/", call.id);
    let mut entries = Vec::new();
    let mut links = Vec::new();
    for change in store::changes(ctx.pool, ctx.task_id)
        .await?
        .into_iter()
        .rev()
    {
        if !change.op_key.starts_with(&prefix) || change.kind != "created_entry" {
            continue;
        }
        let row = match blocks::block_by_id_any_state(ctx.pool, change.block_id).await? {
            Some(row) => row,
            // Recorded, then the process stopped before the entry was
            // made: made now, from what was recorded.
            None => match recreate_entry(ctx, database_id, &change).await? {
                Some(row) => row,
                None => continue,
            },
        };
        if !row.alive {
            continue;
        }
        let title = title_of(&row);
        entries.push(json!({ "id": row.id, "title": title }));
        links.push(link(row.id, &title, "entry", Some(database_id), "created"));
    }
    let total = entries.len();
    entries.truncate(50);
    links.truncate(50);
    links.insert(
        0,
        link(database_id, database_title, "database", None, "modified"),
    );
    Ok(Outcome::Done {
        result: result(json!({ "created": total, "entries": entries, "truncated": total > 50 })),
        links,
    })
}

async fn recreate_entry(
    ctx: &Ctx<'_>,
    database_id: Uuid,
    change: &store::ChangeRow,
) -> Result<Option<BlockRow>, AppError> {
    let Some(after) = &change.after else {
        return Ok(None);
    };
    let row = ReviewRow {
        title: after["title"].as_str().unwrap_or_default().to_string(),
        values: after["values"].as_object().cloned().unwrap_or_default(),
        flags: Map::new(),
        written: Map::new(),
    };
    add_missing_options(ctx, database_id, std::slice::from_ref(&row)).await?;
    let (entry, _) = collection_service::create_entry_as(
        ctx.pool,
        database_id,
        Some(row.title),
        row.values,
        Map::new(),
        NewBlockIdentity {
            id: Some(change.block_id),
            created_by: Some(ctx.user_id),
        },
        &ctx.viewer.graph,
    )
    .await?;
    Ok(Some(entry))
}

/// Options a batch uses that its column does not list yet, added first
/// so no entry holds an orphan choice.
async fn add_missing_options(
    ctx: &Ctx<'_>,
    database_id: Uuid,
    rows: &[ReviewRow],
) -> Result<(), AppError> {
    let row = blocks::get_block(ctx.pool, database_id).await?;
    let schema = collection_service::parse_schema(&row.properties)?;
    for col in schema.iter().filter(|p| {
        matches!(
            p.property_type,
            PropertyType::Select | PropertyType::MultiSelect
        )
    }) {
        let mut wanted: Vec<String> = Vec::new();
        for r in rows {
            let Some(v) = r.values.get(&col.name) else {
                continue;
            };
            let names: Vec<String> = match v {
                Value::String(s) => vec![s.clone()],
                Value::Array(a) => a
                    .iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect(),
                _ => vec![],
            };
            for n in names {
                if !col.options.iter().any(|o| o.name == n) && !wanted.contains(&n) {
                    wanted.push(n);
                }
            }
        }
        if wanted.is_empty() {
            continue;
        }
        let mut options = col.options.clone();
        options.extend(option_list(ctx.task_id, &col.name, &wanted));
        options.truncate(MAX_OPTIONS.max(col.options.len()));
        collection_service::update_property_options(ctx.pool, database_id, &col.name, options)
            .await?;
    }
    Ok(())
}

/// Create `rows` under ids derived from `op` (one per row index).
pub(super) async fn write_entries(
    ctx: &Ctx<'_>,
    op: &str,
    database_id: Uuid,
    rows: &[ReviewRow],
) -> Result<Vec<Uuid>, AppError> {
    add_missing_options(ctx, database_id, rows).await?;
    let mut ids = Vec::with_capacity(rows.len());
    for (i, r) in rows.iter().enumerate() {
        let key = format!("{op}/{i}");
        let id = derived_id(ctx.task_id, &key);
        store::record_change(
            ctx.pool,
            ctx.task_id,
            &key,
            id,
            "created_entry",
            None,
            Some(&json!({ "title": r.title, "values": r.values })),
        )
        .await?;
        let (entry, _) = collection_service::create_entry_as(
            ctx.pool,
            database_id,
            Some(r.title.clone()),
            r.values.clone(),
            Map::new(),
            NewBlockIdentity {
                id: Some(id),
                created_by: Some(ctx.user_id),
            },
            &ctx.viewer.graph,
        )
        .await?;
        ids.push(entry.id);
    }
    journal(ctx, CREATE_ENTRIES, Some(database_id), &ids).await;
    Ok(ids)
}

/// A reviewed batch: every value checked again, strictly (the person may
/// have typed anything). `Err` names the first bad cell.
pub(super) fn check_reviewed_rows(
    columns: &[ReviewColumn],
    rows: Vec<ReviewedRow>,
) -> Result<Vec<ReviewRow>, (usize, String)> {
    let by_name: HashMap<String, &ReviewColumn> =
        columns.iter().map(|c| (c.name.to_lowercase(), c)).collect();
    let mut out = Vec::with_capacity(rows.len());
    for (i, row) in rows.into_iter().enumerate() {
        let title = clean_title(&row.title).map_err(|_| (i, "title".to_string()))?;
        let mut values = Map::new();
        for (name, raw) in row.values {
            let Some(col) = by_name.get(&name.to_lowercase()) else {
                return Err((i, name));
            };
            let empty = raw.is_null() || raw.as_str().is_some_and(|s| s.trim().is_empty());
            if empty {
                continue;
            }
            let value = match col.kind {
                PropertyType::Date => raw.as_str().and_then(iso_date).map(Value::String),
                PropertyType::Number => number_of(&raw),
                PropertyType::Boolean => raw.as_bool().map(Value::Bool),
                PropertyType::Select => raw.as_str().map(|s| Value::String(s.trim().to_string())),
                PropertyType::MultiSelect => raw.as_array().map(|a| {
                    json!(
                        a.iter()
                            .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                    )
                }),
                _ => raw.as_str().map(|s| Value::String(s.trim().to_string())),
            };
            match value {
                Some(v) => {
                    values.insert(col.name.clone(), v);
                }
                None => return Err((i, col.name.clone())),
            }
        }
        out.push(ReviewRow {
            title,
            values,
            flags: Map::new(),
            written: Map::new(),
        });
    }
    Ok(out)
}

/// One row as the person sends it back from the review table.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReviewedRow {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub values: Map<String, Value>,
}

// ---------------------------------------------------------------- updates

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateArg {
    entry_id: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    values: Map<String, Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateEntriesArgs {
    updates: Vec<UpdateArg>,
}

/// One entry's change, fitted and checked.
struct PlannedUpdate {
    entry: BlockRow,
    database: BlockRow,
    title: Option<String>,
    values: Map<String, Value>,
}

async fn plan_updates(
    ctx: &Ctx<'_>,
    call: &ToolCall,
) -> Result<Result<Vec<PlannedUpdate>, Outcome>, AppError> {
    let a: UpdateEntriesArgs = match serde_json::from_value(call.arguments.clone()) {
        Ok(a) => a,
        Err(e) => return Ok(Err(invalid(e))),
    };
    if a.updates.is_empty() || a.updates.len() > MAX_UPDATES {
        return Ok(Err(invalid(format!("between 1 and {MAX_UPDATES} updates"))));
    }
    let mut planned = Vec::with_capacity(a.updates.len());
    let mut seen = HashSet::new();
    for u in a.updates {
        let Some(id) = Uuid::parse_str(u.entry_id.trim()).ok() else {
            return Ok(Err(not_found()));
        };
        if !seen.insert(id) {
            return Ok(Err(invalid(format!("entry {id} twice"))));
        }
        if !can_write(ctx, id).await {
            return Ok(Err(not_found()));
        }
        let entry = match blocks::get_block(ctx.pool, id).await {
            Ok(r) if r.block_type == BlockType::Page => r,
            Ok(_) | Err(AppError::NotFound(_)) => return Ok(Err(not_found())),
            Err(e) => return Err(e),
        };
        let Some(parent) = entry.parent_id else {
            return Ok(Err(invalid(format!(
                "{id} is a page, not a database entry"
            ))));
        };
        let database = match blocks::get_block(ctx.pool, parent).await {
            Ok(r) if r.block_type == BlockType::Collection => r,
            Ok(_) => {
                return Ok(Err(invalid(format!(
                    "{id} is a page, not a database entry"
                ))));
            }
            Err(AppError::NotFound(_)) => return Ok(Err(not_found())),
            Err(e) => return Err(e),
        };
        let schema = collection_service::parse_schema(&database.properties)?;
        let columns = writable_columns(&schema);
        let mut values = Map::new();
        for (name, raw) in &u.values {
            let Some(col) = columns.get(&name.to_lowercase()) else {
                return Ok(Err(invalid(format!(
                    "no writable column '{name}' (protected and computed columns cannot be written)"
                ))));
            };
            match fit(col, raw) {
                (_, Some(Flag::AmbiguousDate | Flag::InvalidNumber | Flag::Doubtful)) => {
                    return Ok(Err(invalid(format!(
                        "'{name}': {} is not a valid {} (dates: YYYY-MM-DD)",
                        as_written(raw),
                        serde_json::to_value(col.property_type).unwrap_or_default()
                    ))));
                }
                (v, _) => {
                    values.insert(col.name.clone(), v.unwrap_or(Value::Null));
                }
            }
        }
        let title = match u.title.as_deref().map(clean_title) {
            Some(Ok(t)) => Some(t),
            Some(Err(e)) => return Ok(Err(invalid(e))),
            None => None,
        };
        if values.is_empty() && title.is_none() {
            return Ok(Err(invalid(format!("nothing to change on {id}"))));
        }
        // As the entry will store them (an option's own casing, a list
        // without repeats): undo compares with what is stored, and every
        // entry is checked before the first is written.
        let values = match collection_service::validate_and_canonicalize_values(&schema, values) {
            Ok(v) => v,
            Err(e) => {
                let detail = match &e {
                    AppError::ValidationError(m) => m.clone(),
                    other => other.as_refusal().map(|r| r.message).unwrap_or_default(),
                };
                return Ok(Err(invalid(detail)));
            }
        };
        planned.push(PlannedUpdate {
            entry,
            database,
            title,
            values,
        });
    }
    Ok(Ok(planned))
}

fn current_values(entry: &BlockRow) -> Map<String, Value> {
    entry
        .properties
        .get("values")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

async fn update_entries(
    ctx: &Ctx<'_>,
    call: &ToolCall,
    approved: bool,
) -> Result<Outcome, AppError> {
    let planned = match plan_updates(ctx, call).await? {
        Ok(p) => p,
        Err(outcome) => return Ok(outcome),
    };
    let ours: HashSet<Uuid> = store::created_ids(ctx.pool, ctx.task_id)
        .await?
        .into_iter()
        .collect();
    let all_ours = planned.iter().all(|p| ours.contains(&p.entry.id));
    if !approved && !all_ours && !already_recorded(ctx, &call.id).await? {
        let items = planned
            .iter()
            .map(|p| {
                let current = current_values(&p.entry);
                let mut changes: Vec<ValidationChange> = p
                    .values
                    .iter()
                    .map(|(col, after)| ValidationChange {
                        column: col.clone(),
                        before: current
                            .get(col)
                            .map(|v| redact::prompt_value(v).unwrap_or(Value::Null))
                            .unwrap_or(Value::Null),
                        after: after.clone(),
                    })
                    .collect();
                if let Some(t) = &p.title {
                    changes.insert(
                        0,
                        ValidationChange {
                            column: "title".into(),
                            before: json!(title_of(&p.entry)),
                            after: json!(t),
                        },
                    );
                }
                ValidationItem {
                    id: p.entry.id,
                    title: title_of(&p.entry),
                    kind: "entry".into(),
                    database_id: Some(p.database.id),
                    database_title: Some(title_of(&p.database)),
                    changes,
                }
            })
            .collect();
        return Ok(Outcome::Ask(Pending::Validation {
            call_id: call.id.clone(),
            tool: UPDATE_ENTRIES.into(),
            items,
        }));
    }
    let mut links = Vec::new();
    let mut ids = Vec::new();
    for p in &planned {
        let current = current_values(&p.entry);
        let before_values: Map<String, Value> = p
            .values
            .keys()
            .map(|k| (k.clone(), current.get(k).cloned().unwrap_or(Value::Null)))
            .collect();
        let mut before = json!({ "values": before_values });
        let mut after = json!({ "values": p.values });
        if let Some(t) = &p.title {
            before["title"] = json!(title_of(&p.entry));
            after["title"] = json!(t);
        }
        if !ours.contains(&p.entry.id) {
            store::record_change(
                ctx.pool,
                ctx.task_id,
                &format!("{}/{}", call.id, p.entry.id),
                p.entry.id,
                "modified_entry",
                Some(&before),
                Some(&after),
            )
            .await?;
        }
        if !p.values.is_empty() {
            collection_service::update_entry_values(
                ctx.pool,
                p.entry.id,
                p.values.clone(),
                ctx.user_id,
            )
            .await?;
        }
        if let Some(t) = &p.title {
            block_service::update_block_properties(
                ctx.pool,
                p.entry.id,
                json!({ "title": t }),
                ctx.user_id,
            )
            .await?;
        }
        let title = p.title.clone().unwrap_or_else(|| title_of(&p.entry));
        links.push(link(
            p.entry.id,
            &title,
            "entry",
            Some(p.database.id),
            "modified",
        ));
        ids.push(p.entry.id);
    }
    journal(ctx, UPDATE_ENTRIES, ids.first().copied(), &ids).await;
    Ok(Outcome::Done {
        result: result(json!({ "updated": ids.len(), "entryIds": ids })),
        links,
    })
}

// ---------------------------------------------------------------- pages

struct NoLinks;

impl Links for NoLinks {
    fn resolve(&self, _: &str) -> Option<Target> {
        None
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreatePageArgs {
    title: String,
    markdown: String,
    #[serde(default)]
    parent_page_id: Option<String>,
}

async fn create_page(ctx: &Ctx<'_>, call: &ToolCall) -> Result<Outcome, AppError> {
    let a: CreatePageArgs = match serde_json::from_value(call.arguments.clone()) {
        Ok(a) => a,
        Err(e) => return Ok(invalid(e)),
    };
    let title = match clean_title(&a.title) {
        Ok(t) => t,
        Err(e) => return Ok(invalid(e)),
    };
    if a.markdown.chars().count() > MAX_PAGE_CHARS {
        return Ok(invalid(format!(
            "text longer than {MAX_PAGE_CHARS} characters"
        )));
    }
    let parent = match a
        .parent_page_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(s) => match Uuid::parse_str(s) {
            Ok(id) if writable_page(ctx, id).await? => Some(id),
            _ => return Ok(not_found()),
        },
    };
    let content = Value::Array(import_markdown::to_nodes(&a.markdown, &NoLinks));
    let id = derived_id(ctx.task_id, &format!("{}/page", call.id));
    store::record_change(
        ctx.pool,
        ctx.task_id,
        &call.id,
        id,
        "created_page",
        None,
        Some(&json!({ "title": title })),
    )
    .await?;
    let (page, fresh) =
        block_service::create_page_as(ctx.pool, Some(id), parent, ctx.user_id, &ctx.viewer.graph)
            .await?;
    // A replay finds the page made but maybe not written (the process
    // stopped in between): it is written while it has no body yet.
    if fresh || page.properties.get("content").is_none() {
        block_service::update_block_properties(
            ctx.pool,
            page.id,
            json!({ "title": title, "content": content }),
            ctx.user_id,
        )
        .await?;
    }
    journal(ctx, CREATE_PAGE, Some(page.id), &[page.id]).await;
    Ok(Outcome::Done {
        result: result(json!({ "pageId": page.id, "title": title })),
        links: vec![link(page.id, &title, "page", None, "created")],
    })
}

// ---------------------------------------------------------------- dispatch

/// The plan a `share_plan` call carries, cleaned.
pub fn plan_of(call: &ToolCall) -> Option<Vec<String>> {
    let steps = call.arguments.get("steps")?.as_array()?;
    let out: Vec<String> = steps
        .iter()
        .filter_map(Value::as_str)
        .map(|s| s.trim().chars().take(300).collect::<String>())
        .filter(|s| !s.is_empty())
        .take(MAX_PLAN_STEPS)
        .collect();
    (!out.is_empty()).then_some(out)
}

/// Run a write tool call. `approved`: the person approved this very call
/// (a `Pending::Validation`); a review goes through `write_entries`.
pub async fn run(ctx: &Ctx<'_>, call: &ToolCall, approved: bool) -> Outcome {
    let outcome = match call.name.as_str() {
        CREATE_DATABASE => create_database(ctx, call).await,
        ADD_COLUMNS => add_columns(ctx, call, approved).await,
        CREATE_ENTRIES => create_entries(ctx, call).await,
        UPDATE_ENTRIES => update_entries(ctx, call, approved).await,
        CREATE_PAGE => create_page(ctx, call).await,
        _ => Ok(failed("unknown_tool")),
    };
    outcome.unwrap_or_else(|e| {
        tracing::warn!(tool = %call.name, "assistant write failed: {e:?}");
        match e.as_refusal() {
            Some(r) => failed(r.code),
            None if matches!(e, AppError::ValidationError(_)) => invalid("refused by validation"),
            None if matches!(e, AppError::NotFound(_)) => not_found(),
            None => failed("unavailable"),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn col(kind: PropertyType, options: &[&str]) -> Property {
        let mut p: Property =
            serde_json::from_value(json!({ "name": "C", "type": "text" })).unwrap();
        p.property_type = kind;
        p.options = options
            .iter()
            .map(|o| SelectOption::new(*o, None))
            .collect();
        p
    }

    #[test]
    fn a_date_is_never_guessed() {
        let date = col(PropertyType::Date, &[]);
        assert_eq!(
            fit(&date, &json!("2026-03-04")).0,
            Some(json!("2026-03-04T00:00:00Z"))
        );
        for unsure in ["03/04", "4 mars", "mardi", "2026-03", "04/03/2026"] {
            assert_eq!(
                fit(&date, &json!(unsure)),
                (None, Some(Flag::AmbiguousDate)),
                "{unsure}"
            );
        }
    }

    #[test]
    fn numbers_read_the_french_way_and_new_choices_are_flagged() {
        let n = col(PropertyType::Number, &[]);
        assert_eq!(fit(&n, &json!("12,50 €")).0, Some(json!(12.5)));
        assert_eq!(fit(&n, &json!("douze")), (None, Some(Flag::InvalidNumber)));
        let s = col(PropertyType::Select, &["Courses"]);
        assert_eq!(fit(&s, &json!("Courses")), (Some(json!("Courses")), None));
        assert_eq!(fit(&s, &json!("Loisirs")).1, Some(Flag::NewOption));
    }

    #[test]
    fn a_reviewed_row_is_checked_strictly() {
        let columns = vec![
            ReviewColumn {
                name: "Date".into(),
                kind: PropertyType::Date,
                options: vec![],
            },
            ReviewColumn {
                name: "Montant".into(),
                kind: PropertyType::Number,
                options: vec![],
            },
        ];
        let ok = check_reviewed_rows(
            &columns,
            vec![ReviewedRow {
                title: "Pain".into(),
                values: json!({ "Date": "2026-03-04", "Montant": "1,20" })
                    .as_object()
                    .unwrap()
                    .clone(),
            }],
        )
        .unwrap();
        assert_eq!(ok[0].values["Date"], json!("2026-03-04T00:00:00Z"));
        assert_eq!(ok[0].values["Montant"], json!(1.2));
        let bad = check_reviewed_rows(
            &columns,
            vec![ReviewedRow {
                title: "Pain".into(),
                values: json!({ "Date": "03/04" }).as_object().unwrap().clone(),
            }],
        );
        assert_eq!(bad.unwrap_err(), (0, "Date".to_string()));
    }

    #[test]
    fn derived_ids_are_stable_per_task_and_call() {
        let t = Uuid::new_v4();
        assert_eq!(derived_id(t, "c1/0"), derived_id(t, "c1/0"));
        assert_ne!(derived_id(t, "c1/0"), derived_id(t, "c1/1"));
        assert_ne!(derived_id(t, "c1/0"), derived_id(Uuid::new_v4(), "c1/0"));
    }
}
