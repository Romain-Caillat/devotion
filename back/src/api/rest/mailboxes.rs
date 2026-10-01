//! capture/sync-mailboxes — `/api/mailboxes` and `/api/mails`.
//!
//! Private routes (not on the middleware allowlist), hidden from
//! restricted devices (`device_route` → 404), user-only (a share link or
//! a device gets 401 before any lookup), and owner-only: another
//! person's mailbox or mail answers 404 like an unknown one. The
//! password travels in a request body only, never in an address (request
//! URIs reach the trace log), and no response carries it; the mailbox
//! address is never in a query string either.

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::api::rest::access::Access;
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::mail::{self, ConnectInput, MailConfig, MailQuery};

use super::response::{created, ok};

/// The rejection text may quote the body (the password): keep it out.
fn bad_body() -> AppError {
    AppError::ValidationError(
        "Expected a JSON body with an address, a server and a password".into(),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectBody {
    pub address: String,
    #[serde(default)]
    pub username: Option<String>,
    pub password: String,
    pub host: String,
    pub port: i64,
}

// Not derived: the password stays out of every log.
impl std::fmt::Debug for ConnectBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectBody")
            .field("host", &self.host)
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

impl From<ConnectBody> for ConnectInput {
    fn from(b: ConnectBody) -> Self {
        ConnectInput {
            address: b.address,
            username: b.username,
            password: b.password,
            host: b.host,
            port: b.port,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuessBody {
    pub address: String,
}

/// `POST /api/mailboxes/guess`
pub async fn guess(
    access: Access,
    body: Result<Json<GuessBody>, JsonRejection>,
) -> Result<Response, AppError> {
    access.user_id()?;
    let Json(body) = body.map_err(|_| AppError::ValidationError("Expected an address".into()))?;
    Ok(ok(mail::guess(&body.address).await?).into_response())
}

/// `POST /api/mailboxes/test` — tries the connection, stores nothing.
pub async fn test(
    Extension(cfg): Extension<MailConfig>,
    access: Access,
    body: Result<Json<ConnectBody>, JsonRejection>,
) -> Result<Response, AppError> {
    access.user_id()?;
    let Json(body) = body.map_err(|_| bad_body())?;
    Ok(ok(mail::test(&cfg, body.into()).await).into_response())
}

/// `POST /api/mailboxes`
pub async fn create(
    State(pool): State<PgPool>,
    Extension(cfg): Extension<MailConfig>,
    access: Access,
    body: Result<Json<ConnectBody>, JsonRejection>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    let Json(body) = body.map_err(|_| bad_body())?;
    let mailbox = mail::create(&pool, &cfg, user_id, body.into()).await?;
    // Who and which mailbox (by id): never its address — another member's
    // address must not surface in the owner-read journal — nor the
    // password.
    audit_service::record(
        &pool,
        AuditEvent::MailboxAdded,
        Actor::caller(&access.caller),
        Some(mailbox.id),
        json!({}),
    )
    .await;
    Ok(created(mailbox).into_response())
}

/// `GET /api/mailboxes`
pub async fn list(State(pool): State<PgPool>, access: Access) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(mail::list(&pool, user_id).await?).into_response())
}

/// `DELETE /api/mailboxes/{id}` — the mailbox and its copied mails; the
/// real mailbox is not touched.
pub async fn delete(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    mail::delete(&pool, user_id, id).await?;
    // The mailbox id only, never its address (see `create`).
    audit_service::record(
        &pool,
        AuditEvent::MailboxRemoved,
        Actor::caller(&access.caller),
        Some(id),
        json!({}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `POST /api/mailboxes/{id}/sync`
pub async fn sync(
    State(pool): State<PgPool>,
    Extension(cfg): Extension<MailConfig>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(mail::sync_now(&pool, &cfg, user_id, id).await?).into_response())
}

/// Read as text: an empty value (`?mailbox_id=&limit=`) means "not
/// given", as the contract writes it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MailsParams {
    pub mailbox_id: Option<String>,
    pub folder: Option<String>,
    pub before: Option<String>,
    pub limit: Option<String>,
}

fn given(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// `GET /api/mails?mailbox_id=&folder=&before=&limit=`
pub async fn list_mails(
    State(pool): State<PgPool>,
    access: Access,
    params: Result<Query<MailsParams>, QueryRejection>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    let Query(p) = params.map_err(|e| AppError::ValidationError(e.body_text()))?;
    let mailbox_id = given(p.mailbox_id)
        .map(|s| s.parse::<Uuid>())
        .transpose()
        .map_err(|_| AppError::ValidationError("mailbox_id must be a UUID".into()))?;
    let limit = given(p.limit)
        .map(|s| s.parse::<i64>())
        .transpose()
        .map_err(|_| AppError::ValidationError("limit must be a number".into()))?;
    let page = mail::list_mails(
        &pool,
        user_id,
        MailQuery {
            mailbox_id,
            folder: given(p.folder),
            before: given(p.before),
            limit,
        },
    )
    .await?;
    Ok(ok(page).into_response())
}

/// `GET /api/mails/{id}`
pub async fn get_mail(
    State(pool): State<PgPool>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    Ok(ok(mail::get_mail(&pool, user_id, id).await?).into_response())
}
