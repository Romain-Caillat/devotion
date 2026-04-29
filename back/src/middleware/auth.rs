//! Story 4.1 — `CallerIdentity` extraction middleware (loose by default).
//!
//! - **No `Authorization` header**: the request proceeds WITHOUT a
//!   `CallerIdentity` extension. This is the LOOSE posture that lets
//!   Stories 1.x-3.x's existing tests keep passing.
//! - **`Authorization: Bearer <token>` present + valid**: inject the
//!   `CallerIdentity` extension so handlers can opt into requiring auth
//!   via `Extension(caller): Extension<CallerIdentity>` (strict — 500
//!   if absent) or `Option<Extension<CallerIdentity>>` (loose).
//! - **`Authorization` present but token invalid / expired / revoked**:
//!   return 401 immediately — a token that's PRESENT but bad is a
//!   positive client error, not "I forgot to log in".
//!
//! Stories 4.2-4.6 incrementally add `Extension(caller)` to specific
//! handlers (per-endpoint strict-auth gate).

use axum::Extension;
use axum::extract::Request;
use axum::http::header;
use axum::middleware::Next;
use axum::response::Response;

use crate::error::AppError;
use crate::services::auth::{self, AuthState};

pub async fn caller_identity_middleware(
    Extension(state): Extension<AuthState>,
    mut req: Request,
    next: Next,
) -> Result<Response, AppError> {
    if let Some(auth_header) = req.headers().get(header::AUTHORIZATION) {
        let auth_str = auth_header
            .to_str()
            .map_err(|_| AppError::Unauthorized("INVALID_ACCESS_TOKEN".into()))?;
        let token = auth_str
            .strip_prefix("Bearer ")
            .ok_or_else(|| AppError::Unauthorized("INVALID_ACCESS_TOKEN".into()))?;
        if token.is_empty() {
            return Err(AppError::Unauthorized("INVALID_ACCESS_TOKEN".into()));
        }
        let identity = auth::caller_identity_for_access_token(&state.pool, &state.hmac_key, token)
            .await?
            .ok_or_else(|| AppError::Unauthorized("INVALID_ACCESS_TOKEN".into()))?;
        req.extensions_mut().insert(identity);
    }
    Ok(next.run(req).await)
}
