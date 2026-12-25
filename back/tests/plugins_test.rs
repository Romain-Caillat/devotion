//! plugins/declare-capabilities — who may use a plugin, and what leaves
//! towards it: nothing before approval, nothing undeclared.

use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, Request, StatusCode};
use axum::routing::{delete, get, post};
use axum::{Extension, Json, Router};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{as_test_user, connect_pool, create_user, read_json, user_identity};

use devotion_back::api::rest;
use devotion_back::services::auth::{CallerIdentity, DeviceLevel};
use devotion_back::services::plugin_service::PluginConfig;

const TOKEN: &str = "plugin-test-token";

#[derive(Clone)]
struct Plugin {
    manifest: Arc<Mutex<Value>>,
    calls: Arc<Mutex<Vec<Value>>>,
}

fn manifest() -> Value {
    json!({
        "protocol": 1,
        "id": "demo",
        "name": { "en": "Demo", "fr": "Démo" },
        "description": "One lamp",
        "panels": [{ "id": "main", "title": "Lamp" }],
        "actions": [{ "id": "switch", "label": "Switch the lamp" }],
        "ignored": "a newer plugin may send more"
    })
}

fn signed(headers: &HeaderMap) -> Result<(), StatusCode> {
    let given = headers.get("authorization").and_then(|v| v.to_str().ok());
    if given == Some(&format!("Bearer {TOKEN}")) {
        Ok(())
    } else {
        Err(StatusCode::UNAUTHORIZED)
    }
}

/// A plugin on this machine that remembers the actions it got.
async fn plugin() -> (Plugin, String) {
    let state = Plugin {
        manifest: Arc::new(Mutex::new(manifest())),
        calls: Arc::default(),
    };
    let app = Router::new()
        .route(
            "/manifest",
            get(|State(p): State<Plugin>, h: HeaderMap| async move {
                signed(&h)?;
                Ok::<_, StatusCode>(Json(p.manifest.lock().unwrap().clone()))
            }),
        )
        .route(
            "/events",
            get(|h: HeaderMap| async move {
                signed(&h)?;
                Ok::<_, StatusCode>("data: {\"panels\":{\"main\":[]}}\n\ndata: broken\n\n")
            }),
        )
        .route(
            "/action",
            post(
                |State(p): State<Plugin>, h: HeaderMap, Json(call): Json<Value>| async move {
                    signed(&h)?;
                    let refuse = call["value"] == "bad";
                    p.calls.lock().unwrap().push(call);
                    Ok::<_, StatusCode>(if refuse {
                        (
                            StatusCode::CONFLICT,
                            Json(json!({ "error": { "en": "No", "fr": "Non" } })),
                        )
                    } else {
                        (StatusCode::OK, Json(json!({})))
                    })
                },
            ),
        )
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (state, format!("http://{addr}"))
}

struct Client {
    app: Router,
    caller: CallerIdentity,
}

impl Client {
    async fn new(pool: &PgPool, admin: bool) -> Self {
        let email = format!("plugins-{}@home.test", Uuid::new_v4());
        let user = create_user(pool, &email, admin).await;
        let app = Router::new()
            .route(
                "/api/plugins",
                get(rest::plugins::list).post(rest::plugins::add),
            )
            .route("/api/plugins/{id}", delete(rest::plugins::remove))
            .route("/api/plugins/{id}/offer", get(rest::plugins::offer))
            .route("/api/plugins/{id}/approve", post(rest::plugins::approve))
            .route("/api/plugins/{id}/events", get(rest::plugins::events))
            .route("/api/plugins/{id}/action", post(rest::plugins::action))
            .with_state(pool.clone())
            .layer(Extension(PluginConfig::new(Some(&[7u8; 32]))));
        Self {
            app: as_test_user(app, pool.clone()),
            caller: user_identity(user),
        }
    }

    async fn raw(&self, method: &str, path: &str, body: Value) -> axum::response::Response {
        let mut req = Request::builder()
            .method(method)
            .uri(format!("/api/plugins{path}"))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        req.extensions_mut().insert(self.caller.clone());
        self.app.clone().oneshot(req).await.unwrap()
    }

    async fn send(&self, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
        let res = self.raw(method, path, body).await;
        let status = res.status();
        if status == StatusCode::NO_CONTENT {
            return (status, Value::Null);
        }
        (status, read_json(res).await)
    }

    async fn refused(&self, method: &str, path: &str, body: Value) -> String {
        let (status, body) = self.send(method, path, body).await;
        assert!(status.is_client_error(), "{method} {path}: {status}");
        body["error"]["code"].as_str().unwrap_or_default().into()
    }

    /// Adds the plugin; its path once stored.
    async fn add(&self, url: &str) -> String {
        let (status, body) = self
            .send("POST", "", json!({ "url": url, "token": TOKEN }))
            .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert!(!body.to_string().contains(TOKEN));
        assert_eq!(body["data"]["manifest"], Value::Null);
        format!("/{}", body["data"]["id"].as_str().unwrap())
    }

    async fn approve(&self, path: &str) {
        let (_, offer) = self
            .send("GET", &format!("{path}/offer"), Value::Null)
            .await;
        assert_eq!(offer["data"]["approved"], false);
        let shown = json!({ "manifest": offer["data"]["manifest"] });
        let (status, body) = self.send("POST", &format!("{path}/approve"), shown).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
}

#[tokio::test]
async fn only_an_administrator_in_person_reaches_any_route() {
    let Some(pool) = connect_pool("plugins_access").await else {
        return;
    };
    let (seen, url) = plugin().await;
    let admin = Client::new(&pool, true).await;
    let path = admin.add(&url).await;
    admin.approve(&path).await;

    let member = Client::new(&pool, false).await;
    let mut wall = Client::new(&pool, true).await;
    wall.caller.device_level = DeviceLevel::Restricted;
    for other in [&member, &wall] {
        for (method, tail) in [
            ("GET", String::new()),
            ("POST", String::new()),
            ("DELETE", path.clone()),
            ("GET", format!("{path}/offer")),
            ("POST", format!("{path}/approve")),
            ("GET", format!("{path}/events")),
            ("POST", format!("{path}/action")),
        ] {
            let code = other
                .refused(method, &tail, json!({ "action": "switch" }))
                .await;
            assert_eq!(code, "INSUFFICIENT_ROLE_FOR_PLUGINS", "{method} {tail}");
        }
    }
    assert!(seen.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn nothing_is_shown_or_sent_before_approval_nor_undeclared_after() {
    let Some(pool) = connect_pool("plugins_approval").await else {
        return;
    };
    let (seen, url) = plugin().await;
    let admin = Client::new(&pool, true).await;
    let path = admin.add(&url).await;
    let (events, action) = (format!("{path}/events"), format!("{path}/action"));
    let switch = json!({ "action": "switch", "key": "a", "value": true });

    assert_eq!(
        admin.refused("GET", &events, Value::Null).await,
        "PLUGIN_NOT_APPROVED"
    );
    assert_eq!(
        admin.refused("POST", &action, switch.clone()).await,
        "PLUGIN_NOT_APPROVED"
    );
    // Approving something else than what is offered now.
    let mut other = manifest();
    other["actions"] = json!([]);
    let code = admin
        .refused(
            "POST",
            &format!("{path}/approve"),
            json!({ "manifest": other }),
        )
        .await;
    assert_eq!(code, "PLUGIN_CHANGED");

    admin.approve(&path).await;
    let res = admin.raw("GET", &events, Value::Null).await;
    assert_eq!(res.status(), StatusCode::OK);
    let text = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .unwrap();
    let text = String::from_utf8(text.to_vec()).unwrap();
    assert!(text.contains("event: state\ndata: {\"panels\":{\"main\":[]}}"));
    assert!(!text.contains("broken"));

    let (status, body) = admin.send("POST", &action, switch.clone()).await;
    assert_eq!(
        (status, &body["data"]["refused"]),
        (StatusCode::OK, &Value::Null)
    );
    assert_eq!(*seen.calls.lock().unwrap(), [switch]);
    let (_, body) = admin
        .send(
            "POST",
            &action,
            json!({ "action": "switch", "value": "bad" }),
        )
        .await;
    assert_eq!(body["data"]["refused"]["fr"], "Non");
    let code = admin
        .refused("POST", &action, json!({ "action": "erase" }))
        .await;
    assert_eq!(code, "PLUGIN_ACTION_UNKNOWN");
    assert_eq!(seen.calls.lock().unwrap().len(), 2);

    // The plugin now asks for more: closed until someone looks at it.
    seen.manifest.lock().unwrap()["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "id": "erase", "label": "Erase everything" }));
    assert_eq!(
        admin.refused("GET", &events, Value::Null).await,
        "PLUGIN_CHANGED"
    );
    admin.approve(&path).await;

    let journal: Vec<(String, Value)> =
        sqlx::query_as("SELECT event, details FROM audit_events WHERE actor_id = $1 ORDER BY id")
            .bind(admin.caller.subject_id)
            .fetch_all(&pool)
            .await
            .unwrap();
    let names: Vec<&str> = journal.iter().map(|(e, _)| e.as_str()).collect();
    assert_eq!(
        names,
        [
            "plugin_approved",
            "plugin_acted",
            "plugin_acted",
            "plugin_approved"
        ]
    );
    assert_eq!(
        journal[2].1,
        json!({ "plugin": "demo", "action": "switch", "ok": false })
    );

    assert_eq!(
        admin.send("DELETE", &path, Value::Null).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        admin.send("DELETE", &path, Value::Null).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn a_plugin_that_cannot_be_used_is_not_stored() {
    let Some(pool) = connect_pool("plugins_add").await else {
        return;
    };
    let (seen, url) = plugin().await;
    let admin = Client::new(&pool, true).await;
    for (body, code) in [
        (
            json!({ "url": url, "token": "wrong" }),
            "PLUGIN_UNREACHABLE",
        ),
        (
            json!({ "url": "http://10.0.0.5:8094", "token": TOKEN }),
            "VALIDATION_ERROR_PLUGIN_URL",
        ),
        (
            json!({ "url": url, "token": "two words" }),
            "VALIDATION_ERROR_PLUGIN_TOKEN",
        ),
        (
            json!({ "url": url, "token": TOKEN, "certificate": "not a certificate" }),
            "VALIDATION_ERROR_PLUGIN_CERTIFICATE",
        ),
    ] {
        assert_eq!(admin.refused("POST", "", body).await, code);
    }
    for (key, value) in [
        ("protocol", json!(2)),
        ("panels", json!([])),
        ("panels", json!([{ "id": "Up/../x", "title": "x" }])),
        (
            "actions",
            json!([{ "id": "a", "label": "x" }, { "id": "a", "label": "y" }]),
        ),
        ("name", json!("")),
    ] {
        let mut broken = manifest();
        broken[key] = value;
        *seen.manifest.lock().unwrap() = broken;
        let code = admin
            .refused("POST", "", json!({ "url": url, "token": TOKEN }))
            .await;
        assert_eq!(code, "PLUGIN_BAD_MANIFEST", "{key}");
    }
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM plugins WHERE url = $1")
        .bind(&url)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, 0);
}

#[tokio::test]
async fn a_plugin_widget_names_a_plugin_and_a_panel_and_nothing_else() {
    let Some(pool) = connect_pool("plugins_widget").await else {
        return;
    };
    let app = as_test_user(
        Router::new()
            .route(
                "/api/blocks/dashboards",
                post(rest::blocks::create_dashboard),
            )
            .route("/api/blocks/{id}/widgets", post(rest::blocks::add_widget))
            .with_state(pool.clone()),
        pool.clone(),
    );
    let send = |uri: String, body: Value| {
        let app = app.clone();
        async move {
            let req = Request::post(uri)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap();
            let res = app.oneshot(req).await.unwrap();
            (res.status(), read_json(res).await)
        }
    };
    let (_, body) = send("/api/blocks/dashboards".into(), json!({})).await;
    let uri = format!(
        "/api/blocks/{}/widgets",
        body["data"]["id"].as_str().unwrap()
    );
    let plugin = Uuid::new_v4();
    let good = json!({ "plugin": plugin, "panel": "main" });
    let (status, body) = send(uri.clone(), json!({ "type": "plugin", "config": good })).await;
    assert!(status.is_success(), "{body}");
    assert_eq!(body["data"]["properties"]["layout"][0]["config"], good);
    for config in [
        json!({ "plugin": "x", "panel": "main" }),
        json!({ "plugin": plugin, "panel": "<b>" }),
        json!({ "plugin": plugin }),
        json!({ "plugin": plugin, "panel": "main", "url": "x" }),
    ] {
        let (status, body) = send(uri.clone(), json!({ "type": "plugin", "config": config })).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            body["error"]["code"],
            "VALIDATION_ERROR_WIDGET_CONFIG_PLUGIN"
        );
    }
}
