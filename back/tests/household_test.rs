//! access/manage-household — inviting, joining with a passkey, approving
//! and removing members, through the real middleware, handlers and
//! WebAuthn verification (software authenticator, as in
//! `passkeys_test`), with one long-lived permission graph like the
//! server's, so removal is checked against the in-memory mirror.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode, header};
use axum::routing::{delete, get, post};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;
use webauthn_authenticator_rs::WebauthnAuthenticator;
use webauthn_authenticator_rs::softpasskey::SoftPasskey;
use webauthn_rs::prelude::{CreationChallengeResponse, RequestChallengeResponse, Url};
use webauthn_rs_proto::AllowCredentials;

mod common;
use common::{connect_pool, create_user, session};

use devotion_back::api::rest;
use devotion_back::services::auth::AuthState;
use devotion_back::services::passkey_service::PasskeyState;
use devotion_back::services::permission_service::PermissionGraph;
use devotion_back::services::throttle_service::SignInThrottle;

const KEY: &[u8] = &[13u8; 32];
const ORIGIN: &str = "http://localhost:3334";
const IPHONE_SAFARI: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1";

struct Env {
    pool: PgPool,
    app: Router,
}

async fn setup() -> Option<Env> {
    let pool = connect_pool("household").await?;
    let graph = Arc::new(PermissionGraph::build_from_db(&pool).await.expect("graph"));
    let passkeys = PasskeyState::new("localhost", &[ORIGIN.to_string()]).expect("relying party");
    let app = Router::new()
        .route(
            "/api/auth/join/options",
            post(rest::household::join_options),
        )
        .route("/api/auth/join", post(rest::household::join))
        .route("/api/auth/join/collect", post(rest::household::collect))
        .route("/api/household/members", get(rest::household::list_members))
        .route(
            "/api/household/members/{user_id}",
            delete(rest::household::remove_member),
        )
        .route(
            "/api/household/invitations",
            get(rest::household::list_invitations).post(rest::household::invite),
        )
        .route(
            "/api/household/invitations/{id}",
            delete(rest::household::revoke_invitation),
        )
        .route(
            "/api/household/invitations/{id}/approve",
            post(rest::household::approve),
        )
        .route(
            "/api/household/invitations/{id}/deny",
            post(rest::household::deny),
        )
        .route(
            "/api/auth/passkey/options",
            post(rest::passkeys::sign_in_options),
        )
        .route("/api/auth/passkey", post(rest::passkeys::sign_in))
        .route(
            "/api/auth/device-requests",
            post(rest::device_requests::create),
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
            "/api/devices",
            get(rest::devices::list).post(rest::devices::create),
        )
        .route("/api/devices/pair", post(rest::devices::pair))
        .route("/api/devices/me", get(rest::devices::me))
        .route(
            "/api/devices/requests/{id}/approve",
            post(rest::device_requests::approve),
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

/// One person's authenticator. See `passkeys_test` for the two things
/// the test does that a platform authenticator would do itself.
struct Authenticator {
    inner: WebauthnAuthenticator<SoftPasskey>,
    creds: Vec<(Vec<u8>, Vec<u8>)>,
}

impl Authenticator {
    fn new() -> Self {
        Self {
            inner: WebauthnAuthenticator::new(SoftPasskey::new(true)),
            creds: Vec::new(),
        }
    }

    fn create(&mut self, options: &Value) -> Value {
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
        let mut rcr: RequestChallengeResponse = serde_json::from_value(options.clone()).unwrap();
        if rcr.public_key.allow_credentials.is_empty() {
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
    peer: Option<IpAddr>,
) -> Reply {
    let mut req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::USER_AGENT, IPHONE_SAFARI);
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
    send(env, who, method, uri, body, None).await
}

fn unique_email(tag: &str) -> String {
    format!("household-{tag}-{}@example.test", Uuid::new_v4().simple())
}

/// A signed-in account holding one passkey.
struct Person {
    id: Uuid,
    email: String,
    token: String,
    key: Authenticator,
}

async fn person(env: &Env, is_admin: bool) -> Person {
    let email = unique_email("user");
    let id = create_user(&env.pool, &email, is_admin).await;
    let token = session(&env.pool, KEY, id).await.access_token;
    let mut p = Person {
        id,
        email,
        token,
        key: Authenticator::new(),
    };
    let r = call(
        env,
        As::User(&p.token),
        "POST",
        "/api/passkeys/options",
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let credential = p.key.create(&r.body["data"]["options"]);
    let r = call(
        env,
        As::User(&p.token),
        "POST",
        "/api/passkeys",
        Some(json!({ "ceremonyId": r.body["data"]["ceremonyId"], "credential": credential, "name": "Phone" })),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    p
}

/// The admin adds someone; returns (invitation id, code).
async fn invite(env: &Env, admin: &Person, name: &str, email: &str) -> (Uuid, String) {
    let r = call(
        env,
        As::User(&admin.token),
        "POST",
        "/api/household/invitations",
        Some(json!({ "name": name, "email": email })),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let url = r.body["data"]["joinUrl"].as_str().unwrap();
    assert!(url.starts_with("http://app.test/join?code="), "{url}");
    let code = url.rsplit('=').next().unwrap().to_string();
    (
        r.body["data"]["invitation"]["id"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap(),
        code,
    )
}

/// The invited person registers a passkey on their device; returns
/// (poll secret, number shown).
async fn join(env: &Env, key: &mut Authenticator, code: &str) -> (String, i64) {
    let r = call(
        env,
        As::Nobody,
        "POST",
        "/api/auth/join/options",
        Some(json!({ "code": code })),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let mut credential = key.create(&r.body["data"]["options"]);
    // access/enforce-encryption-tiers — what the joining browser reports
    // of its authenticator waits with the request until the approval.
    credential["authenticatorAttachment"] = json!("platform");
    credential["response"]["transports"] = json!(["internal", "hybrid"]);
    let r = call(
        env,
        As::Nobody,
        "POST",
        "/api/auth/join",
        Some(json!({ "ceremonyId": r.body["data"]["ceremonyId"], "credential": credential })),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    (
        r.body["data"]["secret"].as_str().unwrap().to_string(),
        r.body["data"]["matchNumber"].as_i64().unwrap(),
    )
}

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

fn approving(id: Uuid, number: i64) -> Value {
    json!({ "purpose": "approve_member", "requestId": id, "number": number })
}

async fn collect(env: &Env, secret: &str) -> Reply {
    call(
        env,
        As::Nobody,
        "POST",
        "/api/auth/join/collect",
        Some(json!({ "secret": secret })),
    )
    .await
}

/// The whole way in; returns the new member, signed in on the device
/// they joined from, with the passkey they registered.
async fn join_member(env: &Env, admin: &mut Person, name: &str) -> (Person, String) {
    let email = unique_email("joiner");
    let invited_email = email.clone();
    let (id, code) = invite(env, admin, name, &email).await;
    let mut key = Authenticator::new();
    let (secret, number) = join(env, &mut key, &code).await;
    let proof = step_up(env, admin, approving(id, number)).await;
    let r = call(
        env,
        As::User(&admin.token),
        "POST",
        &format!("/api/household/invitations/{id}/approve"),
        Some(json!({ "stepUp": proof })),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let r = collect(env, &secret).await;
    assert_eq!(r.body["data"]["status"], "approved", "{}", r.body);
    let member = Person {
        id: r.body["data"]["user"]["id"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap(),
        email: invited_email,
        token: r.body["data"]["access_token"].as_str().unwrap().to_string(),
        key,
    };
    let reported: (Option<String>, Option<Vec<String>>) =
        sqlx::query_as("SELECT attachment, transports FROM passkeys WHERE user_id = $1")
            .bind(member.id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(
        reported,
        (
            Some("platform".to_string()),
            Some(vec!["internal".to_string(), "hybrid".to_string()])
        ),
        "the member's passkey keeps how it is reached"
    );
    (member, secret)
}

async fn passkey_sign_in(env: &Env, key: &mut Authenticator) -> Reply {
    let r = call(env, As::Nobody, "POST", "/api/auth/passkey/options", None).await;
    let answer = json!({ "ceremonyId": r.body["data"]["ceremonyId"], "credential": key.get(&r.body["data"]["options"]) });
    call(env, As::Nobody, "POST", "/api/auth/passkey", Some(answer)).await
}

async fn audit_count(pool: &PgPool, event: &str, actor: Uuid) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM audit_events WHERE event = $1 AND actor_id = $2")
        .bind(event)
        .bind(actor)
        .fetch_one(pool)
        .await
        .unwrap()
}

fn has_member(list: &Value, id: Uuid) -> bool {
    list.as_array()
        .unwrap()
        .iter()
        .any(|m| m["id"] == id.to_string())
}

// ------------------------------------------------------------ tests

#[tokio::test]
async fn an_invited_person_joins_with_their_own_passkey_once_approved() {
    let Some(env) = setup().await else { return };
    let mut admin = person(&env, true).await;
    let email = unique_email("lina");
    let (id, code) = invite(&env, &admin, "Lina", &email).await;

    // One open invitation per email, and never an existing account's.
    let r = call(
        &env,
        As::User(&admin.token),
        "POST",
        "/api/household/invitations",
        Some(json!({ "name": "Lina", "email": email.to_uppercase() })),
    )
    .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.body);

    // The person opens the link on their own device.
    let mut key = Authenticator::new();
    let r = call(
        &env,
        As::Nobody,
        "POST",
        "/api/auth/join/options",
        Some(json!({ "code": code })),
    )
    .await;
    assert_eq!(r.body["data"]["name"], "Lina");
    assert_eq!(r.body["data"]["email"], email);
    let credential = key.create(&r.body["data"]["options"]);
    let r = call(
        &env,
        As::Nobody,
        "POST",
        "/api/auth/join",
        Some(json!({ "ceremonyId": r.body["data"]["ceremonyId"], "credential": credential })),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let secret = r.body["data"]["secret"].as_str().unwrap().to_string();
    let number = r.body["data"]["matchNumber"].as_i64().unwrap();
    assert!((1000..=9999).contains(&number));

    // The code worked once.
    let r = call(
        &env,
        As::Nobody,
        "POST",
        "/api/auth/join/options",
        Some(json!({ "code": code })),
    )
    .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.body["error"]["code"], "INVALID_INVITATION");

    // No account yet: the device waits, the person cannot sign in.
    assert_eq!(
        collect(&env, &secret).await.body["data"]["status"],
        "pending"
    );
    assert_eq!(
        passkey_sign_in(&env, &mut key).await.status,
        StatusCode::UNAUTHORIZED
    );

    // The admin sees the request, never the number.
    let r = call(
        &env,
        As::User(&admin.token),
        "GET",
        "/api/household/invitations",
        None,
    )
    .await;
    let row = r.body["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == id.to_string())
        .unwrap()
        .clone();
    assert_eq!(row["state"], "requested");
    assert_eq!(row["description"], "Safari on iPhone");
    assert!(row.get("matchNumber").is_none(), "{row}");

    // Wrong number: no challenge. Right number: approve.
    let wrong = if number == 9999 { 1000 } else { number + 1 };
    let r = call(
        &env,
        As::User(&admin.token),
        "POST",
        "/api/passkeys/step-up",
        Some(approving(id, wrong)),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.body["error"]["code"], "WRONG_APPROVAL_NUMBER");
    let proof = step_up(&env, &mut admin, approving(id, number)).await;
    let r = call(
        &env,
        As::User(&admin.token),
        "POST",
        &format!("/api/household/invitations/{id}/approve"),
        Some(json!({ "stepUp": proof.clone() })),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let member: Uuid = r.body["data"]["id"].as_str().unwrap().parse().unwrap();
    // Decided once.
    let r = call(
        &env,
        As::User(&admin.token),
        "POST",
        &format!("/api/household/invitations/{id}/approve"),
        Some(json!({ "stepUp": proof })),
    )
    .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);

    // The device collects a session of the new account, once.
    let r = collect(&env, &secret).await;
    assert_eq!(r.body["data"]["status"], "approved", "{}", r.body);
    assert_eq!(r.body["data"]["user"]["id"], member.to_string());
    assert!(r.set_cookie.unwrap().starts_with("refresh_token="));
    let token = r.body["data"]["access_token"].as_str().unwrap().to_string();
    assert_eq!(
        collect(&env, &secret).await.body["data"]["status"],
        "closed"
    );

    // The new member sees the household, with their name.
    let r = call(
        &env,
        As::User(&token),
        "GET",
        "/api/household/members",
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    let me = r.body["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == member.to_string())
        .unwrap()
        .clone();
    assert_eq!(me["name"], "Lina");
    assert_eq!(me["isAdmin"], false);
    let in_household: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM group_members gm JOIN groups g ON g.id = gm.group_id WHERE g.name = 'foyer' AND gm.user_id = $1)",
    )
    .bind(member)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(in_household);

    // Later, anywhere: the passkey registered while joining signs in.
    let r = passkey_sign_in(&env, &mut key).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["user"]["id"], member.to_string());
    // The sign-in says who is signed in, by name (the account menu).
    assert_eq!(r.body["user"]["name"], "Lina");

    // The account's email is taken now.
    let r = call(
        &env,
        As::User(&admin.token),
        "POST",
        "/api/household/invitations",
        Some(json!({ "name": "Lina", "email": email })),
    )
    .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);

    for event in ["member_invited", "member_approved"] {
        assert_eq!(audit_count(&env.pool, event, admin.id).await, 1, "{event}");
    }
    let requested: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_events WHERE event = 'member_join_requested' AND details->>'invitationId' = $1",
    )
    .bind(id.to_string())
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(requested, 1);
}

#[tokio::test]
async fn only_an_administrator_manages_and_approvals_do_not_cross() {
    let Some(env) = setup().await else { return };
    let mut admin = person(&env, true).await;
    let member = person(&env, false).await;
    let (id, code) = invite(&env, &admin, "Sam", &unique_email("sam")).await;
    let mut key = Authenticator::new();
    let (secret, number) = join(&env, &mut key, &code).await;

    // A member sees the household but manages nothing.
    let r = call(
        &env,
        As::User(&member.token),
        "GET",
        "/api/household/members",
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(has_member(&r.body["data"], admin.id));
    for (method, uri, body) in [
        ("GET", "/api/household/invitations".to_string(), None),
        (
            "POST",
            "/api/household/invitations".to_string(),
            Some(json!({ "name": "X", "email": unique_email("x") })),
        ),
        ("DELETE", format!("/api/household/invitations/{id}"), None),
        (
            "POST",
            format!("/api/household/invitations/{id}/deny"),
            None,
        ),
        (
            "DELETE",
            format!("/api/household/members/{}", admin.id),
            None,
        ),
        (
            "POST",
            "/api/passkeys/step-up".to_string(),
            Some(approving(id, number)),
        ),
    ] {
        let r = call(&env, As::User(&member.token), method, &uri, body).await;
        assert_eq!(
            r.status,
            StatusCode::FORBIDDEN,
            "{method} {uri}: {}",
            r.body
        );
        assert_eq!(
            r.body["error"]["code"],
            "INSUFFICIENT_ROLE_TO_MANAGE_HOUSEHOLD"
        );
    }

    // Nobody, and a share-link guest, see nothing.
    let r = call(
        &env,
        As::User(&member.token),
        "POST",
        "/api/blocks/collections",
        Some(json!({})),
    )
    .await;
    let db: Uuid = r.body["data"]["id"].as_str().unwrap().parse().unwrap();
    let r = call(
        &env,
        As::User(&member.token),
        "POST",
        "/api/share-tokens",
        Some(json!({ "objectId": db, "expiresInSeconds": 3600 })),
    )
    .await;
    let guest = r.body["data"]["url"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap()
        .to_string();
    for who in [As::Nobody, As::Guest(&guest)] {
        let r = call(&env, who, "GET", "/api/household/members", None).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    }

    // A step-up for something else does not approve a member...
    let other = step_up(&env, &mut admin, json!({ "purpose": "add_passkey" })).await;
    let r = call(
        &env,
        As::User(&admin.token),
        "POST",
        &format!("/api/household/invitations/{id}/approve"),
        Some(json!({ "stepUp": other })),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.body["error"]["code"], "STEP_UP_FAILED");
    // ...and a member approval does not approve a new-device request.
    let r = call(
        &env,
        As::Nobody,
        "POST",
        "/api/auth/device-requests",
        Some(json!({ "email": admin.email })),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    let proof = step_up(&env, &mut admin, approving(id, number)).await;
    let device_request: Uuid =
        sqlx::query_scalar("SELECT id FROM device_requests WHERE user_id = $1")
            .bind(admin.id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    let r = call(
        &env,
        As::User(&admin.token),
        "POST",
        &format!("/api/devices/requests/{device_request}/approve"),
        Some(json!({ "stepUp": proof, "kind": "trusted" })),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.body);
    assert_eq!(r.body["error"]["code"], "STEP_UP_FAILED");
    assert_eq!(
        collect(&env, &secret).await.body["data"]["status"],
        "pending"
    );

    // Denied: the device learns it is over, the code stays spent.
    let r = call(
        &env,
        As::User(&admin.token),
        "POST",
        &format!("/api/household/invitations/{id}/deny"),
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert_eq!(
        collect(&env, &secret).await.body["data"]["status"],
        "closed"
    );
    assert_eq!(
        passkey_sign_in(&env, &mut key).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        audit_count(&env.pool, "member_join_denied", admin.id).await,
        1
    );
}

#[tokio::test]
async fn three_wrong_numbers_close_a_join_request() {
    let Some(env) = setup().await else { return };
    let admin = person(&env, true).await;
    let (id, code) = invite(&env, &admin, "Noa", &unique_email("noa")).await;
    let mut key = Authenticator::new();
    let (secret, number) = join(&env, &mut key, &code).await;
    let wrong = if number == 9999 { 1000 } else { number + 1 };
    for expected in [
        "WRONG_APPROVAL_NUMBER",
        "WRONG_APPROVAL_NUMBER",
        "APPROVAL_NUMBER_EXHAUSTED",
    ] {
        let r = call(
            &env,
            As::User(&admin.token),
            "POST",
            "/api/passkeys/step-up",
            Some(approving(id, wrong)),
        )
        .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN);
        assert_eq!(r.body["error"]["code"], expected);
    }
    let r = call(
        &env,
        As::User(&admin.token),
        "POST",
        "/api/passkeys/step-up",
        Some(approving(id, number)),
    )
    .await;
    assert_eq!(
        r.status,
        StatusCode::NOT_FOUND,
        "closed, even with the right number"
    );
    assert_eq!(
        collect(&env, &secret).await.body["data"]["status"],
        "closed"
    );
}

#[tokio::test]
async fn revoked_and_wrong_codes_are_refused_and_throttled() {
    let Some(env) = setup().await else { return };
    let admin = person(&env, true).await;
    let (id, code) = invite(&env, &admin, "Eli", &unique_email("eli")).await;
    let r = call(
        &env,
        As::User(&admin.token),
        "DELETE",
        &format!("/api/household/invitations/{id}"),
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    let r = call(
        &env,
        As::Nobody,
        "POST",
        "/api/auth/join/options",
        Some(json!({ "code": code })),
    )
    .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        audit_count(&env.pool, "member_invitation_revoked", admin.id).await,
        1
    );

    // Guessing codes from one address ends in a lock.
    let ip = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 77));
    let mut locked = false;
    for _ in 0..30 {
        let r = send(
            &env,
            As::Nobody,
            "POST",
            "/api/auth/join/options",
            Some(json!({ "code": "guess" })),
            Some(ip),
        )
        .await;
        if r.status == StatusCode::TOO_MANY_REQUESTS {
            locked = true;
            break;
        }
        assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    }
    assert!(locked, "repeated bad codes are throttled");
}

#[tokio::test]
async fn a_removed_member_loses_every_access_and_the_admin_keeps_their_pages() {
    let Some(env) = setup().await else { return };
    let mut admin = person(&env, true).await;
    let (mut member, _) = join_member(&env, &mut admin, "Max").await;

    // The member's own database, a share link on it, a wall display.
    let r = call(
        &env,
        As::User(&member.token),
        "POST",
        "/api/blocks/collections",
        Some(json!({})),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let db: Uuid = r.body["data"]["id"].as_str().unwrap().parse().unwrap();
    let r = call(
        &env,
        As::User(&member.token),
        "POST",
        "/api/share-tokens",
        Some(json!({ "objectId": db, "expiresInSeconds": 3600 })),
    )
    .await;
    let guest = r.body["data"]["url"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap()
        .to_string();
    let r = call(
        &env,
        As::User(&member.token),
        "POST",
        "/api/devices",
        Some(json!({ "name": "Wall", "kind": "restricted", "allowedDatabases": [db] })),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let pairing = r.body["data"]["pairingUrl"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap()
        .to_string();
    let r = call(
        &env,
        As::Nobody,
        "POST",
        "/api/devices/pair",
        Some(json!({ "code": pairing })),
    )
    .await;
    let wall = r
        .set_cookie
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .strip_prefix("devotion_device=")
        .unwrap()
        .to_string();
    assert_eq!(
        call(&env, As::Device(&wall), "GET", "/api/devices/me", None)
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &env,
            As::Guest(&guest),
            "GET",
            &format!("/api/blocks/{db}"),
            None
        )
        .await
        .status,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &env,
            As::User(&admin.token),
            "GET",
            &format!("/api/blocks/{db}"),
            None
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );

    // Never oneself; an unknown member is 404.
    let r = call(
        &env,
        As::User(&admin.token),
        "DELETE",
        &format!("/api/household/members/{}", admin.id),
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.body["error"]["code"], "CANNOT_REMOVE_SELF");
    let r = call(
        &env,
        As::User(&admin.token),
        "DELETE",
        &format!("/api/household/members/{}", Uuid::new_v4()),
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);

    let r = call(
        &env,
        As::User(&admin.token),
        "DELETE",
        &format!("/api/household/members/{}", member.id),
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);

    // Every way in is gone, at once.
    assert_eq!(
        call(
            &env,
            As::User(&member.token),
            "GET",
            "/api/household/members",
            None
        )
        .await
        .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(&env, As::Device(&wall), "GET", "/api/devices/me", None)
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            &env,
            As::Guest(&guest),
            "GET",
            &format!("/api/blocks/{db}"),
            None
        )
        .await
        .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        passkey_sign_in(&env, &mut member.key).await.status,
        StatusCode::UNAUTHORIZED
    );

    // Their database now belongs to the admin (the live graph says so).
    assert_eq!(
        call(
            &env,
            As::User(&admin.token),
            "GET",
            &format!("/api/blocks/{db}"),
            None
        )
        .await
        .status,
        StatusCode::OK
    );
    let r = call(
        &env,
        As::User(&admin.token),
        "GET",
        "/api/household/members",
        None,
    )
    .await;
    assert!(!has_member(&r.body["data"], member.id));
    let details: Value = sqlx::query_scalar(
        "SELECT details FROM audit_events WHERE event = 'member_removed' AND actor_id = $1",
    )
    .bind(admin.id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(details["name"], "Max");
    assert_eq!(details["pagesTransferred"], 1);
    assert_eq!(details["shareLinksRevoked"], 1);
    assert_eq!(
        details["devicesRevoked"], 2,
        "the joining phone and the wall: {details}"
    );

    // Removed once.
    let r = call(
        &env,
        As::User(&admin.token),
        "DELETE",
        &format!("/api/household/members/{}", member.id),
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_member_removed_before_collecting_gets_nothing() {
    let Some(env) = setup().await else { return };
    let mut admin = person(&env, true).await;
    let (id, code) = invite(&env, &admin, "Ada", &unique_email("ada")).await;
    let mut key = Authenticator::new();
    let (secret, number) = join(&env, &mut key, &code).await;
    let proof = step_up(&env, &mut admin, approving(id, number)).await;
    let r = call(
        &env,
        As::User(&admin.token),
        "POST",
        &format!("/api/household/invitations/{id}/approve"),
        Some(json!({ "stepUp": proof })),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let member = r.body["data"]["id"].as_str().unwrap().to_string();
    let r = call(
        &env,
        As::User(&admin.token),
        "DELETE",
        &format!("/api/household/members/{member}"),
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    let r = collect(&env, &secret).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["data"]["status"], "closed");
    assert!(r.set_cookie.is_none());
}
