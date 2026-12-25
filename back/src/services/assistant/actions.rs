//! The assistant's write tools, and the risk rule that decides which run
//! alone and which wait for the person.
//!
//! - **Creating runs alone**: a database and its columns, a page with
//!   text, a single sure entry.
//! - **In a database the task created itself**, entries are written at
//!   once (intelligence/deposit-a-reflection): nothing of the person's is
//!   there yet. A doubtful value is ticked in a "to check" column instead
//!   of blocking.
//! - **Elsewhere, a batch of entries waits for a review** (`Pending::Review`): every
//!   row in a table, doubtful values and ambiguous dates flagged; the
//!   person corrects, then creates. A date the model was not sure of is
//!   never stored as a guess: it stays empty until the person types it.
//! - **Changing what exists waits for "Approve"** (`Pending::Validation`):
//!   values of existing entries, columns added to an existing database, the
//!   widgets of a dashboard.
//!   What this task created itself it may change freely.
//! - Never a deletion, never a protected column, always with the rights
//!   of the person (Editor on the target, the linked-view gate first, so
//!   what they cannot write answers like what does not exist).
//!
//! Every write is idempotent, so a task resumed after a restart never
//! duplicates: blocks get ids derived from the task and the model's call
//! (`derived_id`), and the change is recorded (`assistant_task_changes`)
//! before it is made, keeping the first `before` on a replay.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use devotion_shared::models::block::BlockType;
use devotion_shared::models::property::{Property, PropertyType, SelectOption};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use super::{Link, Pending, ReviewColumn, ReviewRow, ValidationChange, ValidationItem};
use crate::db::agent_uploads;
use crate::db::assistant as store;
use crate::db::blocks::{self, BlockRow, NewBlockIdentity};
use crate::db::files::FileRow;
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::compute_service::Viewer;
use crate::services::import_markdown::{self, Links, Target};
use crate::services::llm::redact;
use crate::services::llm::types::{ToolCall, ToolSpec};
use crate::services::permission_service::{self, Relation};
use crate::services::widget_service::{self, LayoutEdit, Place, WidgetAdd, WidgetChange};
use crate::services::{agent_upload_service, file_service};
use crate::services::{block_service, collection_service, linked_view_service, view_service};
use devotion_shared::models::view::{Filter, Sort, ViewConfig, ViewType};
use devotion_shared::models::widget::{WidgetLayoutEntry, WidgetType};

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
pub const CREATE_VIEW: &str = "create_view";
pub const ADD_IMAGES: &str = "add_images";
pub const ADD_FILES: &str = "add_files";
pub const DEPOSIT: &str = "deposit";
pub const CREATE_DASHBOARD: &str = "create_dashboard";
pub const UPDATE_DASHBOARD: &str = "update_dashboard";
pub const MAX_WIDGETS_AT_ONCE: usize = 20;
pub const MAX_DEPOSIT_DATABASES: usize = 5;
pub const MAX_IMAGES: usize = 20;
pub const MAX_FILES: usize = 10;
/// Largest image or file kept from the web.
const MAX_WEB_BYTES: usize = 10 * 1024 * 1024;
pub const MAX_VIEWS_AT_ONCE: usize = 6;

pub fn is_write_tool(name: &str) -> bool {
    matches!(
        name,
        SHARE_PLAN
            | CREATE_DATABASE
            | ADD_COLUMNS
            | CREATE_ENTRIES
            | UPDATE_ENTRIES
            | CREATE_PAGE
            | CREATE_VIEW
            | ADD_IMAGES
            | ADD_FILES
            | DEPOSIT
            | CREATE_DASHBOARD
            | UPDATE_DASHBOARD
    )
}

/// The column types the assistant may create.
const TYPES: &str = "text, number, date, boolean, select, multi-select";

/// intelligence/deposit-a-reflection — one view of a database, as the
/// agent describes it.
fn view_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "type": { "type": "string", "enum": ["table", "kanban", "calendar", "gallery", "timeline"] },
            "name": { "type": "string" },
            "groupBy": { "type": "string", "description": "kanban: the select column of the board; calendar and timeline: the date column; table: group rows by this column" },
            "sorts": { "type": "array", "items": { "type": "object", "properties": { "property": { "type": "string" }, "direction": { "type": "string", "enum": ["asc", "desc"] } }, "required": ["property", "direction"] } },
            "filters": { "type": "array", "items": { "type": "object" }, "description": "[{property, operator, value}], same operators as read_entries" }
        },
        "required": ["type"],
        "additionalProperties": false
    })
}

/// dashboards/dashboards-from-agents — the settings of a widget and its
/// place, shared by a new widget and a changed one.
fn widget_properties() -> Value {
    json!({
        "databaseId": { "type": "string", "description": "list, metrics, calendar: the database shown" },
        "config": { "type": "object", "description": "text: {markdown}; metrics: {aggregate: count|sum|avg|min|max, property: a number column, null for count}; calendar: {dateProperty: a date column or null}; question: {question}; live: {panel: services|minecraft|jellyfin|netbird|downloads|music|deploys|server}, the server's state, which only administrators see; list: {}" },
        "x": { "type": "integer", "minimum": 0, "maximum": 11, "description": "column of its left edge, out of 12" },
        "y": { "type": "integer", "minimum": 0, "maximum": 11, "description": "row of its top edge, out of 12" },
        "w": { "type": "integer", "minimum": 1, "maximum": 4, "description": "width, each unit is 3 columns" },
        "h": { "type": "integer", "minimum": 1, "maximum": 4, "description": "height in rows" }
    })
}

fn new_widget_schema() -> Value {
    let mut properties = widget_properties();
    properties["type"] = json!({ "type": "string", "enum": ["list", "metrics", "calendar", "text", "question", "live"] });
    json!({ "type": "object", "properties": properties, "required": ["type"], "additionalProperties": false })
}

fn changed_widget_schema() -> Value {
    let mut properties = widget_properties();
    properties["widget"] = json!({ "type": "string", "description": "its id, from read_block" });
    json!({ "type": "object", "properties": properties, "required": ["widget"], "additionalProperties": false })
}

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
                "Create a new database with its columns (types: {TYPES}). Use it for things that repeat with the same fields (steps, expenses, books, appointments), one entry each. Check first that no database already holds them. Every entry has a title, which is not a column. parentPageId: put it inside that page (optional)."
            ),
            parameters: json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "parentPageId": { "type": "string" },
                    "columns": { "type": "array", "items": column_schema() },
                    "views": { "type": "array", "items": view_schema(), "description": "ways to show it besides the default table: calendar by date, gallery, kanban by status…" },
                    "calendar": { "type": "object", "description": "what each entry's event carries in the person's phone calendar (the database is served as a calendar by its date column): location and description name columns, alarmMinutes is how long before the start the phone alerts", "properties": { "location": { "type": "string" }, "description": { "type": "string" }, "alarmMinutes": { "type": "integer", "minimum": 0, "maximum": 10080 } }, "additionalProperties": false }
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
                "Create entries in a database (at most {MAX_ROWS}). values: column name → value (date: YYYY-MM-DD only when day, month AND year are certain; with a time, add the place's UTC offset: 2026-12-03T08:25+01:00 — a time without offset is not a date; otherwise the text exactly as written, and the column listed in uncertain). uncertain: columns whose value you are not sure of. In a database this task created, everything is written at once and an entry with an uncertain value is ticked in a \"to check\" column. Elsewhere, several rows or any uncertain value are shown to the person to check before anything is created."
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
                "Change the title or values of existing entries (at most {MAX_UPDATES}). values: column name → new value (null empties it). The person approves before anything changes, except on entries this task created, or that the person's agents created and the person has not changed since."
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
            name: CREATE_VIEW.into(),
            description: format!(
                "Add ways to show a database (at most {MAX_VIEWS_AT_ONCE} at once): table, kanban (groupBy: a select column), calendar or timeline (groupBy: a date column), gallery (cards with each entry's cover image). sorts and filters as in read_entries. A view changes no data, so it runs at once, on any database the person can edit."
            ),
            parameters: json!({
                "type": "object",
                "properties": {
                    "databaseId": { "type": "string" },
                    "views": { "type": "array", "items": view_schema() }
                },
                "required": ["databaseId", "views"],
                "additionalProperties": false
            }),
        },
        ToolSpec {
            name: DEPOSIT.into(),
            description: format!(
                "Put a finished reflection in Devotion in one call: a page (title, Markdown text, optional image url) holding its databases (at most {MAX_DEPOSIT_DATABASES}), each with columns, views and entries (an entry may carry an image url). Everything is new, so it is written at once; an uncertain value is ticked \"to check\". Use it at the end of a conversation, once the person agreed, after checking nothing on the subject exists. Returns the page's link."
            ),
            parameters: json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "markdown": { "type": "string" },
                    "image": { "type": "string" },
                    "parentPageId": { "type": "string" },
                    "databases": { "type": "array", "items": {
                        "type": "object",
                        "properties": {
                            "title": { "type": "string" },
                            "columns": { "type": "array", "items": column_schema() },
                            "views": { "type": "array", "items": view_schema() },
                            "calendar": { "type": "object", "description": "what each entry's event carries in the person's phone calendar (the database is served as a calendar by its date column): location and description name columns, alarmMinutes is how long before the start the phone alerts", "properties": { "location": { "type": "string" }, "description": { "type": "string" }, "alarmMinutes": { "type": "integer", "minimum": 0, "maximum": 10080 } }, "additionalProperties": false },
                            "entries": { "type": "array", "items": {
                                "type": "object",
                                "properties": {
                                    "title": { "type": "string" },
                                    "values": { "type": "object" },
                                    "uncertain": { "type": "array", "items": { "type": "string" } },
                                    "image": { "type": "string" }
                                },
                                "required": ["values"],
                                "additionalProperties": false
                            } }
                        },
                        "required": ["title", "columns"],
                        "additionalProperties": false
                    } }
                },
                "required": ["title", "markdown"],
                "additionalProperties": false
            }),
        },
        ToolSpec {
            name: ADD_IMAGES.into(),
            description: format!(
                "Give pages or entries this task created an image (at most {MAX_IMAGES}): url is an image on the web, which Devotion downloads and keeps, so it never breaks later; or uploadId, an image sent with request_upload. It becomes the cover, shown at the top of the page and on gallery cards. Each image reports done or its error."
            ),
            parameters: json!({
                "type": "object",
                "properties": {
                    "images": { "type": "array", "items": {
                        "type": "object",
                        "properties": { "blockId": { "type": "string" }, "url": { "type": "string" }, "uploadId": { "type": "string" } },
                        "required": ["blockId"],
                        "additionalProperties": false
                    } }
                },
                "required": ["images"],
                "additionalProperties": false
            }),
        },
        ToolSpec {
            name: ADD_FILES.into(),
            description: format!(
                "Put pictures or documents in the text of a page or an entry (at most {MAX_FILES}). Each has a pageId and either uploadId (a file sent with request_upload) or url (a public address Devotion downloads and keeps). An image shows in the page, with its caption; anything else shows as an attached file. underHeading: the text of a heading of the page, the file goes right under it; without it, at the end. name: the file's name, for a url. Runs at once on a page this task or the person's agents created and the person has not changed since; elsewhere the person approves first."
            ),
            parameters: json!({
                "type": "object",
                "properties": {
                    "files": { "type": "array", "items": {
                        "type": "object",
                        "properties": {
                            "pageId": { "type": "string" },
                            "uploadId": { "type": "string" },
                            "url": { "type": "string" },
                            "name": { "type": "string" },
                            "caption": { "type": "string" },
                            "underHeading": { "type": "string" }
                        },
                        "required": ["pageId"],
                        "additionalProperties": false
                    } }
                },
                "required": ["files"],
                "additionalProperties": false
            }),
        },
        ToolSpec {
            name: CREATE_DASHBOARD.into(),
            description: format!(
                "Create a dashboard with its widgets (at most {MAX_WIDGETS_AT_ONCE}): list, metrics (one number) or calendar of a database, text (a Markdown note), question (asked to Devotion again at each opening), live (the server's state). Check first with search_titles that it does not exist. Without x and y a widget takes the first free spot of the grid, 12 columns by 12 rows; without w and h, its kind's size. One invalid widget and nothing is created."
            ),
            parameters: json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "widgets": { "type": "array", "items": new_widget_schema() }
                },
                "required": ["title", "widgets"],
                "additionalProperties": false
            }),
        },
        ToolSpec {
            name: UPDATE_DASHBOARD.into(),
            description: format!(
                "Change a dashboard: its title, and its widgets, by removing, changing (settings, place, size) or adding some (at most {MAX_WIDGETS_AT_ONCE} of each), all in one call or nothing. Read it first with read_block, which gives each widget's id. A config replaces the whole previous one. Runs at once on a dashboard the person's agents created and the person has not changed since; elsewhere the person approves first."
            ),
            parameters: json!({
                "type": "object",
                "properties": {
                    "dashboardId": { "type": "string" },
                    "title": { "type": "string" },
                    "remove": { "type": "array", "items": { "type": "string" }, "description": "ids of widgets" },
                    "change": { "type": "array", "items": changed_widget_schema() },
                    "add": { "type": "array", "items": new_widget_schema() }
                },
                "required": ["dashboardId"],
                "additionalProperties": false
            }),
        },
        ToolSpec {
            name: CREATE_PAGE.into(),
            description: "Create a new page with a title and a text written in Markdown, for prose: a summary, notes, a decision. A list of similar items belongs in a database instead. Check first that no page on the subject exists. parentPageId: put it inside that page (optional).".into(),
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
    #[serde(default)]
    views: Vec<ViewArg>,
    #[serde(default)]
    calendar: Option<Value>,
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
    // intelligence/share-with-agents — before anything else touches it:
    // what an agent creates is shared with it, or its own next steps
    // would be refused.
    permission_service::share_with_agent(ctx.pool, &ctx.viewer.graph, &ctx.viewer.caller, row.id)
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
    let views = add_views(ctx, &call.id, row.id, &schema, a.views).await?;
    // calendar-server/enrich-calendar-events — place, notes and alarm of
    // its events, on columns it has.
    if let Some(mut cal) = a.calendar {
        if let Value::Object(obj) = &mut cal {
            for key in ["location", "description"] {
                if let Some(Value::String(name)) = obj.get(key).cloned() {
                    match schema
                        .iter()
                        .find(|p| p.name.eq_ignore_ascii_case(name.trim()))
                    {
                        Some(p) => {
                            obj.insert(key.into(), json!(p.name));
                        }
                        None => {
                            obj.remove(key);
                        }
                    }
                }
            }
        }
        if crate::services::caldav_service::EventDetails::from_json(&cal).is_some() {
            block_service::update_block_properties(
                ctx.pool,
                row.id,
                json!({ "calendarEvent": cal }),
                ctx.user_id,
            )
            .await?;
        }
    }
    Ok(Outcome::Done {
        result: result(json!({
            "databaseId": row.id,
            "title": title,
            "columns": describe_columns(&schema),
            "views": views,
        })),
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

// ----------------------------------------------------------------- views

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ViewArg {
    #[serde(rename = "type")]
    view_type: ViewType,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    group_by: Option<String>,
    #[serde(default)]
    sorts: Vec<Sort>,
    #[serde(default)]
    filters: Vec<Filter>,
}

/// intelligence/deposit-a-reflection — add views to a database. A view
/// changes no data: no review, no approval. Each is recorded so "Undo
/// everything" removes it; a replayed call finds its record and adds
/// nothing twice. Column names are matched without regard to case.
async fn add_views(
    ctx: &Ctx<'_>,
    call_id: &str,
    database_id: Uuid,
    schema: &[Property],
    views: Vec<ViewArg>,
) -> Result<Vec<Value>, AppError> {
    if views.len() > MAX_VIEWS_AT_ONCE {
        return Err(AppError::ValidationError(format!(
            "at most {MAX_VIEWS_AT_ONCE} views at once"
        )));
    }
    let canonical = |name: &str| {
        schema
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name.trim()))
            .map(|p| p.name.clone())
            .unwrap_or_else(|| name.trim().to_string())
    };
    let mut made = Vec::new();
    for (i, v) in views.into_iter().enumerate() {
        let op = format!("{call_id}/view{i}");
        if already_recorded(ctx, &op).await? {
            continue;
        }
        let config = ViewConfig {
            view_type: v.view_type,
            filters: v
                .filters
                .into_iter()
                .map(|mut f| {
                    f.property = canonical(&f.property);
                    f
                })
                .collect(),
            sorts: v
                .sorts
                .into_iter()
                .map(|mut s| {
                    s.property = canonical(&s.property);
                    s
                })
                .collect(),
            group_by: v.group_by.as_deref().map(canonical),
        };
        // Validate before creating anything, so a bad view leaves no
        // empty one behind.
        view_service::config_partial(schema, &config, &view_service::Hidden::default())?;
        let name = v.name.as_deref().map(str::trim).filter(|n| !n.is_empty());
        let view =
            view_service::create_view(ctx.pool, &ctx.viewer.graph, database_id, v.view_type, name)
                .await?;
        store::record_change(
            ctx.pool,
            ctx.task_id,
            &op,
            view.id,
            "created_view",
            None,
            Some(&json!({ "databaseId": database_id })),
        )
        .await?;
        let view = view_service::update_view_config(
            ctx.pool,
            view.id,
            config,
            view_service::Hidden::default(),
        )
        .await?;
        made.push(json!({
            "viewId": view.id,
            "name": view.properties.get("name").cloned().unwrap_or(Value::Null),
            "type": view.properties.get("viewType").cloned().unwrap_or(Value::Null),
        }));
    }
    Ok(made)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateViewArgs {
    database_id: String,
    views: Vec<ViewArg>,
}

async fn create_view(ctx: &Ctx<'_>, call: &ToolCall) -> Result<Outcome, AppError> {
    let a: CreateViewArgs = match serde_json::from_value(call.arguments.clone()) {
        Ok(a) => a,
        Err(e) => return Ok(invalid(e)),
    };
    let Ok(database_id) = Uuid::parse_str(a.database_id.trim()) else {
        return Ok(not_found());
    };
    let Ok(row) = blocks::get_block(ctx.pool, database_id).await else {
        return Ok(not_found());
    };
    if row.block_type != BlockType::Collection || !can_write(ctx, database_id).await {
        return Ok(not_found());
    }
    if a.views.is_empty() {
        return Ok(invalid("views: at least one"));
    }
    let schema = collection_service::parse_schema(&row.properties)?;
    let views = match add_views(ctx, &call.id, database_id, &schema, a.views).await {
        Ok(v) => v,
        Err(AppError::ValidationError(e)) => return Ok(invalid(e)),
        Err(e) => match e.as_refusal() {
            Some(r) => return Ok(invalid(r.message.clone())),
            None => return Err(e),
        },
    };
    journal(ctx, CREATE_VIEW, Some(database_id), &[database_id]).await;
    let title = title_of(&row);
    Ok(Outcome::Done {
        result: result(json!({ "databaseId": database_id, "views": views })),
        links: vec![link(database_id, &title, "database", None, "modified")],
    })
}

// ---------------------------------------------------------------- images

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ImageArg {
    block_id: String,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    upload_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddImagesArgs {
    images: Vec<ImageArg>,
}

/// The file a call names: one an agent of this person sent
/// (`agent_upload_service`), or one downloaded under the outbound guard
/// (public addresses only, bounded size and time) and kept. Never a raw
/// file id, and never the address in an error.
async fn fetch_source(
    ctx: &Ctx<'_>,
    url: Option<&str>,
    upload_id: Option<&str>,
    name: Option<&str>,
    images_only: bool,
) -> Result<FileRow, String> {
    use crate::services::outbound_http::{FetchLimits, fetch_public};
    let raw = match (url, upload_id) {
        (None, Some(id)) => {
            let id = Uuid::parse_str(id.trim()).map_err(|_| "upload_not_found".to_string())?;
            let file = agent_uploads::file_of(ctx.pool, ctx.user_id, id)
                .await
                .map_err(|_| "unavailable".to_string())?
                .ok_or_else(|| "upload_not_found".to_string())?;
            if images_only && !file.mime_type.starts_with("image/") {
                return Err("not an image".into());
            }
            return Ok(file);
        }
        (Some(url), None) => url,
        _ => return Err("give either url or uploadId".into()),
    };
    let url = url::Url::parse(raw.trim()).map_err(|_| "not a web address".to_string())?;
    let limits = FetchLimits {
        allow_private: false,
        max_bytes: MAX_WEB_BYTES,
        timeout: std::time::Duration::from_secs(20),
        max_redirects: 3,
        user_agent: "Devotion",
    };
    let bytes = fetch_public(&url, &limits)
        .await
        .map_err(|e| e.to_string())?;
    let kind = infer::get(&bytes);
    if images_only && !kind.is_some_and(|k| k.mime_type().starts_with("image/")) {
        return Err("not an image".into());
    }
    let filename = name
        .or_else(|| url.path_segments().and_then(|mut s| s.next_back()))
        .and_then(agent_upload_service::clean_filename)
        .unwrap_or_else(|| format!("file.{}", kind.map_or("bin", |k| k.extension())));
    let mime = kind.map_or_else(
        || agent_upload_service::declared_mime(&filename),
        |k| k.mime_type(),
    );
    file_service::store_file(ctx.pool, &filename, mime, &bytes)
        .await
        .map_err(|e| match e {
            AppError::ValidationError(_) => "this type of file is not accepted".to_string(),
            _ => "could not be kept".to_string(),
        })
}

/// intelligence/deposit-a-reflection — images on what this task created
/// (an image on someone's existing page is a change: not here). Each is
/// recorded before it is written, so a replay never downloads twice.
async fn add_images(ctx: &Ctx<'_>, call: &ToolCall) -> Result<Outcome, AppError> {
    let a: AddImagesArgs = match serde_json::from_value(call.arguments.clone()) {
        Ok(a) => a,
        Err(e) => return Ok(invalid(e)),
    };
    if a.images.is_empty() || a.images.len() > MAX_IMAGES {
        return Ok(invalid(format!("between 1 and {MAX_IMAGES} images")));
    }
    let changes = store::changes(ctx.pool, ctx.task_id).await?;
    let asked: Vec<Uuid> = a
        .images
        .iter()
        .filter_map(|i| Uuid::parse_str(i.block_id.trim()).ok())
        .collect();
    let owned: HashSet<Uuid> = store::agent_owned(ctx.pool, ctx.user_id, ctx.task_id, &asked)
        .await?
        .into_iter()
        .collect();
    let mut report = Vec::new();
    let mut links = Vec::new();
    for (i, img) in a.images.into_iter().enumerate() {
        let id = Uuid::parse_str(img.block_id.trim()).ok();
        let own = id.filter(|id| {
            owned.contains(id)
                || changes.iter().any(|c| {
                    c.block_id == *id && matches!(c.kind.as_str(), "created_entry" | "created_page")
                })
        });
        let Some(id) = own else {
            report.push(json!({ "blockId": img.block_id, "error": "not_created_by_this_task" }));
            continue;
        };
        let op = format!("{}/image{i}", call.id);
        if already_recorded(ctx, &op).await? {
            report.push(json!({ "blockId": id, "status": "done" }));
            continue;
        }
        let Ok(row) = blocks::get_block(ctx.pool, id).await else {
            report.push(json!({ "blockId": id, "error": "not_found" }));
            continue;
        };
        match fetch_source(
            ctx,
            img.url.as_deref(),
            img.upload_id.as_deref(),
            None,
            true,
        )
        .await
        {
            Ok(file) => {
                let cover = format!("/api/files/{}", file.id);
                store::record_change(
                    ctx.pool,
                    ctx.task_id,
                    &op,
                    id,
                    "set_cover",
                    row.properties.get("cover"),
                    Some(&json!(cover)),
                )
                .await?;
                block_service::update_block_properties(
                    ctx.pool,
                    id,
                    json!({ "cover": cover }),
                    ctx.user_id,
                )
                .await?;
                let in_database = match row.parent_id {
                    Some(p) => blocks::get_block(ctx.pool, p)
                        .await
                        .is_ok_and(|b| b.block_type == BlockType::Collection),
                    None => false,
                };
                let kind = if in_database { "entry" } else { "page" };
                let database = (kind == "entry").then_some(row.parent_id).flatten();
                links.push(link(id, &title_of(&row), kind, database, "modified"));
                report.push(json!({ "blockId": id, "status": "done" }));
            }
            Err(e) => report.push(json!({ "blockId": id, "error": e })),
        }
    }
    if !links.is_empty() {
        journal(ctx, ADD_IMAGES, None, &[]).await;
    }
    Ok(Outcome::Done {
        result: result(json!({ "images": report })),
        links,
    })
}

// ----------------------------------------------------------------- files

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FileArg {
    page_id: String,
    #[serde(default)]
    upload_id: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    caption: Option<String>,
    #[serde(default)]
    under_heading: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddFilesArgs {
    files: Vec<FileArg>,
}

fn node_text(node: &Value, out: &mut String) {
    if let Some(t) = node.get("text").and_then(Value::as_str) {
        out.push_str(t);
    }
    for child in node
        .get("children")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        node_text(child, out);
    }
}

/// A heading as it is compared: case, spaces around and Markdown marks
/// aside.
fn heading_key(raw: &str) -> String {
    raw.trim().trim_start_matches('#').trim().to_lowercase()
}

/// Where in `body` the heading reading `wanted` is.
fn heading_at(body: &[Value], wanted: &str) -> Option<usize> {
    let wanted = heading_key(wanted);
    body.iter().position(|n| {
        let mut text = String::new();
        node_text(n, &mut text);
        matches!(
            n["type"].as_str(),
            Some("h1" | "h2" | "h3" | "h4" | "h5" | "h6")
        ) && heading_key(&text) == wanted
    })
}

fn body_of(row: &BlockRow) -> Vec<Value> {
    row.properties
        .get("content")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The block showing `file`: an image in the page, or an attachment.
fn file_node(file: &FileRow, caption: Option<&str>) -> Value {
    let url = format!("/api/files/{}", file.id);
    let mut node = if file.mime_type.starts_with("image/") {
        json!({ "type": "img", "url": url, "children": [{ "text": "" }] })
    } else {
        json!({ "type": "file", "url": url, "name": file.filename, "children": [{ "text": "" }] })
    };
    if let Some(c) = caption.map(str::trim).filter(|c| !c.is_empty()) {
        node["caption"] = json!([{ "text": c }]);
    }
    node
}

/// intelligence/attach-files-from-agents — images and documents in the
/// text of a page. On a page the agent owns it runs at once; elsewhere it
/// changes what the person has, so it waits for "Approve". Each file is
/// recorded before it is written and undone on its own.
async fn add_files(ctx: &Ctx<'_>, call: &ToolCall, approved: bool) -> Result<Outcome, AppError> {
    let a: AddFilesArgs = match serde_json::from_value(call.arguments.clone()) {
        Ok(a) => a,
        Err(e) => return Ok(invalid(e)),
    };
    if a.files.is_empty() || a.files.len() > MAX_FILES {
        return Ok(invalid(format!("between 1 and {MAX_FILES} files")));
    }
    // Every page and heading is checked before anything is asked or
    // written.
    let mut pages: HashMap<Uuid, BlockRow> = HashMap::new();
    let mut targets: Vec<Uuid> = Vec::new();
    for f in &a.files {
        if f.url.is_some() == f.upload_id.is_some() {
            return Ok(invalid("each file has either url or uploadId"));
        }
        let Ok(id) = Uuid::parse_str(f.page_id.trim()) else {
            return Ok(not_found());
        };
        if let Entry::Vacant(slot) = pages.entry(id) {
            if !writable_page(ctx, id).await? {
                return Ok(not_found());
            }
            slot.insert(blocks::get_block(ctx.pool, id).await?);
        }
        if let Some(h) = &f.under_heading
            && heading_at(&body_of(&pages[&id]), h).is_none()
        {
            return Ok(invalid(format!("no heading '{h}' in the page")));
        }
        targets.push(id);
    }
    let asked: Vec<Uuid> = pages.keys().copied().collect();
    let mut ours: HashSet<Uuid> = store::created_ids(ctx.pool, ctx.task_id)
        .await?
        .into_iter()
        .collect();
    ours.extend(store::agent_owned(ctx.pool, ctx.user_id, ctx.task_id, &asked).await?);
    let all_ours = asked.iter().all(|id| ours.contains(id));
    if !approved && !all_ours && !already_recorded(ctx, &call.id).await? {
        let mut items: Vec<ValidationItem> = Vec::new();
        for (f, id) in a.files.iter().zip(&targets) {
            // The person sees what would come in: the sent file's own
            // name, or the address it would be downloaded from.
            let shown = match (&f.url, &f.upload_id) {
                (Some(url), _) => url.clone(),
                (_, Some(_)) => {
                    match fetch_source(ctx, None, f.upload_id.as_deref(), None, false).await {
                        Ok(file) => file.filename,
                        Err(e) => return Ok(invalid(e)),
                    }
                }
                _ => String::new(),
            };
            let change = ValidationChange {
                column: shown,
                before: Value::Null,
                after: json!(f.under_heading),
            };
            match items.iter_mut().find(|i| i.id == *id) {
                Some(item) => item.changes.push(change),
                None => items.push(ValidationItem {
                    id: *id,
                    title: title_of(&pages[id]),
                    kind: "page".into(),
                    database_id: None,
                    database_title: None,
                    changes: vec![change],
                }),
            }
        }
        return Ok(Outcome::Ask(Pending::Validation {
            call_id: call.id.clone(),
            tool: ADD_FILES.into(),
            items,
        }));
    }
    let mut report = Vec::new();
    let mut links: Vec<Link> = Vec::new();
    // Files put under the same heading keep the order they were given in.
    let mut placed: HashMap<(Uuid, String), usize> = HashMap::new();
    for (i, (f, id)) in a.files.iter().zip(&targets).enumerate() {
        let op = format!("{}/file{i}", call.id);
        if already_recorded(ctx, &op).await? {
            report.push(json!({ "pageId": id, "status": "done" }));
            continue;
        }
        let file = match fetch_source(
            ctx,
            f.url.as_deref(),
            f.upload_id.as_deref(),
            f.name.as_deref(),
            false,
        )
        .await
        {
            Ok(file) => file,
            Err(e) => {
                report.push(json!({ "pageId": id, "error": e }));
                continue;
            }
        };
        let row = blocks::get_block(ctx.pool, *id).await?;
        let base = body_of(&row);
        let mut body = base.clone();
        let node = file_node(&file, f.caption.as_deref());
        let at = f.under_heading.as_deref().and_then(|h| {
            let rank = placed.entry((*id, heading_key(h))).or_insert(0);
            let at = heading_at(&base, h)? + 1 + *rank;
            *rank += 1;
            Some(at)
        });
        body.insert(at.unwrap_or(base.len()).min(base.len()), node);
        store::record_change(
            ctx.pool,
            ctx.task_id,
            &op,
            *id,
            "added_file",
            None,
            Some(&json!({ "name": file.filename, "url": format!("/api/files/{}", file.id) })),
        )
        .await?;
        // `base`: what someone types in the page meanwhile is kept.
        block_service::update_block_properties_from(
            ctx.pool,
            *id,
            json!({ "content": body }),
            Some(base),
            ctx.user_id,
        )
        .await?;
        if !links.iter().any(|l| l.id == *id) {
            links.push(link(*id, &title_of(&row), "page", None, "modified"));
        }
        report.push(json!({ "pageId": id, "name": file.filename, "status": "done" }));
    }
    if !links.is_empty() {
        let ids: Vec<Uuid> = links.iter().map(|l| l.id).collect();
        journal(ctx, ADD_FILES, ids.first().copied(), &ids).await;
    }
    Ok(Outcome::Done {
        result: result(json!({ "files": report })),
        links,
    })
}

// --------------------------------------------------------------- deposit

/// One step of a deposit, run as the tool it stands for under a call id
/// of its own (derived from the deposit's), so a replay finds each step
/// recorded and makes nothing twice.
async fn step(
    ctx: &Ctx<'_>,
    call: &ToolCall,
    key: &str,
    tool: &str,
    args: Value,
) -> Result<Value, String> {
    let sub = ToolCall {
        id: format!("{}/{key}", call.id),
        name: tool.to_string(),
        arguments: args,
    };
    let outcome = match tool {
        CREATE_PAGE => create_page(ctx, &sub).await,
        CREATE_DATABASE => create_database(ctx, &sub).await,
        CREATE_ENTRIES => create_entries(ctx, &sub).await,
        ADD_IMAGES => add_images(ctx, &sub).await,
        _ => return Err("unknown step".into()),
    }
    .map_err(|e| format!("{tool}: {e:?}"))?;
    match outcome {
        Outcome::Done { result, .. } => {
            let v: Value = serde_json::from_str(&result).unwrap_or(Value::Null);
            match v.get("error") {
                Some(e) => Err(format!(
                    "{tool}: {e} {}",
                    v.get("detail").unwrap_or(&Value::Null)
                )),
                None => Ok(v),
            }
        }
        // Entries go into a database this deposit created: never asked.
        Outcome::Ask(_) => Err(format!("{tool}: waits for the person")),
    }
}

/// intelligence/deposit-a-reflection — a page, its databases (columns,
/// views, entries) and images in one call. Generic: nothing in it knows
/// about trips. It runs the existing tools, so the risk rule, the change
/// log and "Undo everything" are theirs.
async fn deposit(ctx: &Ctx<'_>, call: &ToolCall) -> Result<Outcome, AppError> {
    let mut args = match call.arguments.clone() {
        Value::Object(m) => m,
        _ => return Ok(invalid("an object")),
    };
    let databases: Vec<Value> = match args.remove("databases") {
        None => vec![],
        Some(Value::Array(a)) if a.len() <= MAX_DEPOSIT_DATABASES => a,
        Some(_) => {
            return Ok(invalid(format!(
                "at most {MAX_DEPOSIT_DATABASES} databases"
            )));
        }
    };
    let page_image = args
        .remove("image")
        .and_then(|v| v.as_str().map(str::to_string));
    let page = match step(ctx, call, "page", CREATE_PAGE, Value::Object(args)).await {
        Ok(v) => v,
        Err(e) => return Ok(invalid(e)),
    };
    let Some(page_id) = page["pageId"].as_str().map(str::to_string) else {
        return Ok(failed("unavailable"));
    };
    let page_title = page["title"].as_str().unwrap_or_default().to_string();
    let mut images: Vec<Value> = Vec::new();
    if let Some(url) = page_image {
        images.push(json!({ "blockId": page_id, "url": url }));
    }
    let mut made = Vec::new();
    let mut problems = Vec::new();
    for (i, db) in databases.into_iter().enumerate() {
        let Value::Object(mut db) = db else {
            problems.push(format!("database {i}: not an object"));
            continue;
        };
        let entries = db.remove("entries");
        db.insert("parentPageId".into(), json!(page_id));
        let created = match step(
            ctx,
            call,
            &format!("db{i}"),
            CREATE_DATABASE,
            Value::Object(db),
        )
        .await
        {
            Ok(v) => v,
            Err(e) => {
                problems.push(e);
                continue;
            }
        };
        let database_id = created["databaseId"].clone();
        let mut summary = json!({
            "databaseId": database_id,
            "title": created["title"],
            "views": created["views"],
        });
        let mut rows: Vec<Value> = match entries {
            Some(Value::Array(a)) => a,
            _ => vec![],
        };
        let wanted: Vec<(String, String)> = rows
            .iter_mut()
            .filter_map(|r| {
                let obj = r.as_object_mut()?;
                let url = obj.remove("image")?.as_str()?.to_string();
                let title = obj
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                Some((title, url))
            })
            .collect();
        if !rows.is_empty() {
            match step(
                ctx,
                call,
                &format!("db{i}/entries"),
                CREATE_ENTRIES,
                json!({ "databaseId": database_id, "rows": rows }),
            )
            .await
            {
                Ok(v) => {
                    summary["entries"] = v["created"].clone();
                    if let Some(c) = v.get("toCheck") {
                        summary["toCheck"] = c.clone();
                    }
                    let mut pool: Vec<(String, Value)> = v["entries"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|e| {
                            (
                                e["title"].as_str().unwrap_or("").to_string(),
                                e["id"].clone(),
                            )
                        })
                        .collect();
                    for (title, url) in wanted {
                        if let Some(pos) = pool.iter().position(|(t, _)| t.trim() == title.trim()) {
                            let (_, id) = pool.remove(pos);
                            images.push(json!({ "blockId": id, "url": url }));
                        }
                    }
                }
                Err(e) => problems.push(e),
            }
        }
        made.push(summary);
    }
    let mut image_report = Value::Null;
    for (n, chunk) in images.chunks(MAX_IMAGES).enumerate() {
        match step(
            ctx,
            call,
            &format!("images{n}"),
            ADD_IMAGES,
            json!({ "images": chunk }),
        )
        .await
        {
            Ok(v) => {
                let failed: Vec<Value> = v["images"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|r| r.get("error").is_some())
                    .cloned()
                    .collect();
                if !failed.is_empty() {
                    image_report = json!(failed);
                }
            }
            Err(e) => problems.push(e),
        }
    }
    let Ok(page_uuid) = Uuid::parse_str(&page_id) else {
        return Ok(failed("unavailable"));
    };
    let mut out = json!({ "pageId": page_id, "title": page_title, "databases": made });
    if !problems.is_empty() {
        out["problems"] = json!(problems);
    }
    if !image_report.is_null() {
        out["imagesNotKept"] = image_report;
    }
    Ok(Outcome::Done {
        result: result(out),
        links: vec![link(page_uuid, &page_title, "page", None, "created")],
    })
}

/// Whether this task created `database_id` itself, or (for an agent)
/// one of the person's agents did and it was not retouched since.
async fn task_created(ctx: &Ctx<'_>, database_id: Uuid) -> Result<bool, AppError> {
    if store::changes(ctx.pool, ctx.task_id)
        .await?
        .iter()
        .any(|c| c.block_id == database_id && c.kind == "created_database")
    {
        return Ok(true);
    }
    Ok(
        !store::agent_owned(ctx.pool, ctx.user_id, ctx.task_id, &[database_id])
            .await?
            .is_empty(),
    )
}

/// The "to check" column's name, in the person's language.
async fn to_check_column(ctx: &Ctx<'_>) -> String {
    let lang: Option<String> = sqlx::query_scalar("SELECT language FROM users WHERE id = $1")
        .bind(ctx.user_id)
        .fetch_optional(ctx.pool)
        .await
        .ok()
        .flatten()
        .flatten();
    match lang.as_deref() {
        Some(l) if l.starts_with("en") => "To check".into(),
        _ => "À vérifier".into(),
    }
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
    // A time without seconds, with its offset ("2026-12-03T08:25+01:00",
    // "…Z"), as agents and people write it. Never a time without offset.
    let with_z = s.strip_suffix('Z').map(|r| format!("{r}+00:00"));
    let candidate = with_z.as_deref().unwrap_or(s);
    for fmt in ["%Y-%m-%dT%H:%M%:z", "%Y-%m-%d %H:%M%:z"] {
        if let Ok(d) = chrono::DateTime::parse_from_str(candidate, fmt) {
            return Some(
                d.with_timezone(&chrono::Utc)
                    .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            );
        }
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
    // intelligence/deposit-a-reflection — a database this task created
    // holds nothing of the person's yet: its entries are written at once.
    // A doubtful value does not block: the entry is ticked in a "to
    // check" column the person can filter on, and the agent is told.
    if task_created(ctx, database_id).await? {
        let mut to_check = Vec::new();
        if flagged {
            let column = to_check_column(ctx).await;
            add_missing_columns(
                ctx,
                database_id,
                &[(column.clone(), PropertyType::Boolean, vec![])],
            )
            .await?;
            for row in rows.iter_mut().filter(|r| !r.flags.is_empty()) {
                row.values.insert(column.clone(), Value::Bool(true));
                to_check.push(json!({ "title": row.title, "asWritten": row.written }));
            }
        }
        write_entries(ctx, &call.id, database_id, &rows).await?;
        let outcome = created_result(ctx, call, database_id, &title_of(&database)).await?;
        return Ok(match outcome {
            Outcome::Done { result: r, links } if !to_check.is_empty() => {
                let mut v: Value = serde_json::from_str(&r).unwrap_or(json!({}));
                v["toCheck"] = json!(to_check);
                Outcome::Done {
                    result: result(v),
                    links,
                }
            }
            other => other,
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
    let mut ours: HashSet<Uuid> = store::created_ids(ctx.pool, ctx.task_id)
        .await?
        .into_iter()
        .collect();
    // intelligence/let-agents-continue-their-work — what the person's
    // agents made and the person has not retouched stays theirs.
    let ids: Vec<Uuid> = planned.iter().map(|p| p.entry.id).collect();
    ours.extend(store::agent_owned(ctx.pool, ctx.user_id, ctx.task_id, &ids).await?);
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
    permission_service::share_with_agent(ctx.pool, &ctx.viewer.graph, &ctx.viewer.caller, page.id)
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

// ------------------------------------------------------------- dashboards

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NewWidgetArg {
    #[serde(rename = "type")]
    kind: WidgetType,
    database_id: Option<Uuid>,
    config: Option<Value>,
    x: Option<u8>,
    y: Option<u8>,
    w: Option<u8>,
    h: Option<u8>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ChangedWidgetArg {
    widget: Uuid,
    database_id: Option<Uuid>,
    config: Option<Value>,
    x: Option<u8>,
    y: Option<u8>,
    w: Option<u8>,
    h: Option<u8>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateDashboardArgs {
    title: String,
    widgets: Vec<NewWidgetArg>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateDashboardArgs {
    dashboard_id: Uuid,
    title: Option<String>,
    #[serde(default)]
    remove: Vec<Uuid>,
    #[serde(default)]
    change: Vec<ChangedWidgetArg>,
    #[serde(default)]
    add: Vec<NewWidgetArg>,
}

/// New widgets under ids of their own call, so a replay makes the same.
fn widgets_to_add(ctx: &Ctx<'_>, call: &ToolCall, widgets: Vec<NewWidgetArg>) -> Vec<WidgetAdd> {
    widgets
        .into_iter()
        .enumerate()
        .map(|(i, w)| WidgetAdd {
            id: derived_id(ctx.task_id, &format!("{}/widget{i}", call.id)),
            widget_type: w.kind,
            data_source_id: w.database_id,
            config: w.config,
            place: Place {
                x: w.x,
                y: w.y,
                w: w.w,
                h: w.h,
            },
        })
        .collect()
}

/// The layout `edit` makes, or what to tell the agent: a database it
/// cannot read answers like a missing one, a refusal says what is wrong.
async fn planned_layout(
    ctx: &Ctx<'_>,
    layout: Vec<WidgetLayoutEntry>,
    edit: LayoutEdit,
) -> Result<Result<Vec<WidgetLayoutEntry>, Outcome>, AppError> {
    // New settings are checked against the widget's database, new or
    // kept; a move or a resize reads nothing of it.
    let set = edit
        .change
        .iter()
        .filter(|c| c.data_source_id.is_some() || c.config.is_some());
    let changed = set.filter_map(|c| {
        let kept = layout.iter().find(|e| e.id == c.id);
        c.data_source_id.or(kept.and_then(|e| e.data_source_id))
    });
    let added = edit.add.iter().filter_map(|a| a.data_source_id);
    let sources: HashSet<Uuid> = changed.chain(added).collect();
    for source in sources {
        if !widget_service::can_show(ctx.viewer, ctx.pool, source).await {
            return Ok(Err(not_found()));
        }
    }
    match widget_service::plan_layout(ctx.pool, layout, edit).await {
        Ok(layout) => Ok(Ok(layout)),
        Err(e) => match e.as_refusal() {
            Some(r) => Ok(Err(invalid(r.message))),
            None => Err(e),
        },
    }
}

/// dashboards/dashboards-from-agents — a dashboard and its widgets in one
/// call, all of them or nothing.
async fn create_dashboard(ctx: &Ctx<'_>, call: &ToolCall) -> Result<Outcome, AppError> {
    let a: CreateDashboardArgs = match serde_json::from_value(call.arguments.clone()) {
        Ok(a) => a,
        Err(e) => return Ok(invalid(e)),
    };
    let title = match clean_title(&a.title) {
        Ok(t) => t,
        Err(e) => return Ok(invalid(e)),
    };
    if a.widgets.len() > MAX_WIDGETS_AT_ONCE {
        return Ok(invalid(format!("at most {MAX_WIDGETS_AT_ONCE} widgets")));
    }
    let edit = LayoutEdit {
        add: widgets_to_add(ctx, call, a.widgets),
        ..Default::default()
    };
    let layout = match planned_layout(ctx, Vec::new(), edit).await? {
        Ok(l) => l,
        Err(outcome) => return Ok(outcome),
    };
    let id = derived_id(ctx.task_id, &format!("{}/dashboard", call.id));
    let state = widget_service::dashboard_state(&title, &layout);
    store::record_change(
        ctx.pool,
        ctx.task_id,
        &call.id,
        id,
        "created_dashboard",
        None,
        Some(&state),
    )
    .await?;
    block_service::create_dashboard_as(ctx.pool, id, state, ctx.user_id, &ctx.viewer.graph).await?;
    permission_service::share_with_agent(ctx.pool, &ctx.viewer.graph, &ctx.viewer.caller, id)
        .await?;
    journal(ctx, CREATE_DASHBOARD, Some(id), &[id]).await;
    let widgets = widget_service::describe_widgets(ctx.pool, ctx.viewer, &layout).await?;
    Ok(Outcome::Done {
        result: result(json!({ "dashboardId": id, "title": title, "widgets": widgets })),
        links: vec![link(id, &title, "dashboard", None, "created")],
    })
}

/// Only what the agent named: an approved call runs with the person's own
/// rights, and its result goes back to the agent (`task_status`), so it
/// must not describe widgets whose database the agent cannot read.
fn dashboard_updated(id: Uuid, title: &str) -> Outcome {
    Outcome::Done {
        result: result(json!({ "dashboardId": id, "title": title })),
        links: vec![link(id, title, "dashboard", None, "modified")],
    }
}

/// What the person approves: the title, then each widget added, removed
/// or changed, whole, for the screen to word.
async fn dashboard_changes(
    ctx: &Ctx<'_>,
    titles: (&str, &str),
    before: &[WidgetLayoutEntry],
    after: &[WidgetLayoutEntry],
) -> Result<Vec<ValidationChange>, AppError> {
    let mut changes = Vec::new();
    if titles.0 != titles.1 {
        changes.push(ValidationChange {
            column: "title".into(),
            before: json!(titles.0),
            after: json!(titles.1),
        });
    }
    let gone = before
        .iter()
        .filter(|b| after.iter().all(|a| a.id != b.id))
        .map(|b| (Some(b), None));
    let kept = after
        .iter()
        .map(|a| (before.iter().find(|b| b.id == a.id), Some(a)))
        .filter(|(b, a)| *b != *a);
    for (b, a) in gone.chain(kept) {
        let mut sides = Vec::new();
        for side in [b, a] {
            sides.push(match side {
                Some(e) => {
                    let one = std::slice::from_ref(e);
                    widget_service::describe_widgets(ctx.pool, ctx.viewer, one)
                        .await?
                        .remove(0)
                }
                None => Value::Null,
            });
        }
        let after = sides.pop().unwrap_or(Value::Null);
        changes.push(ValidationChange {
            column: "widget".into(),
            before: sides.pop().unwrap_or(Value::Null),
            after,
        });
    }
    Ok(changes)
}

/// dashboards/dashboards-from-agents — title and widgets changed at once,
/// after the person's approval on a dashboard that is theirs.
async fn update_dashboard(
    ctx: &Ctx<'_>,
    call: &ToolCall,
    approved: bool,
) -> Result<Outcome, AppError> {
    let a: UpdateDashboardArgs = match serde_json::from_value(call.arguments.clone()) {
        Ok(a) => a,
        Err(e) => return Ok(invalid(e)),
    };
    if [a.remove.len(), a.change.len(), a.add.len()]
        .iter()
        .any(|n| *n > MAX_WIDGETS_AT_ONCE)
    {
        return Ok(invalid(format!("at most {MAX_WIDGETS_AT_ONCE} widgets")));
    }
    let id = a.dashboard_id;
    if !can_write(ctx, id).await {
        return Ok(not_found());
    }
    let row = match blocks::get_block(ctx.pool, id).await {
        Ok(row) if row.block_type == BlockType::Dashboard => row,
        Ok(_) | Err(AppError::NotFound(_)) => return Ok(not_found()),
        Err(e) => return Err(e),
    };
    let old_title = title_of(&row);
    let layout = widget_service::read_layout(&row);
    let before = widget_service::current_state(&row);
    // A replay finds the change already made.
    let recorded = store::change(ctx.pool, ctx.task_id, &call.id).await?;
    if recorded.is_some_and(|c| c.after.as_ref() == Some(&before)) {
        return Ok(dashboard_updated(id, &old_title));
    }
    let title = match a.title.as_deref().map(clean_title) {
        None => old_title.clone(),
        Some(Ok(t)) => t,
        Some(Err(e)) => return Ok(invalid(e)),
    };
    let edit = LayoutEdit {
        remove: a.remove,
        change: a
            .change
            .into_iter()
            .map(|c| WidgetChange {
                id: c.widget,
                data_source_id: c.database_id,
                config: c.config,
                place: Place {
                    x: c.x,
                    y: c.y,
                    w: c.w,
                    h: c.h,
                },
            })
            .collect(),
        add: widgets_to_add(ctx, call, a.add),
    };
    let next = match planned_layout(ctx, layout.clone(), edit).await? {
        Ok(l) => l,
        Err(outcome) => return Ok(outcome),
    };
    let after = widget_service::dashboard_state(&title, &next);
    if after == before {
        return Ok(invalid("nothing to change"));
    }
    let ours = store::created_ids(ctx.pool, ctx.task_id)
        .await?
        .contains(&id)
        || !store::agent_owned(ctx.pool, ctx.user_id, ctx.task_id, &[id])
            .await?
            .is_empty();
    if !approved && !ours {
        let changes = dashboard_changes(ctx, (&old_title, &title), &layout, &next).await?;
        return Ok(Outcome::Ask(Pending::Validation {
            call_id: call.id.clone(),
            tool: UPDATE_DASHBOARD.into(),
            items: vec![ValidationItem {
                id,
                title: old_title,
                kind: "dashboard".into(),
                database_id: None,
                database_title: None,
                changes,
            }],
        }));
    }
    store::record_change(
        ctx.pool,
        ctx.task_id,
        &call.id,
        id,
        "modified_dashboard",
        Some(&before),
        Some(&after),
    )
    .await?;
    if widget_service::replace_state(ctx.pool, id, &before, &after)
        .await?
        .is_none()
    {
        // Left behind, the record would show a change never made, newer
        // than the edit that prevented it.
        store::forget_change(ctx.pool, ctx.task_id, &call.id).await?;
        return Ok(failed("dashboard_changed_meanwhile"));
    }
    journal(ctx, UPDATE_DASHBOARD, Some(id), &[id]).await;
    Ok(dashboard_updated(id, &title))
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
        CREATE_VIEW => create_view(ctx, call).await,
        ADD_IMAGES => add_images(ctx, call).await,
        ADD_FILES => add_files(ctx, call, approved).await,
        DEPOSIT => deposit(ctx, call).await,
        CREATE_DASHBOARD => create_dashboard(ctx, call).await,
        UPDATE_DASHBOARD => update_dashboard(ctx, call, approved).await,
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

    #[test]
    fn iso_date_takes_a_time_with_its_offset_never_without() {
        assert_eq!(
            iso_date("2026-12-03T08:25+01:00").as_deref(),
            Some("2026-12-03T07:25:00Z")
        );
        assert_eq!(
            iso_date("2026-12-03T08:25Z").as_deref(),
            Some("2026-12-03T08:25:00Z")
        );
        assert_eq!(
            iso_date("2026-12-03T08:25:30+01:00").as_deref(),
            Some("2026-12-03T07:25:30Z")
        );
        assert_eq!(iso_date("2026-12-03T08:25"), None);
        assert_eq!(
            iso_date("2026-12-03").as_deref(),
            Some("2026-12-03T00:00:00Z")
        );
    }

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
