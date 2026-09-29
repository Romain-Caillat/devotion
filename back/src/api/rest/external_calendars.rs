//! calendar-server/ingest-external-calendars — `/api/external-calendars`.
//!
//! Private routes (not on the middleware allowlist), user-only (a share
//! link or a restricted device gets 401 / 404 before any lookup), and
//! owner-only: another user's subscription answers 404 like an unknown
//! one. The subscription address travels in a request body only, never
//! in a query string (request URIs reach the trace log), and no
//! response carries it.

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::api::rest::access::Access;
use crate::error::AppError;
use crate::services::external_calendar_service::{self, ExternalCalendarConfig};

use super::response::{created, ok};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateBody {
    pub name: String,
    pub url: String,
}

// Not `Debug`: the address is a secret.
impl std::fmt::Debug for CreateBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CreateBody")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

pub async fn create(
    State(pool): State<PgPool>,
    Extension(cfg): Extension<ExternalCalendarConfig>,
    access: Access,
    body: Result<Json<CreateBody>, JsonRejection>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    // The rejection text may quote the body: keep it generic.
    let Json(body) = body.map_err(|_| {
        AppError::ValidationError("Expected a JSON body with a name and an address".into())
    })?;
    let calendar =
        external_calendar_service::create(&pool, &cfg, user_id, &body.name, &body.url).await?;
    Ok(created(calendar).into_response())
}

pub async fn list(State(pool): State<PgPool>, access: Access) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(external_calendar_service::list(&pool, user_id).await?).into_response())
}

pub async fn delete(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    external_calendar_service::delete(&pool, user_id, id).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

pub async fn refresh(
    State(pool): State<PgPool>,
    Extension(cfg): Extension<ExternalCalendarConfig>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(external_calendar_service::refresh(&pool, &cfg, user_id, id).await?).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventsParams {
    pub from: String,
    pub to: String,
}

fn parse_instant(v: &str, field: &str) -> Result<DateTime<Utc>, AppError> {
    DateTime::parse_from_rfc3339(v)
        .map(|d| d.with_timezone(&Utc))
        .map_err(|_| AppError::ValidationError(format!("Invalid '{field}' date")))
}

/// `GET /api/external-calendars/events?from=…&to=…` — the caller's
/// external occurrences overlapping the range (RFC 3339 instants).
pub async fn events(
    State(pool): State<PgPool>,
    access: Access,
    params: Result<Query<EventsParams>, QueryRejection>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    let Query(p) = params.map_err(|e| AppError::ValidationError(e.body_text()))?;
    let (from, to) = (parse_instant(&p.from, "from")?, parse_instant(&p.to, "to")?);
    Ok(ok(external_calendar_service::events(&pool, user_id, from, to).await?).into_response())
}
