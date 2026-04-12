use async_graphql::{
    Context, EmptyMutation, ErrorExtensions, ID, Object, Schema, SimpleObject, Subscription,
};
use futures_util::stream::{Stream, StreamExt};
use sqlx::PgPool;
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;
use uuid::Uuid;

use crate::db::blocks;
use crate::events::BlockChangeEvent;

pub type DevotionSchema = Schema<QueryRoot, EmptyMutation, SubscriptionRoot>;

pub fn build_schema(
    pool: PgPool,
    event_sender: broadcast::Sender<BlockChangeEvent>,
) -> DevotionSchema {
    Schema::build(QueryRoot, EmptyMutation, SubscriptionRoot)
        .data(pool)
        .data(event_sender)
        .finish()
}

#[derive(SimpleObject, Clone)]
#[graphql(rename_fields = "camelCase")]
pub struct BlockObject {
    pub id: ID,
    #[graphql(name = "type")]
    pub block_type: String,
    pub parent_id: Option<ID>,
    pub sort_order: f64,
    pub version: i64,
    pub properties: async_graphql::Json<serde_json::Value>,
    pub encryption_tier: i32,
    pub alive: bool,
    pub created_by: Option<ID>,
    pub updated_by: Option<ID>,
    pub created_at: String,
    pub updated_at: String,
}

impl From<blocks::BlockRow> for BlockObject {
    fn from(row: blocks::BlockRow) -> Self {
        Self {
            id: ID(row.id.to_string()),
            block_type: row.block_type,
            parent_id: row.parent_id.map(|id| ID(id.to_string())),
            sort_order: row.sort_order,
            version: row.version,
            properties: async_graphql::Json(row.properties),
            encryption_tier: row.encryption_tier as i32,
            alive: row.alive,
            created_by: row.created_by.map(|id| ID(id.to_string())),
            updated_by: row.updated_by.map(|id| ID(id.to_string())),
            created_at: row.created_at.to_rfc3339(),
            updated_at: row.updated_at.to_rfc3339(),
        }
    }
}

#[derive(SimpleObject, Clone)]
#[graphql(rename_fields = "camelCase")]
pub struct BlockTreeNode {
    #[graphql(flatten)]
    pub block: BlockObject,
    pub children: Vec<BlockTreeNode>,
}

pub struct QueryRoot;

#[Object]
impl QueryRoot {
    /// Fetch a single block by ID
    async fn block(&self, ctx: &Context<'_>, id: ID) -> async_graphql::Result<BlockObject> {
        let pool = ctx.data::<PgPool>()?;
        let uuid = id
            .parse::<Uuid>()
            .map_err(|_| async_graphql::Error::new("Invalid block ID"))?;
        let row = blocks::get_block(pool, uuid)
            .await
            .map_err(app_error_to_gql)?;
        Ok(row.into())
    }

    /// Fetch a block and its descendants up to a given depth.
    ///
    /// Uses a single `WITH RECURSIVE` PostgreSQL query to avoid N+1 round
    /// trips, then assembles the flat result into a tree in Rust. Depth is
    /// clamped to 0..=20 — clients requesting deeper trees are truncated.
    async fn block_tree(
        &self,
        ctx: &Context<'_>,
        id: ID,
        #[graphql(default = 1)] depth: i32,
    ) -> async_graphql::Result<BlockTreeNode> {
        let pool = ctx.data::<PgPool>()?;
        let uuid = id
            .parse::<Uuid>()
            .map_err(|_| async_graphql::Error::new("Invalid block ID"))?;

        // Hard cap the depth to protect the DB and our memory.
        let depth = depth.clamp(0, 20);

        let rows = blocks::list_subtree(pool, uuid, depth)
            .await
            .map_err(app_error_to_gql)?;

        if rows.is_empty() {
            return Err(app_error_to_gql(crate::error::AppError::NotFound(format!(
                "Block {uuid} not found"
            ))));
        }

        assemble_tree(rows, uuid)
            .ok_or_else(|| async_graphql::Error::new("Failed to assemble block tree"))
    }

    /// Fetch all pages as a flat list (for sidebar tree building)
    async fn pages(&self, ctx: &Context<'_>) -> async_graphql::Result<Vec<BlockObject>> {
        let pool = ctx.data::<PgPool>()?;
        let rows = blocks::list_page_tree(pool)
            .await
            .map_err(app_error_to_gql)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }
}

/// Assemble a flat list of blocks (as returned by `list_subtree`) into a
/// `BlockTreeNode` rooted at `root_id`. Time complexity: O(n) where n is
/// the number of rows.
///
/// The algorithm:
///   1. Group rows by `parent_id` once (single pass, HashMap).
///   2. Walk from the root, taking each node from a lookup map and
///      recursively attaching its children by id.
///
/// Returns `None` if the root isn't in the rows (e.g., block not found).
fn assemble_tree(rows: Vec<blocks::BlockRow>, root_id: Uuid) -> Option<BlockTreeNode> {
    use std::collections::HashMap;

    // Single-pass: build (id → BlockTreeNode stub) and (parent_id → [child ids])
    let mut nodes: HashMap<Uuid, BlockTreeNode> = HashMap::with_capacity(rows.len());
    let mut children_by_parent: HashMap<Uuid, Vec<Uuid>> = HashMap::new();

    for row in rows {
        let id = row.id;
        if let Some(parent_id) = row.parent_id {
            children_by_parent.entry(parent_id).or_default().push(id);
        }
        nodes.insert(
            id,
            BlockTreeNode {
                block: row.into(),
                children: Vec::new(),
            },
        );
    }

    attach_children(root_id, &mut nodes, &children_by_parent)
}

fn attach_children(
    id: Uuid,
    nodes: &mut std::collections::HashMap<Uuid, BlockTreeNode>,
    children_by_parent: &std::collections::HashMap<Uuid, Vec<Uuid>>,
) -> Option<BlockTreeNode> {
    let mut node = nodes.remove(&id)?;
    if let Some(child_ids) = children_by_parent.get(&id) {
        // Children are already in the right order because `list_subtree`
        // returns them ordered by (depth ASC, sort_order ASC).
        for child_id in child_ids {
            if let Some(child) = attach_children(*child_id, nodes, children_by_parent) {
                node.children.push(child);
            }
        }
    }
    Some(node)
}

#[derive(SimpleObject, Clone)]
#[graphql(rename_fields = "camelCase")]
pub struct BlockChangeEventObject {
    pub id: ID,
    pub event_type: String,
    pub block_type: String,
}

impl From<BlockChangeEvent> for BlockChangeEventObject {
    fn from(event: BlockChangeEvent) -> Self {
        Self {
            id: ID(event.id),
            event_type: event.event_type,
            block_type: event.block_type,
        }
    }
}

pub struct SubscriptionRoot;

#[Subscription]
impl SubscriptionRoot {
    /// Stream of block change events (INSERT, UPDATE, DELETE).
    ///
    /// SECURITY TODO (Epic 4 — Permissions, Sharing & Device Management):
    /// Story 1.12 AC #2 specifies "only clients with permission receive
    /// updates". Today every subscriber receives every event because the
    /// authentication/permission system doesn't exist yet. Once Epic 4
    /// lands auth + Zanzibar-style permissions, this resolver MUST:
    ///
    ///   1. Read the current user from `ctx` (e.g. via an auth extension
    ///      that injects a `User` into the GraphQL context data)
    ///   2. Fetch the block referenced by `event.id` and consult the
    ///      permission graph: `permissions.can_read(user, block_id)`
    ///   3. `filter_map` out events the user cannot read BEFORE they
    ///      reach the client, so clients can't infer existence of
    ///      inaccessible blocks by their IDs appearing in the stream
    ///   4. On permission revocation, existing subscriptions should be
    ///      torn down (refresh-auth check on each event is acceptable
    ///      for v1; a dedicated revocation channel is the long-term fix)
    ///
    /// Until Epic 4, the broadcast fan-out in `events.rs` sends the same
    /// stream to every subscriber without filtering.
    async fn block_changed(
        &self,
        ctx: &Context<'_>,
    ) -> async_graphql::Result<impl Stream<Item = BlockChangeEventObject>> {
        let tx = ctx.data::<broadcast::Sender<BlockChangeEvent>>()?;
        let rx = tx.subscribe();
        Ok(BroadcastStream::new(rx)
            .filter_map(|res| async move { res.ok().map(BlockChangeEventObject::from) }))
    }
}

fn app_error_to_gql(err: crate::error::AppError) -> async_graphql::Error {
    match err {
        crate::error::AppError::NotFound(msg) => async_graphql::Error::new(msg).extend_with(
            |_, e: &mut async_graphql::ErrorExtensionValues| e.set("code", "NOT_FOUND"),
        ),
        crate::error::AppError::ValidationError(msg) => async_graphql::Error::new(msg).extend_with(
            |_, e: &mut async_graphql::ErrorExtensionValues| e.set("code", "VALIDATION_ERROR"),
        ),
        crate::error::AppError::InternalError(_) => {
            async_graphql::Error::new("An internal error occurred").extend_with(
                |_, e: &mut async_graphql::ErrorExtensionValues| e.set("code", "INTERNAL_ERROR"),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn row(id: Uuid, parent: Option<Uuid>, sort: f64) -> blocks::BlockRow {
        blocks::BlockRow {
            id,
            block_type: "text".to_string(),
            parent_id: parent,
            sort_order: sort,
            version: 1,
            properties: serde_json::json!({}),
            encryption_tier: 4,
            alive: true,
            created_by: None,
            updated_by: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn assemble_tree_root_only() {
        let root = Uuid::new_v4();
        let rows = vec![row(root, None, 0.0)];
        let tree = assemble_tree(rows, root).expect("tree");
        assert_eq!(tree.block.id.0, root.to_string());
        assert!(tree.children.is_empty());
    }

    #[test]
    fn assemble_tree_flat_children() {
        let root = Uuid::new_v4();
        let c1 = Uuid::new_v4();
        let c2 = Uuid::new_v4();
        let rows = vec![
            row(root, None, 0.0),
            row(c1, Some(root), 1.0),
            row(c2, Some(root), 2.0),
        ];
        let tree = assemble_tree(rows, root).expect("tree");
        assert_eq!(tree.children.len(), 2);
        assert_eq!(tree.children[0].block.id.0, c1.to_string());
        assert_eq!(tree.children[1].block.id.0, c2.to_string());
        assert!(tree.children[0].children.is_empty());
        assert!(tree.children[1].children.is_empty());
    }

    #[test]
    fn assemble_tree_nested() {
        let root = Uuid::new_v4();
        let c1 = Uuid::new_v4();
        let gc1 = Uuid::new_v4();
        let gc2 = Uuid::new_v4();
        let rows = vec![
            row(root, None, 0.0),
            row(c1, Some(root), 1.0),
            row(gc1, Some(c1), 1.0),
            row(gc2, Some(c1), 2.0),
        ];
        let tree = assemble_tree(rows, root).expect("tree");
        assert_eq!(tree.children.len(), 1);
        assert_eq!(tree.children[0].children.len(), 2);
        assert_eq!(tree.children[0].children[0].block.id.0, gc1.to_string());
        assert_eq!(tree.children[0].children[1].block.id.0, gc2.to_string());
    }

    #[test]
    fn assemble_tree_respects_sort_order() {
        // Children should come out in the order given — `list_subtree` already
        // orders by sort_order ASC, so we trust the input order here.
        let root = Uuid::new_v4();
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let c = Uuid::new_v4();
        let rows = vec![
            row(root, None, 0.0),
            // Order in the Vec matches the SQL ORDER BY, so insertion order
            // is what assemble_tree will preserve.
            row(a, Some(root), 10.0),
            row(b, Some(root), 20.0),
            row(c, Some(root), 30.0),
        ];
        let tree = assemble_tree(rows, root).expect("tree");
        let ids: Vec<_> = tree.children.iter().map(|c| c.block.id.0.clone()).collect();
        assert_eq!(ids, vec![a.to_string(), b.to_string(), c.to_string()]);
    }

    #[test]
    fn assemble_tree_ignores_orphans() {
        // An orphan row (parent_id not in the set) should simply not appear
        // in the resulting tree, not crash.
        let root = Uuid::new_v4();
        let orphan = Uuid::new_v4();
        let missing_parent = Uuid::new_v4();
        let rows = vec![row(root, None, 0.0), row(orphan, Some(missing_parent), 1.0)];
        let tree = assemble_tree(rows, root).expect("tree");
        assert_eq!(tree.children.len(), 0);
    }

    #[test]
    fn assemble_tree_returns_none_for_missing_root() {
        let root = Uuid::new_v4();
        let other = Uuid::new_v4();
        let rows = vec![row(other, None, 0.0)];
        assert!(assemble_tree(rows, root).is_none());
    }
}
