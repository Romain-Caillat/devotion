//! editor/run-action-buttons — `POST /api/blocks/{hostId}/actions/run`.
//!
//! The host is the block holding the button. The whole request is a 404
//! for a clicker who cannot read it; past that, each step checks its
//! own rights and a refused step is reported, not thrown.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::response::IntoResponse;
use chrono::{DateTime, NaiveDate};
use devotion_shared::models::action::ActionProgram;
use serde::Deserialize;
use sqlx::PgPool;
use uuid::Uuid;

use super::access::Access;
use super::response::ok;
use crate::error::AppError;
use crate::services::action_service::{self, RunClock, RunScope};

const MAX_LABEL_CHARS: usize = 200;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClockBody {
    /// `YYYY-MM-DD`, the clicker's day.
    pub today: Option<String>,
    /// RFC 3339 with the clicker's offset.
    pub now: Option<String>,
    pub today_text: Option<String>,
    pub now_text: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunBody {
    #[serde(default)]
    pub label: String,
    pub actions: ActionProgram,
    #[serde(default)]
    pub clock: ClockBody,
}

fn clock_of(body: ClockBody) -> Result<RunClock, AppError> {
    let today = body
        .today
        .map(|d| NaiveDate::parse_from_str(&d, "%Y-%m-%d"))
        .transpose()
        .map_err(|_| AppError::ValidationError("clock.today must be YYYY-MM-DD".into()))?;
    let now = body
        .now
        .map(|n| DateTime::parse_from_rfc3339(&n))
        .transpose()
        .map_err(|_| AppError::ValidationError("clock.now must be an RFC 3339 time".into()))?;
    Ok(RunClock {
        today,
        now,
        today_text: body.today_text,
        now_text: body.now_text,
    })
}

pub async fn run(
    State(pool): State<PgPool>,
    Path(host_id): Path<Uuid>,
    access: Access,
    body: Result<Json<RunBody>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    // A share link or a wall device never runs actions.
    access.user_id()?;
    access.linked_view_gate(&pool, host_id).await?;
    access.read(host_id).await?;
    let Json(body) = body.map_err(|r| AppError::ValidationError(r.body_text()))?;
    body.actions.validate().map_err(AppError::ValidationError)?;
    let label: String = body.label.trim().chars().take(MAX_LABEL_CHARS).collect();
    let clock = clock_of(body.clock)?;
    let report = action_service::run(
        &pool,
        RunScope {
            graph: &access.graph,
            caller: &access.caller,
            host_id,
            label: &label,
        },
        &body.actions,
        clock,
    )
    .await?;
    Ok(ok(report))
}
