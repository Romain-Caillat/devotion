use std::sync::Arc;

use async_graphql::{
    Context, EmptyMutation, Enum, ErrorExtensions, ID, InputObject, Object, Schema, SimpleObject,
    Subscription,
};
use devotion_shared::models::view::{Filter, FilterOperator, Sort, SortDirection, ViewConfig};
use futures_util::stream::{Stream, StreamExt};
use sqlx::PgPool;
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;
use uuid::Uuid;

use crate::db::blocks;
use crate::error::{ErrorDetails, classify_validation};
use crate::events::BlockChangeEvent;
use crate::services::auth::{CallerIdentity, SubjectType};
use crate::services::permission_service::{self, PermissionGraph, PermissionRow, Relation};

pub type DevotionSchema = Schema<QueryRoot, EmptyMutation, SubscriptionRoot>;

/// Story 4.3 — build the GraphQL schema with the permission graph
/// injected as request-time context data. The `CallerIdentity` is
/// attached per-request by `graphql_handler` (the auth middleware
/// refuses `POST /api/graphql` and the socket without one).
pub fn build_schema(
    pool: PgPool,
    event_sender: broadcast::Sender<BlockChangeEvent>,
    permission_graph: Arc<PermissionGraph>,
) -> DevotionSchema {
    Schema::build(QueryRoot, EmptyMutation, SubscriptionRoot)
        .data(pool)
        .data(event_sender)
        .data(permission_graph)
        // DoS guards: bound query depth and field-count complexity so a
        // single pathological request cannot walk an unbounded recursive
        // structure or request millions of fields. Both limits are
        // enforced before any resolver runs.
        .limit_depth(10)
        .limit_complexity(500)
        .finish()
}

/// The caller attached by `graphql_handler`. A schema executed without
/// one (never the case behind the auth middleware) answers
/// `INVALID_ACCESS_TOKEN`, like a missing token.
fn require_caller<'a>(ctx: &'a Context<'_>) -> async_graphql::Result<&'a CallerIdentity> {
    ctx.data::<CallerIdentity>().map_err(|_| {
        async_graphql::Error::new("Authentication required.").extend_with(
            |_, e: &mut async_graphql::ErrorExtensionValues| e.set("code", "INVALID_ACCESS_TOKEN"),
        )
    })
}

fn permission_graph_from_ctx<'a>(
    ctx: &'a Context<'_>,
) -> async_graphql::Result<&'a Arc<PermissionGraph>> {
    ctx.data::<Arc<PermissionGraph>>().map_err(|_| {
        async_graphql::Error::new("Server misconfigured (permission graph missing)").extend_with(
            |_, e: &mut async_graphql::ErrorExtensionValues| e.set("code", "INTERNAL_ERROR"),
        )
    })
}

/// Read gate for a SINGLE block id: an identity is required, and it
/// must be able to read the block (users through their tuples, guests
/// through their share scope). 404-on-deny, Gap #13.
async fn read_gate_single(ctx: &Context<'_>, block_id: Uuid) -> async_graphql::Result<()> {
    let caller = require_caller(ctx)?;
    let graph = permission_graph_from_ctx(ctx)?;
    let pool = ctx.data::<PgPool>()?;
    // databases/embed-linked-views — a linked view also takes reading
    // its source; checked first so both denials are the same 404.
    crate::services::linked_view_service::ensure_readable_id(
        pool,
        graph.as_ref(),
        caller,
        block_id,
    )
    .await
    .map_err(app_error_to_gql)?;
    permission_service::ensure_can_read(graph.as_ref(), caller, block_id)
        .await
        .map_err(app_error_to_gql)
}

/// databases/embed-linked-views — drop the linked views whose source the
/// caller cannot read (or whose source is in the trash) from a list of
/// rows, before they are returned.
async fn retain_readable_linked_views(
    ctx: &Context<'_>,
    rows: Vec<blocks::BlockRow>,
) -> async_graphql::Result<Vec<blocks::BlockRow>> {
    let pool = ctx.data::<PgPool>()?;
    let caller = require_caller(ctx)?;
    let graph = permission_graph_from_ctx(ctx)?;
    crate::services::linked_view_service::retain_readable(pool, graph.as_ref(), caller, rows)
        .await
        .map_err(app_error_to_gql)
}

/// compute-columns — the caller as a reader of computed columns.
fn viewer_from_ctx(
    ctx: &Context<'_>,
) -> async_graphql::Result<crate::services::compute_service::Viewer> {
    let caller = require_caller(ctx)?.clone();
    let graph = permission_graph_from_ctx(ctx)?.clone();
    Ok(crate::services::compute_service::Viewer::new(graph, caller))
}

/// Read filter for a LIST of blocks: what the caller cannot read is
/// dropped, never reported.
async fn read_filter_blocks(
    ctx: &Context<'_>,
    rows: Vec<BlockObject>,
) -> async_graphql::Result<Vec<BlockObject>> {
    let caller = require_caller(ctx)?;
    let graph = permission_graph_from_ctx(ctx)?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        if let Ok(uuid) = r.id.parse::<Uuid>()
            && permission_service::ensure_can_read(graph.as_ref(), caller, uuid)
                .await
                .is_ok()
        {
            out.push(r);
        }
    }
    Ok(out)
}

/// access/hide-inaccessible-objects — strip from rows the caller may
/// read every Relation value pointing at a block they may not. Every
/// resolver that returns entries runs its rows through this.
async fn hide_unreadable(
    ctx: &Context<'_>,
    rows: Vec<blocks::BlockRow>,
) -> async_graphql::Result<Vec<blocks::BlockRow>> {
    let pool = ctx.data::<PgPool>()?;
    let caller = require_caller(ctx)?;
    let graph = permission_graph_from_ctx(ctx)?;
    crate::services::visibility_service::hide_unreadable_relations(pool, graph, caller, rows)
        .await
        .map_err(app_error_to_gql)
}

/// What `BlockObject.encryptionTier` answers since migration 045 dropped
/// the column: the value every block was created with.
const LEGACY_ENCRYPTION_TIER: i32 = 4;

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
    /// access/enforce-encryption-tiers — the per-block tier column is gone
    /// (migration 045; protection is per value now, see
    /// `services::protected_value`). The field stays, always 4, so an
    /// installed app built before keeps loading: its queries still ask
    /// for it, and an unknown field fails the whole query. Nothing reads
    /// it.
    #[graphql(deprecation = "Always 4: protection is chosen per value, not per block")]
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
            encryption_tier: LEGACY_ENCRYPTION_TIER,
            alive: row.alive,
            created_by: row.created_by.map(|id| ID(id.to_string())),
            updated_by: row.updated_by.map(|id| ID(id.to_string())),
            created_at: row.created_at.to_rfc3339(),
            updated_at: row.updated_at.to_rfc3339(),
        }
    }
}

/// platform/work-offline — a position in a database's change order.
#[derive(InputObject)]
#[graphql(rename_fields = "camelCase")]
pub struct ChangeCursorInput {
    /// RFC 3339, as returned in `ChangeCursor.updatedAt`.
    pub updated_at: String,
    pub id: ID,
}

impl ChangeCursorInput {
    fn key(self) -> async_graphql::Result<crate::services::offline_service::ChangeKey> {
        let at = chrono::DateTime::parse_from_rfc3339(&self.updated_at)
            .map_err(|_| async_graphql::Error::new("Invalid cursor"))?
            .with_timezone(&chrono::Utc);
        let id = self
            .id
            .parse::<Uuid>()
            .map_err(|_| async_graphql::Error::new("Invalid cursor"))?;
        Ok((at, id))
    }
}

#[derive(SimpleObject, Clone)]
#[graphql(rename_fields = "camelCase")]
pub struct ChangeCursor {
    pub updated_at: String,
    pub id: ID,
}

impl From<crate::services::offline_service::ChangeKey> for ChangeCursor {
    fn from((at, id): crate::services::offline_service::ChangeKey) -> Self {
        Self {
            updated_at: at.to_rfc3339(),
            id: ID(id.to_string()),
        }
    }
}

/// platform/work-offline — one page of `changedSince`.
#[derive(SimpleObject)]
#[graphql(rename_fields = "camelCase")]
pub struct ChangedBlocks {
    pub blocks: Vec<BlockObject>,
    /// Pass as `after` for the next page; null on the last page.
    pub next_cursor: Option<ChangeCursor>,
    /// Store as the next pass's `after` once the last page is read.
    pub resume_from: Option<ChangeCursor>,
}

/// databases/embed-linked-views — `linkedView(id)`.
#[derive(SimpleObject, Clone)]
#[graphql(rename_fields = "camelCase")]
pub struct LinkedViewObject {
    pub view: BlockObject,
    pub source: BlockObject,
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
        read_gate_single(ctx, uuid).await?;
        let row = blocks::get_block(pool, uuid)
            .await
            .map_err(app_error_to_gql)?;
        let mut rows = hide_unreadable(ctx, vec![row]).await?;
        let row = rows
            .pop()
            .ok_or_else(|| async_graphql::Error::new("Block not found"))?;
        // Formulas read the row as the caller sees it (hidden links gone).
        let row = crate::services::compute_service::with_computed_values(
            pool,
            &viewer_from_ctx(ctx)?,
            row,
        )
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
        let rows = hide_unreadable(ctx, rows).await?;
        let blocks: Vec<BlockObject> = rows.into_iter().map(Into::into).collect();
        read_filter_blocks(ctx, blocks).await
    }

    /// Story 2.3 + 2.4: list the direct page-typed children of a
    /// collection. Filter / sort / group-by are applied server-side
    /// via `view_service::list_filtered_entries`, which itself
    /// short-circuits to Story 2.3's `list_children_pages` when the
    /// config is default (empty filters / sorts / no group-by) —
    /// callers don't need to branch here.
    ///
    /// Returns NOT_FOUND if the target block doesn't exist, is soft-
    /// deleted, or is not of type `collection`.
    async fn collection_entries(
        &self,
        ctx: &Context<'_>,
        collection_id: ID,
        #[graphql(default)] filters: Vec<FilterInputGql>,
        #[graphql(default)] sorts: Vec<SortInputGql>,
        group_by: Option<String>,
    ) -> async_graphql::Result<Vec<BlockObject>> {
        let pool = ctx.data::<PgPool>()?;
        let uuid = collection_id
            .parse::<Uuid>()
            .map_err(|_| async_graphql::Error::new("Invalid collection ID"))?;

        read_gate_single(ctx, uuid).await?;
        let config = to_view_config(filters, sorts, group_by);
        // Filters and sorts see a link to an unreadable entry as an
        // empty cell, the rows come back without it, and computed columns
        // are evaluated on what is left.
        let viewer = viewer_from_ctx(ctx)?;
        let rows =
            crate::services::view_service::list_filtered_entries(pool, &viewer, uuid, &config)
                .await
                .map_err(app_error_to_gql)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// platform/work-offline — the entries and views of a database changed
    /// after `after` (exclusive), oldest change first, trashed ones with
    /// `alive = false`. Same read gate and redaction as
    /// `collectionEntries` (404 on deny). Follow `nextCursor` until it is
    /// null, then keep the last page's `resumeFrom` as the next pass's
    /// `after` (it stays a minute behind now, so a write that committed
    /// late is read again rather than missed).
    async fn changed_since(
        &self,
        ctx: &Context<'_>,
        collection_id: ID,
        after: Option<ChangeCursorInput>,
        limit: Option<i32>,
    ) -> async_graphql::Result<ChangedBlocks> {
        let pool = ctx.data::<PgPool>()?;
        let uuid = collection_id
            .parse::<Uuid>()
            .map_err(|_| async_graphql::Error::new("Invalid collection ID"))?;
        read_gate_single(ctx, uuid).await?;
        let page = crate::services::pagination::Pagination::<()>::parse(None, limit.map(i64::from))
            .map_err(app_error_to_gql)?;
        let after = after.map(ChangeCursorInput::key).transpose()?;
        let viewer = viewer_from_ctx(ctx)?;
        let changes =
            crate::services::offline_service::changed_since(pool, &viewer, uuid, after, page.limit)
                .await
                .map_err(app_error_to_gql)?;
        Ok(ChangedBlocks {
            blocks: changes.blocks.into_iter().map(Into::into).collect(),
            next_cursor: changes.next.map(ChangeCursor::from),
            resume_from: changes.resume_from.map(ChangeCursor::from),
        })
    }

    /// platform/work-offline — the ids of a database's alive entries, for
    /// the reconcile pass (a local entry not listed was deleted or is no
    /// longer readable). Same read gate as `collectionEntries`.
    async fn entry_ids(
        &self,
        ctx: &Context<'_>,
        collection_id: ID,
    ) -> async_graphql::Result<Vec<ID>> {
        let pool = ctx.data::<PgPool>()?;
        let uuid = collection_id
            .parse::<Uuid>()
            .map_err(|_| async_graphql::Error::new("Invalid collection ID"))?;
        read_gate_single(ctx, uuid).await?;
        let ids = crate::services::offline_service::entry_ids(pool, uuid)
            .await
            .map_err(app_error_to_gql)?;
        Ok(ids.into_iter().map(|id| ID(id.to_string())).collect())
    }

    /// compute-columns — footer totals of a collection's Table view:
    /// `{ "<column>": <value> }` for every column that declares a total,
    /// computed over the rows `filters` keep.
    async fn collection_totals(
        &self,
        ctx: &Context<'_>,
        collection_id: ID,
        #[graphql(default)] filters: Vec<FilterInputGql>,
    ) -> async_graphql::Result<async_graphql::Json<serde_json::Value>> {
        let pool = ctx.data::<PgPool>()?;
        let uuid = collection_id
            .parse::<Uuid>()
            .map_err(|_| async_graphql::Error::new("Invalid collection ID"))?;
        read_gate_single(ctx, uuid).await?;
        let config = to_view_config(filters, vec![], None);
        let viewer = viewer_from_ctx(ctx)?;
        let totals =
            crate::services::view_service::collection_totals(pool, &viewer, uuid, config.filters)
                .await
                .map_err(app_error_to_gql)?;
        Ok(async_graphql::Json(serde_json::Value::Object(totals)))
    }

    /// compute-columns — the databases the caller can read that hold a
    /// Relation column pointing at this collection: the sources a Rollup
    /// can aggregate. Unreadable databases are simply absent.
    async fn incoming_relations(
        &self,
        ctx: &Context<'_>,
        collection_id: ID,
    ) -> async_graphql::Result<Vec<BlockObject>> {
        let pool = ctx.data::<PgPool>()?;
        let uuid = collection_id
            .parse::<Uuid>()
            .map_err(|_| async_graphql::Error::new("Invalid collection ID"))?;
        read_gate_single(ctx, uuid).await?;
        let rows = crate::services::collection_service::list_collections_linking_to(pool, uuid)
            .await
            .map_err(app_error_to_gql)?;
        let rows = hide_unreadable(ctx, rows).await?;
        let blocks: Vec<BlockObject> = rows.into_iter().map(Into::into).collect();
        read_filter_blocks(ctx, blocks).await
    }

    /// Every view of a collection, in tab order. A collection that has
    /// none yet gets a default "Table" view, so there is always one to
    /// open (`databases/manage-named-views`).
    ///
    /// Returns NOT_FOUND when the target id is not an alive
    /// `collection` block (Gap #13 — same shape as a missing block;
    /// no leak between "wrong type" and "doesn't exist").
    async fn collection_views(
        &self,
        ctx: &Context<'_>,
        collection_id: ID,
    ) -> async_graphql::Result<Vec<BlockObject>> {
        let pool = ctx.data::<PgPool>()?;
        let uuid = collection_id
            .parse::<Uuid>()
            .map_err(|_| async_graphql::Error::new("Invalid collection ID"))?;
        read_gate_single(ctx, uuid).await?;
        let graph = permission_graph_from_ctx(ctx)?;
        let rows = crate::services::view_service::list_views(pool, graph.as_ref(), uuid)
            .await
            .map_err(app_error_to_gql)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Story 2.10 — title-prefix search over a collection's entries for
    /// the Relation cell's popover picker. Server-side paginated; cap
    /// at 50 results.
    ///
    /// `query == ""` returns the most-recently-updated 50 entries (open-
    /// the-popover state). Non-empty queries title-search via ILIKE with
    /// LIKE metacharacters escaped (mirror of `search_pages`).
    ///
    /// `excludeEntryId` is the self-relation guard — when the cell sits
    /// in the same target collection, the client passes its row's id so
    /// the user can't pick "self" as the relation target.
    ///
    /// Gated on read access to the collection; its entries inherit it.
    ///
    /// Complexity = `1 + limit` (defence-in-depth on top of the schema-
    /// level `limit_complexity(500)`); a malicious nested-aliases query
    /// can't multiply complexity past the cap.
    #[graphql(complexity = "1 + limit as usize")]
    async fn search_collection_entries(
        &self,
        ctx: &Context<'_>,
        collection_id: ID,
        query: String,
        #[graphql(default = 50)] limit: i32,
        exclude_entry_id: Option<ID>,
    ) -> async_graphql::Result<Vec<BlockObject>> {
        let pool = ctx.data::<PgPool>()?;
        let uuid = collection_id
            .parse::<Uuid>()
            .map_err(|_| async_graphql::Error::new("Invalid collection ID"))?;
        read_gate_single(ctx, uuid).await?;
        // Defence-in-depth: cap at 50 here even though `search_collection_entries`
        // also clamps. A request with `limit: 1000` should be rejected, not
        // silently truncated, so the client surfaces a real error.
        if !(1..=50).contains(&limit) {
            return Err(app_error_to_gql(crate::error::AppError::ValidationError(
                "limit must be between 1 and 50".to_string(),
            )));
        }
        let exclude_uuid = match exclude_entry_id {
            Some(id) => Some(
                id.parse::<Uuid>()
                    .map_err(|_| async_graphql::Error::new("Invalid excludeEntryId"))?,
            ),
            None => None,
        };
        // Type-check parent so we surface NOT_FOUND for non-collection
        // ids instead of an empty list (Gap #13 — same shape as
        // collection_views).
        let parent = crate::db::blocks::get_block(pool, uuid)
            .await
            .map_err(app_error_to_gql)?;
        if parent.block_type != devotion_shared::models::block::BlockType::Collection {
            return Err(app_error_to_gql(crate::error::AppError::NotFound(format!(
                "Block {uuid} not found"
            ))));
        }
        let rows = crate::db::blocks::search_collection_entries(
            pool,
            uuid,
            &query,
            limit as i64,
            exclude_uuid,
        )
        .await
        .map_err(app_error_to_gql)?;
        let rows = hide_unreadable(ctx, rows).await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// databases/embed-linked-views — a linked view and the database it
    /// shows. NOT_FOUND unless the caller can read the page AND the
    /// source (alive), exactly like a block that never existed. Entries
    /// come from `collectionEntries(source.id, …)` as for any view.
    async fn linked_view(
        &self,
        ctx: &Context<'_>,
        id: ID,
    ) -> async_graphql::Result<LinkedViewObject> {
        let pool = ctx.data::<PgPool>()?;
        let uuid = id
            .parse::<Uuid>()
            .map_err(|_| async_graphql::Error::new("Invalid block ID"))?;
        read_gate_single(ctx, uuid).await?;
        let caller = require_caller(ctx)?;
        let graph = permission_graph_from_ctx(ctx)?;
        let (view, source) =
            crate::services::linked_view_service::load_readable(pool, graph.as_ref(), caller, uuid)
                .await
                .map_err(app_error_to_gql)?;
        Ok(LinkedViewObject {
            view: view.into(),
            source: source.into(),
        })
    }

    /// Story 2.10 — batched id-resolver for Relation chip titles.
    ///
    /// One round-trip per visible-relation-set change in TableView.
    /// Soft-deleted ids drop silently; caller renders an "Unresolved"
    /// chip. Cap at 200 ids per request — exceeded → `VALIDATION_ERROR`.
    ///
    /// Ids the caller may not read are dropped exactly like deleted
    /// ones, so the caller cannot tell the two apart.
    ///
    /// Complexity = `1 + ids.len()` (defence-in-depth on top of the
    /// schema-level `limit_complexity(500)`).
    #[graphql(complexity = "1 + ids.len()")]
    async fn blocks_by_ids(
        &self,
        ctx: &Context<'_>,
        ids: Vec<ID>,
    ) -> async_graphql::Result<Vec<BlockObject>> {
        let pool = ctx.data::<PgPool>()?;
        if ids.len() > 200 {
            return Err(app_error_to_gql(crate::error::AppError::ValidationError(
                format!("blocksByIds: max 200 ids per request (got {})", ids.len()),
            )));
        }
        let mut uuids = Vec::with_capacity(ids.len());
        for id in ids {
            uuids.push(
                id.parse::<Uuid>()
                    .map_err(|_| async_graphql::Error::new("Invalid block ID in ids"))?,
            );
        }
        let rows = crate::db::blocks::list_blocks_by_ids(pool, &uuids)
            .await
            .map_err(app_error_to_gql)?;
        let rows = retain_readable_linked_views(ctx, rows).await?;
        let rows = hide_unreadable(ctx, rows).await?;
        let blocks: Vec<BlockObject> = rows.into_iter().map(Into::into).collect();
        read_filter_blocks(ctx, blocks).await
    }

    /// Story 4.4 — anchor + scope for the CURRENT request's guest
    /// caller. `<GuestView>` calls this to resolve the shared block's
    /// id + type and dispatch to the right read-only view. Non-guest
    /// callers get an error (this query is meaningless without a guest
    /// token). The anchor is resolved from the share token row keyed by
    /// the guest's `subject_id` (== the share_token_id).
    async fn share_token_context(
        &self,
        ctx: &Context<'_>,
    ) -> async_graphql::Result<ShareTokenContextObject> {
        let caller = require_caller(ctx)?;
        if caller.subject_type != SubjectType::Guest {
            return Err(
                async_graphql::Error::new("Not a guest session").extend_with(
                    |_, e: &mut async_graphql::ErrorExtensionValues| e.set("code", "NOT_FOUND"),
                ),
            );
        }
        let pool = ctx.data::<PgPool>()?;
        let row = crate::db::share_tokens::find_by_id(pool, caller.subject_id)
            .await
            .map_err(app_error_to_gql)?
            .ok_or_else(|| {
                async_graphql::Error::new("Share link not found").extend_with(
                    |_, e: &mut async_graphql::ErrorExtensionValues| e.set("code", "NOT_FOUND"),
                )
            })?;
        let block = crate::db::blocks::get_block(pool, row.object_id)
            .await
            .map_err(app_error_to_gql)?;
        Ok(ShareTokenContextObject {
            object_id: ID(row.object_id.to_string()),
            block_type: block.block_type.to_string(),
            scoped_blocks: row
                .scoped_blocks
                .iter()
                .map(|u| ID(u.to_string()))
                .collect(),
            expires_at: row.expires_at.to_rfc3339(),
        })
    }

    /// Story 4.3 AC6 — direct-attached permission tuples for a block.
    /// Caller must have `≥ Viewer` on the target; otherwise `404`-
    /// equivalent (Gap #13 invisible-denial).
    async fn permissions_by_object(
        &self,
        ctx: &Context<'_>,
        object_id: ID,
    ) -> async_graphql::Result<Vec<PermissionTupleObject>> {
        let pool = ctx.data::<PgPool>()?;
        let caller = require_caller(ctx)?;
        let graph = permission_graph_from_ctx(ctx)?;
        let uuid = object_id
            .parse::<Uuid>()
            .map_err(|_| async_graphql::Error::new("Invalid object ID"))?;
        crate::services::linked_view_service::refuse_as_share_target(pool, uuid)
            .await
            .map_err(app_error_to_gql)?;
        let rows: Vec<PermissionRow> =
            permission_service::list_by_object(pool, graph.as_ref(), caller.subject_id, uuid)
                .await
                .map_err(app_error_to_gql)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Story 4.3 — caller's effective relation on a block. Returns
    /// `"none"` when the caller has no access (NOT a 404; the absence
    /// of a tuple is non-secret to a logged-in user asking about a
    /// specific id they already know).
    async fn effective_role_on_block(
        &self,
        ctx: &Context<'_>,
        block_id: ID,
    ) -> async_graphql::Result<String> {
        let caller = require_caller(ctx)?;
        let graph = permission_graph_from_ctx(ctx)?;
        let uuid = block_id
            .parse::<Uuid>()
            .map_err(|_| async_graphql::Error::new("Invalid block ID"))?;
        // databases/embed-linked-views — no role on a linked view the
        // caller cannot see (its source unreadable or in the trash).
        let pool = ctx.data::<PgPool>()?;
        match crate::services::linked_view_service::ensure_readable_id(
            pool,
            graph.as_ref(),
            caller,
            uuid,
        )
        .await
        {
            Ok(()) => {}
            Err(crate::error::AppError::NotFound(_)) => return Ok("none".to_string()),
            Err(e) => return Err(app_error_to_gql(e)),
        }
        let role = graph.effective_relation(caller.subject_id, uuid).await;
        Ok(role
            .map(|r| r.as_wire_str().to_string())
            .unwrap_or_else(|| "none".to_string()))
    }
}

/// Story 4.4 — GraphQL output type for the `shareTokenContext` query.
#[derive(SimpleObject, Clone)]
#[graphql(rename_fields = "camelCase")]
pub struct ShareTokenContextObject {
    pub object_id: ID,
    pub block_type: String,
    pub scoped_blocks: Vec<ID>,
    pub expires_at: String,
}

/// Story 4.3 — GraphQL output type for the `permissionsByObject` query.
#[derive(SimpleObject, Clone)]
#[graphql(rename_fields = "camelCase")]
pub struct PermissionTupleObject {
    pub id: ID,
    pub relation: String,
    pub subject_type: String,
    pub subject_id: ID,
    pub subject_label: String,
    pub granted_by: Option<ID>,
    pub created_at: String,
}

impl From<PermissionRow> for PermissionTupleObject {
    fn from(row: PermissionRow) -> Self {
        Self {
            id: ID(row.id.to_string()),
            relation: row.relation.as_wire_str().to_string(),
            subject_type: row.subject_type.as_wire_str().to_string(),
            subject_id: ID(row.subject_id.to_string()),
            subject_label: row.subject_label,
            granted_by: row.granted_by.map(|id| ID(id.to_string())),
            created_at: row.created_at.to_rfc3339(),
        }
    }
}

/// GraphQL-facing mirror of the shared `FilterOperator` enum.
/// Mapped 1:1 below so the shared crate stays decoupled from
/// async-graphql. Variants serialize as UPPER_SNAKE_CASE on the
/// wire (GraphQL convention) — clients pass `GT` / `IS_EMPTY` etc.
#[derive(Enum, Copy, Clone, Eq, PartialEq)]
#[graphql(name = "FilterOperator")]
pub enum FilterOperatorGql {
    Equals,
    NotEquals,
    Contains,
    NotContains,
    StartsWith,
    EndsWith,
    Gt,
    Gte,
    Lt,
    Lte,
    Before,
    After,
    OnOrBefore,
    OnOrAfter,
    IsEmpty,
    IsNotEmpty,
    ContainsAny,
    ContainsAll,
}

impl From<FilterOperatorGql> for FilterOperator {
    fn from(op: FilterOperatorGql) -> Self {
        match op {
            FilterOperatorGql::Equals => FilterOperator::Equals,
            FilterOperatorGql::NotEquals => FilterOperator::NotEquals,
            FilterOperatorGql::Contains => FilterOperator::Contains,
            FilterOperatorGql::NotContains => FilterOperator::NotContains,
            FilterOperatorGql::StartsWith => FilterOperator::StartsWith,
            FilterOperatorGql::EndsWith => FilterOperator::EndsWith,
            FilterOperatorGql::Gt => FilterOperator::Gt,
            FilterOperatorGql::Gte => FilterOperator::Gte,
            FilterOperatorGql::Lt => FilterOperator::Lt,
            FilterOperatorGql::Lte => FilterOperator::Lte,
            FilterOperatorGql::Before => FilterOperator::Before,
            FilterOperatorGql::After => FilterOperator::After,
            FilterOperatorGql::OnOrBefore => FilterOperator::OnOrBefore,
            FilterOperatorGql::OnOrAfter => FilterOperator::OnOrAfter,
            FilterOperatorGql::IsEmpty => FilterOperator::IsEmpty,
            FilterOperatorGql::IsNotEmpty => FilterOperator::IsNotEmpty,
            FilterOperatorGql::ContainsAny => FilterOperator::ContainsAny,
            FilterOperatorGql::ContainsAll => FilterOperator::ContainsAll,
        }
    }
}

#[derive(Enum, Copy, Clone, Eq, PartialEq)]
#[graphql(name = "SortDirection")]
pub enum SortDirectionGql {
    Asc,
    Desc,
}

impl From<SortDirectionGql> for SortDirection {
    fn from(d: SortDirectionGql) -> Self {
        match d {
            SortDirectionGql::Asc => SortDirection::Asc,
            SortDirectionGql::Desc => SortDirection::Desc,
        }
    }
}

/// GraphQL input type for one filter row. `operator` is a GraphQL
/// enum (see `FilterOperatorGql`) so clients get schema-level
/// validation; `value` is an opaque JSON scalar whose shape depends
/// on the property's type.
#[derive(InputObject)]
#[graphql(name = "FilterInput", rename_fields = "camelCase")]
pub struct FilterInputGql {
    pub property: String,
    pub operator: FilterOperatorGql,
    pub value: Option<async_graphql::Json<serde_json::Value>>,
}

/// GraphQL input type for one sort row.
#[derive(InputObject)]
#[graphql(name = "SortInput", rename_fields = "camelCase")]
pub struct SortInputGql {
    pub property: String,
    pub direction: SortDirectionGql,
}

/// Convert GraphQL input arrays into a typed `ViewConfig`.
/// Operator / direction enums are validated at the GraphQL layer so
/// only property-resolution and value-coercion errors remain for
/// `view_service::list_filtered_entries` to raise.
fn to_view_config(
    filters: Vec<FilterInputGql>,
    sorts: Vec<SortInputGql>,
    group_by: Option<String>,
) -> ViewConfig {
    let out_filters = filters
        .into_iter()
        .map(|f| Filter {
            property: f.property,
            operator: f.operator.into(),
            value: f.value.map(|async_graphql::Json(v)| v),
        })
        .collect();

    let out_sorts = sorts
        .into_iter()
        .map(|s| Sort {
            property: s.property,
            direction: s.direction.into(),
        })
        .collect();

    // Story 2.5: viewType is a UI dispatcher; the GraphQL surface
    // intentionally does NOT accept it as an input (spec §Scope:
    // "No GraphQL schema change"). It defaults to Table here.
    //
    // SQL parity: `list_filtered_entries`'s `is_default()` short-circuit
    // requires view_type == Table, so this default is the
    // performance-conservative choice — a fresh GraphQL query with no
    // filters / sorts / group_by hits the legacy fast path. Kanban
    // configs always carry a group_by (Kanban is grouped by definition),
    // so they bypass the fast path through the group_by check, not
    // through view_type. Any future caller that reads view_type back
    // from this constructed config gets Table — be aware.
    ViewConfig {
        view_type: devotion_shared::models::view::ViewType::Table,
        filters: out_filters,
        sorts: out_sorts,
        group_by,
    }
}

#[derive(SimpleObject, Clone)]
#[graphql(rename_fields = "camelCase")]
pub struct BlockChangeEventObject {
    pub id: ID,
    pub event_type: String,
    pub block_type: String,
    /// Story 2.9 — present when the changed block has a parent (every
    /// page / view block does; top-level pages don't).
    pub parent_id: Option<ID>,
    /// Story 2.9 — present when the changed block sits in a collection
    /// (the collection itself, its `collection-view` children, and any
    /// `page`-typed entries the collection holds). Subscribers compare
    /// this to their open-collection id to skip irrelevant refetches.
    pub collection_id: Option<ID>,
}

impl From<BlockChangeEvent> for BlockChangeEventObject {
    fn from(event: BlockChangeEvent) -> Self {
        Self {
            id: ID(event.id),
            event_type: event.event_type,
            block_type: event.block_type,
            parent_id: event.parent_id.map(ID),
            collection_id: event.collection_id.map(ID),
        }
    }
}

pub struct SubscriptionRoot;

/// One event's fate in `block_changed`: delivered, filtered out, or the
/// end of the stream (the subscriber's device was revoked).
enum Step {
    Deliver(BlockChangeEventObject),
    Skip,
    Stop,
}

#[Subscription]
impl SubscriptionRoot {
    /// Stream of block change events (INSERT, UPDATE, DELETE), filtered
    /// per-event by the caller's `can_access(_, event.id, Viewer)`.
    ///
    /// Story 4.3 — closes the Story 1.12 SECURITY TODO. Unauthenticated
    /// subscribers (no `CallerIdentity` in the GraphQL context) receive
    /// an empty stream. Authenticated subscribers see only the events
    /// for blocks they can `can_access(..., Viewer)` on.
    ///
    /// **Known v1 gap**: DELETE events for a block the caller could
    /// formerly see are NOT delivered (the block is gone from the
    /// graph; `can_access` returns false). Frontend recovers via the
    /// next page reload. A future story can carry the block's
    /// `parent_id` inside the event so the parent's caller still sees
    /// the DELETE notification.
    async fn block_changed(
        &self,
        ctx: &Context<'_>,
    ) -> async_graphql::Result<impl Stream<Item = BlockChangeEventObject>> {
        let tx = ctx.data::<broadcast::Sender<BlockChangeEvent>>()?;
        let rx = tx.subscribe();
        let caller = require_caller(ctx)?.clone();
        let graph = permission_graph_from_ctx(ctx)?.clone();
        let pool = ctx.data::<PgPool>()?.clone();
        let stream = BroadcastStream::new(rx).then(move |res| {
            let caller = caller.clone();
            let graph = graph.clone();
            let pool = pool.clone();
            async move {
                let event = match res.ok() {
                    Some(e) => e,
                    None => return Step::Skip,
                };
                // access/register-devices — a revoked device loses its
                // open subscription too, not only its next request: the
                // stream ends at the first event after the revoke.
                if caller.subject_type == SubjectType::Device {
                    let active = match caller.device_id {
                        Some(id) => crate::db::devices::is_active(&pool, id)
                            .await
                            .unwrap_or(false),
                        None => false,
                    };
                    if !active {
                        return Step::Stop;
                    }
                }
                let block_id = match event.id.parse::<Uuid>() {
                    Ok(u) => u,
                    Err(_) => return Step::Skip,
                };
                // Story 4.4 — a guest subscriber sees only in-scope
                // events (the share-token scope walk); a user sees what
                // `can_access` allows. The guest expiry is enforced at
                // the HTTP layer (the next query 401s and tears down the
                // page); the per-event scope filter is stable across the
                // token's life.
                let check = || async {
                    match caller.subject_type {
                        // A restricted device's readable scope is its
                        // allowlist already intersected with its owner's
                        // access (`device_service::identity_for_device_token`).
                        SubjectType::Guest | SubjectType::Device => {
                            graph
                                .can_guest_access(
                                    caller.scoped_blocks.as_deref().unwrap_or(&[]),
                                    block_id,
                                )
                                .await
                        }
                        SubjectType::User => {
                            graph
                                .can_access(caller.subject_id, block_id, Relation::Viewer)
                                .await
                        }
                    }
                };
                let mut allowed = check().await;
                // A new block's NOTIFY fires when its row commits, just
                // before the creator's owner tuple reaches the graph:
                // give it a moment instead of dropping every INSERT.
                if !allowed && event.event_type == "INSERT" {
                    for _ in 0..10 {
                        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                        if check().await {
                            allowed = true;
                            break;
                        }
                    }
                }
                // databases/embed-linked-views — an event on a linked
                // view reaches only those who can read its source too.
                if allowed && event.block_type == crate::services::linked_view_service::WIRE {
                    allowed = crate::services::linked_view_service::ensure_readable_id(
                        &pool, &graph, &caller, block_id,
                    )
                    .await
                    .is_ok();
                }
                if allowed {
                    Step::Deliver(BlockChangeEventObject::from(event))
                } else {
                    Step::Skip
                }
            }
        });
        Ok(stream
            .take_while(|step| std::future::ready(!matches!(step, Step::Stop)))
            .filter_map(|step| {
                std::future::ready(match step {
                    Step::Deliver(e) => Some(e),
                    _ => None,
                })
            }))
    }
}

fn app_error_to_gql(err: crate::error::AppError) -> async_graphql::Error {
    match err {
        crate::error::AppError::NotFound(msg) => async_graphql::Error::new(msg).extend_with(
            |_, e: &mut async_graphql::ErrorExtensionValues| e.set("code", "NOT_FOUND"),
        ),
        crate::error::AppError::ValidationError(msg) => {
            let ErrorDetails {
                code,
                orphan_property,
                params,
            } = classify_validation(&msg);
            async_graphql::Error::new(msg).extend_with(
                move |_, e: &mut async_graphql::ErrorExtensionValues| {
                    e.set("code", code);
                    if let Some(name) = &orphan_property {
                        e.set("orphanProperty", name.as_str());
                    }
                    set_params(e, &params);
                },
            )
        }
        crate::error::AppError::Refused(r) => async_graphql::Error::new(r.message).extend_with(
            move |_, e: &mut async_graphql::ErrorExtensionValues| {
                e.set("code", r.code);
                set_params(e, &r.params);
            },
        ),
        crate::error::AppError::InternalError(_) => {
            async_graphql::Error::new("An internal error occurred").extend_with(
                |_, e: &mut async_graphql::ErrorExtensionValues| e.set("code", "INTERNAL_ERROR"),
            )
        }
        crate::error::AppError::Unauthorized(code) => async_graphql::Error::new(
            "Authentication required.",
        )
        .extend_with(move |_, e: &mut async_graphql::ErrorExtensionValues| e.set("code", code)),
        crate::error::AppError::Forbidden(code) => async_graphql::Error::new("Insufficient role.")
            .extend_with(move |_, e: &mut async_graphql::ErrorExtensionValues| e.set("code", code)),
        crate::error::AppError::TooManyRequests { retry_after_secs } => async_graphql::Error::new(
            "Too many attempts. Try again later.",
        )
        .extend_with(move |_, e: &mut async_graphql::ErrorExtensionValues| {
            e.set("code", "TOO_MANY_ATTEMPTS");
            e.set("retryAfterSeconds", retry_after_secs);
        }),
    }
}

/// polish-errors-lang — the values a coded refusal's text needs, as the
/// `params` extension (same shape as REST's `details.params`).
fn set_params(
    e: &mut async_graphql::ErrorExtensionValues,
    params: &serde_json::Map<String, serde_json::Value>,
) {
    if params.is_empty() {
        return;
    }
    if let Ok(v) = async_graphql::Value::from_json(serde_json::Value::Object(params.clone())) {
        e.set("params", v);
    }
}
