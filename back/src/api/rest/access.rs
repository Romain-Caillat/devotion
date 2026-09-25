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
use uuid::Uuid;

use crate::error::AppError;
use crate::services::auth::{CallerIdentity, SubjectType};
use crate::services::permission_service::{self, PermissionGraph, PermissionGraphExt, Relation};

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
            .ok_or_else(|| AppError::internal("permission graph missing", "extension not mounted"))?;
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
}
