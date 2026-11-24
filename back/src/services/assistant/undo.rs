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
use crate::services::{block_service, collection_service, linked_view_service};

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
        "created_page" => "page",
        "created_view" => "view",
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

pub async fn run(pool: &PgPool, viewer: &Viewer, task: &TaskRow) -> Result<(), AppError> {
    let user = task.user_id;
    let mut undone = 0usize;
    let mut kept_items: Vec<Value> = Vec::new();
    for change in store::changes(pool, task.id).await? {
        let Some(row) = blocks::block_by_id_any_state(pool, change.block_id).await? else {
            continue;
        };
        if !row.alive {
            continue;
        }
        if !can_write(pool, viewer, &row).await {
            kept_items.push(kept(&row, &change, "no_access", vec![]));
            continue;
        }
        match change.kind.as_str() {
            "created_entry" | "created_page" => {
                let others =
                    store::edited_since_by_others(pool, row.id, change.created_at, user).await?;
                if others.is_empty() {
                    block_service::delete_block(pool, row.id).await?;
                    undone += 1;
                } else {
                    kept_items.push(kept(&row, &change, "edited", others));
                }
            }
            "created_database" => {
                if store::alive_entries(pool, row.id).await? > 0 {
                    kept_items.push(kept(&row, &change, "entries_added", vec![]));
                } else {
                    block_service::delete_block(pool, row.id).await?;
                    undone += 1;
                }
            }
            "modified_entry" => {
                let (restored, changed) = restore_entry(pool, &row, &change, user).await?;
                if restored {
                    undone += 1;
                }
                if changed {
                    let others =
                        store::edited_since_by_others(pool, row.id, change.created_at, user)
                            .await?;
                    kept_items.push(kept(&row, &change, "edited", others));
                }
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
                    kept_items.push(kept(&row, &change, "column_in_use", vec![]));
                } else {
                    undone += 1;
                }
            }
            // intelligence/deposit-a-reflection — a view holds no data:
            // it goes unless it is the database's last one.
            "created_view" => {
                if crate::services::view_service::delete_view(pool, row.id)
                    .await
                    .is_ok()
                {
                    undone += 1;
                }
            }
            // The image goes with the block its task created (above);
            // on its own it is nothing to undo.
            "set_cover" => {}
            other => tracing::warn!(kind = other, "unknown assistant change; left as is"),
        }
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
