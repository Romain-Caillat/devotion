use async_graphql::{
    Context, EmptyMutation, ErrorExtensions, Object, Schema, SimpleObject, Subscription, ID,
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
        let row = blocks::get_block(pool, uuid).await.map_err(app_error_to_gql)?;
        Ok(row.into())
    }

    /// Fetch a block and its descendants up to a given depth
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
        let row = blocks::get_block(pool, uuid).await.map_err(app_error_to_gql)?;
        let children = if depth > 0 {
            fetch_children_recursive(pool, uuid, depth - 1).await?
        } else {
            vec![]
        };
        Ok(BlockTreeNode {
            block: row.into(),
            children,
        })
    }

    /// Fetch all pages as a flat list (for sidebar tree building)
    async fn pages(&self, ctx: &Context<'_>) -> async_graphql::Result<Vec<BlockObject>> {
        let pool = ctx.data::<PgPool>()?;
        let rows = blocks::list_page_tree(pool).await.map_err(app_error_to_gql)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }
}

fn fetch_children_recursive(
    pool: &PgPool,
    parent_id: Uuid,
    remaining_depth: i32,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = async_graphql::Result<Vec<BlockTreeNode>>> + Send + '_>> {
    Box::pin(async move {
        let children = blocks::list_children(pool, parent_id).await.map_err(app_error_to_gql)?;

        let mut nodes = Vec::with_capacity(children.len());
        for child in children {
            let child_id = child.id;
            let grandchildren = if remaining_depth > 0 {
                fetch_children_recursive(pool, child_id, remaining_depth - 1).await?
            } else {
                vec![]
            };
            nodes.push(BlockTreeNode {
                block: child.into(),
                children: grandchildren,
            });
        }
        Ok(nodes)
    })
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
        Ok(BroadcastStream::new(rx).filter_map(|res| async move {
            res.ok().map(BlockChangeEventObject::from)
        }))
    }
}

fn app_error_to_gql(err: crate::error::AppError) -> async_graphql::Error {
    match err {
        crate::error::AppError::NotFound(msg) => {
            async_graphql::Error::new(msg).extend_with(|_, e: &mut async_graphql::ErrorExtensionValues| e.set("code", "NOT_FOUND"))
        }
        crate::error::AppError::ValidationError(msg) => {
            async_graphql::Error::new(msg).extend_with(|_, e: &mut async_graphql::ErrorExtensionValues| e.set("code", "VALIDATION_ERROR"))
        }
        crate::error::AppError::InternalError(_) => {
            async_graphql::Error::new("An internal error occurred").extend_with(|_, e: &mut async_graphql::ErrorExtensionValues| e.set("code", "INTERNAL_ERROR"))
        }
    }
}
