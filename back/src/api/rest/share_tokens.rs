//! Story 4.4 — `/api/share-tokens/*` REST handlers.
//!
//! Strict-auth AND user-only: a missing `Authorization` header (or a
//! guest share token) results in `401 INVALID_ACCESS_TOKEN`. A guest
//! cannot mint / list / revoke links — only a logged-in user with
//! `>= Admin` on the target can. The permission graph extension is
//! required (a missing graph is a wiring bug → `500 INTERNAL_ERROR`).

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;
use crate::services::auth::{AuthState, CallerIdentity, SubjectType};
use crate::services::permission_service::PermissionGraphExt;
use crate::services::share_token_service::{self, ShareLinkRow};

use super::response::{created, ok};

/// Origin used to build the shareable URL. Mounted as an axum
/// `Extension` in `main.rs` from `Config::resolve_frontend_origin`.
#[derive(Clone)]
pub struct FrontendOrigin(pub String);

/// Strict-auth + user-only. A guest share-token identity is rejected
/// (only a logged-in user mints/manages links).
fn require_user(caller: Option<Extension<CallerIdentity>>) -> Result<CallerIdentity, AppError> {
    let caller = caller
        .map(|Extension(c)| c)
        .ok_or_else(|| AppError::Unauthorized("INVALID_ACCESS_TOKEN".into()))?;
    if caller.subject_type != SubjectType::User {
        return Err(AppError::Unauthorized("INVALID_ACCESS_TOKEN".into()));
    }
    Ok(caller)
}

fn require_graph(
    graph: Option<Extension<PermissionGraphExt>>,
) -> Result<PermissionGraphExt, AppError> {
    graph
        .map(|Extension(g)| g)
        .ok_or_else(|| AppError::InternalError("permission graph not mounted".into()))
}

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
    graph: Option<Extension<PermissionGraphExt>>,
    caller: Option<Extension<CallerIdentity>>,
    Json(body): Json<CreateShareTokenBody>,
) -> Result<Response, AppError> {
    let caller = require_user(caller)?;
    let graph = require_graph(graph)?;

    let minted = share_token_service::mint(
        &pool,
        &auth_state.hmac_key,
        graph.as_ref(),
        caller.subject_id,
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
    graph: Option<Extension<PermissionGraphExt>>,
    caller: Option<Extension<CallerIdentity>>,
    Path(object_id): Path<Uuid>,
) -> Result<Response, AppError> {
    let caller = require_user(caller)?;
    let graph = require_graph(graph)?;
    let rows: Vec<ShareLinkRow> =
        share_token_service::list_by_object(&pool, graph.as_ref(), caller.subject_id, object_id)
            .await?;
    Ok(ok(rows).into_response())
}

// =====================================================================
// DELETE /api/share-tokens/{token_id}
// =====================================================================

pub async fn revoke(
    State(pool): State<PgPool>,
    graph: Option<Extension<PermissionGraphExt>>,
    caller: Option<Extension<CallerIdentity>>,
    Path(token_id): Path<Uuid>,
) -> Result<Response, AppError> {
    let caller = require_user(caller)?;
    let graph = require_graph(graph)?;
    share_token_service::revoke(&pool, graph.as_ref(), caller.subject_id, token_id).await?;
    Ok((StatusCode::NO_CONTENT, ()).into_response())
}
