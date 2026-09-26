//! Story 4.1 — REST auth endpoints.
//!
//! `POST /api/auth/login`     → returns `{ user, access_token, refresh_token, ... }` + sets cookie.
//! `POST /api/auth/refresh`   → single-use refresh-token rotation.
//! `POST /api/auth/logout`    → revokes the current session.
//!
//! The `refresh_token` lives in BOTH the response body and an
//! `HttpOnly Secure SameSite=Lax` cookie scoped to `/api/auth`. Browsers
//! prefer the cookie (HttpOnly safer); Tauri / native clients that
//! cannot read HttpOnly cookies use the body channel.

use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::throttle::Throttle;
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::auth::{self, AuthState, UserPublic};
use crate::services::throttle_service::{self, Surface};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoginBody {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct RefreshBody {
    pub refresh_token: Option<String>,
}

impl Default for RefreshBody {
    fn default() -> Self {
        Self {
            refresh_token: None,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct LoginResponse {
    pub user: UserPublic,
    pub access_token: String,
    pub refresh_token: String,
    pub access_expires_at: DateTime<Utc>,
}

impl From<auth::LoginOutput> for LoginResponse {
    fn from(o: auth::LoginOutput) -> Self {
        Self {
            user: o.user,
            access_token: o.access_token,
            refresh_token: o.refresh_token,
            access_expires_at: o.access_expires_at,
        }
    }
}

const REFRESH_COOKIE_NAME: &str = "refresh_token";
const REFRESH_COOKIE_PATH: &str = "/api/auth";
const REFRESH_COOKIE_MAX_AGE_SECS: i64 = 90 * 24 * 60 * 60; // 90 days

// **Review patch [P4]** — `SameSite=Strict` (was `Lax`) on the refresh
// cookie. With Lax + `credentials: 'include'`, an evil.com page that
// triggers a top-level form POST to /api/auth/refresh would silently
// rotate the legitimate user's refresh token (CSRF — the response is
// blocked cross-origin via CORS, but the rotation already revoked the
// legit user's session). Strict refuses to send the cookie on any
// cross-site request, including the form-POST navigation, closing
// the CSRF surface. Same-tab navigation from the user's own bookmark
// or app shell is unaffected (still a same-site request).
pub(crate) fn refresh_cookie_value(token: &str, secure: bool) -> String {
    let secure_flag = if secure { "; Secure" } else { "" };
    format!(
        "{REFRESH_COOKIE_NAME}={token}; Path={REFRESH_COOKIE_PATH}; HttpOnly{secure_flag}; SameSite=Strict; Max-Age={REFRESH_COOKIE_MAX_AGE_SECS}"
    )
}

fn clearing_cookie_value(secure: bool) -> String {
    let secure_flag = if secure { "; Secure" } else { "" };
    format!(
        "{REFRESH_COOKIE_NAME}=; Path={REFRESH_COOKIE_PATH}; HttpOnly{secure_flag}; SameSite=Strict; Max-Age=0"
    )
}

/// Detect whether the response should set the `Secure` cookie flag.
/// In dev (HTTP) we drop it so the browser stores the cookie; in prod
/// (HTTPS) we keep it. We infer "is this HTTPS?" from the request's
/// `x-forwarded-proto` header (typical reverse-proxy contract) or from
/// the request URI scheme as a fallback.
pub(crate) fn is_https_request(headers: &HeaderMap) -> bool {
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.eq_ignore_ascii_case("https"))
        .unwrap_or(false)
}

fn parse_refresh_token_from_cookie(headers: &HeaderMap) -> Option<String> {
    let cookie = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in cookie.split(';') {
        let part = part.trim();
        if let Some(value) = part.strip_prefix(&format!("{REFRESH_COOKIE_NAME}=")) {
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn parse_bearer_token(headers: &HeaderMap) -> Option<String> {
    let auth = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let token = auth.strip_prefix("Bearer ")?;
    if token.is_empty() {
        None
    } else {
        Some(token.to_string())
    }
}

// -------------------------- POST /api/auth/login --------------------------

// Review patch [P6] — handlers take `Extension<AuthState>` only;
// the `State<PgPool>` extractor was dead code (the pool lives inside
// `AuthState.pool` already). Removing it avoids the misleading
// "unused variable" prefix and the latent extractor-mismatch risk
// when this module is mounted under a Router whose state was attached
// at a different layer.
pub async fn login(
    Extension(auth_state): Extension<AuthState>,
    throttle: Throttle,
    headers: HeaderMap,
    Json(body): Json<LoginBody>,
) -> Result<Response, AppError> {
    // access/rate-limit-sign-in — reserved before argon2 runs; a locked
    // account or address is refused even with the right password.
    let ticket = throttle.begin(Surface::SignIn, Some(&body.email))?;
    let output = match auth::login(&auth_state.pool, &auth_state.hmac_key, &body.email, &body.password).await {
        Ok(output) => {
            ticket.succeeded();
            output
        }
        Err(AppError::ValidationError(_)) => {
            let lockouts = ticket.failed();
            // Unknown email and wrong password record the same row (the
            // typed email, no user id): no lookup, no timing difference.
            audit_service::record(
                &auth_state.pool,
                AuditEvent::SignInFailed,
                Actor::anonymous(&body.email),
                None,
                serde_json::json!({}),
            )
            .await;
            throttle_service::record_lockouts(&auth_state.pool, lockouts).await;
            return Err(AppError::Unauthorized("INVALID_CREDENTIALS".into()));
        }
        Err(other) => return Err(other),
    };
    audit_service::record(
        &auth_state.pool,
        AuditEvent::SignIn,
        Actor::user(output.user.id),
        None,
        serde_json::json!({}),
    )
    .await;

    let secure = is_https_request(&headers);
    let cookie = refresh_cookie_value(&output.refresh_token, secure);
    let response = (
        StatusCode::OK,
        [(header::SET_COOKIE, cookie)],
        Json(LoginResponse {
            user: output.user,
            access_token: output.access_token,
            refresh_token: output.refresh_token,
            access_expires_at: output.access_expires_at,
        }),
    );
    Ok(response.into_response())
}

// -------------------------- POST /api/auth/refresh --------------------------

pub async fn refresh(
    Extension(auth_state): Extension<AuthState>,
    headers: HeaderMap,
    body: Option<Json<RefreshBody>>,
) -> Result<Response, AppError> {
    let cookie_token = parse_refresh_token_from_cookie(&headers);
    let body_token = body.and_then(|Json(b)| b.refresh_token);
    let token = cookie_token
        .or(body_token)
        .ok_or_else(|| AppError::Unauthorized("INVALID_REFRESH_TOKEN".into()))?;

    let output = auth::refresh(&auth_state.pool, &auth_state.hmac_key, &token)
        .await
        .map_err(|e| match e {
            AppError::ValidationError(_) => AppError::Unauthorized("INVALID_REFRESH_TOKEN".into()),
            other => other,
        })?;

    let secure = is_https_request(&headers);
    let cookie = refresh_cookie_value(&output.refresh_token, secure);
    let response = (
        StatusCode::OK,
        [(header::SET_COOKIE, cookie)],
        Json(LoginResponse {
            user: output.user,
            access_token: output.access_token,
            refresh_token: output.refresh_token,
            access_expires_at: output.access_expires_at,
        }),
    );
    Ok(response.into_response())
}

// -------------------------- POST /api/auth/logout --------------------------

pub async fn logout(
    Extension(auth_state): Extension<AuthState>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    if let Some(token) = parse_bearer_token(&headers) {
        auth::logout(&auth_state.pool, &auth_state.hmac_key, &token).await?;
    }
    let secure = is_https_request(&headers);
    let cookie = clearing_cookie_value(secure);
    let response = (StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]);
    Ok(response.into_response())
}
