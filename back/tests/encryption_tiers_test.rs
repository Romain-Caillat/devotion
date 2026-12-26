//! access/enforce-encryption-tiers — the server side of protected values,
//! through the real middleware and handlers: wrapped key copies behind a
//! passkey step-up (software authenticator, as in `household_test`),
//! envelopes stored opaque, the preview as the only clear part (index,
//! keyless callers), and the clear value erased from history and trash
//! when a column turns protected.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::routing::{delete, get, post, put};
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

use devotion_back::api::graphql::{DevotionSchema, build_schema};
use devotion_back::api::rest;
use devotion_back::services::auth::{AuthState, CallerIdentity};
use devotion_back::services::live_doc_service::LiveDocs;
use devotion_back::services::passkey_service::PasskeyState;
use devotion_back::services::permission_service::PermissionGraph;
use devotion_back::services::throttle_service::SignInThrottle;

const KEY: &[u8] = &[29u8; 32];

async fn graphql_handler(
    schema: axum::Extension<DevotionSchema>,
    axum::Extension(caller): axum::Extension<CallerIdentity>,
    req: async_graphql_axum::GraphQLRequest,
) -> async_graphql_axum::GraphQLResponse {
    schema.execute(req.into_inner().data(caller)).await.into()
}
const ORIGIN: &str = "http://localhost:3334";

struct Env {
    pool: PgPool,
    app: Router,
    graph: Arc<PermissionGraph>,
}

async fn setup() -> Option<Env> {
    let pool = connect_pool("encryption_tiers").await?;
    let graph = Arc::new(PermissionGraph::build_from_db(&pool).await.expect("graph"));
    let passkeys = PasskeyState::new("localhost", &[ORIGIN.to_string()]).expect("relying party");
    let (events, _) = tokio::sync::broadcast::channel(64);
    let schema = build_schema(pool.clone(), events, graph.clone());
    let app = Router::new()
        .route("/api/graphql", post(graphql_handler))
        .route("/api/blocks/pages/search", get(rest::blocks::search_pages))
        .route(
            "/api/passkeys",
            get(rest::passkeys::list).post(rest::passkeys::register),
        )
        .route("/api/passkeys/{id}", delete(rest::passkeys::remove))
        .route(
            "/api/passkeys/options",
            post(rest::passkeys::registration_options),
        )
        .route(
            "/api/passkeys/step-up",
            post(rest::passkeys::step_up_options),
        )
        .route("/api/keys", get(rest::keys::list).post(rest::keys::add))
        .route("/api/keys/{id}", delete(rest::keys::remove))
        .route("/api/devices", post(rest::devices::create))
        .route("/api/devices/pair", post(rest::devices::pair))
        .route(
            "/api/blocks/collections",
            post(rest::collections::create_database),
        )
        .route(
            "/api/blocks/{id}",
            get(rest::blocks::get_block).delete(rest::blocks::delete_block),
        )
        .route(
            "/api/blocks/{id}/properties",
            post(rest::collections::add_property),
        )
        .route(
            "/api/blocks/{id}/property-protection",
            put(rest::collections::set_property_protection),
        )
        .route(
            "/api/blocks/{id}/entries",
            post(rest::collections::create_entry),
        )
        .route(
            "/api/blocks/{id}/values",
            axum::routing::patch(rest::collections::update_entry_values),
        )
        .route("/api/blocks/{id}/history", get(rest::history::list))
        .route(
            "/api/blocks/{id}/history/{revision_id}",
            get(rest::history::get),
        )
        .route("/api/share-tokens", post(rest::share_tokens::create))
        .route("/api/files/upload", post(rest::files::upload_file))
        .route(
            "/api/blocks/{id}/protect-file",
            post(rest::files::protect_attached_file),
        )
        .with_state(pool.clone())
        .layer(axum::Extension(schema))
        .layer(axum::middleware::from_fn(
            devotion_back::middleware::auth::caller_identity_middleware,
        ))
        .layer(axum::Extension(AuthState {
            pool: pool.clone(),
            hmac_key: KEY.to_vec(),
        }))
        .layer(axum::Extension(SignInThrottle::default()))
        .layer(axum::Extension(passkeys))
        .layer(axum::Extension(graph.clone()))
        .layer(axum::Extension(rest::share_tokens::FrontendOrigin(
            "http://app.test".into(),
        )));
    Some(Env { pool, app, graph })
}

// ------------------------------------------------------------ the "browser"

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
        // Answer with the first credential this authenticator holds.
        rcr.public_key.allow_credentials.retain(|c| {
            self.creds
                .iter()
                .any(|(id, _)| id.as_slice() == c.id.as_ref())
        });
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

async fn call(env: &Env, who: As<'_>, method: &str, uri: &str, body: Option<Value>) -> Reply {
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
    let req = match body {
        Some(b) => req
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(b.to_string()))
            .unwrap(),
        None => req.body(Body::empty()).unwrap(),
    };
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

struct Person {
    id: Uuid,
    token: String,
    key: Authenticator,
}

async fn person(env: &Env) -> Person {
    person_reporting(env, None, None).await
}

/// A person whose one passkey was registered by a browser that reported
/// this attachment and these transports.
async fn person_reporting(
    env: &Env,
    attachment: Option<&str>,
    transports: Option<&[&str]>,
) -> Person {
    let email = format!("tiers-{}@example.test", Uuid::new_v4().simple());
    let id = create_user(&env.pool, &email, true).await;
    let token = session(&env.pool, KEY, id).await.access_token;
    let mut p = Person {
        id,
        token,
        key: Authenticator::new(),
    };
    add_passkey_reporting(env, &mut p, None, attachment, transports).await;
    p
}

/// Register a passkey held by `p.key` (a step-up from an existing one
/// when `proof` is given).
async fn add_passkey(env: &Env, p: &mut Person, proof: Option<Value>) -> Uuid {
    add_passkey_reporting(env, p, proof, None, None).await
}

/// `add_passkey`, with what the browser reports of the authenticator:
/// `authenticatorAttachment` and `response.transports`, where
/// `PublicKeyCredential.toJSON()` puts them.
async fn add_passkey_reporting(
    env: &Env,
    p: &mut Person,
    proof: Option<Value>,
    attachment: Option<&str>,
    transports: Option<&[&str]>,
) -> Uuid {
    let body = proof.map(|s| json!({ "stepUp": s }));
    let r = call(
        env,
        As::User(&p.token),
        "POST",
        "/api/passkeys/options",
        body,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let mut credential = p.key.create(&r.body["data"]["options"]);
    if let Some(a) = attachment {
        credential["authenticatorAttachment"] = json!(a);
    }
    if let Some(t) = transports {
        credential["response"]["transports"] = json!(t);
    }
    let r = call(
        env,
        As::User(&p.token),
        "POST",
        "/api/passkeys",
        Some(json!({ "ceremonyId": r.body["data"]["ceremonyId"], "credential": credential, "name": "Key" })),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    r.body["data"]["id"].as_str().unwrap().parse().unwrap()
}

async fn step_up(env: &Env, p: &mut Person, purpose: &str) -> Value {
    let r = call(
        env,
        As::User(&p.token),
        "POST",
        "/api/passkeys/step-up",
        Some(json!({ "purpose": purpose })),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let credential = p.key.get(&r.body["data"]["options"]);
    json!({ "ceremonyId": r.body["data"]["ceremonyId"], "credential": credential })
}

// base64url of 16, 12 and 48 bytes: shapes only, the server never looks
// inside.
const KEY_ID: &str = "a2V5LWlkLTE2LWJ5dGVzIQ";
const SALT: &str = "cHJmLXNhbHQtMzItYnl0ZXMtLS0tLS0tLS0tLS0tLS0";
const IV: &str = "AAECAwQFBgcICQoL";
const WRAPPED: &str = "d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3d3";

const SALT_2: &str = "c2Vjb25kLXNhbHQtMzItYnl0ZXMtLS0tLS0tLS0tLS0";

fn pk(level: &str, authenticator: &str, key_id: &str, version: i32) -> Value {
    json!({
        "level": level, "keyVersion": version, "keyId": key_id,
        "wrapper": { "kind": "passkey", "authenticator": authenticator },
        "alg": "A256GCM", "salt": SALT, "iv": IV, "ct": WRAPPED,
    })
}

fn card(level: &str) -> Value {
    json!({
        "level": level, "keyVersion": 1, "keyId": KEY_ID,
        "wrapper": { "kind": "recovery", "kdf": { "alg": "argon2id", "m": 65536, "t": 3, "p": 1 } },
        "alg": "A256GCM", "salt": SALT, "iv": IV, "ct": WRAPPED,
    })
}

fn batch(copies: Vec<Value>, proof: Value) -> Value {
    json!({ "copies": copies, "stepUp": proof })
}

fn passkey_copy(
    level: &str,
    authenticator: &str,
    key_id: &str,
    version: i32,
    proof: Value,
) -> Value {
    batch(vec![pk(level, authenticator, key_id, version)], proof)
}

fn card_copy(level: &str, proof: Value) -> Value {
    batch(vec![card(level)], proof)
}

fn envelope(level: &str, preview: Option<Value>) -> Value {
    let mut e = json!({ "v": 1, "level": level, "alg": "A256GCM", "kv": 1, "iv": IV,
                        "ct": "Y2lwaGVydGV4dC1ieXRlcy1hbmQtdGFn" });
    if let Some(p) = preview {
        e["preview"] = p;
    }
    e
}

// ------------------------------------------------------------ keys

#[tokio::test]
async fn a_key_copy_takes_a_step_up_and_is_bound_to_the_passkey_that_signed() {
    let Some(env) = setup().await else { return };
    let mut p = person(&env).await;

    let r = call(&env, As::User(&p.token), "GET", "/api/keys", None).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.body["data"], json!([]));

    // A step-up for something else does not add a copy.
    let other = step_up(&env, &mut p, "add_passkey").await;
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        "/api/keys",
        Some(passkey_copy("secret", "platform", KEY_ID, 1, other)),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.body);
    assert_eq!(r.body["error"]["code"], "STEP_UP_FAILED");

    let proof = step_up(&env, &mut p, "manage_keys").await;
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        "/api/keys",
        Some(passkey_copy("secret", "platform", KEY_ID, 1, proof)),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let copy = &r.body["data"][0];
    let passkeys = call(&env, As::User(&p.token), "GET", "/api/passkeys", None).await;
    assert_eq!(
        copy["passkeyId"], passkeys.body["data"][0]["id"],
        "bound to the signer"
    );
    assert!(
        copy["credentialId"].is_string(),
        "the client needs it to ask for the PRF"
    );
    assert_eq!(copy["ct"], WRAPPED);

    // The same proof is single use.
    let r = call(&env, As::User(&p.token), "GET", "/api/keys", None).await;
    assert_eq!(r.body["data"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn the_model_limits_who_wraps_which_key() {
    let Some(env) = setup().await else { return };
    let mut p = person(&env).await;

    // The YubiKey key: a security key only; never the paper card. The
    // shape is checked before the gesture is spent: the same proof
    // then serves for the accepted copy.
    let proof = step_up(&env, &mut p, "manage_keys").await;
    for body in [
        passkey_copy("yubikey", "platform", KEY_ID, 1, proof.clone()),
        card_copy("yubikey", proof.clone()),
    ] {
        let r = call(&env, As::User(&p.token), "POST", "/api/keys", Some(body)).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.body);
    }
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        "/api/keys",
        Some(passkey_copy("yubikey", "security-key", KEY_ID, 1, proof)),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);

    // One key per version: another key id under version 1 is refused.
    let proof = step_up(&env, &mut p, "manage_keys").await;
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        "/api/keys",
        Some(passkey_copy(
            "secret",
            "platform",
            "b3RoZXIta2V5LWlkLTE2Yg",
            1,
            proof,
        )),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let proof = step_up(&env, &mut p, "manage_keys").await;
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        "/api/keys",
        Some(card_copy("secret", proof)),
    )
    .await;
    assert_eq!(
        r.status,
        StatusCode::FORBIDDEN,
        "a different key under the same version: {}",
        r.body
    );
    assert_eq!(r.body["error"]["code"], "KEY_ID_MISMATCH");

    // A weak KDF on the card is refused before any gesture is spent.
    let proof = step_up(&env, &mut p, "manage_keys").await;
    let mut weak = card_copy("secret", proof);
    weak["copies"][0]["wrapper"]["kdf"]["m"] = json!(1024);
    let r = call(&env, As::User(&p.token), "POST", "/api/keys", Some(weak)).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.body);
}

#[tokio::test]
async fn the_last_copy_of_a_key_cannot_be_removed_and_nobody_else_reaches_them() {
    let Some(env) = setup().await else { return };
    let mut p = person(&env).await;
    let proof = step_up(&env, &mut p, "manage_keys").await;
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        "/api/keys",
        Some(passkey_copy("secret", "platform", KEY_ID, 1, proof)),
    )
    .await;
    let first: Uuid = r.body["data"][0]["id"].as_str().unwrap().parse().unwrap();

    let proof = step_up(&env, &mut p, "manage_keys").await;
    let r = call(
        &env,
        As::User(&p.token),
        "DELETE",
        &format!("/api/keys/{first}"),
        Some(json!({ "stepUp": proof })),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.body);
    assert_eq!(r.body["error"]["code"], "LAST_KEY_COPY");

    // Another person, and a keyless caller, see none of it.
    let stranger = person(&env).await;
    let r = call(&env, As::User(&stranger.token), "GET", "/api/keys", None).await;
    assert_eq!(r.body["data"], json!([]));
    let mut stranger = stranger;
    let proof = step_up(&env, &mut stranger, "manage_keys").await;
    let r = call(
        &env,
        As::User(&stranger.token),
        "DELETE",
        &format!("/api/keys/{first}"),
        Some(json!({ "stepUp": proof })),
    )
    .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);

    // With the paper card holding a copy too, the passkey copy can go.
    let proof = step_up(&env, &mut p, "manage_keys").await;
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        "/api/keys",
        Some(card_copy("secret", proof)),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let proof = step_up(&env, &mut p, "manage_keys").await;
    let r = call(
        &env,
        As::User(&p.token),
        "DELETE",
        &format!("/api/keys/{first}"),
        Some(json!({ "stepUp": proof })),
    )
    .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
}

#[tokio::test]
async fn deleting_a_passkey_that_holds_the_last_copy_is_refused() {
    let Some(env) = setup().await else { return };
    let mut p = person(&env).await;
    let add = step_up(&env, &mut p, "add_passkey").await;
    let second = add_passkey(&env, &mut p, Some(add)).await;
    // Whichever passkey answers holds the copy; the other holds none.
    let proof = step_up(&env, &mut p, "manage_keys").await;
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        "/api/keys",
        Some(passkey_copy("secret", "platform", KEY_ID, 1, proof)),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let holder: Uuid = r.body["data"][0]["passkeyId"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let list = call(&env, As::User(&p.token), "GET", "/api/passkeys", None).await;
    let other: Uuid = list.body["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["id"].as_str().unwrap().parse::<Uuid>().unwrap())
        .find(|id| *id != holder)
        .unwrap();
    assert!(other == second || holder == second);
    let r = call(
        &env,
        As::User(&p.token),
        "DELETE",
        &format!("/api/passkeys/{holder}"),
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.body);
    assert_eq!(r.body["error"]["code"], "LAST_KEY_COPY");
    let r = call(
        &env,
        As::User(&p.token),
        "DELETE",
        &format!("/api/passkeys/{other}"),
        None,
    )
    .await;
    assert_eq!(
        r.status,
        StatusCode::NO_CONTENT,
        "a passkey without copies still goes: {}",
        r.body
    );
}

#[tokio::test]
async fn one_step_up_wraps_both_levels_for_the_signer_or_nothing() {
    let Some(env) = setup().await else { return };
    let mut p = person(&env).await;
    const YK_ID: &str = "eXViaWtleS1rZXktaWQtMT";
    let mut yk = pk("yubikey", "security-key", YK_ID, 1);

    // One salt for both levels would let one PRF output derive both
    // wrapping keys: refused, before the gesture is spent.
    let proof = step_up(&env, &mut p, "manage_keys").await;
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        "/api/keys",
        Some(batch(
            vec![pk("secret", "security-key", KEY_ID, 1), yk.clone()],
            proof.clone(),
        )),
    )
    .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.body);

    yk["salt"] = json!(SALT_2);
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        "/api/keys",
        Some(batch(
            vec![pk("secret", "security-key", KEY_ID, 1), yk.clone()],
            proof,
        )),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let copies = r.body["data"].as_array().unwrap();
    assert_eq!(copies.len(), 2);
    assert_eq!(
        copies[0]["passkeyId"], copies[1]["passkeyId"],
        "both bound to the one signer"
    );

    // A batch where one copy is refused stores none of it: the signer
    // already holds the Secret copy, so the new YubiKey-level one (another
    // version, would be accepted alone) must not land either.
    let proof = step_up(&env, &mut p, "manage_keys").await;
    let mut yk2 = pk("yubikey", "security-key", "eXViaWtleS1rZXktaWQtMj", 2);
    yk2["salt"] = json!(SALT_2);
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        "/api/keys",
        Some(batch(
            vec![yk2, pk("secret", "security-key", KEY_ID, 1)],
            proof,
        )),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.body);
    assert_eq!(r.body["error"]["code"], "KEY_COPY_EXISTS");
    let r = call(&env, As::User(&p.token), "GET", "/api/keys", None).await;
    assert_eq!(
        r.body["data"].as_array().unwrap().len(),
        2,
        "nothing half-stored"
    );
}

#[tokio::test]
async fn a_new_recovery_card_replaces_the_old_one() {
    let Some(env) = setup().await else { return };
    let mut p = person(&env).await;
    let proof = step_up(&env, &mut p, "manage_keys").await;
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        "/api/keys",
        Some(passkey_copy("secret", "platform", KEY_ID, 1, proof)),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);

    let proof = step_up(&env, &mut p, "manage_keys").await;
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        "/api/keys",
        Some(card_copy("secret", proof)),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let old = r.body["data"][0]["id"].clone();

    let proof = step_up(&env, &mut p, "manage_keys").await;
    let mut regenerated = card("secret");
    regenerated["salt"] = json!(SALT_2);
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        "/api/keys",
        Some(batch(vec![regenerated], proof)),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let new = r.body["data"][0]["id"].clone();

    let r = call(&env, As::User(&p.token), "GET", "/api/keys", None).await;
    let cards: Vec<&Value> = r.body["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["wrapper"] == "recovery")
        .collect();
    assert_eq!(cards.len(), 1, "one card at a time: {}", r.body);
    assert_eq!(cards[0]["id"], new);
    assert_eq!(cards[0]["salt"], SALT_2);
    assert_ne!(cards[0]["id"], old);
}

/// `(event, details)` of `user`'s key-related audit events, oldest first.
async fn key_journal(env: &Env, user: Uuid) -> Vec<(String, Value)> {
    sqlx::query_as(
        "SELECT event, details FROM audit_events
          WHERE actor_id = $1
            AND event IN ('key_copies_added', 'key_copy_removed',
                          'recovery_card_replaced', 'passkey_removed')
          ORDER BY id",
    )
    .bind(user)
    .fetch_all(&env.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn every_key_copy_change_is_journaled_without_key_material() {
    let Some(env) = setup().await else { return };
    let mut p = person(&env).await;

    // A copy behind the passkey, the first card, a new card, removing the
    // passkey copy (the card still opens the level).
    let proof = step_up(&env, &mut p, "manage_keys").await;
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        "/api/keys",
        Some(passkey_copy("secret", "platform", KEY_ID, 1, proof)),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let first = r.body["data"][0]["id"].as_str().unwrap().to_string();
    let signer = r.body["data"][0]["passkeyId"].clone();
    let proof = step_up(&env, &mut p, "manage_keys").await;
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        "/api/keys",
        Some(card_copy("secret", proof)),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let proof = step_up(&env, &mut p, "manage_keys").await;
    let mut regenerated = card("secret");
    regenerated["salt"] = json!(SALT_2);
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        "/api/keys",
        Some(batch(vec![regenerated], proof)),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let proof = step_up(&env, &mut p, "manage_keys").await;
    let r = call(
        &env,
        As::User(&p.token),
        "DELETE",
        &format!("/api/keys/{first}"),
        Some(json!({ "stepUp": proof })),
    )
    .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);

    // A passkey removed with the copy it held.
    let add = step_up(&env, &mut p, "add_passkey").await;
    add_passkey(&env, &mut p, Some(add)).await;
    let proof = step_up(&env, &mut p, "manage_keys").await;
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        "/api/keys",
        Some(passkey_copy("secret", "platform", KEY_ID, 1, proof)),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let holder = r.body["data"][0]["passkeyId"].as_str().unwrap().to_string();
    let r = call(
        &env,
        As::User(&p.token),
        "DELETE",
        &format!("/api/passkeys/{holder}"),
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);

    let journal = key_journal(&env, p.id).await;
    let events: Vec<&str> = journal.iter().map(|(e, _)| e.as_str()).collect();
    assert_eq!(
        events,
        [
            "key_copies_added",
            "key_copies_added",
            "recovery_card_replaced",
            "key_copy_removed",
            "key_copies_added",
            "passkey_removed",
        ]
    );
    let added = &journal[0].1;
    assert_eq!(added["holder"], "passkey");
    assert_eq!(added["passkeyId"], signer);
    assert_eq!(added["passkey"], "Key");
    assert_eq!(added["approvedWith"], "Key");
    assert_eq!(
        added["copies"],
        json!([{ "id": first, "level": "secret", "keyVersion": 1 }])
    );
    let card_added = &journal[1].1;
    assert_eq!(card_added["holder"], "recovery_card");
    assert!(card_added.get("passkey").is_none(), "{card_added}");
    assert_eq!(card_added["approvedWithId"], signer);
    assert_eq!(journal[2].1["holder"], "recovery_card");
    let removed = &journal[3].1;
    assert_eq!(removed["holder"], "passkey");
    assert_eq!(removed["copies"][0]["id"], first.as_str());
    assert_eq!(
        journal[5].1["keyCopies"],
        json!([{ "level": "secret", "keyVersion": 1 }])
    );

    // Never a salt, an IV, a ciphertext, KDF parameters or a key id.
    for (event, details) in &journal {
        let text = details.to_string();
        for secret in [KEY_ID, SALT, SALT_2, IV, WRAPPED, "argon2id"] {
            assert!(!text.contains(secret), "{event} leaks {secret}: {text}");
        }
        for field in ["salt", "iv", "ct", "keyId", "kdf"] {
            assert!(
                !text.contains(&format!("\"{field}\"")),
                "{event} has {field}: {text}"
            );
        }
    }
}

/// `(attachment, transports, backup_eligible, the BE flag inside the
/// stored webauthn-rs credential)` of a passkey.
async fn reported(
    env: &Env,
    passkey: Uuid,
) -> (
    Option<String>,
    Option<Vec<String>>,
    Option<bool>,
    Option<bool>,
) {
    sqlx::query_as(
        "SELECT attachment, transports, backup_eligible,
                (passkey -> 'cred' ->> 'backup_eligible')::BOOLEAN
           FROM passkeys WHERE id = $1",
    )
    .bind(passkey)
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_passkey_keeps_how_it_is_reached_from_its_registration() {
    let Some(env) = setup().await else { return };
    let mut p = person_reporting(&env, Some("cross-platform"), Some(&["usb", "nfc"])).await;
    let r = call(&env, As::User(&p.token), "GET", "/api/passkeys", None).await;
    let yubikey: Uuid = r.body["data"][0]["id"].as_str().unwrap().parse().unwrap();
    let (attachment, transports, synced, stored) = reported(&env, yubikey).await;
    assert_eq!(attachment.as_deref(), Some("cross-platform"));
    assert_eq!(transports, Some(vec!["usb".to_string(), "nfc".to_string()]));
    // Read from the authenticator data; the stored credential agrees, which
    // is what migration 044 reads back for passkeys registered before.
    assert!(synced.is_some());
    assert_eq!(synced, stored);

    // A browser that reports nothing: unknown, not "no".
    let add = step_up(&env, &mut p, "add_passkey").await;
    let quiet = add_passkey(&env, &mut p, Some(add)).await;
    let (attachment, transports, _, _) = reported(&env, quiet).await;
    assert_eq!((attachment, transports), (None, None));
}

#[tokio::test]
async fn the_yubikey_key_is_refused_behind_a_passkey_reported_as_not_a_yubikey() {
    let Some(env) = setup().await else { return };
    const YK_ID: &str = "eXViaWtleS1rZXktaWQtMT";
    for (attachment, transports) in [
        // Face ID / Touch ID, even when the client claims a security key.
        (Some("platform"), None),
        // A phone reached by QR code answers as `cross-platform`.
        (Some("cross-platform"), Some(&["hybrid", "internal"][..])),
    ] {
        let mut p = person_reporting(&env, attachment, transports).await;
        let proof = step_up(&env, &mut p, "manage_keys").await;
        let r = call(
            &env,
            As::User(&p.token),
            "POST",
            "/api/keys",
            Some(passkey_copy("yubikey", "security-key", YK_ID, 1, proof)),
        )
        .await;
        assert_eq!(
            r.status,
            StatusCode::FORBIDDEN,
            "{attachment:?}: {}",
            r.body
        );
        assert_eq!(r.body["error"]["code"], "NOT_A_SECURITY_KEY");
        let r = call(&env, As::User(&p.token), "GET", "/api/keys", None).await;
        assert_eq!(r.body["data"], json!([]), "nothing stored");

        // The Secret key still goes behind it.
        let proof = step_up(&env, &mut p, "manage_keys").await;
        let r = call(
            &env,
            As::User(&p.token),
            "POST",
            "/api/keys",
            Some(passkey_copy("secret", "platform", KEY_ID, 1, proof)),
        )
        .await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    }

    // Reported as a security key, or never reported (every passkey
    // registered before this check): accepted, as before.
    for (attachment, transports) in [
        (Some("cross-platform"), Some(&["usb", "nfc"][..])),
        (None, None),
    ] {
        let mut p = person_reporting(&env, attachment, transports).await;
        let proof = step_up(&env, &mut p, "manage_keys").await;
        let r = call(
            &env,
            As::User(&p.token),
            "POST",
            "/api/keys",
            Some(passkey_copy("yubikey", "security-key", YK_ID, 1, proof)),
        )
        .await;
        assert_eq!(r.status, StatusCode::CREATED, "{attachment:?}: {}", r.body);
    }
}

// ------------------------------------------------------------ values

struct Db {
    id: Uuid,
    entry: Uuid,
}

/// A database with a text column "Passport" (tagged, so the semantic
/// index reads it) and a date column "Expiry", one entry.
async fn database(env: &Env, token: &str) -> Db {
    let r = call(
        env,
        As::User(token),
        "POST",
        "/api/blocks/collections",
        Some(json!({})),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let id: Uuid = r.body["data"]["id"].as_str().unwrap().parse().unwrap();
    for (name, ty, tag) in [
        ("Passport", "text", "is-person"),
        ("Expiry", "date", "is-deadline"),
    ] {
        let r = call(
            env,
            As::User(token),
            "POST",
            &format!("/api/blocks/{id}/properties"),
            Some(json!({ "name": name, "type": ty, "semanticTags": [tag] })),
        )
        .await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    }
    let r = call(
        env,
        As::User(token),
        "POST",
        &format!("/api/blocks/{id}/entries"),
        Some(json!({ "title": "Me" })),
    )
    .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    Db {
        id,
        entry: r.body["data"]["id"].as_str().unwrap().parse().unwrap(),
    }
}

async fn set_values(env: &Env, token: &str, entry: Uuid, values: Value) -> Reply {
    call(
        env,
        As::User(token),
        "PATCH",
        &format!("/api/blocks/{entry}/values"),
        Some(json!({ "values": values })),
    )
    .await
}

async fn index_texts(
    pool: &PgPool,
    entry: Uuid,
) -> Vec<(Option<String>, Option<chrono::DateTime<chrono::Utc>>)> {
    sqlx::query_as(
        "SELECT value_text, value_date FROM semantic_index WHERE block_id = $1 ORDER BY property",
    )
    .bind(entry)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn an_envelope_is_stored_opaque_and_only_its_preview_is_indexed() {
    let Some(env) = setup().await else { return };
    let p = person(&env).await;
    let db = database(&env, &p.token).await;

    let r = set_values(
        &env,
        &p.token,
        db.entry,
        json!({
            "Passport": envelope("secret", Some(json!("…4521"))),
            "Expiry": envelope("secret", Some(json!("2031-05-01T00:00:00Z"))),
        }),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let r = call(
        &env,
        As::User(&p.token),
        "GET",
        &format!("/api/blocks/{}", db.entry),
        None,
    )
    .await;
    assert_eq!(
        r.body["data"]["properties"]["values"]["Passport"]["ct"],
        envelope("secret", None)["ct"],
        "the owner gets the ciphertext back"
    );

    let rows = index_texts(&env.pool, db.entry).await;
    assert!(
        rows.iter().any(|(t, _)| t.as_deref() == Some("…4521")),
        "{rows:?}"
    );
    assert!(
        rows.iter()
            .any(|(_, d)| d.map(|d| d.to_rfc3339()) == Some("2031-05-01T00:00:00+00:00".into())),
        "a date preview still drives deadlines: {rows:?}"
    );
    assert!(
        rows.iter()
            .all(|(t, _)| !t.as_deref().unwrap_or("").contains("Y2lwaGVy")),
        "no ciphertext in the index"
    );

    // A stray key or a preview of the wrong type is refused.
    let mut bad = envelope("secret", None);
    bad["clear"] = json!("12AB34567");
    assert_eq!(
        set_values(&env, &p.token, db.entry, json!({ "Passport": bad }))
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    let r = set_values(
        &env,
        &p.token,
        db.entry,
        json!({ "Expiry": envelope("secret", Some(json!("soon"))) }),
    )
    .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_readable_value_never_replaces_a_protected_one_unasked() {
    let Some(env) = setup().await else { return };
    let p = person(&env).await;
    let db = database(&env, &p.token).await;
    let sealed = envelope("secret", Some(json!("2031-05-01T00:00:00Z")));
    let r = set_values(&env, &p.token, db.entry, json!({ "Expiry": sealed })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);

    // The calendar's "move to another day": the column is ordinary, only
    // this value is protected.
    let clear = json!({ "Expiry": "2031-06-01T00:00:00Z" });
    let r = set_values(&env, &p.token, db.entry, clear.clone()).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.body);
    assert_eq!(r.body["error"]["code"], "VALIDATION_ERROR_VALUE_PROTECTED");
    let stored: Value =
        sqlx::query_scalar("SELECT properties->'values'->'Expiry' FROM blocks WHERE id = $1")
            .bind(db.entry)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(stored["ct"], sealed["ct"], "still encrypted");

    // Another cell of the same entry still saves.
    let r = set_values(&env, &p.token, db.entry, json!({ "Passport": "x" })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);

    // Asked for, it is written.
    let r = call(
        &env,
        As::User(&p.token),
        "PATCH",
        &format!("/api/blocks/{}/values", db.entry),
        Some(json!({ "values": clear, "makeOrdinary": true })),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(
        r.body["data"]["properties"]["values"]["Expiry"],
        "2031-06-01T00:00:00Z"
    );

    // A protected cell can still be emptied.
    let r = set_values(&env, &p.token, db.entry, json!({ "Expiry": sealed })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let r = set_values(&env, &p.token, db.entry, json!({ "Expiry": null })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
}

#[tokio::test]
async fn keyless_callers_get_the_preview_and_never_the_ciphertext() {
    let Some(env) = setup().await else { return };
    let p = person(&env).await;
    let db = database(&env, &p.token).await;
    set_values(
        &env,
        &p.token,
        db.entry,
        json!({ "Passport": envelope("secret", Some(json!("…4521"))) }),
    )
    .await;

    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        "/api/share-tokens",
        Some(json!({ "objectId": db.id, "expiresInSeconds": 3600 })),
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
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        "/api/devices",
        Some(json!({
            "name": "Wall", "kind": "restricted", "allowedDatabases": [db.id],
            "allowedActions": ["create_entry", "update_entry"],
        })),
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

    let ct = envelope("secret", None)["ct"].as_str().unwrap().to_string();
    let entries = format!(
        "{{ collectionEntries(collectionId: \"{}\") {{ id properties }} blocksByIds(ids: [\"{}\"]) {{ id properties }} }}",
        db.id, db.entry
    );
    let title: String = sqlx::query_scalar("SELECT properties->>'title' FROM blocks WHERE id = $1")
        .bind(db.entry)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    for (name, who) in [("guest", As::Guest(&guest)), ("device", As::Device(&wall))] {
        let who2 = || match &who {
            As::Guest(g) => As::Guest(g),
            As::Device(d) => As::Device(d),
            _ => unreachable!(),
        };
        let r = call(
            &env,
            who2(),
            "GET",
            &format!("/api/blocks/{}", db.entry),
            None,
        )
        .await;
        assert_eq!(r.status, StatusCode::OK, "{name}: {}", r.body);
        let cell = &r.body["data"]["properties"]["values"]["Passport"];
        assert_eq!(cell["preview"], "…4521");
        assert!(
            cell.get("ct").is_none() && cell.get("iv").is_none(),
            "{cell}"
        );

        // Every other way to read the entry: GraphQL (what a wall uses)
        // and search.
        let r = call(
            &env,
            who2(),
            "POST",
            "/api/graphql",
            Some(json!({ "query": entries })),
        )
        .await;
        assert_eq!(r.status, StatusCode::OK, "{name}: {}", r.body);
        assert!(
            r.body["data"]["collectionEntries"]
                .as_array()
                .is_some_and(|a| !a.is_empty()),
            "{name}: {}",
            r.body
        );
        assert!(
            !r.body.to_string().contains(&ct),
            "{name}: ciphertext through GraphQL: {}",
            r.body
        );
        let r = call(
            &env,
            who2(),
            "GET",
            &format!("/api/blocks/pages/search?q={}", urlencode(&title)),
            None,
        )
        .await;
        assert!(
            !r.body.to_string().contains(&ct),
            "{name}: ciphertext through search: {}",
            r.body
        );
    }

    // A device allowed to edit gets the edited entry back: still no
    // ciphertext for the cell it did not touch.
    let r = call(
        &env,
        As::Device(&wall),
        "PATCH",
        &format!("/api/blocks/{}/values", db.entry),
        Some(json!({ "values": { "Expiry": "2031-05-01T00:00:00Z" } })),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(
        r.body["data"]["properties"]["values"]["Passport"]["preview"],
        "…4521"
    );
    assert!(
        !r.body.to_string().contains(&ct),
        "ciphertext in a device's write answer: {}",
        r.body
    );
    // And what it echoes back of a protected cell is refused, not stored.
    let echoed = r.body["data"]["properties"]["values"]["Passport"].clone();
    let r = call(
        &env,
        As::Device(&wall),
        "PATCH",
        &format!("/api/blocks/{}/values", db.entry),
        Some(json!({ "values": { "Passport": echoed } })),
    )
    .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.body);
    let stored: Value =
        sqlx::query_scalar("SELECT properties->'values'->'Passport' FROM blocks WHERE id = $1")
            .bind(db.entry)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(stored["ct"], ct.as_str());
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

#[tokio::test]
async fn protecting_a_column_erases_its_clear_values_from_history_and_trash() {
    let Some(env) = setup().await else { return };
    let p = person(&env).await;
    let db = database(&env, &p.token).await;
    let secret = "12AB34567";
    let r = set_values(&env, &p.token, db.entry, json!({ "Passport": secret })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    // A second entry, holding a clear value, goes to the trash.
    let r = call(
        &env,
        As::User(&p.token),
        "POST",
        &format!("/api/blocks/{}/entries", db.id),
        Some(json!({ "title": "Old", "values": { "Passport": "99ZZ00000" } })),
    )
    .await;
    let trashed: Uuid = r.body["data"]["id"].as_str().unwrap().parse().unwrap();
    let r = call(
        &env,
        As::User(&p.token),
        "DELETE",
        &format!("/api/blocks/{trashed}"),
        None,
    )
    .await;
    assert!(r.status.is_success(), "{} {}", r.status, r.body);

    let protect = |level: Value| json!({ "name": "Passport", "level": level });
    // Still a clear value alive: the raise is refused.
    let r = call(
        &env,
        As::User(&p.token),
        "PUT",
        &format!("/api/blocks/{}/property-protection", db.id),
        Some(protect(json!("secret"))),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.body);
    assert_eq!(r.body["error"]["code"], "CLEAR_VALUES_REMAIN");

    // Close the editing window: the clear value is in a past version,
    // which the next write does not overwrite in place.
    sqlx::query(
        "UPDATE block_revisions SET created_at = created_at - interval '1 day' WHERE block_id = $1",
    )
    .bind(db.entry)
    .execute(&env.pool)
    .await
    .unwrap();
    // The client re-writes it encrypted: the clear value leaves the history.
    let r = set_values(
        &env,
        &p.token,
        db.entry,
        json!({ "Passport": envelope("secret", Some(json!("…4567"))) }),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let dump: String = sqlx::query_scalar("SELECT COALESCE(string_agg(properties::text, ' '), '') FROM block_revisions WHERE block_id = $1")
        .bind(db.entry).fetch_one(&env.pool).await.unwrap();
    assert!(
        !dump.contains(secret),
        "history still holds the clear value: {dump}"
    );

    let r = call(
        &env,
        As::User(&p.token),
        "PUT",
        &format!("/api/blocks/{}/property-protection", db.id),
        Some(protect(json!("secret"))),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let trashed_props: Value = sqlx::query_scalar("SELECT properties FROM blocks WHERE id = $1")
        .bind(trashed)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert!(
        !trashed_props.to_string().contains("99ZZ00000"),
        "trash still holds the clear value: {trashed_props}"
    );

    // From now on the column takes nothing but envelopes of its level.
    assert_eq!(
        set_values(
            &env,
            &p.token,
            db.entry,
            json!({ "Passport": "clear again" })
        )
        .await
        .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        set_values(
            &env,
            &p.token,
            db.entry,
            json!({ "Passport": envelope("yubikey", None) })
        )
        .await
        .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        set_values(
            &env,
            &p.token,
            db.entry,
            json!({ "Passport": envelope("secret", None) })
        )
        .await
        .status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn lowering_a_column_takes_its_owner_a_fresh_gesture_and_leaves_a_trace() {
    let Some(env) = setup().await else { return };
    let mut p = person(&env).await;
    let db = database(&env, &p.token).await;
    let r = set_values(
        &env,
        &p.token,
        db.entry,
        json!({ "Passport": envelope("secret", Some(json!("…4567"))) }),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let put = |token: String, level: Value, step_up: Option<Value>| {
        let uri = format!("/api/blocks/{}/property-protection", db.id);
        let env = &env;
        async move {
            let mut body = json!({ "name": "Passport", "level": level });
            if let Some(proof) = step_up {
                body["stepUp"] = proof;
            }
            call(env, As::User(&token), "PUT", &uri, Some(body)).await
        }
    };
    // Raising takes write access only.
    let r = put(p.token.clone(), json!("secret"), None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let level_of = |body: &Value| {
        body["data"]["properties"]["schema"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == "Passport")
            .unwrap()
            .get("protection")
            .cloned()
    };
    assert_eq!(level_of(&r.body), Some(json!("secret")));

    // Someone who only reads the database can neither raise nor lower it;
    // someone who cannot read it gets what a missing database gets.
    let reader = person(&env).await;
    let stranger = person(&env).await;
    let mut editor = person(&env).await;
    for (who, relation) in [
        (
            reader.id,
            devotion_back::services::permission_service::Relation::Viewer,
        ),
        (
            editor.id,
            devotion_back::services::permission_service::Relation::Editor,
        ),
    ] {
        devotion_back::services::permission_service::grant(
            &env.pool,
            &env.graph,
            p.id,
            db.id,
            relation,
            devotion_back::services::permission_service::PermissionSubjectType::User,
            who,
        )
        .await
        .unwrap();
    }
    for level in [json!(null), json!("yubikey")] {
        let by_reader = put(reader.token.clone(), level.clone(), None).await;
        assert_eq!(
            by_reader.status,
            StatusCode::FORBIDDEN,
            "{}",
            by_reader.body
        );
        let by_stranger = put(stranger.token.clone(), level, None).await;
        assert_eq!(
            by_stranger.status,
            StatusCode::NOT_FOUND,
            "{}",
            by_stranger.body
        );
    }
    // An editor (a stolen session alike) cannot lower it: no gesture, no
    // lowering; with their own gesture, still not the owner.
    let r = put(editor.token.clone(), json!(null), None).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.body);
    assert_eq!(r.body["error"]["code"], "STEP_UP_REQUIRED");
    let proof = step_up(&env, &mut editor, "lower_protection").await;
    let r = put(editor.token.clone(), json!(null), Some(proof)).await;
    assert_eq!(
        r.body["error"]["code"], "PROTECTION_LOWER_OWNER_ONLY",
        "{}",
        r.body
    );
    // The owner too needs the gesture, made for this very purpose.
    let r = put(p.token.clone(), json!(null), None).await;
    assert_eq!(r.body["error"]["code"], "STEP_UP_REQUIRED", "{}", r.body);
    let other_purpose = step_up(&env, &mut p, "manage_keys").await;
    let r = put(p.token.clone(), json!(null), Some(other_purpose)).await;
    assert_eq!(r.body["error"]["code"], "STEP_UP_FAILED", "{}", r.body);
    assert_eq!(
        set_values(&env, &p.token, db.entry, json!({ "Passport": "clear" }))
            .await
            .status,
        StatusCode::BAD_REQUEST,
        "still protected"
    );
    let journal = |env: &Env| {
        let pool = env.pool.clone();
        async move {
            sqlx::query_as::<_, (Option<Uuid>, Value)>(
                "SELECT actor_id, details FROM audit_events
                  WHERE event = 'column_protection_lowered' AND object_id = $1 ORDER BY id",
            )
            .bind(db.id)
            .fetch_all(&pool)
            .await
            .unwrap()
        }
    };
    assert!(journal(&env).await.is_empty());

    // The owner lowers it with a fresh gesture: the envelope stays as it
    // was until the client writes the value back in clear, which the
    // column takes again; the journal says who, which column, from what.
    let proof = step_up(&env, &mut p, "lower_protection").await;
    let r = put(p.token.clone(), json!(null), Some(proof)).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(level_of(&r.body), None);
    assert_eq!(
        journal(&env).await,
        vec![(
            Some(p.id),
            json!({ "column": "Passport", "from": "secret", "to": null, "approvedWith": "Key" })
        )]
    );
    let stored: Value =
        sqlx::query_scalar("SELECT properties -> 'values' -> 'Passport' FROM blocks WHERE id = $1")
            .bind(db.entry)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(stored["ct"], envelope("secret", None)["ct"]);
    let r = call(
        &env,
        As::User(&p.token),
        "PATCH",
        &format!("/api/blocks/{}/values", db.entry),
        Some(json!({ "values": { "Passport": "12AB34567" }, "makeOrdinary": true })),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(
        r.body["data"]["properties"]["values"]["Passport"],
        "12AB34567"
    );
    let rows = index_texts(&env.pool, db.entry).await;
    assert!(
        rows.iter().any(|(t, _)| t.as_deref() == Some("12AB34567")),
        "the index reads the value again: {rows:?}"
    );
}

#[tokio::test]
async fn a_yubikey_column_is_lowered_only_with_a_yubikey_gesture() {
    let Some(env) = setup().await else { return };
    // The owner's one passkey was registered as Face ID / Touch ID.
    let mut p = person_reporting(&env, Some("platform"), None).await;
    let db = database(&env, &p.token).await;
    let uri = format!("/api/blocks/{}/property-protection", db.id);
    let r = call(
        &env,
        As::User(&p.token),
        "PUT",
        &uri,
        Some(json!({ "name": "Passport", "level": "yubikey" })),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    for level in [json!(null), json!("secret")] {
        let proof = step_up(&env, &mut p, "lower_protection").await;
        let r = call(
            &env,
            As::User(&p.token),
            "PUT",
            &uri,
            Some(json!({ "name": "Passport", "level": level, "stepUp": proof })),
        )
        .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{level}: {}", r.body);
        assert_eq!(r.body["error"]["code"], "PROTECTION_LOWER_NEEDS_YUBIKEY");
    }
}

// ------------------------------------------------------------ files

const READABLE: &[u8] = b"%PDF-1.7\n numero 12AB34567 \n%%EOF\n";

fn para(t: &str) -> Value {
    json!({ "type": "p", "children": [{ "text": t }] })
}

fn file_node(file: Uuid, name: &str) -> Value {
    json!({ "type": "file", "id": "n1", "url": format!("/api/files/{file}"),
            "name": name, "isUpload": true, "children": [{ "text": "" }] })
}

/// A page of `owner` whose body is `body` (written as the REST path
/// does: stored body, history).
async fn page_with(env: &Env, owner: Uuid, body: &[Value]) -> Uuid {
    let page = devotion_back::services::block_service::create_page(&env.pool, owner, &env.graph)
        .await
        .unwrap();
    LiveDocs::global()
        .write_body(&env.pool, page.id, None, body, owner)
        .await
        .unwrap();
    page.id
}

/// The readable upload, as attaching it in a page stores it.
/// A real name no other row holds, to look for afterwards.
fn real_name() -> String {
    format!("passeport-{}.pdf", Uuid::new_v4().simple())
}

async fn readable_upload(env: &Env, name: &str) -> Uuid {
    devotion_back::services::file_service::store_file(&env.pool, name, "application/pdf", READABLE)
        .await
        .unwrap()
        .id
}

fn file_header(preview: &str) -> Value {
    json!({ "v": 1, "level": "secret", "alg": "A256GCM", "kv": 1, "iv": IV, "preview": preview })
}

/// The encrypted upload, through the real upload route (which records
/// the uploader).
async fn encrypted_upload(env: &Env, token: &str) -> Uuid {
    let boundary = "devotion-test-boundary";
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"encryption\"\r\n\r\n{}\r\n\
         --{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"protected.bin\"\r\n\
         Content-Type: application/octet-stream\r\n\r\n",
        file_header("exp. 2031")
    )
    .into_bytes();
    body.extend_from_slice(b"ciphertext-bytes-and-tag-0123456789");
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let res = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/files/upload")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let bytes = axum::body::to_bytes(res.into_body(), common::MAX_TEST_BODY)
        .await
        .unwrap();
    let json: Value = serde_json::from_slice(&bytes).unwrap();
    json["data"]["id"].as_str().unwrap().parse().unwrap()
}

async fn protect_file(
    env: &Env,
    token: &str,
    page: Uuid,
    file: Uuid,
    protected: Option<Uuid>,
) -> Reply {
    let mut body = json!({ "fileId": file });
    if let Some(p) = protected {
        body["protectedFileId"] = json!(p);
    }
    call(
        env,
        As::User(token),
        "POST",
        &format!("/api/blocks/{page}/protect-file"),
        Some(body),
    )
    .await
}

/// How many rows of `table` hold `needle` (as text, or as bytes for the
/// live document updates).
async fn rows_holding(pool: &PgPool, sql: &str, needle: &str) -> i64 {
    sqlx::query_scalar(sql)
        .bind(needle)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn readable_copies(pool: &PgPool, file: Uuid, name: &str) -> Vec<String> {
    let mut found = Vec::new();
    for needle in [file.to_string(), name.to_string()] {
        for (what, sql) in [
            (
                "blocks",
                "SELECT COUNT(*) FROM blocks WHERE strpos(properties::text, $1) > 0",
            ),
            (
                "history",
                "SELECT COUNT(*) FROM block_revisions WHERE strpos(properties::text, $1) > 0",
            ),
            (
                "live document",
                "SELECT COUNT(*) FROM page_live_doc_updates WHERE position(convert_to($1, 'UTF8') in data) > 0",
            ),
            (
                "files",
                "SELECT COUNT(*) FROM files WHERE id::text = $1 OR filename = $1",
            ),
            (
                "captures",
                "SELECT COUNT(*) FROM document_captures WHERE file_id::text = $1",
            ),
        ] {
            let n = rows_holding(pool, sql, &needle).await;
            if n > 0 {
                found.push(format!("{what}: {n} row(s) hold {needle}"));
            }
        }
    }
    found
}

#[tokio::test]
async fn protecting_an_attached_file_leaves_no_readable_copy_anywhere() {
    let Some(env) = setup().await else { return };
    let p = person(&env).await;
    let name = real_name();
    let old = readable_upload(&env, &name).await;
    let stored: String = sqlx::query_scalar("SELECT storage_path FROM files WHERE id = $1")
        .bind(old)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    let on_disk = devotion_back::services::file_service::storage_root().join(&stored);
    assert!(on_disk.exists());

    // The page: two versions in its history hold the readable node, and
    // its live document's stored updates too.
    let page = page_with(&env, p.id, &[para("scan below"), file_node(old, &name)]).await;
    sqlx::query(
        "UPDATE block_revisions SET created_at = created_at - interval '1 day' WHERE block_id = $1",
    )
    .bind(page)
    .execute(&env.pool)
    .await
    .unwrap();
    let docs = LiveDocs::global();
    docs.join(&env.pool, page).await.unwrap();
    docs.leave(page).await;
    docs.write_body(
        &env.pool,
        page,
        None,
        &[para("scan below, passport"), file_node(old, &name)],
        p.id,
    )
    .await
    .unwrap();
    // A trashed copy of the page, edited live too, holds it as well.
    let copy = page_with(&env, p.id, &[file_node(old, &name)]).await;
    docs.join(&env.pool, copy).await.unwrap();
    docs.leave(copy).await;
    let r = call(
        &env,
        As::User(&p.token),
        "DELETE",
        &format!("/api/blocks/{copy}"),
        None,
    )
    .await;
    assert!(r.status.is_success(), "{} {}", r.status, r.body);
    // The capture it came from, and the example made from it.
    let capture =
        devotion_back::db::documents::create_capture(&env.pool, p.id, old, "application/pdf")
            .await
            .unwrap();
    devotion_back::db::documents::set_capture_summary(&env.pool, capture.id, "Romain's passport")
        .await
        .unwrap();
    devotion_back::db::documents::push_example(
        &env.pool,
        p.id,
        Uuid::new_v4(),
        capture.id,
        "Romain's passport",
        "Passport",
        &json!({}),
        5,
    )
    .await
    .unwrap();
    assert!(!readable_copies(&env.pool, old, &name).await.is_empty());

    // Asked first, before any gesture or upload: allowed.
    let r = protect_file(&env, &p.token, page, old, None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["data"]["allowed"], true);

    let new = encrypted_upload(&env, &p.token).await;
    let r = protect_file(&env, &p.token, page, old, Some(new)).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let node = &r.body["data"]["properties"]["content"][1];
    assert_eq!(node["url"], format!("/api/files/{new}"));
    assert_eq!(node["name"], "exp. 2031", "the hint, never the real name");
    assert_eq!(node["encryption"], file_header("exp. 2031"));
    assert_eq!(node["id"], "n1");
    assert_eq!(
        r.body["data"]["properties"]["content"][0],
        para("scan below, passport")
    );

    assert_eq!(
        readable_copies(&env.pool, old, &name).await,
        Vec::<String>::new()
    );
    assert_eq!(anywhere(&env.pool, &name).await, Vec::<String>::new());
    assert_eq!(
        anywhere(&env.pool, &old.to_string()).await,
        Vec::<String>::new()
    );
    assert!(!on_disk.exists(), "the readable bytes left the disk");
    let examples: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM document_examples WHERE user_id = $1 AND summary = $2",
    )
    .bind(p.id)
    .bind("Romain's passport")
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(examples, 0);
    // The trashed copy shows the protected file if it is restored.
    let trashed: Value = sqlx::query_scalar("SELECT properties FROM blocks WHERE id = $1")
        .bind(copy)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(trashed["content"][0]["url"], format!("/api/files/{new}"));
    // The live document still opens, with the protected file in it.
    let room = docs.join(&env.pool, page).await.unwrap();
    assert_eq!(room.body()[1]["url"], format!("/api/files/{new}"));
    docs.leave(page).await;

    // A retry answers with the page and changes nothing.
    let again = protect_file(&env, &p.token, page, old, Some(new)).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(
        again.body["data"]["properties"]["content"][1]["url"],
        format!("/api/files/{new}")
    );
}

#[tokio::test]
async fn a_file_attached_somewhere_else_too_is_refused_and_nothing_changes() {
    let Some(env) = setup().await else { return };
    let p = person(&env).await;
    let name = real_name();
    let old = readable_upload(&env, &name).await;
    let page = page_with(&env, p.id, &[file_node(old, &name)]).await;
    let other = page_with(&env, p.id, &[para("same scan"), file_node(old, &name)]).await;
    let new = encrypted_upload(&env, &p.token).await;

    for protected in [None, Some(new)] {
        let r = protect_file(&env, &p.token, page, old, protected).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.body);
        assert_eq!(r.body["error"]["code"], "FILE_USED_ELSEWHERE");
    }
    let body: Value =
        sqlx::query_scalar("SELECT properties -> 'content' FROM blocks WHERE id = $1")
            .bind(page)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(body, json!([file_node(old, &name)]));
    let still: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM files WHERE id = $1")
        .bind(old)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(
        still, 1,
        "the readable upload is still there, for the other page"
    );

    // The page's own cover counts as elsewhere too.
    sqlx::query("UPDATE blocks SET properties = properties - 'content' WHERE id = $1")
        .bind(other)
        .execute(&env.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE blocks SET properties = properties || jsonb_build_object('cover', $2::text) WHERE id = $1")
        .bind(page)
        .bind(format!("/api/files/{old}"))
        .execute(&env.pool)
        .await
        .unwrap();
    let r = protect_file(&env, &p.token, page, old, None).await;
    assert_eq!(r.body["error"]["code"], "FILE_USED_ELSEWHERE", "{}", r.body);
}

#[tokio::test]
async fn only_the_page_owner_swaps_in_an_encrypted_upload_of_their_own() {
    let Some(env) = setup().await else { return };
    let p = person(&env).await;
    let stranger = person(&env).await;
    let name = real_name();
    let old = readable_upload(&env, &name).await;
    let page = page_with(&env, p.id, &[file_node(old, &name)]).await;

    // Someone who cannot read the page gets what a missing page gets.
    let theirs = encrypted_upload(&env, &stranger.token).await;
    let r = protect_file(&env, &stranger.token, page, old, Some(theirs)).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.body);
    // Someone who may edit the page but does not own it is refused, asked
    // first or not: the file would go under their key, and the owner
    // could never open it again.
    let editor = person(&env).await;
    devotion_back::services::permission_service::grant(
        &env.pool,
        &env.graph,
        p.id,
        page,
        devotion_back::services::permission_service::Relation::Editor,
        devotion_back::services::permission_service::PermissionSubjectType::User,
        editor.id,
    )
    .await
    .unwrap();
    let editors = encrypted_upload(&env, &editor.token).await;
    for protected in [None, Some(editors)] {
        let r = protect_file(&env, &editor.token, page, old, protected).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.body);
        assert_eq!(r.body["error"]["code"], "FILE_PROTECT_OWNER_ONLY");
    }
    // Someone else's encrypted upload, or a readable one, is not a
    // replacement.
    let readable = readable_upload(&env, &name).await;
    for bad in [theirs, readable] {
        let r = protect_file(&env, &p.token, page, old, Some(bad)).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.body);
        assert_eq!(r.body["error"]["code"], "PROTECTED_FILE_INVALID");
    }
    // A file not in this page's body is not found there.
    let elsewhere = readable_upload(&env, &name).await;
    let r = protect_file(&env, &p.token, page, elsewhere, None).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.body);
    // An attachment already protected is said so.
    let mine = encrypted_upload(&env, &p.token).await;
    let protected_page = page_with(&env, p.id, &[file_node(mine, &name)]).await;
    let r = protect_file(&env, &p.token, protected_page, mine, None).await;
    assert_eq!(
        r.body["error"]["code"], "FILE_ALREADY_PROTECTED",
        "{}",
        r.body
    );
    // Nothing was erased along the way.
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM files WHERE id = $1")
        .bind(old)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn citing_someone_elses_file_in_ones_own_page_erases_nothing_of_theirs() {
    let Some(env) = setup().await else { return };
    let a = person(&env).await;
    let c = person(&env).await;
    let name = real_name();
    let old = readable_upload(&env, &name).await;
    // A's page held the file, then went to the trash: A's trash and A's
    // history still hold it. It is attached in no live page any more.
    let theirs = page_with(&env, a.id, &[para("scan"), file_node(old, &name)]).await;
    let r = call(
        &env,
        As::User(&a.token),
        "DELETE",
        &format!("/api/blocks/{theirs}"),
        None,
    )
    .await;
    assert!(r.status.is_success(), "{} {}", r.status, r.body);
    let history: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM block_revisions WHERE block_id = $1 AND strpos(properties::text, $2) > 0",
    )
    .bind(theirs)
    .bind(old.to_string())
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(history > 0);

    // C, who knows the file's id, cites it in their own page and asks.
    let mine = page_with(&env, c.id, &[file_node(old, &name)]).await;
    let new = encrypted_upload(&env, &c.token).await;
    for protected in [None, Some(new)] {
        let r = protect_file(&env, &c.token, mine, old, protected).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.body);
        assert_eq!(r.body["error"]["code"], "FILE_KEPT_ELSEWHERE");
    }
    // Nothing of A's moved: the trashed page, its history, the file.
    let trashed: Value = sqlx::query_scalar("SELECT properties FROM blocks WHERE id = $1")
        .bind(theirs)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(trashed["content"][1]["url"], format!("/api/files/{old}"));
    let still: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM block_revisions WHERE block_id = $1 AND strpos(properties::text, $2) > 0",
    )
    .bind(theirs)
    .bind(old.to_string())
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(still, history);
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM files WHERE id = $1")
        .bind(old)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(n, 1);

    // A document capture A made of a file cited nowhere else is A's too.
    let name = real_name();
    let captured = readable_upload(&env, &name).await;
    devotion_back::db::documents::create_capture(&env.pool, a.id, captured, "application/pdf")
        .await
        .unwrap();
    let mine = page_with(&env, c.id, &[file_node(captured, &name)]).await;
    let r = protect_file(&env, &c.token, mine, captured, None).await;
    assert_eq!(r.body["error"]["code"], "FILE_KEPT_ELSEWHERE", "{}", r.body);
    let captures: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM document_captures WHERE file_id = $1")
            .bind(captured)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(captures, 1);
}

#[tokio::test]
async fn a_failure_after_the_live_swap_puts_the_readable_file_back() {
    let Some(env) = setup().await else { return };
    let p = person(&env).await;
    let name = real_name();
    let old = readable_upload(&env, &name).await;
    let docs = LiveDocs::global();
    // The page is edited live: its body changes through its room first,
    // before the erasing transaction.
    let page = page_with(&env, p.id, &[para("scan"), file_node(old, &name)]).await;
    docs.join(&env.pool, page).await.unwrap();
    docs.leave(page).await;
    // Another page's stored live document mentions the file and cannot
    // be opened: compacting it, after the swap, fails.
    let other = page_with(&env, p.id, &[para("elsewhere")]).await;
    sqlx::query(
        "INSERT INTO page_live_doc_updates (page_id, data) VALUES ($1, convert_to($2, 'UTF8'))",
    )
    .bind(other)
    .bind(format!("not a document update {old}"))
    .execute(&env.pool)
    .await
    .unwrap();

    let new = encrypted_upload(&env, &p.token).await;
    let r = protect_file(&env, &p.token, page, old, Some(new)).await;
    assert!(r.status.is_server_error(), "{} {}", r.status, r.body);

    // Nothing changed: the page shows the readable file again, in its row
    // and in its live document, and the readable copy is all there.
    let body: Value =
        sqlx::query_scalar("SELECT properties -> 'content' FROM blocks WHERE id = $1")
            .bind(page)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(body[1], file_node(old, &name), "{body}");
    let room = docs.join(&env.pool, page).await.unwrap();
    assert_eq!(room.body()[1], file_node(old, &name));
    docs.leave(page).await;
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM files WHERE id = $1")
        .bind(old)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
    // The encrypted upload, attached nowhere, is gone.
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM files WHERE id = $1")
        .bind(new)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    // The block menu can offer it again, and the server would take it.
    let r = protect_file(&env, &p.token, page, old, None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
}

#[tokio::test]
async fn protecting_one_bill_keeps_the_example_of_another_with_the_same_summary() {
    let Some(env) = setup().await else { return };
    let p = person(&env).await;
    let collection = Uuid::new_v4();
    let mut bills = Vec::new();
    for month in ["septembre", "octobre"] {
        let name = real_name();
        let file = readable_upload(&env, &name).await;
        let capture =
            devotion_back::db::documents::create_capture(&env.pool, p.id, file, "application/pdf")
                .await
                .unwrap();
        devotion_back::db::documents::set_capture_summary(&env.pool, capture.id, "Facture EDF")
            .await
            .unwrap();
        devotion_back::db::documents::push_example(
            &env.pool,
            p.id,
            collection,
            capture.id,
            "Facture EDF",
            &format!("EDF {month}"),
            &json!({}),
            5,
        )
        .await
        .unwrap();
        bills.push((file, name));
    }
    let (file, name) = &bills[0];
    let page = page_with(&env, p.id, &[file_node(*file, name)]).await;
    let new = encrypted_upload(&env, &p.token).await;
    let r = protect_file(&env, &p.token, page, *file, Some(new)).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let left: Vec<String> = sqlx::query_scalar(
        "SELECT title FROM document_examples WHERE user_id = $1 AND collection_id = $2",
    )
    .bind(p.id)
    .bind(collection)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(left, vec!["EDF octobre".to_string()]);
}

/// Every text, JSON or byte column of every table that still holds
/// `needle`: what a readable copy would leave behind, wherever it is.
async fn anywhere(pool: &PgPool, needle: &str) -> Vec<String> {
    let columns: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT table_name::text, column_name::text, data_type::text FROM information_schema.columns \
         WHERE table_schema = 'public' AND table_name <> '_sqlx_migrations' \
           AND data_type IN ('text', 'character varying', 'json', 'jsonb', 'bytea', 'ARRAY')",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let mut found = Vec::new();
    for (table, column, kind) in columns {
        let test = if kind == "bytea" {
            format!("position(convert_to($1, 'UTF8') in \"{column}\") > 0")
        } else {
            format!("strpos(\"{column}\"::text, $1) > 0")
        };
        let n: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM \"{table}\" WHERE {test}"))
            .bind(needle)
            .fetch_one(pool)
            .await
            .unwrap();
        if n > 0 {
            found.push(format!("{table}.{column}: {n}"));
        }
    }
    found
}

#[tokio::test]
async fn a_page_never_edited_live_and_a_trashed_copy_keep_no_readable_copy_either() {
    let Some(env) = setup().await else { return };
    let p = person(&env).await;
    let name = real_name();
    let old = readable_upload(&env, &name).await;
    // Neither page is ever opened live: the body is swapped inside the
    // erasing transaction, the trashed copy rewritten in place.
    let page = page_with(&env, p.id, &[para("scan"), file_node(old, &name)]).await;
    sqlx::query(
        "UPDATE block_revisions SET created_at = created_at - interval '1 day' WHERE block_id = $1",
    )
    .bind(page)
    .execute(&env.pool)
    .await
    .unwrap();
    LiveDocs::global()
        .write_body(
            &env.pool,
            page,
            None,
            &[para("scan, again"), file_node(old, &name)],
            p.id,
        )
        .await
        .unwrap();
    let copy = page_with(&env, p.id, &[file_node(old, &name)]).await;
    let r = call(
        &env,
        As::User(&p.token),
        "DELETE",
        &format!("/api/blocks/{copy}"),
        None,
    )
    .await;
    assert!(r.status.is_success(), "{} {}", r.status, r.body);
    assert!(!anywhere(&env.pool, &name).await.is_empty());

    let new = encrypted_upload(&env, &p.token).await;
    let r = protect_file(&env, &p.token, page, old, Some(new)).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(
        r.body["data"]["properties"]["content"],
        json!([para("scan, again"), {
            "type": "file", "id": "n1", "url": format!("/api/files/{new}"), "name": "exp. 2031",
            "encryption": file_header("exp. 2031"), "isUpload": true, "children": [{ "text": "" }],
        }])
    );
    assert_eq!(
        anywhere(&env.pool, &name).await,
        Vec::<String>::new(),
        "the real name is nowhere"
    );
    assert_eq!(
        anywhere(&env.pool, &old.to_string()).await,
        Vec::<String>::new(),
        "the readable upload is referenced nowhere"
    );
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM files WHERE id = $1")
        .bind(old)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    // The history keeps its versions, with the protected file in them.
    let versions: Vec<Value> = sqlx::query_scalar(
        "SELECT properties FROM block_revisions WHERE block_id = $1 ORDER BY created_at",
    )
    .bind(page)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    // (The first version is the empty page as created.)
    let with_body: Vec<&Value> = versions
        .iter()
        .filter(|v| v.get("content").is_some())
        .collect();
    assert!(with_body.len() >= 2, "{versions:?}");
    for v in with_body {
        assert_eq!(v["content"][1]["url"], format!("/api/files/{new}"), "{v}");
    }
    let trashed: Value = sqlx::query_scalar("SELECT properties FROM blocks WHERE id = $1")
        .bind(copy)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(trashed["content"][0]["url"], format!("/api/files/{new}"));
}
