//! Story 4.1 — `CallerIdentity` extraction middleware. Strict since
//! access/enforce-write-authorization: a request without a valid
//! identity is refused unless its route is on the public allowlist.
//!
//! Historical notes (the loose posture it replaced):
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
use crate::services::auth::{self, AuthState, CallerIdentity};
use crate::services::file_url_service;

/// Story 4.3 — convert an optional `Extension<CallerIdentity>` (from
/// Story 4.1's loose middleware) into a required identity. Returns
/// `Err(AppError::Unauthorized("INVALID_ACCESS_TOKEN"))` when the
/// header was absent. Used by every `/api/permissions/*` and (in
/// Story 4.3b) every `/api/blocks/*` handler that requires auth.
pub fn caller_or_unauthorized(
    caller: Option<Extension<CallerIdentity>>,
) -> Result<CallerIdentity, AppError> {
    caller
        .map(|Extension(c)| c)
        .ok_or_else(|| AppError::Unauthorized("INVALID_ACCESS_TOKEN".into()))
}

pub async fn caller_identity_middleware(
    Extension(state): Extension<AuthState>,
    mut req: Request,
    next: Next,
) -> Result<Response, AppError> {
    // 1. Bearer User token wins (Story 4.1). A logged-in user opening a
    //    share link is still themselves, with full tuple access.
    if let Some(token) = extract_access_token(&req)? {
        let identity = auth::caller_identity_for_access_token(&state.pool, &state.hmac_key, &token)
            .await?
            .ok_or_else(|| AppError::Unauthorized("INVALID_ACCESS_TOKEN".into()))?;
        req.extensions_mut().insert(identity);
        return Ok(next.run(req).await);
    }

    // 2. Story 4.4 — guest share-token fallback. The token arrives as a
    //    `?st=<raw>` query param (so a pasted URL works) OR an
    //    `X-Share-Token` header (the SPA's fetch/GraphQL calls prefer a
    //    header so the token doesn't leak into query-string server
    //    logs). Present-but-invalid → hard 401 INVALID_SHARE_TOKEN.
    if let Some(raw) = extract_share_token(&req) {
        if raw.is_empty() {
            return Err(AppError::Unauthorized("INVALID_SHARE_TOKEN".into()));
        }
        let identity = auth::caller_identity_for_share_token(&state.pool, &state.hmac_key, &raw)
            .await?
            .ok_or_else(|| AppError::Unauthorized("INVALID_SHARE_TOKEN".into()))?;
        req.extensions_mut().insert(identity);
        return Ok(next.run(req).await);
    }

    // 3. access/enforce-write-authorization — no identity at all: only
    //    the public allowlist gets through. Everything else is 401.
    if is_public(req.method(), req.uri().path()) {
        return Ok(next.run(req).await);
    }
    // access/sign-file-urls — `<img>` / `<video>` send no header: a file
    // request passes on a valid signature alone (the handler checks it
    // again, for signed-in callers too).
    if req.method() == axum::http::Method::GET
        && file_url_service::is_validly_signed(&state.hmac_key, req.uri().path(), req.uri().query())
    {
        return Ok(next.run(req).await);
    }
    Err(AppError::Unauthorized("INVALID_ACCESS_TOKEN".into()))
}

/// Routes reachable without any identity. Keep this list short and
/// explicit; a new route is private unless it is added here.
/// - auth: signing in / refreshing / signing out is how one gets an
///   identity in the first place;
/// - health probes;
/// - the GraphiQL page in debug builds only.
///
/// Files are not on it: they are served at signed addresses only.
fn is_public(method: &axum::http::Method, path: &str) -> bool {
    use axum::http::Method;
    match (method, path) {
        (&Method::POST, "/api/auth/login" | "/api/auth/refresh" | "/api/auth/logout") => true,
        (&Method::GET, "/api/health" | "/api/ready") => true,
        #[cfg(debug_assertions)]
        (&Method::GET, "/api/graphql") => true,
        (&Method::OPTIONS, _) => true,
        _ => false,
    }
}

/// The user's access token: the `Authorization: Bearer` header, or —
/// for the two WebSocket routes, whose browser API cannot set headers —
/// an `access_token` query parameter on the upgrade request.
fn extract_access_token(req: &Request) -> Result<Option<String>, AppError> {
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
        return Ok(Some(token.to_string()));
    }
    let path = req.uri().path();
    if !(path.starts_with("/api/collab/") || path == "/api/graphql/ws") {
        return Ok(None);
    }
    let Some(query) = req.uri().query() else { return Ok(None) };
    for pair in query.split('&') {
        if let Some(v) = pair.strip_prefix("access_token=") {
            if v.is_empty() {
                return Err(AppError::Unauthorized("INVALID_ACCESS_TOKEN".into()));
            }
            // Access tokens are URL-safe base64: no percent-decoding.
            return Ok(Some(v.to_string()));
        }
    }
    Ok(None)
}

/// Pull the raw share token from the `X-Share-Token` header (preferred)
/// or the `?st=` query parameter. Share tokens are URL-safe base64
/// (`[A-Za-z0-9_-]`), so the query value needs no percent-decoding.
fn extract_share_token(req: &Request) -> Option<String> {
    if let Some(h) = req.headers().get("x-share-token")
        && let Ok(s) = h.to_str()
    {
        return Some(s.to_string());
    }
    let query = req.uri().query()?;
    for pair in query.split('&') {
        if let Some(v) = pair.strip_prefix("st=") {
            return Some(v.to_string());
        }
    }
    None
}
