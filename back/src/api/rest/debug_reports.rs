//! platform/report-ui-feedback — `POST /api/debug-reports` (any
//! signed-in member sends one) and `GET /api/debug-reports`
//! (administrators only; anyone else gets 404, the list does not exist
//! for them). Restricted devices and guests never reach either.

use axum::Extension;
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Query, State};
use axum::response::IntoResponse;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use sqlx::PgPool;

use super::access::Access;
use super::response::{created, ok};
use crate::error::AppError;
use crate::services::audit_service;
use crate::services::debug_report_service::{self, DebugReportsConfig, NewReport};

/// Route body cap: ten elements of a few kB each, plus the context.
pub const BODY_LIMIT: usize = 128 * 1024;

pub async fn create(
    State(pool): State<PgPool>,
    Extension(cfg): Extension<DebugReportsConfig>,
    access: Access,
    body: Result<axum::Json<NewReport>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let user_id = access.user_id()?;
    let axum::Json(report) = body.map_err(|e| AppError::ValidationError(e.body_text()))?;
    let report = debug_report_service::create(&pool, &cfg, user_id, report).await?;
    Ok(created(report))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListParams {
    pub since: Option<DateTime<Utc>>,
    pub limit: Option<i64>,
}

pub async fn list(
    State(pool): State<PgPool>,
    access: Access,
    params: Result<Query<ListParams>, QueryRejection>,
) -> Result<impl IntoResponse, AppError> {
    let user_id = access.user_id()?;
    // Deny before validating: a non-admin gets the same 404 whatever
    // the query string holds.
    audit_service::ensure_admin(&pool, user_id).await?;
    let Query(p) = params.map_err(|e| AppError::ValidationError(e.body_text()))?;
    Ok(ok(
        debug_report_service::list(&pool, p.since, p.limit).await?
    ))
}
