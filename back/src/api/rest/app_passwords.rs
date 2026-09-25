//! calendar-server/serve-caldav — `/api/app-passwords` REST handlers.
//!
//! Private routes (not on the middleware allowlist) and user-only: a
//! share-link guest cannot mint a standing credential. Each user sees
//! and revokes only their own passwords.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Deserialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::api::rest::access::Access;
use crate::error::AppError;
use crate::services::app_password_service;
use crate::services::auth::AuthState;

use super::response::{created, ok};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateAppPasswordBody {
    pub name: String,
}

pub async fn create(
    State(pool): State<PgPool>,
    Extension(auth_state): Extension<AuthState>,
    access: Access,
    Json(body): Json<CreateAppPasswordBody>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    let minted = app_password_service::create(&pool, &auth_state.hmac_key, user_id, &body.name).await?;
    Ok(created(minted).into_response())
}

pub async fn list(State(pool): State<PgPool>, access: Access) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(app_password_service::list(&pool, user_id).await?).into_response())
}

pub async fn revoke(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    app_password_service::revoke(&pool, user_id, id).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
