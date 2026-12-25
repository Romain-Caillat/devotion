//! plugins/declare-capabilities — REST surface of plugins
//! (`services::plugin_service`). Everything here is for an administrator
//! in person on a trusted device: no guest link, wall screen or agent,
//! even on a dashboard shared with them.
//!
//! - `GET    /api/plugins`               every plugin, with what was approved
//! - `POST   /api/plugins`               `{ url, token, certificate? }`
//! - `DELETE /api/plugins/{id}`
//! - `GET    /api/plugins/{id}/offer`    `{ manifest, approved }`, asked now
//! - `POST   /api/plugins/{id}/approve`  `{ manifest }`, as it was shown
//! - `GET    /api/plugins/{id}/events`   SSE, one `state` frame per change
//! - `POST   /api/plugins/{id}/action`   `{ action, key?, value }` →
//!   `{ refused }`: null, or why in the plugin's words

use std::convert::Infallible;

use axum::Extension;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::StreamExt;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use super::access::Access;
use super::response::{created, ok};
use crate::error::AppError;
use crate::services::audit_service::Actor;
use crate::services::plugin_service::{self, ActionCall, Approval, NewPlugin, PluginConfig};

pub const BODY_LIMIT: usize = 64 * 1024;

fn body<T>(b: Result<axum::Json<T>, JsonRejection>) -> Result<T, AppError> {
    b.map(|axum::Json(v)| v)
        .map_err(|e| AppError::ValidationError(e.body_text()))
}

async fn admin(pool: &PgPool, access: &Access) -> Result<(), AppError> {
    access
        .admin_in_person(pool, "INSUFFICIENT_ROLE_FOR_PLUGINS")
        .await
}

pub async fn list(
    State(pool): State<PgPool>,
    access: Access,
) -> Result<impl IntoResponse, AppError> {
    admin(&pool, &access).await?;
    Ok(ok(plugin_service::list(&pool).await?))
}

pub async fn add(
    State(pool): State<PgPool>,
    Extension(cfg): Extension<PluginConfig>,
    access: Access,
    b: Result<axum::Json<NewPlugin>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    admin(&pool, &access).await?;
    Ok(created(plugin_service::add(&pool, &cfg, body(b)?).await?))
}

pub async fn remove(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    admin(&pool, &access).await?;
    plugin_service::remove(&pool, Actor::caller(&access.caller), id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn offer(
    State(pool): State<PgPool>,
    Extension(cfg): Extension<PluginConfig>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    admin(&pool, &access).await?;
    Ok(ok(plugin_service::offer(&pool, &cfg, id).await?))
}

pub async fn approve(
    State(pool): State<PgPool>,
    Extension(cfg): Extension<PluginConfig>,
    access: Access,
    Path(id): Path<Uuid>,
    b: Result<axum::Json<Approval>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    admin(&pool, &access).await?;
    let actor = Actor::caller(&access.caller);
    Ok(ok(plugin_service::approve(
        &pool,
        &cfg,
        actor,
        id,
        body(b)?,
    )
    .await?))
}

pub async fn events(
    State(pool): State<PgPool>,
    Extension(cfg): Extension<PluginConfig>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    admin(&pool, &access).await?;
    let states = plugin_service::events(&pool, &cfg, id).await?;
    let frames = states.map(|s| Ok::<_, Infallible>(Event::default().event("state").data(s)));
    Ok(Sse::new(frames).keep_alive(KeepAlive::default()))
}

pub async fn action(
    State(pool): State<PgPool>,
    Extension(cfg): Extension<PluginConfig>,
    access: Access,
    Path(id): Path<Uuid>,
    b: Result<axum::Json<ActionCall>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    admin(&pool, &access).await?;
    let actor = Actor::caller(&access.caller);
    let refused = plugin_service::act(&pool, &cfg, actor, id, body(b)?).await?;
    Ok(ok(json!({ "refused": refused })))
}
