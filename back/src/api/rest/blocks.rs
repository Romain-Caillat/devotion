use axum::Json;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use devotion_shared::models::widget::WidgetType;
use serde::Deserialize;
use sqlx::PgPool;
use uuid::Uuid;

use super::access::Access;
use super::response::{created, ok, ok_page};
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::pagination::{self, Pagination};
use crate::services::{block_service, compute_service, permission_service, widget_service};

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreatePageBody {
    /// platform/work-offline — a client-chosen id: sending the same
    /// create again returns the page it made (200) instead of a second
    /// one.
    #[serde(default)]
    pub id: Option<Uuid>,
    /// Create the page under this page (a sub-page) instead of at the root.
    #[serde(default)]
    pub parent_id: Option<Uuid>,
}

/// `POST /api/blocks/pages` — 201 with the new page; 200 with the
/// existing one when `id` names a page this caller already created
/// under the same parent (a replayed create). No body, or `{}`, is the
/// plain root-level create.
pub async fn create_page(
    State(pool): State<PgPool>,
    access: Access,
    body: Option<Json<CreatePageBody>>,
) -> Result<axum::response::Response, AppError> {
    let created_by = access.user_id()?;
    let body = body.map(|Json(b)| b).unwrap_or_default();
    if let Some(parent) = body.parent_id {
        access.linked_view_gate(&pool, parent).await?;
        access.write(parent).await?;
    }
    let (block, fresh) =
        block_service::create_page_as(&pool, body.id, body.parent_id, created_by, &access.graph)
            .await?;
    Ok(if fresh {
        created(block).into_response()
    } else {
        ok(block).into_response()
    })
}

/// Story 3.1 — create a new top-level dashboard block. Mirrors
/// `create_page` (single line wrapper); the dashboard lives in the
/// unified `blocks` table and inherits soft-delete / realtime / route
/// plumbing from the existing block infrastructure.
///
/// Story 4.2 — when authenticated (CallerIdentity extension present)
/// the dashboard's creator is recorded as `owner` in the permission
/// graph so future `can_access` checks against this dashboard
/// resolve true for the creator.
pub async fn create_dashboard(
    State(pool): State<PgPool>,
    access: Access,
) -> Result<impl IntoResponse, AppError> {
    let created_by = access.user_id()?;
    let block = block_service::create_dashboard(&pool, created_by, &access.graph).await?;
    Ok(created(block))
}

pub async fn get_block(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
) -> Result<impl IntoResponse, AppError> {
    access.linked_view_gate(&pool, id).await?;
    access.read(id).await?;
    let block = block_service::get_block(&pool, id).await?;
    // Strip hidden links first: formulas read what the reader sees.
    let block = access.hide_one(&pool, block).await?;
    let block = compute_service::with_computed_values(&pool, &access.viewer(), block).await?;
    Ok(ok(block))
}

#[derive(Deserialize)]
pub struct UpdateBlockBody {
    pub properties: serde_json::Value,
    /// The values this edit was made on top of, as the writer last saw
    /// them. Only `content` is used: on a page edited live, the body is
    /// merged from it instead of replacing what others typed since.
    #[serde(default)]
    pub base: Option<UpdateBase>,
}

#[derive(Deserialize)]
pub struct UpdateBase {
    #[serde(default)]
    pub content: Option<Vec<serde_json::Value>>,
    /// platform/work-offline — the page title the edit was made on. A
    /// title changed since is still overwritten (last writer wins) and
    /// comes back in `superseded` as `{cell: "title", serverValue}`.
    #[serde(default)]
    pub title: Option<String>,
}

/// `PATCH /api/blocks/{id}` — answers `{data, superseded}`;
/// `superseded` is empty unless a `base.title` was overtaken.
pub async fn update_block(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
    Json(body): Json<UpdateBlockBody>,
) -> Result<impl IntoResponse, AppError> {
    access.linked_view_gate(&pool, id).await?;
    access.write(id).await?;
    let author = access.caller.subject_id;
    let base = body
        .base
        .map(|b| block_service::WriteBase {
            content: b.content,
            title: b.title,
        })
        .unwrap_or_default();
    let (block, superseded) =
        block_service::update_block_properties_on(&pool, id, body.properties, base, author).await?;
    // Strip hidden links first: formulas read what the reader sees.
    let block = access.hide_one(&pool, block).await?;
    let block = compute_service::with_computed_values(&pool, &access.viewer(), block).await?;
    Ok(Json(
        serde_json::json!({ "data": block, "superseded": superseded }),
    ))
}

/// editor/anchor-live-editing-server-side — merge a Yjs update (raw
/// bytes) into the page's live document and store it before answering:
/// an editor that must know its edits are saved (before a restore, or
/// a database marker), or one sending what it typed offline. Replaying
/// an update the server already holds changes nothing.
pub async fn push_live_state(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
    body: axum::body::Bytes,
) -> Result<impl IntoResponse, AppError> {
    let author = access.user_id()?;
    access.linked_view_gate(&pool, id).await?;
    access.write(id).await?;
    crate::services::live_doc_service::LiveDocs::global()
        .push_update(&pool, id, &body, author)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn delete_block(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
) -> Result<impl IntoResponse, AppError> {
    access.linked_view_gate(&pool, id).await?;
    access.write(id).await?;
    block_service::delete_block(&pool, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `?cursor=&limit=` on a list route (see `services::pagination`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageParams {
    pub cursor: Option<String>,
    pub limit: Option<i64>,
}

fn page_params(params: Result<Query<PageParams>, QueryRejection>) -> Result<PageParams, AppError> {
    params
        .map(|Query(p)| p)
        .map_err(|e| AppError::ValidationError(e.body_text()))
}

/// The sidebar tree, roots first, one page at a time: a client that
/// shows the first page while it fetches the rest draws the top of the
/// tree at once. Only readable blocks are listed and counted.
pub async fn list_page_tree(
    State(pool): State<PgPool>,
    access: Access,
    params: Result<Query<PageParams>, QueryRejection>,
) -> Result<impl IntoResponse, AppError> {
    let p = page_params(params)?;
    let page = Pagination::parse(p.cursor.as_deref(), p.limit)?;
    let (pool_ref, access_ref) = (&pool, &access);
    let mut page = pagination::fill_visible(
        &page,
        |after, n| block_service::list_page_tree_after(pool_ref, after, n),
        |rows| access_ref.visible(rows, |b| b.id),
        block_service::tree_key,
    )
    .await?;
    page.items = access.hide(&pool, page.items).await?;
    Ok(ok_page(page))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MovePageBody {
    pub parent_id: Option<Uuid>,
    pub sort_order: f64,
}

#[derive(Deserialize)]
pub struct SearchQuery {
    pub q: Option<String>,
}

pub async fn search_pages(
    State(pool): State<PgPool>,
    access: Access,
    axum::extract::Query(query): axum::extract::Query<SearchQuery>,
) -> Result<impl IntoResponse, AppError> {
    let q = query.q.unwrap_or_default();
    let pages = block_service::search_pages(&pool, &q).await?;
    // Filter first, then cap: hidden matches must not use up the page.
    let mut pages = access.visible(pages, |b| b.id).await;
    pages.truncate(block_service::SEARCH_RESULT_LIMIT);
    Ok(ok(access.hide(&pool, pages).await?))
}

pub async fn list_trashed_pages(
    State(pool): State<PgPool>,
    access: Access,
    params: Result<Query<PageParams>, QueryRejection>,
) -> Result<impl IntoResponse, AppError> {
    let p = page_params(params)?;
    let page = Pagination::parse(p.cursor.as_deref(), p.limit)?;
    let (pool_ref, access_ref) = (&pool, &access);
    let mut page = pagination::fill_visible(
        &page,
        |after, n| block_service::list_trashed_pages(pool_ref, after, n),
        |rows| access_ref.visible(rows, |b| b.id),
        block_service::trash_key,
    )
    .await?;
    page.items = access.hide(&pool, page.items).await?;
    Ok(ok_page(page))
}

pub async fn restore_page(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
) -> Result<impl IntoResponse, AppError> {
    access.linked_view_gate(&pool, id).await?;
    access.write(id).await?;
    let block = block_service::restore_page(&pool, id, &access.graph).await?;
    Ok(ok(access.hide_one(&pool, block).await?))
}

/// Deleting for good is the owner's call, not any editor's.
pub async fn permanent_delete_block(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
) -> Result<impl IntoResponse, AppError> {
    access.linked_view_gate(&pool, id).await?;
    access.own(id).await?;
    let deleted = block_service::permanent_delete_block(&pool, id, &access.graph).await?;
    // access/build-audit-log — ids only: the journal must not keep the
    // content (a title) the deletion was meant to remove.
    audit_service::record(
        &pool,
        AuditEvent::PermanentlyDeleted,
        Actor::caller(&access.caller),
        Some(id),
        serde_json::json!({ "deletedIds": deleted }),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

/// The copy lands next to the source, so it takes write access there.
pub async fn duplicate_page(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
) -> Result<impl IntoResponse, AppError> {
    let created_by = access.user_id()?;
    access.linked_view_gate(&pool, id).await?;
    access.write(id).await?;
    let block = block_service::duplicate_page(&pool, id, created_by, &access.graph).await?;
    Ok(created(access.hide_one(&pool, block).await?))
}

/// Reordering a block under the parent it has takes `Editor`. Another
/// parent changes who inherits which role on it, the owner's included:
/// that takes the owner, who also stays the owner where it lands.
pub async fn move_page(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
    Json(body): Json<MovePageBody>,
) -> Result<impl IntoResponse, AppError> {
    access.linked_view_gate(&pool, id).await?;
    access.write(id).await?;
    let reparented = access.graph.parent_of(id).await != Some(body.parent_id);
    if reparented && access.own(id).await.is_err() {
        return Err(AppError::Forbidden("INSUFFICIENT_ROLE_TO_MOVE".into()));
    }
    if let Some(parent) = body.parent_id {
        access.linked_view_gate(&pool, parent).await?;
        access.write(parent).await?;
    }
    let block =
        block_service::move_page(&pool, id, body.parent_id, body.sort_order, &access.graph).await?;
    // The role may have come from the old parent only (a database entry).
    if reparented && access.own(id).await.is_err() {
        permission_service::set_owner_on_create(
            &pool,
            &access.graph,
            id,
            body.parent_id,
            access.user_id()?,
        )
        .await?;
    }
    Ok(ok(access.hide_one(&pool, block).await?))
}

/// Story 3.2 + 3.3 — body for `POST /api/blocks/{id}/widgets`. The
/// wire shape is camelCase (`type`, `dataSourceId`, `config`);
/// `deny_unknown_fields` hard-rejects any client trying to smuggle
/// `id` / `x` / `y` / etc. (those fields are minted server-side per
/// AC2). `config` is optional — when absent the service falls back to
/// `default_config_for(widget_type)` (Story 3.3 AC2.1).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AddWidgetBody {
    #[serde(rename = "type")]
    pub widget_type: WidgetType,
    #[serde(default)]
    pub data_source_id: Option<Uuid>,
    /// Story 3.3 — optional per-type config bag. Absent → server fills
    /// in the per-type default; explicit `Some(_)` → validated against
    /// the per-type schema.
    #[serde(default)]
    pub config: Option<serde_json::Value>,
    /// Absent → the first free spot.
    #[serde(default)]
    pub spot: Option<widget_service::Spot>,
}

/// Story 3.2 + 3.3 — body for `PATCH /api/blocks/{id}/widgets/{widget_id}`.
/// Both `dataSourceId` and `config` are patchable; re-typing is
/// destroy-and-recreate (AC3.2). `data_source_id` is
/// `Option<serde_json::Value>` so the service layer can distinguish
/// "absent" from "explicit null". `config` is `Option<serde_json::Value>`
/// (absent → unchanged; present → validated).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PatchWidgetBody {
    #[serde(default)]
    pub data_source_id: Option<serde_json::Value>,
    /// Story 3.3 — optional per-type config replacement. Absent →
    /// existing config preserved; present → validated against the
    /// existing widget_type + (effective) data source.
    #[serde(default)]
    pub config: Option<serde_json::Value>,
}

/// Story 3.2 + 3.3 — append a widget to a dashboard's layout. Returns
/// the updated dashboard block (caller diffs `properties.layout` to
/// find the new entry's id).
pub async fn add_widget(
    State(pool): State<PgPool>,
    Path(dashboard_id): Path<Uuid>,
    access: Access,
    Json(body): Json<AddWidgetBody>,
) -> Result<impl IntoResponse, AppError> {
    access.linked_view_gate(&pool, dashboard_id).await?;
    access.write(dashboard_id).await?;
    // A widget displays its source: pointing it at a database the
    // caller cannot read would leak that database on the dashboard.
    if let Some(source) = body.data_source_id {
        access.linked_view_gate(&pool, source).await?;
        access.read(source).await?;
    }
    let block = widget_service::add_widget(
        &pool,
        dashboard_id,
        body.widget_type,
        body.data_source_id,
        body.config,
        body.spot,
    )
    .await?;
    Ok(created(block))
}

/// Story 3.2 + 3.3 — patch one widget's `dataSourceId` and/or `config`.
/// Returns the updated dashboard block.
pub async fn patch_widget(
    State(pool): State<PgPool>,
    Path((dashboard_id, widget_id)): Path<(Uuid, Uuid)>,
    access: Access,
    Json(body): Json<PatchWidgetBody>,
) -> Result<impl IntoResponse, AppError> {
    access.linked_view_gate(&pool, dashboard_id).await?;
    access.write(dashboard_id).await?;
    // Map `serde_json::Value` → `Option<Option<Uuid>>` for dataSourceId.
    let parsed_source: Option<Option<Uuid>> = match body.data_source_id {
        None => None,
        Some(serde_json::Value::Null) => Some(None),
        Some(serde_json::Value::String(s)) => Some(Some(s.parse::<Uuid>().map_err(|_| {
            AppError::ValidationError("dataSourceId must be a UUID string or null".into())
        })?)),
        Some(_) => {
            return Err(AppError::ValidationError(
                "dataSourceId must be a UUID string or null".into(),
            ));
        }
    };

    if let Some(Some(source)) = parsed_source {
        access.linked_view_gate(&pool, source).await?;
        access.read(source).await?;
    }
    let block =
        widget_service::patch_widget(&pool, dashboard_id, widget_id, parsed_source, body.config)
            .await?;
    Ok(ok(block))
}

/// Story 3.2 — remove a widget from a dashboard's layout. Returns 204
/// on success; 400 with `VALIDATION_ERROR_WIDGET_NOT_FOUND` when the
/// widget id is absent (AC3.3 / AC4).
pub async fn remove_widget(
    State(pool): State<PgPool>,
    Path((dashboard_id, widget_id)): Path<(Uuid, Uuid)>,
    access: Access,
) -> Result<impl IntoResponse, AppError> {
    access.linked_view_gate(&pool, dashboard_id).await?;
    access.write(dashboard_id).await?;
    widget_service::remove_widget(&pool, dashboard_id, widget_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Story 3.4 — body for `PATCH /api/blocks/{id}/layout`. Bulk update of
/// per-widget geometry (`x` / `y` / `w` / `h`) for one or more widgets in
/// a single locked transaction. Geometry-only — `dataSourceId` and
/// `config` go through `patch_widget` (Story 3.3 contract preserved).
///
/// `deny_unknown_fields` per-entry rejects any client trying to smuggle
/// `type` / `dataSourceId` / `config` through this side. The boundary is
/// sharp by design.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PatchLayoutBody {
    pub widgets: Vec<PatchLayoutEntry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PatchLayoutEntry {
    pub id: Uuid,
    pub x: u8,
    pub y: u8,
    pub w: u8,
    pub h: u8,
}

/// Story 3.4 — bulk-update geometry for a dashboard's widgets. Returns
/// the full updated dashboard `Block` (caller diffs `properties.layout`
/// to confirm the moves applied).
pub async fn patch_layout(
    State(pool): State<PgPool>,
    Path(dashboard_id): Path<Uuid>,
    access: Access,
    Json(body): Json<PatchLayoutBody>,
) -> Result<impl IntoResponse, AppError> {
    access.linked_view_gate(&pool, dashboard_id).await?;
    access.write(dashboard_id).await?;
    let patches = body
        .widgets
        .into_iter()
        .map(|p| widget_service::PatchedGeometry {
            id: p.id,
            x: p.x,
            y: p.y,
            w: p.w,
            h: p.h,
        })
        .collect();
    let block = widget_service::patch_layout(&pool, dashboard_id, patches).await?;
    Ok(ok(block))
}
