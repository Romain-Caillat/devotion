//! intelligence/connect-claude-everywhere — an MCP client (a claude.ai
//! connector) connects with OAuth instead of a pasted token: discovery
//! from `/api/mcp`'s 401, registration, the person's consent, code +
//! PKCE, then refresh. The grant is an agent token, listed and revoked
//! like one.

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use axum::routing::{get, post};
use base64::Engine;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{MAX_TEST_BODY, connect_pool, create_user, session};

use devotion_back::api::rest;
use devotion_back::services::auth::AuthState;
use devotion_back::services::permission_service::{PermissionGraph, PermissionGraphExt};

const KEY: &[u8] = &[71u8; 32];
const REDIRECT: &str = "https://claude.ai/api/mcp/auth_callback";
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";

fn challenge() -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(VERIFIER.as_bytes()))
}

fn app(pool: PgPool) -> Router {
    let graph_pool = pool.clone();
    Router::new()
        .route(
            "/.well-known/oauth-protected-resource/api/mcp",
            get(rest::oauth::protected_resource),
        )
        .route(
            "/.well-known/oauth-authorization-server",
            get(rest::oauth::authorization_server),
        )
        .route("/api/oauth/register", post(rest::oauth::register))
        .route("/api/oauth/token", post(rest::oauth::token))
        .route("/api/oauth/client", get(rest::oauth::client))
        .route("/api/oauth/approve", post(rest::oauth::approve))
        .route("/api/agent-tokens", get(rest::agent_tokens::list))
        .route(
            "/api/agent-tokens/{id}",
            axum::routing::delete(rest::agent_tokens::revoke),
        )
        .with_state(pool.clone())
        .merge(devotion_back::api::mcp::router(
            pool.clone(),
            vec!["localhost".into()],
            None,
        ))
        .layer(axum::middleware::from_fn(
            devotion_back::middleware::auth::caller_identity_middleware,
        ))
        .layer(axum::Extension(AuthState {
            pool,
            hmac_key: KEY.to_vec(),
        }))
        .layer(axum::middleware::from_fn(
            move |mut req: axum::extract::Request, next: axum::middleware::Next| {
                let pool = graph_pool.clone();
                async move {
                    let graph = PermissionGraph::build_from_db(&pool).await.expect("graph");
                    req.extensions_mut()
                        .insert::<PermissionGraphExt>(std::sync::Arc::new(graph));
                    next.run(req).await
                }
            },
        ))
}

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, axum::http::HeaderMap, Value) {
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = axum::body::to_bytes(res.into_body(), MAX_TEST_BODY)
        .await
        .unwrap();
    let text = String::from_utf8_lossy(&bytes).into_owned();
    (
        status,
        headers,
        serde_json::from_str(&text).unwrap_or(Value::String(text)),
    )
}

fn json_req(method: Method, uri: &str, token: Option<&str>, body: Option<Value>) -> Request<Body> {
    let mut req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, "localhost");
    if let Some(t) = token {
        req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    match body {
        Some(b) => req
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(b.to_string())),
        None => req.body(Body::empty()),
    }
    .unwrap()
}

fn form_req(fields: &[(&str, &str)]) -> Request<Body> {
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(fields)
        .finish();
    Request::builder()
        .method(Method::POST)
        .uri("/api/oauth/token")
        .header(header::HOST, "localhost")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body))
        .unwrap()
}

fn mcp_list(token: Option<&str>) -> Request<Body> {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {} });
    let mut req = Request::builder()
        .method(Method::POST)
        .uri("/api/mcp")
        .header(header::HOST, "localhost")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream");
    if let Some(t) = token {
        req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    req.body(Body::from(body.to_string())).unwrap()
}

async fn register(app: &Router) -> String {
    let (status, _, body) = send(
        app,
        json_req(
            Method::POST,
            "/api/oauth/register",
            None,
            Some(json!({ "client_name": "Claude", "redirect_uris": [REDIRECT] })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body["client_id"].as_str().unwrap().to_string()
}

/// Consent as the person; returns the code from the redirect.
async fn consent(app: &Router, session: &str, client_id: &str) -> String {
    let (status, _, body) = send(
        app,
        json_req(
            Method::POST,
            "/api/oauth/approve",
            Some(session),
            Some(json!({
                "clientId": client_id,
                "redirectUri": REDIRECT,
                "codeChallenge": challenge(),
                "codeChallengeMethod": "S256",
                "state": "xyz",
                "resource": "http://localhost/api/mcp",
            })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let to = url::Url::parse(body["data"]["redirectTo"].as_str().unwrap()).unwrap();
    assert!(to.as_str().starts_with(REDIRECT));
    let q: std::collections::HashMap<_, _> = to.query_pairs().into_owned().collect();
    assert_eq!(q["state"], "xyz");
    assert_eq!(q["iss"], "http://localhost");
    q["code"].clone()
}

#[tokio::test]
async fn a_connector_discovers_registers_gets_consent_and_renews() {
    let Some(pool) = connect_pool("oauth").await else {
        return;
    };
    let app = app(pool.clone());
    let user = create_user(&pool, &format!("oauth-{}@mcp.test", Uuid::new_v4()), false).await;
    let session = session(&pool, KEY, user).await.access_token;

    // Discovery: the 401 names the resource metadata, which names us.
    let (status, headers, _) = send(&app, mcp_list(None)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let challenge_header = headers[header::WWW_AUTHENTICATE].to_str().unwrap();
    assert!(
        challenge_header.contains(
            "resource_metadata=\"http://localhost/.well-known/oauth-protected-resource/api/mcp\""
        ),
        "{challenge_header}"
    );
    let (_, _, prm) = send(
        &app,
        json_req(
            Method::GET,
            "/.well-known/oauth-protected-resource/api/mcp",
            None,
            None,
        ),
    )
    .await;
    assert_eq!(prm["resource"], "http://localhost/api/mcp");
    assert_eq!(prm["authorization_servers"][0], "http://localhost");
    let (_, _, asm) = send(
        &app,
        json_req(
            Method::GET,
            "/.well-known/oauth-authorization-server",
            None,
            None,
        ),
    )
    .await;
    assert_eq!(
        asm["authorization_endpoint"],
        "http://localhost/oauth/authorize"
    );
    assert_eq!(asm["code_challenge_methods_supported"][0], "S256");

    let client_id = register(&app).await;

    // The consent page asks who is asking; a foreign redirect is unknown.
    let (status, _, body) = send(
        &app,
        json_req(
            Method::GET,
            &format!(
                "/api/oauth/client?clientId={client_id}&redirectUri={}",
                url::form_urlencoded::byte_serialize(REDIRECT.as_bytes()).collect::<String>()
            ),
            Some(&session),
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["name"], "Claude");
    let (status, _, _) = send(
        &app,
        json_req(
            Method::GET,
            &format!(
                "/api/oauth/client?clientId={client_id}&redirectUri=https%3A%2F%2Fevil.example%2Fcb"
            ),
            Some(&session),
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Approving needs the person's session.
    let (status, _, _) = send(
        &app,
        json_req(Method::POST, "/api/oauth/approve", None, Some(json!({}))),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let code = consent(&app, &session, &client_id).await;

    // A wrong verifier spends nothing useful: the code is gone after one try.
    let (status, _, body) = send(
        &app,
        form_req(&[
            ("grant_type", "authorization_code"),
            ("client_id", &client_id),
            ("code", &code),
            ("redirect_uri", REDIRECT),
            ("code_verifier", &"x".repeat(43)),
        ]),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "invalid_grant");

    let code = consent(&app, &session, &client_id).await;
    let exchange = [
        ("grant_type", "authorization_code"),
        ("client_id", client_id.as_str()),
        ("code", code.as_str()),
        ("redirect_uri", REDIRECT),
        ("code_verifier", VERIFIER),
    ];
    let (status, headers, tokens) = send(&app, form_req(&exchange)).await;
    assert_eq!(status, StatusCode::OK, "{tokens}");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    let access = tokens["access_token"].as_str().unwrap().to_string();
    let refresh = tokens["refresh_token"].as_str().unwrap().to_string();
    assert!(access.starts_with("dva_"));
    // A code works once.
    let (status, _, _) = send(&app, form_req(&exchange)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // The access token opens /api/mcp; the refresh token never does.
    let (status, _, _) = send(&app, mcp_list(Some(&access))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = send(&app, mcp_list(Some(&refresh))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // Nor does the access token open REST.
    let (status, _, _) = send(
        &app,
        json_req(Method::GET, "/api/agent-tokens", Some(&access), None),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // The grant is listed as a connector.
    let (_, _, list) = send(
        &app,
        json_req(Method::GET, "/api/agent-tokens", Some(&session), None),
    )
    .await;
    let grants = list["data"].as_array().unwrap();
    assert_eq!(grants.len(), 1);
    assert_eq!(grants[0]["name"], "Claude");
    assert_eq!(grants[0]["connector"], true);
    let grant_id = grants[0]["id"].as_str().unwrap().to_string();

    // Refresh rotates both tokens on the same grant.
    let (status, _, renewed) = send(
        &app,
        form_req(&[
            ("grant_type", "refresh_token"),
            ("client_id", &client_id),
            ("refresh_token", &refresh),
        ]),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{renewed}");
    let access2 = renewed["access_token"].as_str().unwrap().to_string();
    let refresh2 = renewed["refresh_token"].as_str().unwrap().to_string();
    let (status, _, _) = send(&app, mcp_list(Some(&access))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "old access token is dead");
    let (status, _, _) = send(&app, mcp_list(Some(&access2))).await;
    assert_eq!(status, StatusCode::OK);
    // (The old refresh token's grace and replay: see
    // `a_lost_refresh_answer_is_retried_and_a_replay_revokes_the_grant`.)
    let (_, _, list) = send(
        &app,
        json_req(Method::GET, "/api/agent-tokens", Some(&session), None),
    )
    .await;
    assert_eq!(list["data"][0]["id"], grant_id.as_str());

    // Revoking from Settings ends both tokens.
    let (status, _, _) = send(
        &app,
        json_req(
            Method::DELETE,
            &format!("/api/agent-tokens/{grant_id}"),
            Some(&session),
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _, _) = send(&app, mcp_list(Some(&access2))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, _) = send(
        &app,
        form_req(&[
            ("grant_type", "refresh_token"),
            ("client_id", &client_id),
            ("refresh_token", &refresh2),
        ]),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn registration_and_consent_refuse_what_they_must() {
    let Some(pool) = connect_pool("oauth").await else {
        return;
    };
    let app = app(pool.clone());
    let user = create_user(&pool, &format!("oauth-{}@mcp.test", Uuid::new_v4()), false).await;
    let session = session(&pool, KEY, user).await.access_token;

    let (status, _, body) = send(
        &app,
        json_req(
            Method::POST,
            "/api/oauth/register",
            None,
            Some(json!({ "client_name": "X", "redirect_uris": ["http://evil.example/cb"] })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "invalid_redirect_uri");

    let client_id = register(&app).await;
    for (method, resource) in [
        ("plain", "http://localhost/api/mcp"),
        ("S256", "https://other.example/api/mcp"),
    ] {
        let (status, _, body) = send(
            &app,
            json_req(
                Method::POST,
                "/api/oauth/approve",
                Some(&session),
                Some(json!({
                    "clientId": client_id,
                    "redirectUri": REDIRECT,
                    "codeChallenge": challenge(),
                    "codeChallengeMethod": method,
                    "resource": resource,
                })),
            ),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "{method} {resource}: {body}"
        );
    }
}

/// Code exchange for a fresh grant: `(access, refresh)`.
async fn connect(app: &Router, session: &str, client_id: &str) -> (String, String) {
    let code = consent(app, session, client_id).await;
    let (status, _, tokens) = send(
        app,
        form_req(&[
            ("grant_type", "authorization_code"),
            ("client_id", client_id),
            ("code", &code),
            ("redirect_uri", REDIRECT),
            ("code_verifier", VERIFIER),
        ]),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{tokens}");
    (
        tokens["access_token"].as_str().unwrap().to_string(),
        tokens["refresh_token"].as_str().unwrap().to_string(),
    )
}

async fn renew(app: &Router, client_id: &str, refresh: &str) -> (StatusCode, Value) {
    let (status, _, body) = send(
        app,
        form_req(&[
            ("grant_type", "refresh_token"),
            ("client_id", client_id),
            ("refresh_token", refresh),
        ]),
    )
    .await;
    (status, body)
}

#[tokio::test]
async fn a_lost_refresh_answer_is_retried_and_a_replay_revokes_the_grant() {
    let Some(pool) = connect_pool("oauth").await else {
        return;
    };
    let app = app(pool.clone());
    let user = create_user(&pool, &format!("oauth-{}@mcp.test", Uuid::new_v4()), false).await;
    let session = session(&pool, KEY, user).await.access_token;
    let client_id = register(&app).await;
    let (_, refresh1) = connect(&app, &session, &client_id).await;

    // The phone renews, but the answer is lost on the way.
    let (status, lost) = renew(&app, &client_id, &refresh1).await;
    assert_eq!(status, StatusCode::OK, "{lost}");
    let lost_refresh = lost["refresh_token"].as_str().unwrap().to_string();

    // It retries with the token it still holds: honoured within the grace.
    let (status, retried) = renew(&app, &client_id, &refresh1).await;
    assert_eq!(status, StatusCode::OK, "a retry within the grace: {retried}");
    let access = retried["access_token"].as_str().unwrap().to_string();
    let refresh2 = retried["refresh_token"].as_str().unwrap().to_string();
    let (status, _, _) = send(&app, mcp_list(Some(&access))).await;
    assert_eq!(status, StatusCode::OK);
    // What the lost answer carried was replaced: refused, nothing revoked.
    let (status, _) = renew(&app, &client_id, &lost_refresh).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _, _) = send(&app, mcp_list(Some(&access))).await;
    assert_eq!(status, StatusCode::OK, "a dead token alone revokes nothing");

    // Rotation goes on normally; then the grace of the token it replaced
    // runs out, and that token comes back: someone else holds it.
    let (status, renewed) = renew(&app, &client_id, &refresh2).await;
    assert_eq!(status, StatusCode::OK, "{renewed}");
    let access3 = renewed["access_token"].as_str().unwrap().to_string();
    sqlx::query(
        "UPDATE agent_tokens SET prev_refresh_until = now() - interval '1 second'
         WHERE user_id = $1",
    )
    .bind(user)
    .execute(&pool)
    .await
    .unwrap();
    let (status, body) = renew(&app, &client_id, &refresh2).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "invalid_grant");

    // The whole grant is revoked: the live tokens die with it.
    let (status, _, _) = send(&app, mcp_list(Some(&access3))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let refresh3 = renewed["refresh_token"].as_str().unwrap();
    let (status, _) = renew(&app, &client_id, refresh3).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let revoked: bool = sqlx::query_scalar(
        "SELECT revoked_at IS NOT NULL FROM agent_tokens WHERE user_id = $1",
    )
    .bind(user)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(revoked);
}

#[tokio::test]
async fn a_configured_issuer_holds_whatever_address_the_consent_came_from() {
    let Some(pool) = connect_pool("oauth").await else {
        return;
    };
    // claude.ai discovers the public address; the person approves on the
    // private one (NetBird). Both must speak of the same issuer.
    let app = app(pool.clone()).layer(axum::Extension(rest::oauth::OAuthOrigins {
        issuer: Some("https://public.example".into()),
        consent: Some("https://home.example".into()),
    }));
    let user = create_user(&pool, &format!("oauth-{}@mcp.test", Uuid::new_v4()), false).await;
    let session = session(&pool, KEY, user).await.access_token;

    let (status, headers, _) = send(&app, mcp_list(None)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(
        headers[header::WWW_AUTHENTICATE]
            .to_str()
            .unwrap()
            .contains("https://public.example/.well-known/oauth-protected-resource/api/mcp")
    );
    let (_, _, prm) = send(
        &app,
        json_req(Method::GET, "/.well-known/oauth-protected-resource/api/mcp", None, None),
    )
    .await;
    assert_eq!(prm["resource"], "https://public.example/api/mcp");
    assert_eq!(prm["authorization_servers"][0], "https://public.example");
    let (_, _, asm) = send(
        &app,
        json_req(Method::GET, "/.well-known/oauth-authorization-server", None, None),
    )
    .await;
    assert_eq!(asm["issuer"], "https://public.example");
    assert_eq!(asm["authorization_endpoint"], "https://home.example/oauth/authorize");
    assert_eq!(asm["token_endpoint"], "https://public.example/api/oauth/token");

    // The consent request reaches us at `localhost`: `iss` and the
    // resource are still the public ones.
    let client_id = register(&app).await;
    let (status, _, body) = send(
        &app,
        json_req(
            Method::POST,
            "/api/oauth/approve",
            Some(&session),
            Some(json!({
                "clientId": client_id,
                "redirectUri": REDIRECT,
                "codeChallenge": challenge(),
                "codeChallengeMethod": "S256",
                "resource": "https://public.example/api/mcp",
            })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let to = url::Url::parse(body["data"]["redirectTo"].as_str().unwrap()).unwrap();
    let q: std::collections::HashMap<_, _> = to.query_pairs().into_owned().collect();
    assert_eq!(q["iss"], "https://public.example");
}
