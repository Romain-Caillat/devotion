//! access/enforce-write-authorization — the one gate every block route
//! goes through.
//!
//! `Access` is an extractor: a handler that takes it cannot run without
//! a valid identity (401 otherwise) and gets the permission graph to
//! check that identity against. Denials follow the project rule: 404
//! for anything the caller cannot see, 403 only when they can see it
//! but lack the role (see `permission_service::ensure_role`).

use std::sync::Arc;

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::audit::is_admin;
use crate::db::blocks::BlockRow;
use crate::error::AppError;
use crate::services::auth::{CallerIdentity, DeviceLevel, SubjectType};
use crate::services::permission_service::{self, PermissionGraph, PermissionGraphExt, Relation};
use crate::services::visibility_service;

pub struct Access {
    pub caller: CallerIdentity,
    pub graph: Arc<PermissionGraph>,
}

impl<S: Send + Sync> FromRequestParts<S> for Access {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let caller = parts
            .extensions
            .get::<CallerIdentity>()
            .cloned()
            .ok_or_else(|| AppError::Unauthorized("INVALID_ACCESS_TOKEN".into()))?;
        let graph = parts
            .extensions
            .get::<PermissionGraphExt>()
            .cloned()
            .ok_or_else(|| {
                AppError::internal("permission graph missing", "extension not mounted")
            })?;
        Ok(Self { caller, graph })
    }
}

impl Access {
    /// The signed-in user; guests (share links) and devices are refused.
    pub fn user_id(&self) -> Result<Uuid, AppError> {
        match self.caller.subject_type {
            SubjectType::User => Ok(self.caller.subject_id),
            _ => Err(AppError::Unauthorized("INVALID_ACCESS_TOKEN".into())),
        }
    }

    /// An administrator, in person, on a trusted device: no guest link,
    /// wall screen or agent. 403 with `code` rather than 401: their
    /// session is fine, a refresh would not help.
    pub async fn admin_in_person(&self, pool: &PgPool, code: &str) -> Result<(), AppError> {
        let in_person = self.caller.subject_type == SubjectType::User
            && self.caller.device_level == DeviceLevel::Trusted
            && self.caller.agent.is_none();
        if in_person && is_admin(pool, self.caller.subject_id).await? {
            Ok(())
        } else {
            Err(AppError::Forbidden(code.into()))
        }
    }

    /// databases/embed-linked-views — the second half of the read rule
    /// on a linked view: the caller must also read its source. Every
    /// handler taking an arbitrary block id calls this **before** its
    /// role check, so an unreadable linked view is a 404, never a 403.
    /// Any other block passes (one primary-key lookup).
    pub async fn linked_view_gate(&self, pool: &PgPool, block_id: Uuid) -> Result<(), AppError> {
        crate::services::linked_view_service::ensure_readable_id(
            pool,
            &self.graph,
            &self.caller,
            block_id,
        )
        .await
    }

    pub async fn read(&self, block_id: Uuid) -> Result<(), AppError> {
        permission_service::ensure_role(&self.graph, &self.caller, block_id, Relation::Viewer).await
    }

    pub async fn write(&self, block_id: Uuid) -> Result<(), AppError> {
        permission_service::ensure_role(&self.graph, &self.caller, block_id, Relation::Editor).await
    }

    pub async fn own(&self, block_id: Uuid) -> Result<(), AppError> {
        permission_service::ensure_role(&self.graph, &self.caller, block_id, Relation::Owner).await
    }

    /// The caller as a reader of computed columns: rollups count only
    /// the linked entries this caller may read.
    pub fn viewer(&self) -> crate::services::compute_service::Viewer {
        crate::services::compute_service::Viewer::new(self.graph.clone(), self.caller.clone())
    }

    /// Keep only the items the caller may read. Lists never 404: what
    /// the caller cannot see is simply absent.
    pub async fn visible<T>(&self, items: Vec<T>, id_of: impl Fn(&T) -> Uuid) -> Vec<T> {
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            if self.read(id_of(&item)).await.is_ok() {
                out.push(item);
            }
        }
        out
    }

    /// access/hide-inaccessible-objects — strip from blocks the caller
    /// may read every pointer to one they may not (a database entry's
    /// Relation cell). Every response that carries entries goes
    /// through this or `hide_one`.
    pub async fn hide(
        &self,
        pool: &PgPool,
        rows: Vec<BlockRow>,
    ) -> Result<Vec<BlockRow>, AppError> {
        visibility_service::hide_unreadable_relations(pool, &self.graph, &self.caller, rows).await
    }

    pub async fn hide_one(&self, pool: &PgPool, row: BlockRow) -> Result<BlockRow, AppError> {
        visibility_service::hide_unreadable_relations_one(pool, &self.graph, &self.caller, row)
            .await
    }
}
