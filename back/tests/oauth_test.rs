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
    let (status, _, _) = send(
        &app,
        form_req(&[
            ("grant_type", "refresh_token"),
            ("client_id", &client_id),
            ("refresh_token", &refresh),
        ]),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "old refresh token is dead");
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

/// Registration is open to the Internet: filling the table must not
/// lock the next real connector out, nor cost anyone their grant.
#[tokio::test]
async fn a_full_table_makes_room_by_dropping_an_unused_client() {
    let Some(pool) = connect_pool("oauth").await else {
        return;
    };
    let app = app(pool.clone());
    let user = create_user(&pool, &format!("oauth-{}@mcp.test", Uuid::new_v4()), false).await;
    let tag = Uuid::new_v4();
    let (used, oldest) = (format!("used-{tag}"), format!("fill-{tag}-1"));
    sqlx::query(
        "INSERT INTO oauth_clients (id, name, redirect_uris, created_at)
         SELECT $1, 'x', '{}'::text[], TIMESTAMPTZ '1999-01-01'
         UNION ALL
         SELECT 'fill-' || $2 || '-' || n, 'x', '{}'::text[], TIMESTAMPTZ '2000-01-01' + n * interval '1 s'
         FROM generate_series(1, 500) n",
    )
    .bind(&used)
    .bind(tag.to_string())
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO agent_tokens (user_id, name, token_hash, expires_at, oauth_client_id)
         VALUES ($1, 'x', $2, now() + interval '1 day', $2)",
    )
    .bind(user)
    .bind(&used)
    .execute(&pool)
    .await
    .unwrap();

    // Several at once: none is refused because another took its place.
    tokio::join!(
        register(&app),
        register(&app),
        register(&app),
        register(&app)
    );

    let left: Vec<String> = sqlx::query_scalar("SELECT id FROM oauth_clients WHERE id = ANY($1)")
        .bind(vec![used.clone(), oldest])
        .fetch_all(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM oauth_clients WHERE id LIKE '%' || $1 || '%'")
        .bind(tag.to_string())
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(left, [used]);
}
