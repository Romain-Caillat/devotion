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

        let config = to_view_config(filters, sorts, group_by);
        let rows = crate::services::view_service::list_filtered_entries(pool, uuid, &config)
            .await
            .map_err(app_error_to_gql)?;
        Ok(rows.into_iter().map(Into::into).collect())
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
        Ok(rows.into_iter().map(Into::into).collect())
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
    }
}

