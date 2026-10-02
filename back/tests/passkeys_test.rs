//! access/sign-in-without-password — passkeys and new-device approval,
//! through the real middleware, handlers and WebAuthn verification.
//!
//! The authenticator is `webauthn-authenticator-rs`'s software passkey:
//! real key pairs, real signatures over the server's challenges. Two
//! things it cannot do are done by the test "browser", both outside
//! what the signature covers: it cannot store a discoverable credential
//! (the test clears that request and remembers the credential itself),
//! and it does not return the user handle (the test adds it, as a
//! platform authenticator would).

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode, header};
use axum::routing::{get, post};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;
use webauthn_authenticator_rs::WebauthnAuthenticator;
use webauthn_authenticator_rs::softpasskey::SoftPasskey;
use webauthn_rs::prelude::{CreationChallengeResponse, RequestChallengeResponse, Url};
use webauthn_rs_proto::{AllowCredentials, UserVerificationPolicy};

mod common;
use common::{connect_pool, create_user, session};

use devotion_back::api::rest;
use devotion_back::services::auth::AuthState;
use devotion_back::services::passkey_service::PasskeyState;
use devotion_back::services::permission_service::PermissionGraph;
use devotion_back::services::recovery_service;
use devotion_back::services::throttle_service::SignInThrottle;

const KEY: &[u8] = &[9u8; 32];
const ORIGIN: &str = "http://localhost:3334";
const IPHONE_SAFARI: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1";

struct Env {
    pool: PgPool,
    app: Router,
}

async fn setup() -> Option<Env> {
    let pool = connect_pool("passkeys").await?;
    let graph = Arc::new(PermissionGraph::build_from_db(&pool).await.expect("graph"));
    let passkeys = PasskeyState::new("localhost", &[ORIGIN.to_string()]).expect("relying party");
    let app = Router::new()
        .route("/api/auth/recover/options", post(rest::recovery::options))
        .route("/api/auth/recover", post(rest::recovery::complete))
        .route(
            "/api/auth/passkey/options",
            post(rest::passkeys::sign_in_options),
        )
        .route("/api/auth/passkey", post(rest::passkeys::sign_in))
        .route("/api/auth/app-sign-in", post(rest::passkeys::app_sign_in))
        .route(
            "/api/auth/app-sign-in/exchange",
            post(rest::passkeys::app_sign_in_exchange),
        )
        .route(
            "/api/auth/device-requests",
            post(rest::device_requests::create),
        )
        .route(
            "/api/auth/device-requests/collect",
            post(rest::device_requests::collect),
        )
        .route(
            "/api/passkeys",
            get(rest::passkeys::list).post(rest::passkeys::register),
        )
        .route(
            "/api/passkeys/options",
            post(rest::passkeys::registration_options),
        )
        .route(
            "/api/passkeys/step-up",
            post(rest::passkeys::step_up_options),
        )
        .route(
            "/api/passkeys/{id}",
            axum::routing::patch(rest::passkeys::rename).delete(rest::passkeys::remove),
        )
        .route("/api/devices", get(rest::devices::list))
        .route("/api/devices/me", get(rest::devices::me))
        .route("/api/devices/requests", get(rest::device_requests::list))
        .route(
            "/api/devices/requests/{id}/approve",
            post(rest::device_requests::approve),
        )
        .route(
            "/api/devices/requests/{id}/deny",
            post(rest::device_requests::deny),
        )
        .route(
            "/api/blocks/collections",
            post(rest::collections::create_database),
        )
        .route("/api/blocks/{id}", get(rest::blocks::get_block))
        .route("/api/share-tokens", post(rest::share_tokens::create))
        .with_state(pool.clone())
        .layer(axum::middleware::from_fn(
            devotion_back::middleware::auth::caller_identity_middleware,
        ))
        .layer(axum::Extension(AuthState {
            pool: pool.clone(),
            hmac_key: KEY.to_vec(),
        }))
        .layer(axum::Extension(SignInThrottle::default()))
        .layer(axum::Extension(passkeys))
        .layer(axum::Extension(graph))
        .layer(axum::Extension(rest::share_tokens::FrontendOrigin(
            "http://app.test".into(),
        )));
    Some(Env { pool, app })
}

// ------------------------------------------------------------ the "browser"

/// One person's authenticator (a phone's Face ID, a YubiKey).
struct Authenticator {
    inner: WebauthnAuthenticator<SoftPasskey>,
    /// (credential id, user handle) of every credential it created.
    creds: Vec<(Vec<u8>, Vec<u8>)>,
}

impl Authenticator {
    fn new() -> Self {
        // `true`: the soft key claims user verification, as Face ID does.
        Self {
            inner: WebauthnAuthenticator::new(SoftPasskey::new(true)),
            creds: Vec::new(),
        }
    }

    fn create(&mut self, options: &Value) -> Value {
        assert_no_null(options);
        let mut ccr: CreationChallengeResponse = serde_json::from_value(options.clone()).unwrap();
        let sel = ccr
            .public_key
            .authenticator_selection
            .as_mut()
            .expect("authenticator selection");
        assert!(
            sel.require_resident_key,
            "the server asks for a discoverable credential"
        );
        assert_eq!(sel.user_verification, UserVerificationPolicy::Required);
        // The soft key cannot store it; this test remembers it instead.
        sel.require_resident_key = false;
        sel.resident_key = None;
        let user: Vec<u8> = ccr.public_key.user.id.to_vec();
        let reg = self
            .inner
            .do_registration(Url::parse(ORIGIN).unwrap(), ccr)
            .expect("register");
        self.creds.push((reg.raw_id.to_vec(), user));
        serde_json::to_value(&reg).unwrap()
    }

    fn get(&mut self, options: &Value) -> Value {
        assert_no_null(options);
        let mut rcr: RequestChallengeResponse = serde_json::from_value(options.clone()).unwrap();
        assert_eq!(
            rcr.public_key.user_verification,
            UserVerificationPolicy::Required
        );
        let discoverable = rcr.public_key.allow_credentials.is_empty();
        if discoverable {
            rcr.public_key.allow_credentials = self
                .creds
                .iter()
                .map(|(id, _)| AllowCredentials {
                    type_: "public-key".into(),
                    id: id.clone().into(),
                    transports: None,
                })
                .collect();
        }
        let mut cred = self
            .inner
            .do_authentication(Url::parse(ORIGIN).unwrap(), rcr)
            .expect("assert");
        let raw = cred.raw_id.to_vec();
        let handle = self
            .creds
            .iter()
            .find(|(id, _)| *id == raw)
            .unwrap()
            .1
            .clone();
        cred.response.user_handle = Some(handle.into());
        serde_json::to_value(&cred).unwrap()
    }
}

/// Browsers reject `null` where WebAuthn expects an enum or a list
/// (a TypeError before any prompt); the challenge must never carry one.
fn assert_no_null(v: &Value) {
    match v {
        Value::Null => panic!("a WebAuthn challenge carries a null"),
        Value::Array(a) => a.iter().for_each(assert_no_null),
        Value::Object(o) => o.values().for_each(assert_no_null),
        _ => {}
    }
}

// ------------------------------------------------------------ requests

enum As<'a> {
    User(&'a str),
    Device(&'a str),
    Guest(&'a str),
    Nobody,
}

struct Reply {
    status: StatusCode,
    body: Value,
    set_cookie: Option<String>,
}

async fn send(
    env: &Env,
    who: As<'_>,
    method: &str,
    uri: &str,
    body: Option<Value>,
    extra: &[(&str, &str)],
    peer: Option<IpAddr>,
) -> Reply {
    let mut req = Request::builder().method(method).uri(uri);
    match who {
        As::User(token) => req = req.header(header::AUTHORIZATION, format!("Bearer {token}")),
        As::Device(cookie) => {
            req = req
                .header(header::COOKIE, format!("devotion_device={cookie}"))
                .header("x-device", "1")
        }
        As::Guest(token) => req = req.header("x-share-token", token),
        As::Nobody => {}
    }
    for (k, v) in extra {
        req = req.header(*k, *v);
    }
    let mut req = match body {
        Some(b) => req
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(b.to_string()))
            .unwrap(),
        None => req.body(Body::empty()).unwrap(),
    };
    if let Some(ip) = peer {
        req.extensions_mut()
            .insert(ConnectInfo(SocketAddr::new(ip, 40000)));
    }
    let res = env.app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let set_cookie = res
        .headers()
        .get(header::SET_COOKIE)
        .map(|v| v.to_str().unwrap().to_string());
    let bytes = axum::body::to_bytes(res.into_body(), common::MAX_TEST_BODY)
        .await
        .unwrap();
    Reply {
        status,
        body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        set_cookie,
    }
}

async fn call(env: &Env, who: As<'_>, method: &str, uri: &str, body: Option<Value>) -> Reply {
    send(env, who, method, uri, body, &[], None).await
}

async fn fresh_user(pool: &PgPool) -> (Uuid, String) {
    let email = format!("passkey-test-{}@example.test", Uuid::new_v4().simple());
    (create_user(pool, &email, false).await, email)
}

/// A signed-in user holding one registered passkey.
struct Person {
    id: Uuid,
    email: String,
    token: String,
    key: Authenticator,
}

async fn person(env: &Env) -> Person {
    let (id, email) = fresh_user(&env.pool).await;
    let token = session(&env.pool, KEY, id).await.access_token;
    let mut p = Person {
        id,
        email,
        token,
        key: Authenticator::new(),
    };
    add_passkey(env, &mut p, None, "Phone").await;
    p
}

async fn add_passkey(env: &Env, p: &mut Person, step_up: Option<Value>, name: &str) -> Uuid {
    let body = step_up.map(|s| json!({ "stepUp": s }));
    let r = call(
        env,
        As::User(&p.token),
        "POST",
        "/api/passkeys/options",
        body,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let credential = p.key.create(&r.body["data"]["options"]);
    let r = call(
        env,
        As::User(&p.token),
        "POST",
        "/api/passkeys",
        Some(json!({ "ceremonyId": r.body["data"]["ceremonyId"], "credential": credential, "name": name })),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    r.body["data"]["id"].as_str().unwrap().parse().unwrap()
}

/// A fresh step-up proof from `p`'s passkey, for `purpose`.
async fn step_up(env: &Env, p: &mut Person, purpose: Value) -> Value {
    let r = call(
        env,
        As::User(&p.token),
        "POST",
        "/api/passkeys/step-up",
        Some(purpose),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let credential = p.key.get(&r.body["data"]["options"]);
    json!({ "ceremonyId": r.body["data"]["ceremonyId"], "credential": credential })
}

/// A new device asks to be let into `email`'s account.
async fn ask(env: &Env, email: &str) -> (String, i64) {
    let r = send(
        env,
        As::Nobody,
        "POST",
        "/api/auth/device-requests",
        Some(json!({ "email": email })),
        &[("user-agent", IPHONE_SAFARI)],
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let d = &r.body["data"];
    (
        d["secret"].as_str().unwrap().to_string(),
        d["matchNumber"].as_i64().unwrap(),
    )
}

async fn collect(env: &Env, secret: &str) -> Reply {
    call(
        env,
        As::Nobody,
        "POST",
        "/api/auth/device-requests/collect",
        Some(json!({ "secret": secret })),
    )
    .await
}

async fn pending(env: &Env, token: &str) -> Vec<Value> {
    let r = call(env, As::User(token), "GET", "/api/devices/requests", None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body["data"].as_array().unwrap().clone()
}

/// The id of `p`'s newest pending request showing `number`. Read from
/// the database: the approving device is never told the number.
async fn request_id(env: &Env, p: &Person, number: i64) -> Uuid {
    let id: Uuid = sqlx::query_scalar(
        "SELECT id FROM device_requests WHERE user_id = $1 AND match_number = $2 AND status = 'pending'
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(p.id)
    .bind(number as i16)
    .fetch_one(&env.pool)
    .await
    .expect("pending request");
    let list = pending(env, &p.token).await;
    let row = list
        .iter()
        .find(|r| r["id"] == id.to_string())
        .expect("listed to its owner");
    assert!(
        row.get("matchNumber").is_none(),
        "the approver never sees the number: {row}"
    );
    id
}

/// The step-up request that approves `id`, with the number typed.
fn approving(id: Uuid, number: i64) -> Value {
    json!({ "purpose": "approve", "requestId": id, "number": number })
}

fn cookie_value(set_cookie: &str, name: &str) -> String {
    set_cookie
        .split(';')
        .next()
        .unwrap()
        .strip_prefix(&format!("{name}="))
        .unwrap()
        .to_string()
}

async fn audit_count(pool: &PgPool, event: &str, actor: Uuid) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM audit_events WHERE event = $1 AND actor_id = $2")
        .bind(event)
        .bind(actor)
        .fetch_one(pool)
        .await
        .unwrap()
}

// ------------------------------------------------------------ tests

#[tokio::test]
async fn a_passkey_signs_in_without_an_email_and_each_answer_works_once() {
    let Some(env) = setup().await else { return };
    let mut p = person(&env).await;

    let r = call(&env, As::Nobody, "POST", "/api/auth/passkey/options", None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let options = r.body["data"]["options"].clone();
    assert_eq!(
        options["publicKey"]["allowCredentials"],
        json!([]),
        "no account is named"
    );
    assert!(
        options.get("mediation").is_none_or(Value::is_null),
        "{options}"
    );
    let answer =
        json!({ "ceremonyId": r.body["data"]["ceremonyId"], "credential": p.key.get(&options) });

    let r = call(
        &env,
        As::Nobody,
        "POST",
        "/api/auth/passkey",
        Some(answer.clone()),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["user"]["id"], p.id.to_string());
    assert!(r.set_cookie.unwrap().starts_with("refresh_token="));
    let token = r.body["access_token"].as_str().unwrap().to_string();
    let r = call(&env, As::User(&token), "GET", "/api/passkeys", None).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.body["data"][0]["lastUsedAt"].is_string(), "{}", r.body);
    assert_eq!(audit_count(&env.pool, "sign_in", p.id).await, 1);

    // The same answer again: refused (the ceremony is spent).
    let r = call(
        &env,
        As::Nobody,
        "POST",
        "/api/auth/passkey",
        Some(answer.clone()),
    )
    .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.body["error"]["code"], "INVALID_PASSKEY");

    // An old answer under a new challenge: refused (signed the wrong one).
    let r = call(&env, As::Nobody, "POST", "/api/auth/passkey/options", None).await;
    let replay =
        json!({ "ceremonyId": r.body["data"]["ceremonyId"], "credential": answer["credential"] });
    let r = call(&env, As::Nobody, "POST", "/api/auth/passkey", Some(replay)).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);

    // A sign-in challenge is not a step-up: answering it cannot approve.
    let r = call(&env, As::Nobody, "POST", "/api/auth/passkey/options", None).await;
    let options = r.body["data"]["options"].clone();
    let (_secret, number) = ask(&env, &p.email).await;
    let id = request_id(&env, &p, number).await;
    let proof =
        json!({ "ceremonyId": r.body["data"]["ceremonyId"], "credential": p.key.get(&options) });
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        &format!("/api/devices/requests/{id}/approve"),
        Some(json!({ "stepUp": proof, "kind": "trusted" })),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.body);
    assert_eq!(r.body["error"]["code"], "STEP_UP_FAILED");
}

/// access/sign-in-from-app — a passkey sign-in in the system sheet, for
/// the installed app: its one-time code, then the app's trade.
async fn sheet_sign_in(env: &Env, p: &mut Person, challenge: &str) -> Reply {
    let r = call(env, As::Nobody, "POST", "/api/auth/passkey/options", None).await;
    let options = r.body["data"]["options"].clone();
    let body = json!({ "ceremonyId": r.body["data"]["ceremonyId"],
                       "credential": p.key.get(&options), "challenge": challenge });
    call(env, As::Nobody, "POST", "/api/auth/app-sign-in", Some(body)).await
}

async fn trade(env: &Env, code: &str, verifier: &str) -> Reply {
    call(
        env,
        As::Nobody,
        "POST",
        "/api/auth/app-sign-in/exchange",
        Some(json!({ "code": code, "verifier": verifier })),
    )
    .await
}

/// The installed app gets a session only with the code the sheet gave
/// AND the secret behind its challenge; a code works once, a wrong
/// secret spends it, and the sheet itself never gets a session.
#[tokio::test]
async fn the_app_trades_the_sheets_code_and_its_secret_for_a_session_once() {
    let Some(env) = setup().await else { return };
    let mut p = person(&env).await;
    // RFC 7636, appendix B.
    let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    let challenge = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

    let r = sheet_sign_in(&env, &mut p, "not-a-challenge").await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.body);
    assert_eq!(r.body["error"]["code"], "VALIDATION_ERROR_APP_CHALLENGE");

    // A wrong secret spends the code: the right one comes too late.
    let r = sheet_sign_in(&env, &mut p, challenge).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert!(r.set_cookie.is_none(), "the sheet gets no session");
    assert!(r.body["data"].get("access_token").is_none(), "{}", r.body);
    let code = r.body["data"]["code"].as_str().unwrap().to_string();
    let other = "x".repeat(43);
    let r = trade(&env, &code, &other).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{}", r.body);
    assert_eq!(r.body["error"]["code"], "INVALID_APP_SIGN_IN");
    let r = trade(&env, &code, verifier).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(audit_count(&env.pool, "sign_in", p.id).await, 0);

    // The right secret: a session for the app, no cookie; then never again.
    let code = sheet_sign_in(&env, &mut p, challenge).await.body["data"]["code"]
        .as_str()
        .unwrap()
        .to_string();
    let r = trade(&env, &code, verifier).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["user"]["id"], p.id.to_string());
    assert!(r.body["refresh_token"].is_string());
    assert!(r.set_cookie.is_none(), "the app keeps its token itself");
    let token = r.body["access_token"].as_str().unwrap().to_string();
    let r = call(&env, As::User(&token), "GET", "/api/passkeys", None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(audit_count(&env.pool, "sign_in", p.id).await, 1);
    let r = trade(&env, &code, verifier).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED, "a code works once");

    // An unknown code, a malformed secret: nothing.
    let r = trade(&env, "unknown", verifier).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    let code = sheet_sign_in(&env, &mut p, challenge).await.body["data"]["code"]
        .as_str()
        .unwrap()
        .to_string();
    let r = trade(&env, &code, "short").await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_second_passkey_needs_the_first_and_the_last_one_stays() {
    let Some(env) = setup().await else { return };
    let mut p = person(&env).await;

    // A second passkey needs a fresh assertion from the first.
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        "/api/passkeys/options",
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.body["error"]["code"], "STEP_UP_REQUIRED");
    let proof = step_up(&env, &mut p, json!({ "purpose": "add_passkey" })).await;
    let second = add_passkey(&env, &mut p, Some(proof.clone()), "YubiKey").await;
    // That proof is spent.
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        "/api/passkeys/options",
        Some(json!({ "stepUp": proof })),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let list = call(&env, As::User(&p.token), "GET", "/api/passkeys", None)
        .await
        .body["data"]
        .clone();
    assert_eq!(list.as_array().unwrap().len(), 2);
    let first: Uuid = list[0]["id"].as_str().unwrap().parse().unwrap();

    // Someone else's passkey does not exist for me.
    let other = person(&env).await;
    for (method, body) in [("PATCH", Some(json!({ "name": "mine" }))), ("DELETE", None)] {
        let r = call(
            &env,
            As::User(&other.token),
            method,
            &format!("/api/passkeys/{first}"),
            body,
        )
        .await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{method}");
    }
    let r = call(
        &env,
        As::User(&p.token),
        "PATCH",
        &format!("/api/passkeys/{first}"),
        Some(json!({ "name": "iPhone" })),
    )
    .await;
    assert_eq!(r.body["data"]["name"], "iPhone");

    // The last passkey stays: without it only a recovery link gets in.
    let r = call(
        &env,
        As::User(&p.token),
        "DELETE",
        &format!("/api/passkeys/{second}"),
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    let r = call(
        &env,
        As::User(&p.token),
        "DELETE",
        &format!("/api/passkeys/{first}"),
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.body["error"]["code"], "LAST_PASSKEY");
    let list = call(&env, As::User(&p.token), "GET", "/api/passkeys", None)
        .await
        .body["data"]
        .clone();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(audit_count(&env.pool, "passkey_removed", p.id).await, 1);
}

#[tokio::test]
async fn a_trusted_device_approves_a_new_one_which_signs_in_once() {
    let Some(env) = setup().await else { return };
    let mut owner = person(&env).await;
    let mut other = person(&env).await;

    let (secret, number) = ask(&env, &owner.email).await;
    assert!(
        (1000..=9999).contains(&number),
        "four digits, no leading zero: {number}"
    );
    // An unknown account gets the same kind of answer.
    let (ghost_secret, _) = ask(
        &env,
        &format!("nobody-{}@example.test", Uuid::new_v4().simple()),
    )
    .await;
    assert_eq!(
        collect(&env, &secret).await.body["data"]["status"],
        "pending"
    );
    assert_eq!(
        collect(&env, &ghost_secret).await.body["data"]["status"],
        "pending"
    );

    // The owner sees it, with the same number and a coarse description.
    let id = request_id(&env, &owner, number).await;
    let listed = pending(&env, &owner.token).await;
    let row = listed.iter().find(|r| r["id"] == id.to_string()).unwrap();
    assert_eq!(row["description"], "Safari on iPhone");
    // Another account does not.
    assert!(
        pending(&env, &other.token)
            .await
            .iter()
            .all(|r| r["id"] != id.to_string())
    );

    // Another account can neither get a challenge for it, nor decide it.
    let r = call(
        &env,
        As::User(&other.token),
        "POST",
        "/api/passkeys/step-up",
        Some(approving(id, number)),
    )
    .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    let others_proof = step_up(&env, &mut other, json!({ "purpose": "add_passkey" })).await;
    let r = call(
        &env,
        As::User(&other.token),
        "POST",
        &format!("/api/devices/requests/{id}/approve"),
        Some(json!({ "stepUp": others_proof, "kind": "trusted" })),
    )
    .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    let r = call(
        &env,
        As::User(&other.token),
        "POST",
        &format!("/api/devices/requests/{id}/deny"),
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);

    // A step-up for another purpose does not approve.
    let wrong = step_up(&env, &mut owner, json!({ "purpose": "add_passkey" })).await;
    let r = call(
        &env,
        As::User(&owner.token),
        "POST",
        &format!("/api/devices/requests/{id}/approve"),
        Some(json!({ "stepUp": wrong, "kind": "trusted" })),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(
        collect(&env, &secret).await.body["data"]["status"],
        "pending"
    );

    // A malformed description is refused before the Face ID is spent.
    let proof = step_up(&env, &mut owner, approving(id, number)).await;
    let r = call(
        &env,
        As::User(&owner.token),
        "POST",
        &format!("/api/devices/requests/{id}/approve"),
        Some(json!({ "stepUp": proof, "kind": "trusted", "allowedDatabases": [Uuid::new_v4()] })),
    )
    .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.body);
    let r = call(
        &env,
        As::User(&owner.token),
        "POST",
        &format!("/api/devices/requests/{id}/approve"),
        Some(json!({ "stepUp": proof, "kind": "trusted" })),
    )
    .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);

    // The new device collects a session of the owner, once.
    let r = collect(&env, &secret).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["data"]["status"], "approved");
    assert_eq!(r.body["data"]["kind"], "trusted");
    assert_eq!(r.body["data"]["user"]["id"], owner.id.to_string());
    assert!(r.set_cookie.unwrap().starts_with("refresh_token="));
    let new_token = r.body["data"]["access_token"].as_str().unwrap().to_string();
    let devices = call(&env, As::User(&new_token), "GET", "/api/devices", None).await;
    assert_eq!(devices.status, StatusCode::OK);
    let d = devices.body["data"].as_array().unwrap();
    assert!(
        d.iter().any(|x| x["name"] == "Safari on iPhone"
            && x["kind"] == "trusted"
            && x["status"] == "paired"),
        "{d:?}"
    );
    let again = collect(&env, &secret).await;
    assert_eq!(again.body["data"]["status"], "closed");
    assert!(again.set_cookie.is_none());

    // Decided: gone from the list, cannot be decided again.
    assert!(
        pending(&env, &owner.token)
            .await
            .iter()
            .all(|r| r["id"] != id.to_string())
    );
    let r = call(
        &env,
        As::User(&owner.token),
        "POST",
        &format!("/api/devices/requests/{id}/deny"),
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);

    assert_eq!(
        audit_count(&env.pool, "device_requested", owner.id).await,
        1
    );
    assert_eq!(
        audit_count(&env.pool, "device_request_approved", owner.id).await,
        1
    );
    assert_eq!(audit_count(&env.pool, "device_paired", owner.id).await, 1);
}

#[tokio::test]
async fn denied_and_expired_requests_give_nothing() {
    let Some(env) = setup().await else { return };
    let mut owner = person(&env).await;

    let (denied, n1) = ask(&env, &owner.email).await;
    let id1 = request_id(&env, &owner, n1).await;
    let r = call(
        &env,
        As::User(&owner.token),
        "POST",
        &format!("/api/devices/requests/{id1}/deny"),
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert_eq!(
        collect(&env, &denied).await.body["data"]["status"],
        "closed"
    );
    let r = call(
        &env,
        As::User(&owner.token),
        "POST",
        "/api/passkeys/step-up",
        Some(approving(id1, n1)),
    )
    .await;
    assert_eq!(
        r.status,
        StatusCode::NOT_FOUND,
        "a denied request cannot be approved"
    );
    assert_eq!(
        audit_count(&env.pool, "device_request_denied", owner.id).await,
        1
    );

    // Approved, but collected too late: nothing.
    let (late, n2) = ask(&env, &owner.email).await;
    let id2 = request_id(&env, &owner, n2).await;
    let proof = step_up(&env, &mut owner, approving(id2, n2)).await;
    let r = call(
        &env,
        As::User(&owner.token),
        "POST",
        &format!("/api/devices/requests/{id2}/approve"),
        Some(json!({ "stepUp": proof, "kind": "trusted" })),
    )
    .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    sqlx::query(
        "UPDATE device_requests SET expires_at = now() - interval '1 second' WHERE id = $1",
    )
    .bind(id2)
    .execute(&env.pool)
    .await
    .unwrap();
    let r = collect(&env, &late).await;
    assert_eq!(r.body["data"]["status"], "closed");
    assert!(r.set_cookie.is_none());

    // Expired while pending: invisible, and cannot be approved.
    let (_, n3) = ask(&env, &owner.email).await;
    let id3 = request_id(&env, &owner, n3).await;
    let proof = step_up(&env, &mut owner, approving(id3, n3)).await;
    sqlx::query(
        "UPDATE device_requests SET expires_at = now() - interval '1 second' WHERE id = $1",
    )
    .bind(id3)
    .execute(&env.pool)
    .await
    .unwrap();
    assert!(
        pending(&env, &owner.token)
            .await
            .iter()
            .all(|r| r["id"] != id3.to_string())
    );
    let r = call(
        &env,
        As::User(&owner.token),
        "POST",
        &format!("/api/devices/requests/{id3}/approve"),
        Some(json!({ "stepUp": proof, "kind": "trusted" })),
    )
    .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);

    // An unknown secret looks like any closed request.
    assert_eq!(
        collect(&env, "not-a-secret").await.body["data"]["status"],
        "closed"
    );
}

#[tokio::test]
async fn restricted_devices_and_guests_never_approve() {
    let Some(env) = setup().await else { return };
    let mut owner = person(&env).await;
    let r = call(
        &env,
        As::User(&owner.token),
        "POST",
        "/api/blocks/collections",
        Some(json!({})),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let groceries: Uuid = r.body["data"]["id"].as_str().unwrap().parse().unwrap();

    // Approve a wall as restricted, on the usual allowlist.
    let (secret, n) = ask(&env, &owner.email).await;
    let id = request_id(&env, &owner, n).await;
    let proof = step_up(&env, &mut owner, approving(id, n)).await;
    let r = call(
        &env,
        As::User(&owner.token),
        "POST",
        &format!("/api/devices/requests/{id}/approve"),
        Some(json!({ "stepUp": proof, "kind": "restricted", "name": "Kitchen wall", "allowedDatabases": [groceries] })),
    )
    .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    let r = collect(&env, &secret).await;
    assert_eq!(r.body["data"]["kind"], "restricted", "{}", r.body);
    assert!(
        r.body["data"].get("access_token").is_none(),
        "a wall never gets a session"
    );
    let cookie = cookie_value(&r.set_cookie.unwrap(), "devotion_device");
    let me = call(&env, As::Device(&cookie), "GET", "/api/devices/me", None).await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.body["data"]["name"], "Kitchen wall");
    let r = call(
        &env,
        As::Device(&cookie),
        "GET",
        &format!("/api/blocks/{groceries}"),
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);

    // A new request for the same account: the wall sees and decides nothing.
    let (secret2, n2) = ask(&env, &owner.email).await;
    let id2 = request_id(&env, &owner, n2).await;
    for (method, uri, body) in [
        ("GET", "/api/devices/requests".to_string(), None),
        (
            "POST",
            format!("/api/devices/requests/{id2}/approve"),
            Some(json!({ "stepUp": { "ceremonyId": "x", "credential": {} }, "kind": "trusted" })),
        ),
        ("POST", format!("/api/devices/requests/{id2}/deny"), None),
        (
            "POST",
            "/api/passkeys/step-up".to_string(),
            Some(approving(id2, n2)),
        ),
        ("GET", "/api/passkeys".to_string(), None),
    ] {
        let r = call(&env, As::Device(&cookie), method, &uri, body).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "device {method} {uri}");
    }

    // A share-link guest neither.
    let r = call(
        &env,
        As::User(&owner.token),
        "POST",
        "/api/share-tokens",
        Some(json!({ "objectId": groceries, "expiresInSeconds": 3600 })),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let guest = r.body["data"]["url"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap()
        .to_string();
    for (method, uri) in [
        ("GET", "/api/devices/requests".to_string()),
        ("POST", format!("/api/devices/requests/{id2}/deny")),
    ] {
        let r = call(&env, As::Guest(&guest), method, &uri, None).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "guest {method} {uri}");
    }
    assert_eq!(
        collect(&env, &secret2).await.body["data"]["status"],
        "pending",
        "still undecided"
    );
}

#[tokio::test]
async fn the_approver_types_the_number_and_three_wrong_ones_close_the_request() {
    let Some(env) = setup().await else { return };
    let mut owner = person(&env).await;
    let other = person(&env).await;
    let (secret, number) = ask(&env, &owner.email).await;
    let id = request_id(&env, &owner, number).await;
    let wrong = if number == 9999 { 1000 } else { number + 1 };
    let step_up_with = |token: String, n: i64| {
        let env = &env;
        async move {
            call(
                env,
                As::User(&token),
                "POST",
                "/api/passkeys/step-up",
                Some(approving(id, n)),
            )
            .await
        }
    };

    // No number, no challenge.
    let r = call(
        &env,
        As::User(&owner.token),
        "POST",
        "/api/passkeys/step-up",
        Some(json!({ "purpose": "approve", "requestId": id })),
    )
    .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.body);

    // Another account's tries are a 404 and cost the owner nothing.
    for _ in 0..3 {
        assert_eq!(
            step_up_with(other.token.clone(), wrong).await.status,
            StatusCode::NOT_FOUND
        );
    }

    // Two wrong numbers: refused (a 403, never a sign-out), still waiting.
    for _ in 0..2 {
        let r = step_up_with(owner.token.clone(), wrong).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.body);
        assert_eq!(r.body["error"]["code"], "WRONG_APPROVAL_NUMBER");
        assert!(r.body["data"].is_null(), "no challenge for a wrong number");
    }
    assert_eq!(
        collect(&env, &secret).await.body["data"]["status"],
        "pending"
    );
    // The right one still works before the last try.
    let early = step_up(&env, &mut owner, approving(id, number)).await;

    // The third wrong one closes the request for good.
    let r = step_up_with(owner.token.clone(), wrong).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.body);
    assert_eq!(r.body["error"]["code"], "APPROVAL_NUMBER_EXHAUSTED");
    assert_eq!(
        collect(&env, &secret).await.body["data"]["status"],
        "closed"
    );
    assert!(
        pending(&env, &owner.token)
            .await
            .iter()
            .all(|r| r["id"] != id.to_string())
    );
    // Even the right number now gets nothing, and neither does the
    // challenge handed out before the request closed.
    assert_eq!(
        step_up_with(owner.token.clone(), number).await.status,
        StatusCode::NOT_FOUND
    );
    let r = call(
        &env,
        As::User(&owner.token),
        "POST",
        &format!("/api/devices/requests/{id}/approve"),
        Some(json!({ "stepUp": early, "kind": "trusted" })),
    )
    .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.body);
    assert_eq!(
        audit_count(&env.pool, "device_request_denied", owner.id).await,
        1
    );

    // A fresh request starts with a fresh budget and approves normally.
    let (secret2, n2) = ask(&env, &owner.email).await;
    let id2 = request_id(&env, &owner, n2).await;
    let proof = step_up(&env, &mut owner, approving(id2, n2)).await;
    let r = call(
        &env,
        As::User(&owner.token),
        "POST",
        &format!("/api/devices/requests/{id2}/approve"),
        Some(json!({ "stepUp": proof, "kind": "trusted" })),
    )
    .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    assert_eq!(
        collect(&env, &secret2).await.body["data"]["status"],
        "approved"
    );
}

#[tokio::test]
async fn asking_is_throttled_per_account_and_per_address() {
    let Some(env) = setup().await else { return };
    let email = format!("target-{}@example.test", Uuid::new_v4().simple());
    let ask_as = |email: String, ip: IpAddr| {
        let env = &env;
        async move {
            send(
                env,
                As::Nobody,
                "POST",
                "/api/auth/device-requests",
                Some(json!({ "email": email })),
                &[],
                Some(ip),
            )
            .await
            .status
        }
    };
    let ip_a = IpAddr::V4(Ipv4Addr::new(203, 0, 113, rand_octet()));
    for _ in 0..5 {
        assert_eq!(ask_as(email.clone(), ip_a).await, StatusCode::OK);
    }
    // The account's budget is spent, from any address.
    let ip_b = IpAddr::V4(Ipv4Addr::new(198, 51, 100, rand_octet()));
    assert_eq!(
        ask_as(email.clone(), ip_b).await,
        StatusCode::TOO_MANY_REQUESTS
    );

    // One address asking for many accounts runs out too.
    let ip_c = IpAddr::V4(Ipv4Addr::new(192, 0, 2, rand_octet()));
    let mut refused = false;
    for i in 0..25 {
        if ask_as(
            format!("spray-{i}-{}@example.test", Uuid::new_v4().simple()),
            ip_c,
        )
        .await
            == StatusCode::TOO_MANY_REQUESTS
        {
            refused = true;
            break;
        }
    }
    assert!(refused, "an address cannot open unlimited requests");
}

fn rand_octet() -> u8 {
    (Uuid::new_v4().as_u128() % 250) as u8 + 1
}

#[tokio::test]
async fn a_refused_new_passkey_is_a_403_not_a_sign_out() {
    let Some(env) = setup().await else { return };
    let (id, _) = fresh_user(&env.pool).await;
    let token = session(&env.pool, KEY, id).await.access_token;
    let mut key = Authenticator::new();
    let r = call(
        &env,
        As::User(&token),
        "POST",
        "/api/passkeys/options",
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let credential = key.create(&r.body["data"]["options"]);

    // A 401 here would make the app drop a perfectly valid session.
    let bad = json!({ "ceremonyId": "made-up", "credential": credential, "name": "Laptop" });
    let res = call(&env, As::User(&token), "POST", "/api/passkeys", Some(bad)).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN);
    assert_eq!(res.body["error"]["code"], "INVALID_PASSKEY");

    let good = json!({ "ceremonyId": r.body["data"]["ceremonyId"], "credential": credential, "name": "Laptop" });
    let res = call(&env, As::User(&token), "POST", "/api/passkeys", Some(good)).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
}

// ------------------------------------------------------------ recovery

/// Mint a recovery link for `email` the way `devotion-server recover`
/// does, and return its secret.
async fn recovery_token(env: &Env, email: &str) -> String {
    let link = recovery_service::issue(&env.pool, KEY, email, ORIGIN)
        .await
        .expect("issue link");
    assert!(
        link.url.starts_with(&format!("{ORIGIN}/recover?token=")),
        "{}",
        link.url
    );
    link.url.split("token=").nth(1).unwrap().to_string()
}

async fn recover_options(env: &Env, token: &str) -> Reply {
    call(
        env,
        As::Nobody,
        "POST",
        "/api/auth/recover/options",
        Some(json!({ "token": token })),
    )
    .await
}

async fn recover_finish(env: &Env, key: &mut Authenticator, started: &Reply) -> Reply {
    let credential = key.create(&started.body["data"]["options"]);
    send(
        env,
        As::Nobody,
        "POST",
        "/api/auth/recover",
        Some(json!({ "ceremonyId": started.body["data"]["ceremonyId"], "credential": credential })),
        &[("user-agent", IPHONE_SAFARI)],
        None,
    )
    .await
}

#[tokio::test]
async fn a_recovery_link_registers_a_new_passkey_and_works_once() {
    let Some(env) = setup().await else { return };
    let p = person(&env).await;
    let token = recovery_token(&env, &p.email.to_uppercase()).await;

    // Two tabs open the link before either finishes.
    let first = recover_options(&env, &token).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!(first.body["data"]["email"], p.email);
    let second = recover_options(&env, &token).await;
    assert_eq!(second.status, StatusCode::OK, "{}", second.body);

    let mut new_key = Authenticator::new();
    let r = recover_finish(&env, &mut new_key, &first).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    assert_eq!(r.body["user"]["id"], p.id.to_string());
    assert!(r.set_cookie.unwrap().starts_with("refresh_token="));
    let recovered = r.body["access_token"].as_str().unwrap().to_string();

    // Signed in, as a trusted device, with the old passkey kept.
    let r = call(&env, As::User(&recovered), "GET", "/api/passkeys", None).await;
    assert_eq!(r.body["data"].as_array().unwrap().len(), 2, "{}", r.body);
    let r = call(&env, As::User(&recovered), "GET", "/api/devices", None).await;
    let d = r.body["data"].as_array().unwrap();
    assert!(
        d.iter().any(|x| x["name"] == "Safari on iPhone"
            && x["kind"] == "trusted"
            && x["status"] == "paired"),
        "{d:?}"
    );
    assert_eq!(audit_count(&env.pool, "recovery_link_used", p.id).await, 1);
    assert_eq!(audit_count(&env.pool, "sign_in", p.id).await, 1);

    // The new passkey signs in on its own.
    let r = call(&env, As::Nobody, "POST", "/api/auth/passkey/options", None).await;
    let answer = json!({ "ceremonyId": r.body["data"]["ceremonyId"], "credential": new_key.get(&r.body["data"]["options"]) });
    let r = call(&env, As::Nobody, "POST", "/api/auth/passkey", Some(answer)).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["user"]["id"], p.id.to_string());

    // The link is spent: the other tab, and any later visit, get nothing.
    let r = recover_finish(&env, &mut Authenticator::new(), &second).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{}", r.body);
    assert_eq!(r.body["error"]["code"], "INVALID_RECOVERY_LINK");
    let r = recover_options(&env, &token).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.body["error"]["code"], "INVALID_RECOVERY_LINK");
    assert_eq!(audit_count(&env.pool, "recovery_link_used", p.id).await, 1);
}

#[tokio::test]
async fn an_unknown_replaced_or_expired_recovery_link_opens_nothing() {
    let Some(env) = setup().await else { return };
    let (id, email) = fresh_user(&env.pool).await;

    let r = recover_options(&env, "not-a-link").await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.body["error"]["code"], "INVALID_RECOVERY_LINK");

    // A newer link voids the older one.
    let older = recovery_token(&env, &email).await;
    let newer = recovery_token(&env, &email).await;
    assert_eq!(
        recover_options(&env, &older).await.status,
        StatusCode::UNAUTHORIZED
    );

    // A link that expires between opening and finishing gives nothing.
    let started = recover_options(&env, &newer).await;
    assert_eq!(started.status, StatusCode::OK, "{}", started.body);
    sqlx::query(
        "UPDATE recovery_links SET expires_at = now() - interval '1 second' WHERE user_id = $1",
    )
    .bind(id)
    .execute(&env.pool)
    .await
    .unwrap();
    let r = recover_finish(&env, &mut Authenticator::new(), &started).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{}", r.body);
    assert_eq!(
        recover_options(&env, &newer).await.status,
        StatusCode::UNAUTHORIZED
    );
    let (passkeys,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM passkeys WHERE user_id = $1")
        .bind(id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(passkeys, 0);

    // No account, no link.
    let missing = format!("nobody-{}@example.test", Uuid::new_v4().simple());
    assert!(
        recovery_service::issue(&env.pool, KEY, &missing, ORIGIN)
            .await
            .is_err()
    );
}
