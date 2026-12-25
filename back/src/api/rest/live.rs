use axum::Extension;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use sqlx::PgPool;

use crate::api::rest::access::Access;
use crate::api::rest::response::ok;
use crate::error::AppError;
use crate::services::live_service::{self, LiveConfig};

/// `GET /api/live` — the collector's latest answer. It names who is
/// connected and what they do, so only an administrator in person reads
/// it (`Access::admin_in_person`), even on a dashboard shared with others.
pub async fn read(
    State(pool): State<PgPool>,
    Extension(cfg): Extension<LiveConfig>,
    access: Access,
) -> Result<Response, AppError> {
    access
        .admin_in_person(&pool, "INSUFFICIENT_ROLE_FOR_LIVE")
        .await?;
    Ok(ok(live_service::read(&cfg).await?).into_response())
}
