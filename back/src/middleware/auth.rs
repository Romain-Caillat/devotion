//! Story 4.1 — `CallerIdentity` extraction middleware. Strict since
//! access/enforce-write-authorization: a request without a valid
//! identity is refused unless its route is on the public allowlist.
//!
//! - **Valid identity** (Bearer token, share token, device cookie):
//!   inject the `CallerIdentity` extension. Handlers read it through
//!   the `api::rest::access::Access` extractor, never as an optional.
//! - **Token present but invalid / expired / revoked**: 401 at once —
//!   a token that is PRESENT but bad is a positive client error, not
//!   "I forgot to log in".
//! - **No identity**: only the `is_public` allowlist gets through.

use axum::Extension;
use axum::extract::Request;
use axum::http::header;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::error::AppError;
use crate::services::agent_token_service;
use crate::services::auth::{self, AuthState, CallerIdentity};
use crate::services::device_service;
use crate::services::file_url_service;
use crate::services::permission_service::PermissionGraphExt;

pub async fn caller_identity_middleware(
    Extension(state): Extension<AuthState>,
    mut req: Request,
    next: Next,
) -> Result<Response, AppError> {
    // 0. calendar-server/serve-caldav — the DAV routes carry HTTP Basic
    //    (email + app password), not a Bearer token, and check it
    //    themselves (`api::dav`). Reading their `Authorization` header
    //    here would 401 every calendar app, so they go straight through.
    if is_self_authenticated(req.uri().path()) {
        return Ok(next.run(req).await);
    }

    // 0b. intelligence/open-to-external-agents — `/api/mcp` takes an agent
    //     token and nothing else; an agent token opens nothing else. The
    //     token spaces never cross, so a leaked session cannot drive an
    //     agent, and a leaked agent token cannot reach REST (nor mint its
    //     successor).
    let agent_token = match req.headers().get(header::AUTHORIZATION) {
        Some(h) => h
            .to_str()
            .ok()
            .and_then(|v| v.strip_prefix("Bearer "))
            .filter(|t| t.starts_with(agent_token_service::PREFIX))
            .map(str::to_string),
        None => None,
    };
    if req.uri().path() == MCP_PATH {
        let raw = agent_token.unwrap_or_default();
        let Some((identity, agent)) =
            agent_token_service::identity_for_token(&state.pool, &state.hmac_key, &raw).await?
        else {
            // intelligence/connect-claude-everywhere — the 401 tells an
            // MCP client where to start OAuth (RFC 9728): a connector
            // that never had a token, or whose access token expired,
            // finds the authorization server from here.
            let mut res = AppError::Unauthorized("INVALID_AGENT_TOKEN".into()).into_response();
            let challenge = format!(
                "Bearer resource_metadata=\"{}\"",
                crate::api::rest::oauth::resource_metadata_url(req.headers())
            );
            if let Ok(value) = header::HeaderValue::from_str(&challenge) {
                res.headers_mut().insert(header::WWW_AUTHENTICATE, value);
            }
            return Ok(res);
        };
        req.extensions_mut().insert(identity);
        req.extensions_mut().insert(agent);
        return Ok(next.run(req).await);
    }
    if agent_token.is_some() {
        return Err(AppError::Unauthorized("INVALID_ACCESS_TOKEN".into()));
    }

    // 1. Bearer User token wins (Story 4.1). A logged-in user opening a
    //    share link is still themselves, with full tuple access.
    if let Some(token) = extract_access_token(&req)? {
        let identity = auth::caller_identity_for_access_token(&state.pool, &state.hmac_key, &token)
            .await?
            .ok_or_else(|| AppError::Unauthorized("INVALID_ACCESS_TOKEN".into()))?;
        req.extensions_mut().insert(identity);
        // For connections that outlive the request (live editing).
        req.extensions_mut()
            .insert(auth::AccessSession::of(&state.hmac_key, &token));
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

    let public = is_public(req.method(), req.uri().path());

    // 3. access/register-devices — a restricted device (wall display).
    //    Its permanent token lives in an HttpOnly cookie and only counts
    //    when the request says it speaks for the device (`X-Device: 1`,
    //    or `?device=1` on the WebSocket upgrade): the same browser can
    //    still be used signed in, or signed out, without the kiosk
    //    cookie getting in the way. Public routes skip it, so a revoked
    //    kiosk can still reach sign-in and forget its cookie.
    if !public && device_mode(&req) {
        let raw = device_cookie(&req).unwrap_or_default();
        let graph = req
            .extensions()
            .get::<PermissionGraphExt>()
            .cloned()
            .ok_or_else(|| {
                AppError::internal("permission graph missing", "extension not mounted")
            })?;
        let identity =
            device_service::identity_for_device_token(&state.pool, &state.hmac_key, &graph, &raw)
                .await?
                .ok_or_else(|| AppError::Unauthorized("INVALID_DEVICE_TOKEN".into()))?;
        enforce_device_route(&identity, req.method(), req.uri().path())?;
        req.extensions_mut().insert(identity);
        return Ok(next.run(req).await);
    }

    // 4. access/enforce-write-authorization — no identity at all: only
    //    the public allowlist gets through. Everything else is 401.
    if public {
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

/// intelligence/open-to-external-agents — the MCP endpoint, reachable
/// with an agent token only.
pub const MCP_PATH: &str = "/api/mcp";

/// intelligence/attach-files-from-agents — one-time upload addresses,
/// under the MCP door so that the proxies let them through with it.
pub const MCP_UPLOADS_PREFIX: &str = "/api/mcp/uploads/";

/// Name of the cookie holding a restricted device's permanent token.
pub const DEVICE_COOKIE: &str = "devotion_device";

/// What a restricted device may do with a route (access/enforce-device-
/// scope). Route-level, so the answer never depends on which block the
/// request names: a refusal leaks nothing about existence.
#[derive(Debug, PartialEq, Eq)]
pub enum DeviceRoute {
    /// Reads; the object-level gate then applies the device scope.
    Read,
    /// A write the device may do only when it holds this action.
    Action(&'static str),
    /// Any other write on content: refused, 403 `READONLY_DEVICE`.
    ReadOnly,
    /// Everything else (sharing, permissions, members, devices, backups,
    /// export, history, trash, uploads, and any route added later):
    /// invisible to a device, 404.
    Hidden,
}

pub fn device_route(method: &axum::http::Method, path: &str) -> DeviceRoute {
    use axum::http::Method;
    let blocks = path.strip_prefix("/api/blocks/");
    match (method, path) {
        (&Method::GET, "/api/devices/me") => DeviceRoute::Read,
        (&Method::POST, "/api/graphql") => DeviceRoute::Read,
        (&Method::GET, "/api/graphql/ws") => DeviceRoute::Read,
        (&Method::GET, p) if p.starts_with("/api/files/") => DeviceRoute::Read,
        _ => match blocks {
            None => DeviceRoute::Hidden,
            Some(rest) => {
                let segments: Vec<&str> = rest.split('/').collect();
                match *method {
                    Method::GET => {
                        let hidden =
                            rest == "trash" || segments.get(1).is_some_and(|s| *s == "history");
                        if hidden {
                            DeviceRoute::Hidden
                        } else {
                            DeviceRoute::Read
                        }
                    }
                    Method::POST if segments.len() == 2 && segments[1] == "entries" => {
                        DeviceRoute::Action(device_service::ACTION_CREATE_ENTRY)
                    }
                    Method::PATCH if segments.len() == 2 && segments[1] == "values" => {
                        DeviceRoute::Action(device_service::ACTION_UPDATE_ENTRY)
                    }
                    _ => DeviceRoute::ReadOnly,
                }
            }
        },
    }
}

fn enforce_device_route(
    identity: &CallerIdentity,
    method: &axum::http::Method,
    path: &str,
) -> Result<(), AppError> {
    match device_route(method, path) {
        DeviceRoute::Read => Ok(()),
        DeviceRoute::Action(action) => {
            let granted = identity
                .allowed_actions
                .as_ref()
                .is_some_and(|a| a.iter().any(|x| x == action));
            if granted {
                Ok(())
            } else {
                Err(AppError::Forbidden("READONLY_DEVICE".into()))
            }
        }
        DeviceRoute::ReadOnly => Err(AppError::Forbidden("READONLY_DEVICE".into())),
        DeviceRoute::Hidden => Err(AppError::NotFound("Not found".into())),
    }
}

/// Whether the request speaks for the device (see step 3 above).
fn device_mode(req: &Request) -> bool {
    let header_mode = req
        .headers()
        .get("x-device")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v == "1");
    let ws_mode = req.uri().path() == "/api/graphql/ws"
        && req
            .uri()
            .query()
            .is_some_and(|q| q.split('&').any(|p| p == "device=1"));
    header_mode || ws_mode
}

/// The device token from its cookie. Device tokens are URL-safe base64,
/// so the value needs no decoding.
fn device_cookie(req: &Request) -> Option<String> {
    let cookies = req.headers().get(header::COOKIE)?.to_str().ok()?;
    cookies.split(';').find_map(|part| {
        part.trim()
            .strip_prefix(DEVICE_COOKIE)
            .and_then(|v| v.strip_prefix('='))
            .map(str::to_string)
    })
}

/// Routes reachable without any identity. Keep this list short and
/// explicit; a new route is private unless it is added here.
/// - auth: signing in with a passkey / refreshing / signing out
///   is how one gets an identity in the first place; so is asking a
///   trusted device to let this one in, and collecting the answer with
///   the request's secret, and redeeming a recovery link minted on the
///   server's command line (access/sign-in-without-password); and
///   joining the household with an invitation code the administrator
///   handed over, then collecting the approval with the request's
///   secret (access/manage-household); and signing in for the
///   installed app from the system sheet, then trading its one-time
///   code with the app's secret (access/sign-in-from-app);
/// - health probes;
/// - first-start setup (`platform/deploy-self-hosted`): no account
///   exists yet, so nobody can hold an identity; the one-time setup
///   code authorizes the creation, and the route 404s once done;
/// - the GraphiQL page in debug builds only;
/// - pairing a device (access/register-devices): the new device has no
///   identity yet, the single-use pairing code in the body is the grant;
///   and forgetting a device cookie, which only clears that cookie;
/// - the CalDAV surface, ONLY because it authenticates itself (see
///   `is_self_authenticated`).
///
/// Files are not on it: they are served at signed addresses only.
fn is_public(method: &axum::http::Method, path: &str) -> bool {
    use axum::http::Method;
    match (method, path) {
        (_, p) if is_self_authenticated(p) => true,
        (&Method::POST, "/api/auth/refresh" | "/api/auth/logout") => true,
        (
            &Method::POST,
            "/api/auth/passkey/options"
            | "/api/auth/passkey"
            | "/api/auth/app-sign-in"
            | "/api/auth/app-sign-in/exchange"
            | "/api/auth/device-requests"
            | "/api/auth/device-requests/collect"
            | "/api/auth/recover/options"
            | "/api/auth/recover"
            | "/api/auth/join/options"
            | "/api/auth/join"
            | "/api/auth/join/collect",
        ) => true,
        (&Method::POST, "/api/devices/pair" | "/api/devices/unpair") => true,
        (&Method::GET, "/api/health" | "/api/ready") => true,
        // intelligence/connect-claude-everywhere — OAuth discovery,
        // client registration and the token endpoint: the MCP client
        // has no Devotion identity, the code + PKCE (or the refresh
        // token) in the body is the grant.
        (
            &Method::GET,
            "/.well-known/oauth-protected-resource"
            | "/.well-known/oauth-protected-resource/api/mcp"
            | "/.well-known/oauth-authorization-server",
        ) => true,
        (&Method::POST, "/api/oauth/register" | "/api/oauth/token") => true,
        // intelligence/attach-files-from-agents — the one-time token in
        // the address is the grant; the handler checks it before it
        // reads a single byte.
        (&Method::PUT, p) if p.starts_with(MCP_UPLOADS_PREFIX) => true,
        (&Method::GET | &Method::POST, "/api/setup") => true,
        (&Method::POST, "/api/setup/options") => true,
        #[cfg(debug_assertions)]
        (&Method::GET, "/api/graphql") => true,
        (&Method::OPTIONS, _) => true,
        _ => false,
    }
}

/// calendar-server/serve-caldav — routes whose handler authenticates
/// the request itself (HTTP Basic with an app password, then `Access`
/// on every read). Exact prefixes: `/davx` or `/api/dav` do not match.
pub fn is_self_authenticated(path: &str) -> bool {
    path == "/dav"
        || path.starts_with("/dav/")
        || path == "/.well-known/caldav"
        || path == "/.well-known/caldav/"
        || path == "/.well-known/carddav"
        || path == "/.well-known/carddav/"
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
    let Some(query) = req.uri().query() else {
        return Ok(None);
    };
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
