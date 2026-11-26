//! intelligence/connect-claude-everywhere — the OAuth routes an MCP
//! client walks through to connect (`services::oauth_service`):
//!
//! - `GET /.well-known/oauth-protected-resource[/api/mcp]` (RFC 9728):
//!   where `/api/mcp`'s 401 points, names the authorization server;
//! - `GET /.well-known/oauth-authorization-server` (RFC 8414);
//! - `POST /api/oauth/register` (RFC 7591), `POST /api/oauth/token`:
//!   public, the client has no Devotion identity;
//! - `GET /api/oauth/client`, `POST /api/oauth/approve`: the consent
//!   page's own calls, with the signed-in person's session.
//!
//! The authorization endpoint itself is the app page `/oauth/authorize`:
//! the person signs in there with their passkey like anywhere else.

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Form, Json};
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;

use crate::api::rest::access::Access;
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::auth::AuthState;
use crate::services::oauth_service::{self, AuthorizeRequest, Failure};

use super::response::ok;

/// The origin the client reached us at. Caddy sets
/// `X-Forwarded-Proto`; without it, loopback is plain HTTP and anything
/// else is HTTPS.
pub fn request_origin(headers: &HeaderMap) -> String {
    let host = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("localhost");
    let proto = headers
        .get("x-forwarded-proto")
        .and_then(|h| h.to_str().ok())
        .unwrap_or_else(|| {
            let name = host.rsplit_once(':').map_or(host, |(h, _)| h);
            if matches!(name, "localhost" | "127.0.0.1" | "[::1]") {
                "http"
            } else {
                "https"
            }
        });
    format!("{proto}://{host}")
}

/// intelligence/connect-claude-everywhere — the addresses OAuth speaks
/// of, fixed by configuration rather than read from each request.
///
/// claude.ai discovers the server at its public address, while the
/// consent page is opened at the address the person reaches Devotion at
/// (NetBird): read from each request, the two disagree, and the `iss`
/// and `resource` the client checks would not match its discovery.
/// - `issuer` (`DEVOTION_OAUTH_ISSUER`): the public origin `/api/mcp` is
///   reached at. Metadata, `iss`, the resource indicator and the 401's
///   `resource_metadata` all use it.
/// - `consent` (`DEVOTION_FRONTEND_ORIGIN`): where the browser is sent to
///   approve (`authorization_endpoint`), which may differ (RFC 8414).
///
/// Unset, each falls back to the request's own origin (one address for
/// everything, as on a laptop or in tests).
#[derive(Debug, Clone, Default)]
pub struct OAuthOrigins {
    pub issuer: Option<String>,
    pub consent: Option<String>,
}

impl OAuthOrigins {
    pub fn from_env(frontend_origin: Option<String>) -> Self {
        let clean = |v: String| {
            let v = v.trim().trim_end_matches('/').to_string();
            (!v.is_empty()).then_some(v)
        };
        Self {
            issuer: std::env::var("DEVOTION_OAUTH_ISSUER").ok().and_then(clean),
            consent: frontend_origin.and_then(clean),
        }
    }

    /// The issuer: the configured one, else the request's origin.
    pub fn issuer(&self, headers: &HeaderMap) -> String {
        self.issuer
            .clone()
            .unwrap_or_else(|| request_origin(headers))
    }

    /// Where the consent page lives: the configured front origin, else
    /// the issuer.
    pub fn consent(&self, headers: &HeaderMap) -> String {
        self.consent
            .clone()
            .unwrap_or_else(|| self.issuer(headers))
    }
}

/// The origins a handler or the middleware works with: the configured
/// ones when the server set them, else none (request origin).
pub fn origins_of(extensions: &axum::http::Extensions) -> OAuthOrigins {
    extensions.get::<OAuthOrigins>().cloned().unwrap_or_default()
}

/// Where `/api/mcp`'s `WWW-Authenticate` sends a client.
pub fn resource_metadata_url(origins: &OAuthOrigins, headers: &HeaderMap) -> String {
    format!(
        "{}/.well-known/oauth-protected-resource/api/mcp",
        origins.issuer(headers)
    )
}

fn no_store(body: serde_json::Value, status: StatusCode) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

fn failure(f: Failure) -> Response {
    match f {
        Failure::OAuth(e) => no_store(
            json!({ "error": e.error, "error_description": e.description }),
            StatusCode::BAD_REQUEST,
        ),
        Failure::App(e) => e.into_response(),
    }
}

pub async fn protected_resource(
    origins: Option<Extension<OAuthOrigins>>,
    headers: HeaderMap,
) -> Response {
    let origin = origins.map(|Extension(o)| o).unwrap_or_default().issuer(&headers);
    Json(json!({
        "resource": oauth_service::resource_url(&origin),
        "authorization_servers": [origin],
        "bearer_methods_supported": ["header"],
        "resource_name": "Devotion",
    }))
    .into_response()
}

pub async fn authorization_server(
    origins: Option<Extension<OAuthOrigins>>,
    headers: HeaderMap,
) -> Response {
    let origins = origins.map(|Extension(o)| o).unwrap_or_default();
    let origin = origins.issuer(&headers);
    let consent = origins.consent(&headers);
    Json(json!({
        "issuer": origin,
        "authorization_endpoint": format!("{consent}/oauth/authorize"),
        "token_endpoint": format!("{origin}/api/oauth/token"),
        "registration_endpoint": format!("{origin}/api/oauth/register"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none"],
        "authorization_response_iss_parameter_supported": true,
    }))
    .into_response()
}

#[derive(Debug, Deserialize)]
pub struct RegisterBody {
    #[serde(default)]
    pub client_name: Option<String>,
    #[serde(default)]
    pub redirect_uris: Vec<String>,
}

pub async fn register(State(pool): State<PgPool>, Json(body): Json<RegisterBody>) -> Response {
    match oauth_service::register(&pool, body.client_name.as_deref(), &body.redirect_uris).await {
        Ok(client) => no_store(json!(client), StatusCode::CREATED),
        Err(f) => failure(f),
    }
}

#[derive(Debug, Deserialize)]
pub struct TokenForm {
    pub grant_type: String,
    #[serde(default)]
    pub client_id: Option<String>,
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub redirect_uri: Option<String>,
    #[serde(default)]
    pub code_verifier: Option<String>,
    #[serde(default)]
    pub refresh_token: Option<String>,
}

pub async fn token(
    State(pool): State<PgPool>,
    Extension(auth_state): Extension<AuthState>,
    Form(form): Form<TokenForm>,
) -> Response {
    let missing = |what: &str| {
        failure(Failure::OAuth(oauth_service::OAuthError {
            error: "invalid_request",
            description: format!("missing {what}"),
        }))
    };
    let Some(client_id) = form.client_id.as_deref() else {
        return missing("client_id");
    };
    let key = &auth_state.hmac_key;
    let issued = match form.grant_type.as_str() {
        "authorization_code" => {
            let (Some(code), Some(redirect_uri), Some(verifier)) = (
                form.code.as_deref(),
                form.redirect_uri.as_deref(),
                form.code_verifier.as_deref(),
            ) else {
                return missing("code, redirect_uri or code_verifier");
            };
            oauth_service::exchange_code(&pool, key, client_id, code, redirect_uri, verifier).await
        }
        "refresh_token" => {
            let Some(refresh) = form.refresh_token.as_deref() else {
                return missing("refresh_token");
            };
            match oauth_service::refresh(&pool, key, client_id, refresh).await {
                Ok(issued) => Ok(issued),
                Err(refused) => {
                    if let Some((id, user_id)) = refused.revoked {
                        // A refresh token used again past its grace: two
                        // parties hold the grant, so it was revoked.
                        tracing::warn!(token = %id, "oauth refresh token replayed; grant revoked");
                        audit_service::record(
                            &pool,
                            AuditEvent::AgentTokenRevoked,
                            Actor::user(user_id),
                            Some(id),
                            json!({ "reason": "refresh_token_replayed", "connector": true }),
                        )
                        .await;
                    }
                    Err(refused.failure)
                }
            }
        }
        _ => {
            return failure(Failure::OAuth(oauth_service::OAuthError {
                error: "unsupported_grant_type",
                description: "authorization_code or refresh_token".into(),
            }));
        }
    };
    match issued {
        Ok(issued) => {
            if let Some((id, name, user_id)) = issued.created {
                // The name only: the token never reaches the journal.
                audit_service::record(
                    &pool,
                    AuditEvent::AgentTokenCreated,
                    Actor::user(user_id),
                    Some(id),
                    json!({ "name": name, "connector": true }),
                )
                .await;
            }
            no_store(json!(issued.response), StatusCode::OK)
        }
        Err(f) => failure(f),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientQuery {
    pub client_id: String,
    pub redirect_uri: String,
}

/// The consent page asks who is asking before showing anything.
pub async fn client(
    State(pool): State<PgPool>,
    access: Access,
    Query(q): Query<ClientQuery>,
) -> Result<Response, AppError> {
    access.user_id()?;
    let client = oauth_service::client_for(&pool, &q.client_id, &q.redirect_uri).await?;
    Ok(ok(json!({ "name": client.name })).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ApproveBody {
    pub client_id: String,
    pub redirect_uri: String,
    pub code_challenge: String,
    #[serde(default)]
    pub code_challenge_method: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub resource: Option<String>,
}

/// The person approved on the consent page: the answer is the address
/// to send the browser back to, carrying the one-time code.
pub async fn approve(
    State(pool): State<PgPool>,
    Extension(auth_state): Extension<AuthState>,
    origins: Option<Extension<OAuthOrigins>>,
    headers: HeaderMap,
    access: Access,
    Json(body): Json<ApproveBody>,
) -> Result<Response, AppError> {
    let user_id = access.user_id()?;
    let redirect_to = oauth_service::approve(
        &pool,
        &auth_state.hmac_key,
        user_id,
        // The issuer, not the consent page's own address: `iss` and the
        // resource must be what the client discovered.
        &origins.map(|Extension(o)| o).unwrap_or_default().issuer(&headers),
        AuthorizeRequest {
            client_id: &body.client_id,
            redirect_uri: &body.redirect_uri,
            code_challenge: &body.code_challenge,
            code_challenge_method: body.code_challenge_method.as_deref().unwrap_or("plain"),
            state: body.state.as_deref(),
            resource: body.resource.as_deref(),
        },
    )
    .await?;
    Ok(ok(json!({ "redirectTo": redirect_to })).into_response())
}
