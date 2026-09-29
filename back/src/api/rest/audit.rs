//! access/build-audit-log — `GET /api/audit`: the security journal,
//! newest first, filtered and paged. Administrators only; anyone else
//! gets 404 (the journal does not exist for them). There is no write,
//! edit or delete route on purpose.

use std::collections::HashMap;

use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::response::IntoResponse;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use sqlx::PgPool;
use uuid::Uuid;

use super::access::Access;
use super::response::ok_page;
use crate::error::AppError;
use crate::services::audit_service::{self, ListQuery};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuditParams {
    pub category: Option<String>,
    pub event: Option<String>,
    pub actor: Option<Uuid>,
    pub object: Option<Uuid>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub cursor: Option<String>,
    pub limit: Option<i64>,
}

pub async fn list(
    State(pool): State<PgPool>,
    access: Access,
    params: Result<Query<AuditParams>, QueryRejection>,
) -> Result<impl IntoResponse, AppError> {
    let user_id = access.user_id()?;
    // Deny before validating: a non-admin must get the same 404 whatever
    // the query string holds.
    audit_service::ensure_admin(&pool, user_id).await?;
    let Query(p) = params.map_err(|e| AppError::ValidationError(e.body_text()))?;
    let mut page = audit_service::list(
        &pool,
        &ListQuery {
            category: p.category,
            event: p.event,
            actor_id: p.actor,
            object_id: p.object,
            from: p.from,
            to: p.to,
            cursor: p.cursor,
            limit: p.limit,
        },
    )
    .await?;

    // Name the objects this administrator may read; the others stay a
    // bare id. Being an administrator of the journal grants nothing on
    // the content itself.
    let mut ids: Vec<Uuid> = page.items.iter().filter_map(|e| e.object_id).collect();
    ids.sort();
    ids.dedup();
    let readable = access.visible(ids, |id| *id).await;
    let titles: HashMap<Uuid, String> =
        crate::db::blocks::list_block_properties_by_ids(&pool, &readable)
            .await?
            .into_iter()
            .map(|(id, _, props)| {
                // Empty for an untitled page: the interface says "Untitled"
                // in the reader's language.
                let title = props
                    .get("title")
                    .and_then(|t| t.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                (id, title)
            })
            .collect();
    for e in &mut page.items {
        if let Some(id) = e.object_id {
            e.object_title = titles.get(&id).cloned();
        }
    }
    Ok(ok_page(page))
}
