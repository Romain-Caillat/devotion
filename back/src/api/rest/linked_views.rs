//! databases/embed-linked-views — insert, configure and copy a linked
//! view. Reads go through GraphQL (`linkedView`), entries through the
//! source's `collectionEntries`.
//!
//! Gate order on every route: the read rule first (the page AND the
//! source, 404 otherwise), the role second (403 only for a caller who
//! can see the view).

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::response::IntoResponse;
use devotion_shared::models::view::{Filter, Sort, ViewConfig, ViewType};
use serde::Deserialize;
use sqlx::PgPool;
use uuid::Uuid;

use super::access::Access;
use super::response::{created, ok};
use crate::error::AppError;
use crate::services::{linked_view_service, view_service};

fn bad_body(rejection: JsonRejection) -> AppError {
    AppError::ValidationError(rejection.body_text())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateLinkedViewBody {
    pub source_collection_id: Uuid,
}

/// `POST /api/blocks/{pageId}/linked-views` — insert a linked view of a
/// database into a page. Write on the page, read on the source.
pub async fn create(
    State(pool): State<PgPool>,
    Path(page_id): Path<Uuid>,
    access: Access,
    body: Result<Json<CreateLinkedViewBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    access.linked_view_gate(&pool, page_id).await?;
    access.write(page_id).await?;
    let Json(body) = body.map_err(bad_body)?;
    access
        .linked_view_gate(&pool, body.source_collection_id)
        .await?;
    access.read(body.source_collection_id).await?;
    let view =
        linked_view_service::create(&pool, &access.graph, page_id, body.source_collection_id)
            .await?;
    Ok(created(view))
}

/// The settings of a linked view. `sourceCollectionId` is not a field:
/// the source never changes, and an unknown field is a 400.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LinkedViewConfigBody {
    #[serde(default)]
    pub view_type: ViewType,
    #[serde(default)]
    pub filters: Vec<Filter>,
    #[serde(default)]
    pub sorts: Vec<Sort>,
    #[serde(default)]
    pub group_by: Option<String>,
    #[serde(default)]
    pub hidden_properties: Vec<String>,
    /// Hidden Kanban columns (Select option ids).
    #[serde(default)]
    pub hidden_options: Vec<Uuid>,
}

/// `PATCH /api/blocks/{id}/linked-view-config` — replace a linked
/// view's settings. They are the page's layout: write on the page.
pub async fn update_config(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
    body: Result<Json<LinkedViewConfigBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    access.linked_view_gate(&pool, id).await?;
    access.read(id).await?;
    access.write(id).await?;
    let Json(body) = body.map_err(bad_body)?;
    let config = ViewConfig {
        view_type: body.view_type,
        filters: body.filters,
        sorts: body.sorts,
        group_by: body.group_by,
    };
    let hidden = view_service::Hidden {
        properties: body.hidden_properties,
        options: body.hidden_options,
    };
    let view = linked_view_service::update_config(&pool, id, config, hidden).await?;
    Ok(ok(view))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CopyLinkedViewBody {
    pub parent_id: Uuid,
}

/// `POST /api/blocks/{id}/linked-view-copy` — an independent copy under
/// another page (a pasted view). Read on the view, write on the target.
pub async fn copy(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    access: Access,
    body: Result<Json<CopyLinkedViewBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    access.linked_view_gate(&pool, id).await?;
    access.read(id).await?;
    let Json(body) = body.map_err(bad_body)?;
    access.linked_view_gate(&pool, body.parent_id).await?;
    access.write(body.parent_id).await?;
    let view = linked_view_service::copy(&pool, &access.graph, id, body.parent_id).await?;
    Ok(created(view))
}
