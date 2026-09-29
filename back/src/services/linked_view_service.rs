//! databases/embed-linked-views — a database shown inside a page that is
//! not its own.
//!
//! A linked view is a `linked-view` block whose parent is the host page
//! and whose `properties.sourceCollectionId` names the database it
//! shows. It carries its own settings (presentation, filters, sorts,
//! group-by, hidden columns — the `collection-view` shape, without a
//! name); the entries, the columns and the database title stay the
//! source's.
//!
//! Riding on the page as its child gives the trash cascade, the restore
//! and permission inheritance for free. What the parent chain does not
//! give is the second half of the read rule:
//!
//! **Reading a linked view takes reading the page AND the source.** The
//! permission graph only walks parents, so `Access::read(linked_view)`
//! passes for any page reader. Every path that can return or act on a
//! `linked-view` row therefore calls [`ensure_readable`] or
//! [`ensure_readable_id`] as well, before any role check: a caller who
//! cannot read the source (or whose source is in the trash) gets the
//! same 404 as for a block that never existed — never a 403 that would
//! confirm it is there.

use devotion_shared::models::block::BlockType;
use devotion_shared::models::view::ViewConfig;
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::blocks::{self, BlockRow};
use crate::error::AppError;
use crate::services::auth::CallerIdentity;
use crate::services::permission_service::{self, PermissionGraph};
use crate::services::{collection_service, view_service};

/// Wire name of the block type (`BlockType::LinkedView`).
pub const WIRE: &str = "linked-view";
/// The property naming the source database. Immutable.
pub const SOURCE_KEY: &str = "sourceCollectionId";

fn not_found() -> AppError {
    // Same message as `permission_service::ensure_can_read`'s deny.
    AppError::NotFound("Block not found".into())
}

/// The source id stored on a linked view row.
pub fn source_id_of(row: &BlockRow) -> Option<Uuid> {
    row.properties
        .get(SOURCE_KEY)
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok())
}

/// The source, when it is an alive database the caller can read.
async fn readable_source(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller: &CallerIdentity,
    source_id: Uuid,
) -> Result<BlockRow, AppError> {
    let source = match blocks::get_block(pool, source_id).await {
        Ok(row) => row,
        Err(AppError::NotFound(_)) => return Err(not_found()),
        Err(e) => return Err(e),
    };
    if source.block_type != BlockType::Collection {
        return Err(not_found());
    }
    permission_service::ensure_can_read(graph, caller, source_id).await?;
    Ok(source)
}

/// The second half of the read rule, on a row already loaded: a
/// `linked-view` row is readable only while its source is an alive
/// database the caller can read. Any other row passes untouched (the
/// caller has run its own `read` on it).
pub async fn ensure_readable(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller: &CallerIdentity,
    row: &BlockRow,
) -> Result<(), AppError> {
    if row.block_type != BlockType::LinkedView {
        return Ok(());
    }
    let source_id = source_id_of(row).ok_or_else(not_found)?;
    readable_source(pool, graph, caller, source_id)
        .await
        .map(|_| ())
}

/// [`ensure_readable`] for a handler that only has an id: one
/// primary-key lookup tells whether the id is a linked view, alive or
/// in the trash. Anything else passes.
pub async fn ensure_readable_id(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller: &CallerIdentity,
    id: Uuid,
) -> Result<(), AppError> {
    let Some(raw) = blocks::text_property_if_type(pool, id, WIRE, SOURCE_KEY).await? else {
        return Ok(());
    };
    let source_id = Uuid::parse_str(&raw).map_err(|_| not_found())?;
    readable_source(pool, graph, caller, source_id)
        .await
        .map(|_| ())
}

/// A linked view is not something one shares: it rides on its page's
/// grants, and a tuple or a share link on it would be a second door to
/// its source's layout. Grant, share-link and their listings answer an
/// id that is a linked view with the uniform 404.
pub async fn refuse_as_share_target(pool: &PgPool, id: Uuid) -> Result<(), AppError> {
    match blocks::text_property_if_type(pool, id, WIRE, SOURCE_KEY).await? {
        Some(_) => Err(not_found()),
        None => Ok(()),
    }
}

/// Drop from a list the linked views the caller may not see.
pub async fn retain_readable(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller: &CallerIdentity,
    rows: Vec<BlockRow>,
) -> Result<Vec<BlockRow>, AppError> {
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        match ensure_readable(pool, graph, caller, &row).await {
            Ok(()) => out.push(row),
            Err(AppError::NotFound(_)) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

/// An alive linked view, or the uniform 404.
async fn load(pool: &PgPool, id: Uuid) -> Result<BlockRow, AppError> {
    let row = match blocks::get_block(pool, id).await {
        Ok(row) => row,
        Err(AppError::NotFound(_)) => return Err(not_found()),
        Err(e) => return Err(e),
    };
    if row.block_type != BlockType::LinkedView {
        return Err(not_found());
    }
    Ok(row)
}

/// The linked view and its source, as the caller may read them
/// (GraphQL `linkedView`). The caller has checked `read` on the view.
pub async fn load_readable(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller: &CallerIdentity,
    id: Uuid,
) -> Result<(BlockRow, BlockRow), AppError> {
    let view = load(pool, id).await?;
    let source_id = source_id_of(&view).ok_or_else(not_found)?;
    let source = readable_source(pool, graph, caller, source_id).await?;
    Ok((view, source))
}

/// A page able to host a linked view, or the uniform 404.
async fn host_page(pool: &PgPool, page_id: Uuid) -> Result<BlockRow, AppError> {
    let page = blocks::get_block(pool, page_id).await?;
    if page.block_type != BlockType::Page {
        return Err(AppError::NotFound(format!("Block {page_id} not found")));
    }
    Ok(page)
}

/// Tier of a new linked view: the stronger of the page's and the
/// source's. Lower numbers protect more (tier 1 is the strongest), so
/// "stronger" is the minimum. Nothing reads the column yet
/// (MEMORY, "Encryption levels"); this only keeps a linked view from
/// being recorded weaker than what it shows.
fn tier_for(page: &BlockRow, source: &BlockRow) -> i16 {
    let known = |t: i16| {
        if t > 0 {
            t
        } else {
            devotion_shared::DEFAULT_ENCRYPTION_TIER
        }
    };
    known(page.encryption_tier).min(known(source.encryption_tier))
}

async fn insert(
    pool: &PgPool,
    graph: &PermissionGraph,
    page: &BlockRow,
    source: &BlockRow,
    config: serde_json::Map<String, serde_json::Value>,
) -> Result<BlockRow, AppError> {
    let mut properties = config;
    properties.insert(
        SOURCE_KEY.to_string(),
        serde_json::Value::String(source.id.to_string()),
    );
    let created = blocks::create_block(
        pool,
        WIRE,
        Some(page.id),
        serde_json::Value::Object(properties),
        tier_for(page, source),
    )
    .await?;
    // Single write source: SQL first, then the graph. No tuple of its
    // own: the view inherits from its page.
    graph.add_block(created.id, Some(page.id)).await;
    Ok(created)
}

/// Insert a linked view of `source_id` into `page_id`. It starts as a
/// copy of the source's first view (presentation, filters, sorts,
/// grouping, hidden columns), then lives on its own.
///
/// The caller has checked write on the page and read on the source,
/// before any validation, so an unknown id and an unreadable one both
/// 404.
pub async fn create(
    pool: &PgPool,
    graph: &PermissionGraph,
    page_id: Uuid,
    source_id: Uuid,
) -> Result<BlockRow, AppError> {
    let page = host_page(pool, page_id).await?;
    let source = blocks::get_block(pool, source_id).await?;
    if source.block_type != BlockType::Collection {
        return Err(AppError::NotFound(format!("Block {source_id} not found")));
    }
    let views = view_service::list_views(pool, graph, source_id).await?;
    let mut config = views
        .first()
        .map(|v| view_service::config_keys_of(&v.properties))
        .unwrap_or_default();
    config
        .entry("viewType".to_string())
        .or_insert_with(|| serde_json::Value::String("table".into()));
    insert(pool, graph, &page, &source, config).await
}

/// Replace a linked view's settings. Validated against the **source**
/// schema, like a native view's; written with strip-then-merge on the
/// config keys only, so `sourceCollectionId` survives.
///
/// The caller has run the read gate (page + source) and write on the
/// linked view (the page).
pub async fn update_config(
    pool: &PgPool,
    id: Uuid,
    config: ViewConfig,
    hidden: view_service::Hidden,
) -> Result<BlockRow, AppError> {
    let view = load(pool, id).await?;
    let source_id = source_id_of(&view).ok_or_else(not_found)?;
    let source = blocks::get_block(pool, source_id).await?;
    if source.block_type != BlockType::Collection {
        return Err(not_found());
    }
    let schema = collection_service::parse_schema(&source.properties)?;
    let partial = view_service::config_partial(&schema, &config, &hidden)?;
    blocks::set_view_config(pool, id, partial).await
}

/// An independent copy of a linked view under `target_page_id` (paste
/// into another page, page duplication): same source, same settings.
/// The caller has run the read gate on the view and write on the target.
pub async fn copy(
    pool: &PgPool,
    graph: &PermissionGraph,
    id: Uuid,
    target_page_id: Uuid,
) -> Result<BlockRow, AppError> {
    let view = load(pool, id).await?;
    let page = host_page(pool, target_page_id).await?;
    let source_id = source_id_of(&view).ok_or_else(not_found)?;
    let source = blocks::get_block(pool, source_id).await?;
    let config = view_service::config_keys_of(&view.properties);
    insert(pool, graph, &page, &source, config).await
}

/// The filters of the view a new entry of `collection_id` is created
/// from: a `collection-view` of that collection, or a `linked-view`
/// whose source is that collection, readable by the caller. Anything
/// else is the uniform 404.
pub async fn filters_for_new_entry(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller: &CallerIdentity,
    collection_id: Uuid,
    view_id: Uuid,
) -> Result<Vec<devotion_shared::models::view::Filter>, AppError> {
    let view = match blocks::get_block(pool, view_id).await {
        Ok(row) => row,
        Err(AppError::NotFound(_)) => return Err(not_found()),
        Err(e) => return Err(e),
    };
    let belongs = match view.block_type {
        BlockType::CollectionView => view.parent_id == Some(collection_id),
        BlockType::LinkedView => source_id_of(&view) == Some(collection_id),
        _ => false,
    };
    if !belongs {
        return Err(not_found());
    }
    permission_service::ensure_can_read(graph, caller, view_id).await?;
    ensure_readable(pool, graph, caller, &view).await?;
    Ok(view_service::stored_view_config(&view.properties).filters)
}

/// After a database is purged for good: remove, for good too, every
/// linked view that showed it (alive or in the trash). Called by
/// `block_service::permanent_delete_block` once its own delete has
/// committed; it drops the returned ids' tuples, share tokens and graph
/// edges with its own.
pub async fn sweep_for_purged(pool: &PgPool, deleted_ids: &[Uuid]) -> Result<Vec<Uuid>, AppError> {
    let sources: Vec<String> = deleted_ids.iter().map(Uuid::to_string).collect();
    let gone = blocks::delete_of_type_with_property_in(pool, WIRE, SOURCE_KEY, &sources).await?;
    Ok(gone)
}

/// Every alive linked view hosted by `page_id`.
pub async fn list_hosted(pool: &PgPool, page_id: Uuid) -> Result<Vec<BlockRow>, AppError> {
    blocks::list_alive_children_of_type(pool, page_id, WIRE).await
}

/// Linked view id → source id, for the linked views hosted by
/// `page_ids` (export: a linked view renders as a link to its source).
pub async fn sources_of_hosted(
    pool: &PgPool,
    page_ids: &[Uuid],
) -> Result<std::collections::HashMap<Uuid, Uuid>, AppError> {
    let rows = blocks::list_alive_of_type_under(pool, page_ids, WIRE).await?;
    Ok(rows
        .iter()
        .filter_map(|r| source_id_of(r).map(|s| (r.id, s)))
        .collect())
}

/// Rewrite, in a page body, every `linked_view` node's `linkedViewId`
/// through `map` (page duplication: the copy's nodes point at the
/// copy's linked views). Nodes whose id is not in the map are left
/// alone. Walks the whole tree (columns, toggles).
pub fn rewrite_marker_ids(
    content: &mut serde_json::Value,
    map: &std::collections::HashMap<Uuid, Uuid>,
) {
    let mut stack = vec![content];
    while let Some(node) = stack.pop() {
        match node {
            serde_json::Value::Array(items) => stack.extend(items.iter_mut()),
            serde_json::Value::Object(obj) => {
                let is_marker = obj.get("type").and_then(|t| t.as_str()) == Some("linked_view");
                if is_marker
                    && let Some(new_id) = obj
                        .get("linkedViewId")
                        .and_then(|v| v.as_str())
                        .and_then(|s| Uuid::parse_str(s).ok())
                        .and_then(|old| map.get(&old))
                {
                    obj.insert(
                        "linkedViewId".to_string(),
                        serde_json::Value::String(new_id.to_string()),
                    );
                }
                if let Some(children) = obj.get_mut("children") {
                    stack.push(children);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn duplicated_body_points_at_the_copies_everywhere_in_the_tree() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let nested = Uuid::new_v4();
        let nested_copy = Uuid::new_v4();
        let untouched = Uuid::new_v4();
        let mut content = json!([
            { "type": "linked_view", "linkedViewId": a.to_string(), "children": [{ "text": "" }] },
            { "type": "column_group", "children": [
                { "type": "column", "children": [
                    { "type": "linked_view", "linkedViewId": nested.to_string(), "children": [] }
                ]}
            ]},
            { "type": "page_link", "linkedViewId": a.to_string(), "children": [] },
            { "type": "linked_view", "linkedViewId": untouched.to_string(), "children": [] },
        ]);
        let map = std::collections::HashMap::from([(a, b), (nested, nested_copy)]);
        rewrite_marker_ids(&mut content, &map);
        assert_eq!(content[0]["linkedViewId"], json!(b.to_string()));
        assert_eq!(
            content[1]["children"][0]["children"][0]["linkedViewId"],
            json!(nested_copy.to_string())
        );
        // Only linked-view markers are rewritten; unknown ids stay.
        assert_eq!(content[2]["linkedViewId"], json!(a.to_string()));
        assert_eq!(content[3]["linkedViewId"], json!(untouched.to_string()));
    }
}
