use axum::Extension;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use sqlx::PgPool;

use crate::api::rest::access::Access;
use crate::api::rest::response::ok;
use crate::db::audit::is_admin;
use crate::error::AppError;
use crate::services::auth::{DeviceLevel, SubjectType};
use crate::services::live_service::{self, LiveConfig};

/// `GET /api/live` — the collector's latest answer. It names who is
/// connected and what they do, so only an administrator, in person, on a
/// trusted device reads it: no guest link, wall screen or agent, even on
/// a dashboard shared with them. 403 rather than 401: their session is
/// fine, a refresh would not help.
pub async fn read(
    State(pool): State<PgPool>,
    Extension(cfg): Extension<LiveConfig>,
    access: Access,
) -> Result<Response, AppError> {
    let caller = &access.caller;
    let in_person = caller.subject_type == SubjectType::User
        && caller.device_level == DeviceLevel::Trusted
        && caller.agent.is_none();
    if !in_person || !is_admin(&pool, caller.subject_id).await? {
        return Err(AppError::Forbidden("INSUFFICIENT_ROLE_FOR_LIVE".into()));
    }
    Ok(ok(live_service::read(&cfg).await?).into_response())
}
