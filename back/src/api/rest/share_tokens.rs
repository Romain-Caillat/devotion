//! Story 4.4 — `/api/share-tokens/*` REST handlers.
//!
//! Every handler takes the `Access` extractor and requires a signed-in
//! user (`Access::user_id`): a share-link guest or a device is refused
//! with `401 INVALID_ACCESS_TOKEN`, like a missing token. Only a user
//! with `>= Admin` on the target can mint / list / revoke links; that
//! rule lives in `share_token_service`.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;
use crate::services::auth::AuthState;
use crate::services::share_token_service::{self, ShareLinkRow};

use super::access::Access;
use super::response::{created, ok};

/// Origin used to build the shareable URL. Mounted as an axum
/// `Extension` in `main.rs` from `Config::resolve_frontend_origin`.
#[derive(Clone)]
pub struct FrontendOrigin(pub String);

// =====================================================================
// POST /api/share-tokens
// =====================================================================

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CreateShareTokenBody {
    pub object_id: Uuid,
    #[serde(default)]
    pub scoped_blocks: Vec<Uuid>,
    pub expires_in_seconds: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CreateShareTokenOutput {
    id: Uuid,
    url: String,
    expires_at: DateTime<Utc>,
}

pub async fn create(
    State(pool): State<PgPool>,
    Extension(auth_state): Extension<AuthState>,
    Extension(origin): Extension<FrontendOrigin>,
    access: Access,
    Json(body): Json<CreateShareTokenBody>,
) -> Result<Response, AppError> {
    let caller_id = access.user_id()?;
    crate::services::linked_view_service::refuse_as_share_target(&pool, body.object_id).await?;
    for scoped in &body.scoped_blocks {
        crate::services::linked_view_service::refuse_as_share_target(&pool, *scoped).await?;
    }

    let minted = share_token_service::mint(
        &pool,
        &auth_state.hmac_key,
        &access.graph,
        caller_id,
        body.object_id,
        body.scoped_blocks,
        body.expires_in_seconds,
    )
    .await?;

    let url = format!(
        "{}/share/{}",
        origin.0.trim_end_matches('/'),
        minted.raw_token
    );
    Ok(created(CreateShareTokenOutput {
        id: minted.id,
        url,
        expires_at: minted.expires_at,
    })
    .into_response())
}

// =====================================================================
// GET /api/share-tokens/by-object/{object_id}
// =====================================================================

pub async fn list_by_object(
    State(pool): State<PgPool>,
    access: Access,
    Path(object_id): Path<Uuid>,
) -> Result<Response, AppError> {
    let caller_id = access.user_id()?;
    crate::services::linked_view_service::refuse_as_share_target(&pool, object_id).await?;
    let rows: Vec<ShareLinkRow> =
        share_token_service::list_by_object(&pool, &access.graph, caller_id, object_id).await?;
    Ok(ok(rows).into_response())
}

// =====================================================================
// DELETE /api/share-tokens/{token_id}
// =====================================================================

pub async fn revoke(
    State(pool): State<PgPool>,
    access: Access,
    Path(token_id): Path<Uuid>,
) -> Result<Response, AppError> {
    let caller_id = access.user_id()?;
    share_token_service::revoke(&pool, &access.graph, caller_id, token_id).await?;
    Ok((StatusCode::NO_CONTENT, ()).into_response())
}
