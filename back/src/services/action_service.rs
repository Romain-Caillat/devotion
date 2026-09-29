//! editor/run-action-buttons — run an action button's steps with the
//! rights of whoever clicks it.
//!
//! - **One write path.** Each step calls the service function behind
//!   the matching REST route and repeats that route's gates (the
//!   linked-view read rule first, then the role), so a step can do
//!   exactly what its clicker could do by hand, and an object they
//!   cannot see fails as "not found", like everywhere else.
//! - **No transaction between steps.** A page body is written through
//!   its live document (`live_doc_service`), which takes its own
//!   transaction and room; wrapping steps in one would hold a pool
//!   connection across rooms. Steps that ran stay done; the first
//!   failing step stops the run, and the report names it.
//! - **"Here" is the editor's job.** Content inserted below the button
//!   goes into the page the clicker is editing: the server checks the
//!   right and resolves the variables, the editor inserts the nodes
//!   (its own live edits are that page's write source).
//! - One audit event per run, with its outcome.
//!
//! The steps model is `devotion_shared::models::action`: it knows
//! nothing about clicks, so a future trigger can call [`run`] too.

use chrono::{DateTime, FixedOffset, NaiveDate, SecondsFormat, Utc};
use devotion_shared::models::action::{ActionProgram, ActionStep, Target};
use devotion_shared::models::{BlockType, Property, PropertyType};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::blocks;
use crate::error::{AppError, classify_validation};
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::auth::CallerIdentity;
use crate::services::permission_service::{PermissionGraph, Relation, ensure_role};
use crate::services::{block_service, collection_service, linked_view_service};

/// Node types never copied by a step into another page: they point at a
/// database or a view the copy would share with the original (the same
/// aliasing `duplicate_page` refuses).
const UNCOPYABLE_NODES: [&str; 2] = ["linked_view", "database_view"];
const MAX_VARIABLE_TEXT_CHARS: usize = 100;

/// When the run happens, as the clicker's device sees it. Every field
/// is optional: missing ones fall back to the server's UTC clock.
#[derive(Debug, Clone, Default)]
pub struct RunClock {
    /// The clicker's calendar day (their timezone).
    pub today: Option<NaiveDate>,
    /// The clicker's current time, with their UTC offset.
    pub now: Option<DateTime<FixedOffset>>,
    /// `{today}` / `{date}` as written in text, in the clicker's language.
    pub today_text: Option<String>,
    /// `{now}` as written in text.
    pub now_text: Option<String>,
}

/// The values the variables stand for in one run.
#[derive(Debug, Clone)]
pub struct Variables {
    today_iso: String,
    now_rfc3339: String,
    today_text: String,
    now_text: String,
    me: String,
}

impl Variables {
    pub fn new(clock: RunClock, me: String) -> Self {
        let now = clock.now.unwrap_or_else(|| Utc::now().fixed_offset());
        let today = clock.today.unwrap_or_else(|| now.date_naive());
        let clip = |s: Option<String>| {
            s.map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty() && t.chars().count() <= MAX_VARIABLE_TEXT_CHARS)
        };
        let today_iso = today.format("%Y-%m-%d").to_string();
        let now_rfc3339 = now.to_rfc3339_opts(SecondsFormat::Secs, true);
        Self {
            today_text: clip(clock.today_text).unwrap_or_else(|| today_iso.clone()),
            now_text: clip(clock.now_text).unwrap_or_else(|| now_rfc3339.clone()),
            today_iso,
            now_rfc3339,
            me,
        }
    }

    /// Replace every variable in a piece of text.
    pub fn text(&self, raw: &str) -> String {
        raw.replace("{today}", &self.today_text)
            .replace("{date}", &self.today_text)
            .replace("{now}", &self.now_text)
            .replace("{me}", &self.me)
    }

    /// A cell value. A date cell whose whole value is a variable takes
    /// the date itself (a day is stored at UTC midnight, like the date
    /// picker does); strings anywhere else take the text form.
    fn cell(&self, property_type: Option<&PropertyType>, value: &Value) -> Value {
        if property_type == Some(&PropertyType::Date)
            && let Some(s) = value.as_str()
        {
            match s.trim() {
                "{today}" | "{date}" => return json!(format!("{}T00:00:00Z", self.today_iso)),
                "{now}" => return json!(self.now_rfc3339),
                _ => {}
            }
        }
        self.strings(value)
    }

    fn strings(&self, value: &Value) -> Value {
        match value {
            Value::String(s) => Value::String(self.text(s)),
            Value::Array(items) => Value::Array(items.iter().map(|v| self.strings(v)).collect()),
            other => other.clone(),
        }
    }

    /// Editor nodes ready to insert: variables in their text, no node
    /// ids (the copies are new nodes), no database or view markers.
    pub fn content(&self, nodes: &[Value]) -> Vec<Value> {
        nodes.iter().filter_map(|n| self.node(n)).collect()
    }

    fn node(&self, node: &Value) -> Option<Value> {
        let Value::Object(map) = node else {
            return Some(node.clone());
        };
        if map
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|t| UNCOPYABLE_NODES.contains(&t))
        {
            return None;
        }
        let mut out = serde_json::Map::with_capacity(map.len());
        for (key, value) in map {
            match (key.as_str(), value) {
                ("id", _) => {}
                ("text", Value::String(s)) => {
                    out.insert(key.clone(), Value::String(self.text(s)));
                }
                ("children", Value::Array(children)) => {
                    let kept: Vec<Value> = children.iter().filter_map(|c| self.node(c)).collect();
                    out.insert(key.clone(), Value::Array(kept));
                }
                _ => {
                    out.insert(key.clone(), value.clone());
                }
            }
        }
        // A node whose only children were markers keeps one empty leaf:
        // an element with no children is not a valid editor node.
        if let Some(Value::Array(children)) = out.get_mut("children")
            && children.is_empty()
        {
            children.push(json!({ "text": "" }));
        }
        Some(out.into())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StepStatus {
    Done,
    Failed,
    Skipped,
}

/// What became of one step. Ids and codes only: never a whole block,
/// so nothing here needs hiding or computing per reader.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepReport {
    pub id: String,
    #[serde(rename = "type")]
    pub step_type: &'static str,
    pub status: StepStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block_id: Option<Uuid>,
    /// `insertContent` here: the nodes for the editor to insert below
    /// the button, variables already filled in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub insert: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum OpenTarget {
    Page { page_id: Uuid },
    Url { url: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RunOutcome {
    Done,
    Failed,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunReport {
    pub outcome: RunOutcome,
    pub steps: Vec<StepReport>,
    /// 1-based position of the step that stopped the run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed_step: Option<usize>,
    /// What to open now the run is over (the last `open` that ran).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open: Option<OpenTarget>,
}

/// Why a step failed, as a wire code the client translates.
#[derive(Debug)]
struct StepError(String);

impl From<AppError> for StepError {
    fn from(err: AppError) -> Self {
        Self(match err {
            AppError::NotFound(_) => "NOT_FOUND".into(),
            AppError::ValidationError(msg) => classify_validation(&msg).code.to_string(),
            AppError::Refused(r) => r.code.to_string(),
            AppError::Forbidden(code) | AppError::Unauthorized(code) => code,
            AppError::TooManyRequests { .. } => "TOO_MANY_ATTEMPTS".into(),
            AppError::InternalError(msg) => {
                tracing::error!("action step failed: {msg}");
                "INTERNAL_ERROR".into()
            }
        })
    }
}

fn step_error(code: &str) -> StepError {
    StepError(code.to_string())
}

/// Who runs the steps and where the button sits.
pub struct RunScope<'a> {
    pub graph: &'a PermissionGraph,
    pub caller: &'a CallerIdentity,
    /// The block holding the button (a page or a database entry).
    pub host_id: Uuid,
    /// Its label, for the journal.
    pub label: &'a str,
}

/// What a step produced for the following ones.
struct Done {
    block_id: Option<Uuid>,
    insert: Option<Vec<Value>>,
    open: Option<OpenTarget>,
}

/// Run `program` step by step. The caller has already checked that the
/// clicker may read the host (the whole request 404s otherwise) and
/// that `program` is valid.
pub async fn run(
    pool: &PgPool,
    scope: RunScope<'_>,
    program: &ActionProgram,
    clock: RunClock,
) -> Result<RunReport, AppError> {
    let author = scope.caller.subject_id;
    let me = crate::db::household::display_name(pool, author)
        .await?
        .unwrap_or_default();
    let vars = Variables::new(clock, me);

    let mut reports = Vec::with_capacity(program.steps.len());
    let mut previous: Option<Uuid> = None;
    let mut open = None;
    let mut failed: Option<(usize, String)> = None;
    for (index, step) in program.steps.iter().enumerate() {
        if failed.is_some() {
            reports.push(StepReport {
                id: step.id().to_string(),
                step_type: step.type_name(),
                status: StepStatus::Skipped,
                block_id: None,
                insert: None,
                code: None,
            });
            continue;
        }
        match run_step(pool, &scope, &vars, step, previous).await {
            Ok(done) => {
                if done.block_id.is_some() {
                    previous = done.block_id;
                }
                if done.open.is_some() {
                    open = done.open;
                }
                reports.push(StepReport {
                    id: step.id().to_string(),
                    step_type: step.type_name(),
                    status: StepStatus::Done,
                    block_id: done.block_id,
                    insert: done.insert,
                    code: None,
                });
            }
            Err(StepError(code)) => {
                reports.push(StepReport {
                    id: step.id().to_string(),
                    step_type: step.type_name(),
                    status: StepStatus::Failed,
                    block_id: None,
                    insert: None,
                    code: Some(code.clone()),
                });
                failed = Some((index + 1, code));
            }
        }
    }

    let outcome = if failed.is_some() {
        RunOutcome::Failed
    } else {
        RunOutcome::Done
    };
    let mut details = json!({
        "label": scope.label,
        "steps": program.steps.len(),
        "outcome": outcome,
    });
    if let Some((n, code)) = &failed {
        details["failedStep"] = json!(n);
        details["failedType"] = json!(program.steps[n - 1].type_name());
        details["code"] = json!(code);
    }
    audit_service::record(
        pool,
        AuditEvent::ActionRun,
        Actor::caller(scope.caller),
        Some(scope.host_id),
        details,
    )
    .await;

    Ok(RunReport {
        outcome,
        steps: reports,
        failed_step: failed.map(|(n, _)| n),
        // Opening something after a failed run would show a half-made
        // result as if it were done.
        open: if outcome == RunOutcome::Done {
            open
        } else {
            None
        },
    })
}

/// The linked-view read rule, then the role: 404 for what the clicker
/// cannot see, 403 only for what they see but may not change.
async fn gate(
    pool: &PgPool,
    scope: &RunScope<'_>,
    id: Uuid,
    role: Relation,
) -> Result<(), StepError> {
    linked_view_service::ensure_readable_id(pool, scope.graph, scope.caller, id).await?;
    ensure_role(scope.graph, scope.caller, id, role).await?;
    Ok(())
}

/// The block a target designates (`here`, `previous`, `page`).
fn target_block(
    scope: &RunScope<'_>,
    target: &Target,
    previous: Option<Uuid>,
) -> Result<Uuid, StepError> {
    match target {
        Target::Here => Ok(scope.host_id),
        Target::Previous => previous.ok_or_else(|| step_error("ACTION_NO_PREVIOUS_RESULT")),
        Target::Page { page_id } => Ok(*page_id),
        Target::Url { .. } => Err(step_error("ACTION_INVALID_TARGET")),
    }
}

/// The schema of the database `entry_id` belongs to, or a clear code
/// when the block is not an entry.
async fn entry_schema(pool: &PgPool, entry_id: Uuid) -> Result<Vec<Property>, StepError> {
    let entry = blocks::get_block(pool, entry_id).await?;
    let parent = match entry.parent_id {
        Some(p) if entry.block_type == BlockType::Page => blocks::get_block(pool, p).await?,
        _ => return Err(step_error("ACTION_NOT_AN_ENTRY")),
    };
    if parent.block_type != BlockType::Collection {
        return Err(step_error("ACTION_NOT_AN_ENTRY"));
    }
    Ok(collection_service::parse_schema(&parent.properties)?)
}

fn property_type<'a>(schema: &'a [Property], name: &str) -> Option<&'a PropertyType> {
    let wanted = name.to_lowercase();
    schema
        .iter()
        .find(|p| p.name.to_lowercase() == wanted)
        .map(|p| &p.property_type)
}

fn cells(
    vars: &Variables,
    schema: &[Property],
    values: &serde_json::Map<String, Value>,
) -> serde_json::Map<String, Value> {
    values
        .iter()
        .map(|(k, v)| (k.clone(), vars.cell(property_type(schema, k), v)))
        .collect()
}

fn title_of(vars: &Variables, title: &Option<String>) -> Option<String> {
    title
        .as_deref()
        .map(|t| vars.text(t))
        .filter(|t| !t.trim().is_empty())
}

/// A page body is "empty" when it is one blank paragraph: appended
/// content then replaces it instead of leaving a blank first line.
fn is_blank_body(nodes: &[Value]) -> bool {
    match nodes {
        [] => true,
        [only] => {
            let children = only.get("children").and_then(Value::as_array);
            only.get("type")
                .and_then(Value::as_str)
                .is_none_or(|t| t == "p")
                && children.is_some_and(|c| {
                    c.iter().all(|leaf| {
                        leaf.get("text")
                            .and_then(Value::as_str)
                            .is_some_and(str::is_empty)
                    })
                })
        }
        _ => false,
    }
}

/// Insert `nodes` (variables already filled in) where `target` says:
/// handed back for the editor below the button (`here`), or appended
/// to another page's body.
async fn insert_nodes(
    pool: &PgPool,
    scope: &RunScope<'_>,
    target: &Target,
    previous: Option<Uuid>,
    nodes: Vec<Value>,
) -> Result<Done, StepError> {
    let page_id = target_block(scope, target, previous)?;
    gate(pool, scope, page_id, Relation::Editor).await?;
    let page = blocks::get_block(pool, page_id).await?;
    if page.block_type != BlockType::Page {
        return Err(step_error("ACTION_NOT_A_PAGE"));
    }
    if matches!(target, Target::Here) {
        return Ok(Done {
            block_id: Some(page_id),
            insert: Some(nodes),
            open: None,
        });
    }
    if nodes.is_empty() {
        return Ok(Done {
            block_id: Some(page_id),
            insert: None,
            open: None,
        });
    }
    // Append to the body as it is now, and say so (`base`): the live
    // document then merges only this insertion, never undoing what
    // someone typed meanwhile.
    crate::services::live_doc_service::LiveDocs::global()
        .save_if_open(page_id)
        .await?;
    let current: Vec<Value> = blocks::get_block(pool, page_id)
        .await?
        .properties
        .get("content")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut body = if is_blank_body(&current) {
        Vec::new()
    } else {
        current.clone()
    };
    body.extend(nodes);
    block_service::update_block_properties_from(
        pool,
        page_id,
        json!({ "content": body }),
        Some(current),
        scope.caller.subject_id,
    )
    .await?;
    Ok(Done {
        block_id: Some(page_id),
        insert: None,
        open: None,
    })
}

async fn run_step(
    pool: &PgPool,
    scope: &RunScope<'_>,
    vars: &Variables,
    step: &ActionStep,
    previous: Option<Uuid>,
) -> Result<Done, StepError> {
    let author = scope.caller.subject_id;
    match step {
        ActionStep::InsertContent {
            target, content, ..
        } => insert_nodes(pool, scope, target, previous, vars.content(content)).await,
        ActionStep::InsertTemplate {
            target,
            template_id,
            ..
        } => {
            // Reading the template needs only the right to read it; one
            // the clicker cannot see (or that is gone) is "not found".
            gate(pool, scope, *template_id, Relation::Viewer).await?;
            // Its body as it is now: what an open live document has not
            // stored yet is stored first (the same read as "Duplicate").
            crate::services::live_doc_service::LiveDocs::global()
                .save_if_open(*template_id)
                .await?;
            let template = blocks::get_block(pool, *template_id).await?;
            if template.block_type != BlockType::Page {
                return Err(step_error("NOT_FOUND"));
            }
            let body: Vec<Value> = template
                .properties
                .get("content")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let nodes = if is_blank_body(&body) {
                Vec::new()
            } else {
                vars.content(&body)
            };
            insert_nodes(pool, scope, target, previous, nodes).await
        }
        ActionStep::CreateEntry {
            database_id,
            title,
            values,
            ..
        } => {
            gate(pool, scope, *database_id, Relation::Editor).await?;
            let database = blocks::get_block(pool, *database_id).await?;
            if database.block_type != BlockType::Collection {
                return Err(step_error("NOT_FOUND"));
            }
            let schema = collection_service::parse_schema(&database.properties)?;
            let entry = collection_service::create_entry(
                pool,
                *database_id,
                title_of(vars, title),
                cells(vars, &schema, values),
                scope.graph,
            )
            .await?;
            Ok(Done {
                block_id: Some(entry.id),
                insert: None,
                open: None,
            })
        }
        ActionStep::DuplicatePage {
            template_id,
            parent_id,
            title,
            ..
        } => {
            // As `POST /api/blocks/{id}/duplicate`: the copy lands next to
            // the template, so writing there is required.
            gate(pool, scope, *template_id, Relation::Editor).await?;
            if let Some(parent) = parent_id {
                gate(pool, scope, *parent, Relation::Editor).await?;
            }
            // The one refusal here is a page holding a database (its copy
            // would share it): say so, not "a value does not fit".
            let copy = block_service::duplicate_page(pool, *template_id, author, scope.graph)
                .await
                .map_err(|e| match e {
                    AppError::ValidationError(_) | AppError::Refused(_) => {
                        step_error("ACTION_CANNOT_COPY_PAGE")
                    }
                    other => other.into(),
                })?;
            if let Some(title) = title_of(vars, title) {
                block_service::update_block_properties(
                    pool,
                    copy.id,
                    json!({ "title": title }),
                    author,
                )
                .await?;
            }
            if let Some(parent) = parent_id
                && copy.parent_id != Some(*parent)
            {
                block_service::move_page(
                    pool,
                    copy.id,
                    Some(*parent),
                    copy.sort_order,
                    scope.graph,
                )
                .await?;
            }
            Ok(Done {
                block_id: Some(copy.id),
                insert: None,
                open: None,
            })
        }
        ActionStep::SetProperty {
            target,
            property,
            value,
            ..
        } => {
            let entry_id = target_block(scope, target, previous)?;
            gate(pool, scope, entry_id, Relation::Editor).await?;
            let schema = entry_schema(pool, entry_id).await?;
            let mut values = serde_json::Map::new();
            values.insert(
                property.clone(),
                vars.cell(property_type(&schema, property), value),
            );
            collection_service::update_entry_values(pool, entry_id, values, author).await?;
            Ok(Done {
                block_id: Some(entry_id),
                insert: None,
                open: None,
            })
        }
        ActionStep::Open { target, .. } => {
            if let Target::Url { url } = target {
                return Ok(Done {
                    block_id: None,
                    insert: None,
                    open: Some(OpenTarget::Url {
                        url: url.trim().to_string(),
                    }),
                });
            }
            let page_id = target_block(scope, target, previous)?;
            gate(pool, scope, page_id, Relation::Viewer).await?;
            blocks::get_block(pool, page_id).await?;
            Ok(Done {
                block_id: Some(page_id),
                insert: None,
                open: Some(OpenTarget::Page { page_id }),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars() -> Variables {
        Variables::new(
            RunClock {
                today: NaiveDate::from_ymd_opt(2026, 9, 27),
                now: DateTime::parse_from_rfc3339("2026-09-27T00:30:00+02:00").ok(),
                today_text: Some("27 septembre 2026".into()),
                now_text: None,
            },
            "Romain".into(),
        )
    }

    #[test]
    fn the_clickers_day_wins_over_the_servers() {
        // 00:30 in Paris is still the 26th in UTC.
        let v = vars();
        assert_eq!(
            v.cell(Some(&PropertyType::Date), &json!("{today}")),
            json!("2026-09-27T00:00:00Z")
        );
        assert_eq!(
            v.cell(Some(&PropertyType::Date), &json!("{now}")),
            json!("2026-09-27T00:30:00+02:00")
        );
        assert_eq!(
            v.text("Réunion du {date} ({me})"),
            "Réunion du 27 septembre 2026 (Romain)"
        );
    }

    #[test]
    fn copied_content_drops_ids_and_database_markers() {
        let nodes = vec![
            json!({ "type": "p", "id": "x", "children": [{ "text": "Ordre du jour {today}" }] }),
            json!({ "type": "linked_view", "linkedViewId": "v", "children": [{ "text": "" }] }),
            json!({ "type": "column_group", "children": [{ "type": "database_view", "children": [{ "text": "" }] }] }),
        ];
        let out = vars().content(&nodes);
        assert_eq!(out.len(), 2);
        assert_eq!(
            out[0],
            json!({ "type": "p", "children": [{ "text": "Ordre du jour 27 septembre 2026" }] })
        );
        assert_eq!(out[1]["children"], json!([{ "text": "" }]));
    }
}
