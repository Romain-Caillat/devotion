//! intelligence/connect-claude-everywhere — the OAuth 2.1 authorization
//! server that lets an MCP client (a claude.ai connector, used from the
//! phone, the computer and the web alike) obtain an agent token without
//! the person ever copying one.
//!
//! What the MCP authorization spec asks of us, and nothing more:
//! - dynamic client registration (RFC 7591), public clients only;
//! - authorization code with PKCE `S256` (no plain, no implicit);
//! - refresh tokens, rotated on every use.
//!
//! The consent screen is Devotion's own page (`/oauth/authorize`), shown
//! to the signed-in person: their session approves, then this service
//! mints the code. A grant is an `agent_tokens` row, so everything the
//! hand-made token already guarantees holds: it opens `/api/mcp` only,
//! acts with exactly the person's rights, always expires (the refresh
//! token slides with use but dies after [`REFRESH_LIFETIME_DAYS`] idle),
//! and is revoked from Settings › Agents.

use base64::Engine;
use chrono::{Duration, Utc};
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::db;
use crate::error::AppError;
use crate::services::agent_token_service::{self, PREFIX};
use crate::services::auth::{hmac_token, random_token};

pub const ACCESS_LIFETIME_SECS: i64 = 3600;
pub const REFRESH_LIFETIME_DAYS: i64 = 90;
const CODE_LIFETIME_SECS: i64 = 300;
/// Prefix of a refresh token: never accepted on `/api/mcp`.
const REFRESH_PREFIX: &str = "dvr_";
const MAX_CLIENT_NAME_CHARS: usize = 100;
const MAX_REDIRECT_URIS: usize = 5;
/// Registration is open to anyone (the spec wants it so); a ceiling
/// keeps a script from filling the table.
const MAX_CLIENTS: i64 = 500;
const MAX_ACTIVE_GRANTS_PER_USER: usize = 50;

/// An OAuth protocol error (RFC 6749 §5.2 / RFC 7591 §3.2.2): the
/// handlers send it as `{"error", "error_description"}` with a 400.
#[derive(Debug)]
pub struct OAuthError {
    pub error: &'static str,
    pub description: String,
}

impl OAuthError {
    fn new(error: &'static str, description: impl Into<String>) -> Self {
        Self {
            error,
            description: description.into(),
        }
    }
}

pub enum Failure {
    OAuth(OAuthError),
    App(AppError),
}

impl From<AppError> for Failure {
    fn from(e: AppError) -> Self {
        Failure::App(e)
    }
}

impl From<OAuthError> for Failure {
    fn from(e: OAuthError) -> Self {
        Failure::OAuth(e)
    }
}

// =====================================================================
// Registration
// =====================================================================

#[derive(Debug, Serialize)]
pub struct RegisteredClient {
    pub client_id: String,
    pub client_name: String,
    pub redirect_uris: Vec<String>,
    pub token_endpoint_auth_method: &'static str,
    pub grant_types: [&'static str; 2],
    pub response_types: [&'static str; 1],
    pub client_id_issued_at: i64,
}

/// A redirect target a code may be sent to: HTTPS, or HTTP on the
/// loopback for a native client (RFC 8252). Never a fragment.
fn valid_redirect_uri(raw: &str) -> bool {
    let Ok(url) = url::Url::parse(raw) else {
        return false;
    };
    if url.fragment().is_some() {
        return false;
    }
    match url.scheme() {
        "https" => url.host_str().is_some(),
        "http" => matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")),
        _ => false,
    }
}

pub async fn register(
    pool: &PgPool,
    client_name: Option<&str>,
    redirect_uris: &[String],
) -> Result<RegisteredClient, Failure> {
    if redirect_uris.is_empty() || redirect_uris.len() > MAX_REDIRECT_URIS {
        return Err(OAuthError::new(
            "invalid_redirect_uri",
            format!("1 to {MAX_REDIRECT_URIS} redirect_uris"),
        )
        .into());
    }
    if let Some(bad) = redirect_uris.iter().find(|u| !valid_redirect_uri(u)) {
        return Err(OAuthError::new(
            "invalid_redirect_uri",
            format!("not an https or loopback URI: {bad}"),
        )
        .into());
    }
    let name: String = client_name
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or("Agent")
        .chars()
        .take(MAX_CLIENT_NAME_CHARS)
        .collect();
    if db::oauth::count_clients(pool).await? >= MAX_CLIENTS {
        return Err(OAuthError::new("invalid_client_metadata", "registration closed").into());
    }
    let id = format!("dvc_{}", random_token());
    db::oauth::insert_client(pool, &id, &name, redirect_uris).await?;
    Ok(RegisteredClient {
        client_id: id,
        client_name: name,
        redirect_uris: redirect_uris.to_vec(),
        token_endpoint_auth_method: "none",
        grant_types: ["authorization_code", "refresh_token"],
        response_types: ["code"],
        client_id_issued_at: Utc::now().timestamp(),
    })
}

// =====================================================================
// Consent
// =====================================================================

/// The registered client, if `redirect_uri` is one of its own. The
/// consent page refuses to show anything otherwise: a code must never
/// be sent to an address the client did not register.
pub async fn client_for(
    pool: &PgPool,
    client_id: &str,
    redirect_uri: &str,
) -> Result<db::oauth::ClientRow, AppError> {
    db::oauth::find_client(pool, client_id)
        .await?
        .filter(|c| c.redirect_uris.iter().any(|u| u == redirect_uri))
        .ok_or_else(|| AppError::NotFound("OAUTH_CLIENT_NOT_FOUND".into()))
}

pub struct AuthorizeRequest<'a> {
    pub client_id: &'a str,
    pub redirect_uri: &'a str,
    pub code_challenge: &'a str,
    pub code_challenge_method: &'a str,
    pub state: Option<&'a str>,
    pub resource: Option<&'a str>,
}

/// The MCP endpoint as a resource indicator (RFC 8707), from the origin
/// the request reached us at.
pub fn resource_url(origin: &str) -> String {
    format!("{}/api/mcp", origin.trim_end_matches('/'))
}

fn same_resource(given: &str, expected: &str) -> bool {
    given.trim_end_matches('/') == expected.trim_end_matches('/')
}

/// The person approved: mint a one-time code and return the address to
/// send the browser to.
pub async fn approve(
    pool: &PgPool,
    hmac_key: &[u8],
    user_id: Uuid,
    origin: &str,
    req: AuthorizeRequest<'_>,
) -> Result<String, AppError> {
    let client = client_for(pool, req.client_id, req.redirect_uri).await?;
    let refuse = |code: &'static str, msg: &str| AppError::refused(code, msg.to_string());
    if req.code_challenge_method != "S256" {
        return Err(refuse(
            "VALIDATION_ERROR_OAUTH_PKCE",
            "code_challenge_method must be S256",
        ));
    }
    if !(43..=128).contains(&req.code_challenge.len()) {
        return Err(refuse(
            "VALIDATION_ERROR_OAUTH_PKCE",
            "invalid code_challenge",
        ));
    }
    if let Some(resource) = req.resource
        && !same_resource(resource, &resource_url(origin))
    {
        return Err(refuse(
            "VALIDATION_ERROR_OAUTH_RESOURCE",
            "resource is not this server's MCP endpoint",
        ));
    }
    let _ = db::oauth::purge_codes(pool).await;
    let code = random_token();
    db::oauth::insert_code(
        pool,
        &hmac_token(hmac_key, &code),
        &client.id,
        user_id,
        req.redirect_uri,
        req.code_challenge,
        Utc::now() + Duration::seconds(CODE_LIFETIME_SECS),
    )
    .await?;
    let mut url = url::Url::parse(req.redirect_uri)
        .map_err(|_| AppError::NotFound("OAUTH_CLIENT_NOT_FOUND".into()))?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("code", &code);
        if let Some(state) = req.state {
            q.append_pair("state", state);
        }
        q.append_pair("iss", origin.trim_end_matches('/'));
    }
    Ok(url.into())
}

// =====================================================================
// Token endpoint
// =====================================================================

#[derive(Debug, Serialize)]
pub struct TokenResponse {
    pub access_token: String,
    pub token_type: &'static str,
    pub expires_in: i64,
    pub refresh_token: String,
}

/// What the person sees the grant as, plus the client's name.
pub struct Issued {
    pub response: TokenResponse,
    /// `Some((token_id, name, user_id))` when a new grant was created.
    pub created: Option<(Uuid, String, Uuid)>,
}

/// A refresh that did not issue: the protocol error, and the grant
/// revoked on the way when its refresh token was replayed.
pub struct RefreshRefused {
    pub failure: Failure,
    /// `Some((token_id, user_id))` when a replay revoked the grant.
    pub revoked: Option<(Uuid, Uuid)>,
}

impl From<Failure> for RefreshRefused {
    fn from(failure: Failure) -> Self {
        Self {
            failure,
            revoked: None,
        }
    }
}

impl From<AppError> for RefreshRefused {
    fn from(e: AppError) -> Self {
        Failure::App(e).into()
    }
}

fn pkce_matches(verifier: &str, challenge: &str) -> bool {
    if !(43..=128).contains(&verifier.len()) {
        return false;
    }
    let digest = Sha256::digest(verifier.as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest) == challenge
}

fn fresh_pair() -> (String, String) {
    (
        format!("{PREFIX}{}", random_token()),
        format!("{REFRESH_PREFIX}{}", random_token()),
    )
}

fn invalid_grant() -> Failure {
    OAuthError::new(
        "invalid_grant",
        "code or refresh token is invalid or expired",
    )
    .into()
}

pub async fn exchange_code(
    pool: &PgPool,
    hmac_key: &[u8],
    client_id: &str,
    code: &str,
    redirect_uri: &str,
    code_verifier: &str,
) -> Result<Issued, Failure> {
    let Some(row) = db::oauth::take_code(pool, &hmac_token(hmac_key, code)).await? else {
        return Err(invalid_grant());
    };
    if row.client_id != client_id
        || row.redirect_uri != redirect_uri
        || !pkce_matches(code_verifier, &row.code_challenge)
    {
        return Err(invalid_grant());
    }
    if agent_token_service::list(pool, row.user_id).await?.len() >= MAX_ACTIVE_GRANTS_PER_USER {
        return Err(OAuthError::new(
            "access_denied",
            "too many agents; revoke one in Devotion's settings",
        )
        .into());
    }
    let client = db::oauth::find_client(pool, client_id)
        .await?
        .ok_or_else(invalid_grant)?;
    let (access, refresh) = fresh_pair();
    let id = db::oauth::insert_grant(
        pool,
        row.user_id,
        client_id,
        &client.name,
        &hmac_token(hmac_key, &access),
        Utc::now() + Duration::seconds(ACCESS_LIFETIME_SECS),
        &hmac_token(hmac_key, &refresh),
        Utc::now() + Duration::days(REFRESH_LIFETIME_DAYS),
    )
    .await?;
    Ok(Issued {
        response: TokenResponse {
            access_token: access,
            token_type: "Bearer",
            expires_in: ACCESS_LIFETIME_SECS,
            refresh_token: refresh,
        },
        created: Some((id, client.name, row.user_id)),
    })
}

/// Rotate a grant's tokens. The refresh token just replaced is honoured
/// once more for a short grace (a client that lost the answer retries);
/// past it, presenting it revokes the grant (RFC 9700 §4.14.2).
pub async fn refresh(
    pool: &PgPool,
    hmac_key: &[u8],
    client_id: &str,
    refresh_token: &str,
) -> Result<Issued, RefreshRefused> {
    if !refresh_token.starts_with(REFRESH_PREFIX) || refresh_token.len() > 256 {
        return Err(invalid_grant().into());
    }
    let (access, refresh) = fresh_pair();
    let rotation = db::oauth::rotate_grant(
        pool,
        &hmac_token(hmac_key, refresh_token),
        client_id,
        &hmac_token(hmac_key, &access),
        Utc::now() + Duration::seconds(ACCESS_LIFETIME_SECS),
        &hmac_token(hmac_key, &refresh),
        Utc::now() + Duration::days(REFRESH_LIFETIME_DAYS),
    )
    .await?;
    match rotation {
        db::oauth::Rotation::Rotated(_) => {}
        db::oauth::Rotation::Reused(id, user_id) => {
            return Err(RefreshRefused {
                failure: invalid_grant(),
                revoked: Some((id, user_id)),
            });
        }
        db::oauth::Rotation::Refused => return Err(invalid_grant().into()),
    }
    Ok(Issued {
        response: TokenResponse {
            access_token: access,
            token_type: "Bearer",
            expires_in: ACCESS_LIFETIME_SECS,
            refresh_token: refresh,
        },
        created: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redirect_uris() {
        assert!(valid_redirect_uri(
            "https://claude.ai/api/mcp/auth_callback"
        ));
        assert!(valid_redirect_uri("http://localhost:6274/callback"));
        assert!(valid_redirect_uri("http://127.0.0.1/cb"));
        assert!(!valid_redirect_uri("http://evil.example/cb"));
        assert!(!valid_redirect_uri("https://claude.ai/cb#frag"));
        assert!(!valid_redirect_uri("javascript:alert(1)"));
    }

    #[test]
    fn pkce_s256() {
        // RFC 7636 appendix B.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
        assert!(pkce_matches(verifier, challenge));
        assert!(!pkce_matches("x".repeat(43).as_str(), challenge));
    }
}
