use std::sync::Arc;

use async_graphql::{
    Context, EmptyMutation, Enum, ErrorExtensions, ID, InputObject, Object, Schema, SimpleObject,
    Subscription,
};
use devotion_shared::models::view::{Filter, FilterOperator, Sort, SortDirection, ViewConfig, ViewType};
use futures_util::stream::{Stream, StreamExt};
use sqlx::PgPool;
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;
use uuid::Uuid;

use crate::db::blocks;
use crate::error::{ErrorDetails, classify_validation};
use crate::events::BlockChangeEvent;
use crate::services::auth::{CallerIdentity, SubjectType};
use crate::services::permission_service::{
    self, PermissionGraph, PermissionRow, Relation,
};

pub type DevotionSchema = Schema<QueryRoot, EmptyMutation, SubscriptionRoot>;

/// Story 4.3 — build the GraphQL schema with the permission graph
/// injected as request-time context data. The `Option<CallerIdentity>`
/// is attached per-request by `graphql_handler` (reads from the axum
/// extension; None when the client has no Bearer token).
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

/// Helper: pull the (optional) caller out of the GraphQL request context.
/// Resolvers that REQUIRE authentication call `require_caller(ctx)?`
/// instead; this one returns the option for resolvers that gracefully
/// degrade (e.g. `block_changed` returns an empty stream).
fn caller_from_ctx<'a>(ctx: &'a Context<'_>) -> Option<&'a CallerIdentity> {
    ctx.data::<Option<CallerIdentity>>()
        .ok()
        .and_then(|c| c.as_ref())
}

fn require_caller<'a>(ctx: &'a Context<'_>) -> async_graphql::Result<&'a CallerIdentity> {
    caller_from_ctx(ctx).ok_or_else(|| {
        async_graphql::Error::new("Authentication required.").extend_with(
            |_, e: &mut async_graphql::ErrorExtensionValues| {
                e.set("code", "INVALID_ACCESS_TOKEN")
            },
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
    permission_service::ensure_can_read(graph.as_ref(), caller, block_id)
        .await
        .map_err(app_error_to_gql)
}

/// compute-columns — the caller as a reader of computed columns.
fn viewer_from_ctx(ctx: &Context<'_>) -> async_graphql::Result<crate::services::compute_service::Viewer> {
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
            && permission_service::ensure_can_read(graph.as_ref(), caller, uuid).await.is_ok()
        {
            out.push(r);
        }
    }
    Ok(out)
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
        read_gate_single(ctx, uuid).await?;
        let row = blocks::get_block(pool, uuid)
            .await
            .map_err(app_error_to_gql)?;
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
        let viewer = viewer_from_ctx(ctx)?;
        let rows =
            crate::services::view_service::list_filtered_entries(pool, &viewer, uuid, &config)
                .await
                .map_err(app_error_to_gql)?;
        Ok(rows.into_iter().map(Into::into).collect())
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
        let blocks: Vec<BlockObject> = rows.into_iter().map(Into::into).collect();
        read_filter_blocks(ctx, blocks).await
    }

    /// Story 2.4: get-or-create the default `collection-view` for a
    /// collection. Lazy-creation is serialized by a row-level lock
    /// on the parent collection so concurrent first-loads converge
    /// to a single view.
    ///
    /// Story 2.9 — kept as a tiny shim for any legacy caller (App.tsx
    /// fall-back, test mocks). The dispatch path now uses
    /// `collectionViewByViewType`. Remove in Story 2.10's polish pass
    /// once every caller has migrated.
    async fn default_collection_view(
        &self,
        ctx: &Context<'_>,
        collection_id: ID,
    ) -> async_graphql::Result<BlockObject> {
        let pool = ctx.data::<PgPool>()?;
        let uuid = collection_id
            .parse::<Uuid>()
            .map_err(|_| async_graphql::Error::new("Invalid collection ID"))?;
        read_gate_single(ctx, uuid).await?;
        let row = crate::services::view_service::get_or_create_default_view(pool, uuid)
            .await
            .map_err(app_error_to_gql)?;
        Ok(row.into())
    }

    /// Story 2.9 — list every alive `collection-view` child of a
    /// collection. Drives the `<ViewSwitcher>` tabs on the frontend so
    /// it can render existing tabs + the lazy-create-on-first-click
    /// affordance for absent viewTypes.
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
        // Type-check the parent first so we surface NOT_FOUND for
        // non-collection ids instead of returning an empty list (which
        // would silently mask the bug).
        let parent = crate::db::blocks::get_block(pool, uuid)
            .await
            .map_err(app_error_to_gql)?;
        if parent.block_type != devotion_shared::models::block::BlockType::Collection {
            return Err(app_error_to_gql(crate::error::AppError::NotFound(
                format!("Block {uuid} not found"),
            )));
        }
        let rows = crate::db::blocks::list_collection_views(pool, uuid)
            .await
            .map_err(app_error_to_gql)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Story 2.9 — get-or-create the `collection-view` block for the
    /// given (collection, view_type) pair. Idempotent under concurrency
    /// (row-locked tx). Returns NOT_FOUND when the parent isn't an
    /// alive `collection` (Gap #13).
    async fn collection_view_by_view_type(
        &self,
        ctx: &Context<'_>,
        collection_id: ID,
        view_type: ViewTypeGql,
    ) -> async_graphql::Result<BlockObject> {
        let pool = ctx.data::<PgPool>()?;
        let uuid = collection_id
            .parse::<Uuid>()
            .map_err(|_| async_graphql::Error::new("Invalid collection ID"))?;
        read_gate_single(ctx, uuid).await?;
        let row = crate::services::view_service::get_or_create_collection_view_by_view_type(
            pool,
            uuid,
            view_type.into(),
        )
        .await
        .map_err(app_error_to_gql)?;
        Ok(row.into())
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
    /// SECURITY TODO (Epic 4 — Permissions): every REST + GraphQL
    /// resolver in this codebase is unauthenticated today. Once auth
    /// lands, gate this resolver on `permissions.can_read(user, collection_id)`.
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
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Story 2.10 — batched id-resolver for Relation chip titles.
    ///
    /// One round-trip per visible-relation-set change in TableView.
    /// Soft-deleted ids drop silently; caller renders an "Unresolved"
    /// chip. Cap at 200 ids per request — exceeded → `VALIDATION_ERROR`.
    ///
    /// SECURITY TODO (Epic 4 — Permissions): once auth lands, filter
    /// the response to ids the caller may read.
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
            return Err(async_graphql::Error::new("Not a guest session").extend_with(
                |_, e: &mut async_graphql::ErrorExtensionValues| e.set("code", "NOT_FOUND"),
            ));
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

/// Story 2.9 — GraphQL mirror of the shared `ViewType` enum.
/// Variants serialize as UPPER_SNAKE_CASE on the wire (GraphQL
/// convention); clients pass `TABLE` / `KANBAN` / `CALENDAR` / `GALLERY`
/// / `TIMELINE` and the `From<ViewTypeGql>` impl maps them to the typed
/// service-layer enum.
#[derive(Enum, Copy, Clone, Eq, PartialEq)]
#[graphql(name = "ViewType")]
pub enum ViewTypeGql {
    Table,
    Kanban,
    Calendar,
    Gallery,
    Timeline,
}

impl From<ViewTypeGql> for ViewType {
    fn from(v: ViewTypeGql) -> Self {
        match v {
            ViewTypeGql::Table => ViewType::Table,
            ViewTypeGql::Kanban => ViewType::Kanban,
            ViewTypeGql::Calendar => ViewType::Calendar,
            ViewTypeGql::Gallery => ViewType::Gallery,
            ViewTypeGql::Timeline => ViewType::Timeline,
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
        let caller = caller_from_ctx(ctx).cloned();
        let graph = permission_graph_from_ctx(ctx)?.clone();
        Ok(BroadcastStream::new(rx).filter_map(move |res| {
            let caller = caller.clone();
            let graph = graph.clone();
            async move {
                let event = match res.ok() {
                    Some(e) => e,
                    None => return None,
                };
                // Unauthenticated subscriber → no events at all.
                let Some(caller) = caller else { return None };
                let block_id = match event.id.parse::<Uuid>() {
                    Ok(u) => u,
                    Err(_) => return None,
                };
                // Story 4.4 — a guest subscriber sees only in-scope
                // events (the share-token scope walk); a user sees what
                // `can_access` allows. The guest expiry is enforced at
                // the HTTP layer (the next query 401s and tears down the
                // page); the per-event scope filter is stable across the
                // token's life.
                let check = || async {
                    match caller.subject_type {
                        SubjectType::Guest => {
                            graph
                                .can_guest_access(
                                    caller.scoped_blocks.as_deref().unwrap_or(&[]),
                                    block_id,
                                )
                                .await
                        }
                        _ => {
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
                if allowed {
                    Some(BlockChangeEventObject::from(event))
                } else {
                    None
                }
            }
        }))
    }
}

fn app_error_to_gql(err: crate::error::AppError) -> async_graphql::Error {
    match err {
        crate::error::AppError::NotFound(msg) => async_graphql::Error::new(msg).extend_with(
            |_, e: &mut async_graphql::ErrorExtensionValues| e.set("code", "NOT_FOUND"),
        ),
        crate::error::AppError::ValidationError(msg) => {
            let ErrorDetails { code, orphan_property } = classify_validation(&msg);
            async_graphql::Error::new(msg).extend_with(
                move |_, e: &mut async_graphql::ErrorExtensionValues| {
                    e.set("code", code);
                    if let Some(name) = &orphan_property {
                        e.set("orphanProperty", name.as_str());
                    }
                },
            )
        }
        crate::error::AppError::InternalError(_) => {
            async_graphql::Error::new("An internal error occurred").extend_with(
                |_, e: &mut async_graphql::ErrorExtensionValues| e.set("code", "INTERNAL_ERROR"),
            )
        }
        crate::error::AppError::Unauthorized(code) => {
            async_graphql::Error::new("Authentication required.").extend_with(
                move |_, e: &mut async_graphql::ErrorExtensionValues| e.set("code", code),
            )
        }
        crate::error::AppError::Forbidden(code) => {
            async_graphql::Error::new("Insufficient role.").extend_with(
                move |_, e: &mut async_graphql::ErrorExtensionValues| e.set("code", code),
            )
        }
    }
}

