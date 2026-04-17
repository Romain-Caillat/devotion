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
        // DoS guards: bound query depth and field-count complexity so a
        // single pathological request cannot walk an unbounded recursive
        // structure or request millions of fields. Both limits are
        // enforced before any resolver runs.
        .limit_depth(10)
        .limit_complexity(500)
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
            // BlockObject's GraphQL wire type is still `String` — the
            // schema exposes the kebab-case name to clients. Convert
            // here via `Display` so the strongly-typed `BlockRow` field
            // round-trips to the same serde representation as before.
            block_type: row.block_type.to_string(),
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

    /// Fetch all pages as a flat list (for sidebar tree building)
    async fn pages(&self, ctx: &Context<'_>) -> async_graphql::Result<Vec<BlockObject>> {
        let pool = ctx.data::<PgPool>()?;
        let rows = blocks::list_page_tree(pool)
            .await
            .map_err(app_error_to_gql)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Story 2.3: list the direct page-typed children of a collection —
    /// the rows of a database. Ordered by `sort_order ASC, created_at ASC`.
    ///
    /// Returns NOT_FOUND if the target block doesn't exist, is soft-
    /// deleted, or is not of type `collection`. Errors surface with the
    /// standard extensions envelope the frontend already parses.
    ///
    /// Read path per architecture.md §API Patterns — writes go through
    /// the REST `/entries` + `/values` routes.
    async fn collection_entries(
        &self,
        ctx: &Context<'_>,
        collection_id: ID,
    ) -> async_graphql::Result<Vec<BlockObject>> {
        let pool = ctx.data::<PgPool>()?;
        let uuid = collection_id
            .parse::<Uuid>()
            .map_err(|_| async_graphql::Error::new("Invalid collection ID"))?;
        let rows = crate::services::collection_service::list_entries(pool, uuid)
            .await
            .map_err(app_error_to_gql)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }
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

