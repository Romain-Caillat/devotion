//! "Undo everything": what the task wrote, walked newest first.
//!
//! - A created entry or page goes to the trash, unless someone else
//!   edited it since (page history authors): then it stays, listed with
//!   their names.
//! - A created database goes to the trash once its own entries are gone;
//!   entries someone else added since keep it, listed.
//! - A changed entry gets back its previous values, cell by cell, where
//!   the cell still holds what the task wrote; a cell changed since is
//!   left as it is, listed.
//! - Columns added to an existing database are removed while no entry
//!   holds a value in them.
//! - A dashboard goes, or gets back its previous widgets, while it is as
//!   the agent left it.
//! - What the person can no longer write is left, listed.
//!
//! The report (`undone`, `kept`) is stored on the task; the task is
//! `undone` and cannot run again.

use serde_json::{Map, Value, json};
use sqlx::PgPool;

use crate::db::assistant::{self as store, ChangeRow, TaskRow};
use crate::db::blocks::{self, BlockRow};
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::compute_service::Viewer;
use crate::services::permission_service::{self, Relation};
use crate::services::{block_service, collection_service, linked_view_service, widget_service};

fn title_of(row: &BlockRow) -> String {
    row.properties
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn kind_of(change: &ChangeRow) -> &'static str {
    match change.kind.as_str() {
        "created_database" | "added_columns" => "database",
        "created_page" | "added_file" => "page",
        "created_view" => "view",
        "created_dashboard" | "modified_dashboard" => "dashboard",
        _ => "entry",
    }
}

async fn can_write(pool: &PgPool, viewer: &Viewer, row: &BlockRow) -> bool {
    linked_view_service::ensure_readable_id(pool, &viewer.graph, &viewer.caller, row.id)
        .await
        .is_ok()
        && permission_service::ensure_role(&viewer.graph, &viewer.caller, row.id, Relation::Editor)
            .await
            .is_ok()
}

fn kept(row: &BlockRow, change: &ChangeRow, reason: &str, by: Vec<String>) -> Value {
    json!({
        "id": row.id,
        "title": title_of(row),
        "kind": kind_of(change),
        "databaseId": if kind_of(change) == "entry" { row.parent_id } else { None },
        "reason": reason,
        "by": by,
    })
}

/// What undoing one change came to.
pub struct ChangeUndone {
    /// Something was taken back.
    pub undone: bool,
    /// What was left, and why (shown to the person).
    pub kept: Option<Value>,
}

pub async fn run(pool: &PgPool, viewer: &Viewer, task: &TaskRow) -> Result<(), AppError> {
    let user = task.user_id;
    let mut undone = 0usize;
    let mut kept_items: Vec<Value> = Vec::new();
    for change in store::changes(pool, task.id).await? {
        // Undone on its own already, from the Activity panel.
        if change.undone_at.is_some() {
            continue;
        }
        let out = undo_change(pool, viewer, user, &change).await?;
        if out.undone {
            undone += 1;
        }
        kept_items.extend(out.kept);
    }
    let report = json!({ "undone": undone, "kept": kept_items });
    store::set_undo_report(pool, task.id, &report).await?;
    audit_service::record(
        pool,
        AuditEvent::AssistantUndone,
        Actor::user(user),
        None,
        json!({ "taskId": task.id, "undone": undone, "kept": kept_items.len() }),
    )
    .await;
    Ok(())
}

/// intelligence/show-agent-activity — undo one change of a task, by the
/// same rules as "Undo everything", and mark it so the whole-task undo
/// skips it. A change already undone answers `TASK_CHANGE_ALREADY_UNDONE`.
pub async fn run_one(
    pool: &PgPool,
    viewer: &Viewer,
    task: &TaskRow,
    op_key: &str,
) -> Result<ChangeUndone, AppError> {
    let change = store::change(pool, task.id, op_key)
        .await?
        .ok_or_else(|| AppError::NotFound("Change not found".into()))?;
    if change.undone_at.is_some() || task.status == "undone" {
        return Err(AppError::refused(
            "TASK_CHANGE_ALREADY_UNDONE",
            "this change is already undone",
        ));
    }
    let out = undo_change(pool, viewer, task.user_id, &change).await?;
    if out.undone {
        store::mark_undone(pool, task.id, op_key).await?;
    }
    audit_service::record(
        pool,
        AuditEvent::AssistantUndone,
        Actor::user(task.user_id),
        Some(change.block_id),
        json!({ "taskId": task.id, "change": op_key, "undone": usize::from(out.undone),
                "kept": usize::from(out.kept.is_some()) }),
    )
    .await;
    Ok(out)
}

async fn undo_change(
    pool: &PgPool,
    viewer: &Viewer,
    user: uuid::Uuid,
    change: &ChangeRow,
) -> Result<ChangeUndone, AppError> {
    let none = ChangeUndone {
        undone: false,
        kept: None,
    };
    let Some(row) = blocks::block_by_id_any_state(pool, change.block_id).await? else {
        return Ok(none);
    };
    if !row.alive {
        return Ok(none);
    }
    if !can_write(pool, viewer, &row).await {
        return Ok(ChangeUndone {
            undone: false,
            kept: Some(kept(&row, change, "no_access", vec![])),
        });
    }
    let done = |undone: bool, kept: Option<Value>| Ok(ChangeUndone { undone, kept });
    match change.kind.as_str() {
        "created_entry" | "created_page" => {
            let others =
                store::edited_since_by_others(pool, row.id, change.created_at, user).await?;
            if others.is_empty() {
                block_service::delete_block(pool, row.id).await?;
                done(true, None)
            } else {
                done(false, Some(kept(&row, change, "edited", others)))
            }
        }
        "created_database" => {
            if store::alive_entries(pool, row.id).await? > 0 {
                done(false, Some(kept(&row, change, "entries_added", vec![])))
            } else {
                block_service::delete_block(pool, row.id).await?;
                done(true, None)
            }
        }
        "modified_entry" => {
            let (restored, changed) = restore_entry(pool, &row, change, user).await?;
            let kept_item = if changed {
                let others =
                    store::edited_since_by_others(pool, row.id, change.created_at, user).await?;
                Some(kept(&row, change, "edited", others))
            } else {
                None
            };
            done(restored, kept_item)
        }
        "added_columns" => {
            let names: Vec<String> = change
                .after
                .as_ref()
                .and_then(|a| a.get("columns"))
                .and_then(|c| serde_json::from_value(c.clone()).ok())
                .unwrap_or_default();
            let schema = collection_service::parse_schema(&row.properties)?;
            let mut in_use = false;
            for name in names {
                if !schema.iter().any(|p| p.name == name) {
                    continue;
                }
                if store::column_in_use(pool, row.id, &name).await? {
                    in_use = true;
                } else {
                    collection_service::delete_property(pool, row.id, &name).await?;
                }
            }
            if in_use {
                done(false, Some(kept(&row, change, "column_in_use", vec![])))
            } else {
                done(true, None)
            }
        }
        // intelligence/deposit-a-reflection — a view holds no data:
        // it goes unless it is the database's last one.
        "created_view" => done(
            crate::services::view_service::delete_view(pool, row.id)
                .await
                .is_ok(),
            None,
        ),
        // intelligence/attach-files-from-agents — the file leaves the
        // page wherever it was moved in it; the rest of the body stays.
        "added_file" => {
            let url = change
                .after
                .as_ref()
                .and_then(|a| a.get("url"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            let body: Vec<Value> = row
                .properties
                .get("content")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let (without, removed) = without_file(&body, url);
            if removed {
                block_service::update_block_properties_from(
                    pool,
                    row.id,
                    json!({ "content": without }),
                    Some(body),
                    user,
                )
                .await?;
            }
            done(removed, None)
        }
        // dashboards/dashboards-from-agents — a dashboard has no page
        // history: it is taken back only while it is exactly as the
        // agent left it.
        "created_dashboard" => {
            if change.after.as_ref() == Some(&widget_service::current_state(&row)) {
                block_service::delete_block(pool, row.id).await?;
                done(true, None)
            } else {
                done(false, Some(kept(&row, change, "edited", vec![])))
            }
        }
        "modified_dashboard" => {
            let back = match (&change.before, &change.after) {
                (Some(before), Some(after)) => {
                    widget_service::replace_state(pool, row.id, after, before).await?
                }
                _ => None,
            };
            match back {
                Some(_) => done(true, None),
                None => done(false, Some(kept(&row, change, "edited", vec![]))),
            }
        }
        // The image goes with the block its task created (above);
        // on its own it is nothing to undo.
        "set_cover" => Ok(none),
        other => {
            tracing::warn!(kind = other, "unknown assistant change; left as is");
            Ok(none)
        }
    }
}

/// `nodes` without the image or file at `url`, and whether one was
/// there. A container left empty (a column) keeps an empty paragraph.
fn without_file(nodes: &[Value], url: &str) -> (Vec<Value>, bool) {
    let mut out = Vec::with_capacity(nodes.len());
    let mut removed = false;
    for node in nodes {
        let is_it = matches!(node["type"].as_str(), Some("img" | "file"))
            && !url.is_empty()
            && node["url"].as_str() == Some(url);
        if is_it {
            removed = true;
            continue;
        }
        let mut node = node.clone();
        if let Some(children) = node.get("children").and_then(Value::as_array) {
            let (mut kept, inside) = without_file(children, url);
            if inside {
                removed = true;
                if kept.is_empty() {
                    kept.push(json!({ "type": "p", "children": [{ "text": "" }] }));
                }
                node["children"] = json!(kept);
            }
        }
        out.push(node);
    }
    (out, removed)
}

/// Put back the previous values of the cells that still hold what the
/// task wrote. Returns (something restored, something changed since).
async fn restore_entry(
    pool: &PgPool,
    row: &BlockRow,
    change: &ChangeRow,
    user: uuid::Uuid,
) -> Result<(bool, bool), AppError> {
    let empty = Map::new();
    let before = change.before.clone().unwrap_or(Value::Null);
    let after = change.after.clone().unwrap_or(Value::Null);
    let current = row
        .properties
        .get("values")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let mut restore = Map::new();
    let mut changed = false;
    if let Some(wrote) = after.get("values").and_then(Value::as_object) {
        for (col, value) in wrote {
            let now = current.get(col).unwrap_or(&Value::Null);
            if now == value {
                let previous = before
                    .get("values")
                    .and_then(|v| v.get(col))
                    .cloned()
                    .unwrap_or(Value::Null);
                restore.insert(col.clone(), previous);
            } else {
                changed = true;
            }
        }
    }
    let mut restored = false;
    if !restore.is_empty() {
        collection_service::update_entry_values(pool, row.id, restore, user).await?;
        restored = true;
    }
    if let Some(wrote) = after.get("title").and_then(Value::as_str) {
        if title_of(row) == wrote {
            let previous = before
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or_default();
            block_service::update_block_properties(
                pool,
                row.id,
                json!({ "title": previous }),
                user,
            )
            .await?;
            restored = true;
        } else {
            changed = true;
        }
    }
    Ok((restored, changed))
}
