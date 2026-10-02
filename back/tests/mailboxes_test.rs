//! capture/sync-mailboxes — the HTTP routes against the fake IMAP
//! mailbox (`services::mail::fake`, real TLS on 127.0.0.1, its
//! authority trusted through `dev_roots`; private addresses allowed by
//! the test config except where the guard itself is under test).

use std::io::Write;
use std::sync::{Arc, Mutex, OnceLock};

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::routing::{delete, get, post};
use chrono::{Duration, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{connect_pool, user_identity};

use devotion_back::api::rest;
use devotion_back::middleware::auth::{DeviceRoute, device_route};
use devotion_back::services::auth::{CallerIdentity, SubjectType};
use devotion_back::services::mail::MailConfig;
use devotion_back::services::mail::fake::{self, FakeMailbox, FakeSmtp, SmtpMode, SmtpQuirks};
use devotion_back::services::mail::filing::run_filings_once;
use devotion_back::services::mail::send::run_outbox_once;
use devotion_back::services::permission_service::{PermissionGraph, PermissionGraphExt};

const HMAC_KEY: [u8; 32] = [7u8; 32];
const USERNAME: &str = "owner@example.org";
/// Distinctive, so a leak anywhere is found by a plain search.
const PASSWORD: &str = "Zq9-app-passw0rd-NEVER-LOGGED";
const WRONG_PASSWORD: &str = "Wr0ng-app-passw0rd-NEVER-LOGGED";

// ------------------------------------------------------------------ logs

/// Every log line of this test binary, at TRACE for everything, through
/// the same IMAP filter as the server (`quiet_imap_logs`).
static LOGS: OnceLock<Arc<Mutex<Vec<u8>>>> = OnceLock::new();

#[derive(Clone)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl Write for Capture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn capture_logs() -> Arc<Mutex<Vec<u8>>> {
    LOGS.get_or_init(|| {
        use tracing_subscriber::prelude::*;
        let buf = Arc::new(Mutex::new(Vec::new()));
        let writer = Capture(buf.clone());
        let _ = tracing_subscriber::registry()
            .with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(move || writer.clone())
                    .with_filter(tracing_subscriber::EnvFilter::new("trace"))
                    .with_filter(devotion_back::services::mail::quiet_imap_logs()),
            )
            .try_init();
        buf
    })
    .clone()
}

fn logs_text() -> String {
    String::from_utf8_lossy(&capture_logs().lock().unwrap()).to_string()
}

// ---------------------------------------------------------------- router

fn config(fake: &FakeMailbox, allow_private: bool, trust_fake: bool) -> MailConfig {
    let mut cfg = MailConfig::new(Some(&HMAC_KEY));
    cfg.allow_private = allow_private;
    if trust_fake {
        cfg.dev_roots = vec![fake.ca_der()];
    }
    cfg
}

/// `x-test-user` names the caller; `x-test-guest` makes it a share-link
/// guest; neither = no identity.
fn app(pool: PgPool, cfg: MailConfig) -> Router {
    use axum::extract::Request as AxumRequest;
    use axum::middleware::Next;
    let graph_pool = pool.clone();
    Router::new()
        .route(
            "/api/mailboxes",
            get(rest::mailboxes::list).post(rest::mailboxes::create),
        )
        .route("/api/mailboxes/guess", post(rest::mailboxes::guess))
        .route("/api/mailboxes/test", post(rest::mailboxes::test))
        .route("/api/mailboxes/{id}", delete(rest::mailboxes::delete))
        .route("/api/mailboxes/{id}/sync", post(rest::mailboxes::sync))
        .route("/api/mails", get(rest::mailboxes::list_mails))
        .route(
            "/api/mails/unread-count",
            get(rest::mailboxes::unread_count),
        )
        .route(
            "/api/mails/{id}/seen",
            axum::routing::put(rest::mailboxes::set_seen),
        )
        .route("/api/mails/{id}", get(rest::mailboxes::get_mail))
        .route(
            "/api/mails/{id}/inline-images",
            get(rest::mailboxes::inline_images),
        )
        .route(
            "/api/mails/{id}/remote-images/{n}",
            get(rest::mailboxes::remote_image),
        )
        .route(
            "/api/mails/{id}/attachments/{index}",
            get(rest::mailboxes::attachment),
        )
        .route(
            "/api/mails/{id}/sender-images",
            axum::routing::put(rest::mailboxes::sender_images),
        )
        .route("/api/mail-drafts", post(rest::mailboxes::create_draft))
        .route(
            "/api/mail-drafts/{id}",
            get(rest::mailboxes::get_draft)
                .put(rest::mailboxes::update_draft)
                .delete(rest::mailboxes::delete_draft),
        )
        .route(
            "/api/mail-drafts/{id}/files",
            post(rest::mailboxes::add_draft_file),
        )
        .route(
            "/api/mail-drafts/{id}/files/{file_id}",
            delete(rest::mailboxes::remove_draft_file),
        )
        .route(
            "/api/mail-drafts/{id}/send",
            post(rest::mailboxes::send_draft),
        )
        .route(
            "/api/mail-drafts/{id}/cancel",
            post(rest::mailboxes::cancel_send),
        )
        .route("/api/mail-recipients", get(rest::mailboxes::known_people))
        .route(
            "/api/mailboxes/{id}/smtp",
            axum::routing::put(rest::mailboxes::set_smtp),
        )
        .with_state(pool)
        .layer(axum::Extension(cfg))
        .layer(axum::middleware::from_fn(
            move |mut req: AxumRequest, next: Next| {
                let pool = graph_pool.clone();
                async move {
                    let header = |req: &AxumRequest, name: &str| {
                        req.headers()
                            .get(name)
                            .and_then(|v| v.to_str().ok())
                            .and_then(|v| v.parse::<Uuid>().ok())
                    };
                    let (user, guest) = (header(&req, "x-test-user"), header(&req, "x-test-guest"));
                    if let Some(user) = user {
                        req.extensions_mut().insert(user_identity(user));
                    } else if let Some(guest) = guest {
                        let identity = CallerIdentity {
                            subject_type: SubjectType::Guest,
                            ..user_identity(guest)
                        };
                        req.extensions_mut().insert(identity);
                    }
                    let graph = PermissionGraph::build_from_db(&pool).await.expect("graph");
                    req.extensions_mut()
                        .insert::<PermissionGraphExt>(Arc::new(graph));
                    next.run(req).await
                }
            },
        ))
}

#[derive(Clone, Copy)]
enum Caller {
    User(Uuid),
    Guest(Uuid),
    Nobody,
}

struct Harness {
    pool: PgPool,
    cfg: MailConfig,
}

impl Harness {
    fn clone_ref(&self) -> Harness {
        Harness {
            pool: self.pool.clone(),
            cfg: self.cfg.clone(),
        }
    }

    async fn call_as(
        &self,
        caller: Caller,
        method: Method,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        match caller {
            Caller::User(u) => req = req.header("x-test-user", u.to_string()),
            Caller::Guest(g) => req = req.header("x-test-guest", g.to_string()),
            Caller::Nobody => {}
        }
        let req = match body {
            Some(b) => req
                .header("content-type", "application/json")
                .body(Body::from(b.to_string()))
                .unwrap(),
            None => req.body(Body::empty()).unwrap(),
        };
        let res = app(self.pool.clone(), self.cfg.clone())
            .oneshot(req)
            .await
            .unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 22)
            .await
            .unwrap();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        };
        (status, body)
    }

    async fn call(
        &self,
        user: Uuid,
        method: Method,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        self.call_as(Caller::User(user), method, uri, body).await
    }

    /// A GET whose answer is bytes, not JSON: status, headers, body.
    async fn get_bytes(
        &self,
        user: Uuid,
        uri: &str,
    ) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        let req = Request::builder()
            .method(Method::GET)
            .uri(uri)
            .header("x-test-user", user.to_string())
            .body(Body::empty())
            .unwrap();
        let res = app(self.pool.clone(), self.cfg.clone())
            .oneshot(req)
            .await
            .unwrap();
        let status = res.status();
        let headers = res.headers().clone();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 26)
            .await
            .unwrap();
        (status, headers, bytes.to_vec())
    }
}

async fn seed_user(pool: &PgPool) -> Uuid {
    sqlx::query_scalar("INSERT INTO users (email) VALUES ($1) RETURNING id")
        .bind(format!("mail-{}@example.test", Uuid::new_v4()))
        .fetch_one(pool)
        .await
        .unwrap()
}

fn connect_body(fake: &FakeMailbox, address: &str, password: &str) -> Value {
    json!({
        "address": address,
        "username": USERNAME,
        "password": password,
        "host": "127.0.0.1",
        "port": fake.port(),
    })
}

async fn add_mailbox(h: &Harness, owner: Uuid, fake: &FakeMailbox) -> String {
    let address = format!("owner-{}@example.org", Uuid::new_v4().simple());
    let (status, body) = h
        .call(
            owner,
            Method::POST,
            "/api/mailboxes",
            Some(connect_body(fake, &address, PASSWORD)),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body["data"]["id"].as_str().unwrap().to_string()
}

async fn sync(h: &Harness, owner: Uuid, id: &str) -> Value {
    let (status, body) = h
        .call(
            owner,
            Method::POST,
            &format!("/api/mailboxes/{id}/sync"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["data"].clone()
}

fn days_ago(n: i64) -> chrono::DateTime<Utc> {
    Utc::now() - Duration::days(n)
}

// ----------------------------------------------------------------- tests

#[tokio::test]
async fn a_mailbox_is_copied_once_then_only_its_new_mail_is_added() {
    capture_logs();
    let Some(pool) = connect_pool("mailboxes_test").await else {
        return;
    };
    let fake = FakeMailbox::start(USERNAME, PASSWORD).await.unwrap();
    let h = Harness {
        cfg: config(&fake, true, true),
        pool,
    };
    let owner = seed_user(&h.pool).await;
    let other = seed_user(&h.pool).await;

    // Two years old: outside the first copy. Then two recent mails, one
    // of them carrying a large attachment, and one sent mail.
    fake.deliver(
        "INBOX",
        fake::message(
            "old@example.org",
            USERNAME,
            "Ancient",
            days_ago(800),
            "Long ago.",
        ),
        days_ago(800),
    );
    let alice_uid = fake.deliver(
        "INBOX",
        fake::message(
            "\"Alice Martin\" <alice@example.org>",
            USERNAME,
            "Rendez-vous",
            days_ago(3),
            "Rendez-vous mardi à 10 h.",
        ),
        days_ago(3),
    );
    let scan_uid = fake.deliver(
        "INBOX",
        fake::message_with_attachment(
            "bank@example.org",
            USERNAME,
            "Relevé",
            days_ago(2),
            "Votre relevé est en pièce jointe.",
            "releve.pdf",
            400 * 1024,
        ),
        days_ago(2),
    );
    fake.deliver(
        "Sent",
        fake::message(
            USERNAME,
            "alice@example.org",
            "Re: Rendez-vous",
            days_ago(1),
            "Parfait.",
        ),
        days_ago(1),
    );

    // Testing stores nothing.
    let (status, tested) = h
        .call(
            owner,
            Method::POST,
            "/api/mailboxes/test",
            Some(connect_body(&fake, "owner@example.org", PASSWORD)),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(tested["data"], json!({ "ok": true, "error": null }));
    let (_, list) = h.call(owner, Method::GET, "/api/mailboxes", None).await;
    assert_eq!(list["data"], json!([]));

    let address = format!("owner-{}@example.org", Uuid::new_v4().simple());
    let (status, created) = h
        .call(
            owner,
            Method::POST,
            "/api/mailboxes",
            Some(connect_body(&fake, &address, PASSWORD)),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let id = created["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(created["data"]["status"], "pending");
    assert_eq!(created["data"]["username"], USERNAME);
    assert_eq!(created["data"]["message_count"], 0);
    assert!(!created.to_string().contains(PASSWORD));

    let synced = sync(&h, owner, &id).await;
    assert_eq!(synced["status"], "ok", "{synced}");
    assert_eq!(synced["message_count"], 3);
    assert_eq!(synced["last_error"], Value::Null);
    assert!(synced["last_synced_at"].is_string());

    let (status, inbox) = h
        .call(
            owner,
            Method::GET,
            &format!("/api/mails?mailbox_id={id}&folder=inbox"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{inbox}");
    let items = inbox["data"]["items"].as_array().unwrap().clone();
    assert_eq!(items.len(), 2);
    assert_eq!(inbox["data"]["next_before"], Value::Null);
    // Newest first.
    assert_eq!(items[0]["subject"], "Relevé");
    assert_eq!(items[0]["has_attachments"], true);
    assert_eq!(items[1]["from_name"], "Alice Martin");
    assert_eq!(items[1]["from_address"], "alice@example.org");
    assert_eq!(items[1]["to"][0]["address"], USERNAME);
    assert_eq!(items[1]["snippet"], "Rendez-vous mardi à 10 h.");

    let (status, scan) = h
        .call(
            owner,
            Method::GET,
            &format!("/api/mails/{}", items[0]["id"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(scan["data"]["text"], "Votre relevé est en pièce jointe.");
    assert_eq!(scan["data"]["text_truncated"], false);
    assert_eq!(scan["data"]["attachments"][0]["name"], "releve.pdf");
    assert_eq!(scan["data"]["attachments"][0]["mime"], "application/pdf");
    assert!(scan["data"]["attachments"][0]["size"].as_i64().unwrap() > 400 * 1024);
    assert_eq!(scan["data"]["folder"], "inbox");

    let (_, sent) = h
        .call(
            owner,
            Method::GET,
            &format!("/api/mails?mailbox_id={id}&folder=sent"),
            None,
        )
        .await;
    assert_eq!(sent["data"]["items"][0]["subject"], "Re: Rendez-vous");

    // The large message: header, structure and its text part only; the
    // small ones whole. (`<tag> UID FETCH <set> <items>`.)
    let commands = fake.commands();
    let fetched_whole = |uid: u32| {
        commands.iter().any(|c| {
            c.ends_with("(UID BODY.PEEK[])")
                && c.split_whitespace()
                    .nth(3)
                    .is_some_and(|set| set.split(',').any(|u| u == uid.to_string()))
        })
    };
    assert!(fetched_whole(alice_uid), "{commands:?}");
    assert!(!fetched_whole(scan_uid), "{commands:?}");
    assert!(
        commands
            .iter()
            .any(|c| c.contains(&format!("FETCH {scan_uid} (UID BODY.PEEK[1]<0.")))
    );

    // A new mail arrives: the next copy adds it, and only it.
    fake.deliver(
        "INBOX",
        fake::message(
            "carol@example.org",
            USERNAME,
            "Nouveau",
            Utc::now(),
            "Bonjour.",
        ),
        Utc::now(),
    );
    assert_eq!(sync(&h, owner, &id).await["message_count"], 4);
    assert_eq!(sync(&h, owner, &id).await["message_count"], 4);
    let (_, all) = h
        .call(
            owner,
            Method::GET,
            &format!("/api/mails?mailbox_id={id}"),
            None,
        )
        .await;
    let subjects: Vec<&str> = all["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["subject"].as_str().unwrap())
        .collect();
    assert_eq!(
        subjects,
        ["Nouveau", "Re: Rendez-vous", "Relevé", "Rendez-vous"]
    );

    // Nothing that writes ever reached the mailbox.
    assert_eq!(fake.writes(), Vec::<String>::new());
    assert!(commands.iter().any(|c| c.contains("EXAMINE")));

    // Another person of the household sees none of it.
    let (_, list) = h.call(other, Method::GET, "/api/mailboxes", None).await;
    assert_eq!(list["data"], json!([]));
    let (status, mails) = h.call(other, Method::GET, "/api/mails", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(mails["data"]["items"], json!([]));
    let mail_id = items[1]["id"].as_str().unwrap();
    for (method, uri) in [
        (Method::GET, format!("/api/mails?mailbox_id={id}")),
        (Method::GET, format!("/api/mails/{mail_id}")),
        (Method::POST, format!("/api/mailboxes/{id}/sync")),
        (Method::DELETE, format!("/api/mailboxes/{id}")),
    ] {
        let (status, _) = h.call(other, method.clone(), &uri, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {uri}");
    }
    // Share-link guests and anonymous callers get nothing either.
    for caller in [Caller::Guest(owner), Caller::Nobody] {
        for uri in [
            "/api/mailboxes".to_string(),
            "/api/mails".to_string(),
            format!("/api/mails/{mail_id}"),
        ] {
            let (status, _) = h.call_as(caller, Method::GET, &uri, None).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
        }
    }

    // The journal says who connected which address, never the password.
    let journal: Vec<(String, Value)> = sqlx::query_as(
        "SELECT event, details FROM audit_events WHERE object_id = $1::uuid ORDER BY id",
    )
    .bind(&id)
    .fetch_all(&h.pool)
    .await
    .unwrap();
    assert_eq!(journal[0].0, "mailbox_added");
    // The journal names who and which mailbox (by id), never the address:
    // another member's address must not reach the owner-read journal.
    assert_eq!(journal[0].1, json!({}));
    assert!(!journal[0].1.to_string().contains(address.as_str()));

    // Removing the mailbox erases it and every copied mail.
    let (status, _) = h
        .call(owner, Method::DELETE, &format!("/api/mailboxes/{id}"), None)
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let left: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM mails WHERE mailbox_id = $1::uuid),
                (SELECT count(*) FROM mailbox_folders WHERE mailbox_id = $1::uuid)",
    )
    .bind(&id)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(left, (0, 0));
    let (status, _) = h
        .call(owner, Method::GET, &format!("/api/mails/{mail_id}"), None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let removed: Option<Value> = sqlx::query_scalar(
        "SELECT details FROM audit_events WHERE object_id = $1::uuid AND event = 'mailbox_removed'",
    )
    .bind(&id)
    .fetch_optional(&h.pool)
    .await
    .unwrap();
    assert_eq!(removed.unwrap(), json!({}));
}

/// A single large message whose structure the client cannot parse (a
/// non-UTF-8 field, here) must be stepped over, not freeze the whole
/// folder behind a false "server unreachable".
#[tokio::test]
async fn one_unreadable_message_is_skipped_not_the_whole_folder() {
    capture_logs();
    let Some(pool) = connect_pool("mailboxes_test").await else {
        return;
    };
    let fake = FakeMailbox::start(USERNAME, PASSWORD).await.unwrap();
    let h = Harness {
        cfg: config(&fake, true, true),
        pool,
    };
    let owner = seed_user(&h.pool).await;

    // Two small mails, then a large one (so it is read through its
    // structure) whose BODYSTRUCTURE carries raw non-UTF-8 bytes in a
    // filename — what some servers echo back from a Latin-1 attachment.
    fake.deliver(
        "INBOX",
        fake::message("a@example.org", USERNAME, "First", days_ago(5), "one"),
        days_ago(5),
    );
    fake.deliver(
        "INBOX",
        fake::message("b@example.org", USERNAME, "Second", days_ago(4), "two"),
        days_ago(4),
    );
    let bad_uid = fake.deliver(
        "INBOX",
        fake::message_with_attachment(
            "c@example.org",
            USERNAME,
            "Unreadable",
            days_ago(3),
            "has a broken structure",
            "resume.pdf",
            400 * 1024,
        ),
        days_ago(3),
    );
    let mut bad = b"(\"application\" \"pdf\" (\"name\" \"".to_vec();
    bad.push(0xE9); // a lone Latin-1 byte: not valid UTF-8
    bad.extend_from_slice(b"resume.pdf\") NIL NIL \"base64\" 100 NIL NIL NIL)");
    fake.set_structure("INBOX", bad_uid, bad);
    fake.deliver(
        "Sent",
        fake::message(USERNAME, "a@example.org", "Reply", days_ago(2), "sent"),
        days_ago(2),
    );

    let id = add_mailbox(&h, owner, &fake).await;
    // Settle: the skip ends a pass early and reconnects, so copy a few
    // times until it reports a clean, finished state.
    let mut last = Value::Null;
    for _ in 0..5 {
        last = sync(&h, owner, &id).await;
    }
    assert_eq!(last["status"], "ok", "{last}");
    // Never the false "unreachable": a skip is not a network fault.
    assert_eq!(last["last_error"], Value::Null, "{last}");
    // The two good inbox mails and the one sent mail, never the bad one.
    assert_eq!(last["message_count"], 3, "{last}");

    let (_, inbox) = h
        .call(
            owner,
            Method::GET,
            &format!("/api/mails?mailbox_id={id}&folder=inbox"),
            None,
        )
        .await;
    let subjects: Vec<&str> = inbox["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["subject"].as_str().unwrap())
        .collect();
    assert_eq!(subjects, ["Second", "First"]);
    assert!(
        logs_text().contains("mail skipped"),
        "a skip must be logged"
    );

    // The folder is not frozen: a new mail after the bad one still copies.
    fake.deliver(
        "INBOX",
        fake::message("d@example.org", USERNAME, "After", Utc::now(), "new"),
        Utc::now(),
    );
    for _ in 0..3 {
        last = sync(&h, owner, &id).await;
    }
    assert_eq!(last["message_count"], 4, "{last}");
    let (_, inbox) = h
        .call(
            owner,
            Method::GET,
            &format!("/api/mails?mailbox_id={id}&folder=inbox"),
            None,
        )
        .await;
    assert_eq!(inbox["data"]["items"][0]["subject"], "After");
    assert_eq!(fake.writes(), Vec::<String>::new());
}

#[tokio::test]
async fn a_new_uidvalidity_starts_the_folder_over_without_duplicates() {
    capture_logs();
    let Some(pool) = connect_pool("mailboxes_test").await else {
        return;
    };
    let fake = FakeMailbox::start(USERNAME, PASSWORD).await.unwrap();
    let h = Harness {
        cfg: config(&fake, true, true),
        pool,
    };
    let owner = seed_user(&h.pool).await;
    for n in 0..2 {
        fake.deliver(
            "INBOX",
            fake::message(
                "a@example.org",
                USERNAME,
                &format!("Mail {n}"),
                days_ago(5 - n),
                "x",
            ),
            days_ago(5 - n),
        );
    }
    // A server without the \Sent mark: found by its French name.
    fake.rename_sent("Envoy&AOk-s", false);
    fake.deliver(
        "Envoy&AOk-s",
        fake::message(USERNAME, "b@example.org", "Envoyé", days_ago(1), "y"),
        days_ago(1),
    );
    let id = add_mailbox(&h, owner, &fake).await;
    assert_eq!(sync(&h, owner, &id).await["message_count"], 3);

    // The store was rebuilt: same mails, new UIDs, new UIDVALIDITY.
    fake.renumber("INBOX", 77);
    fake.deliver(
        "INBOX",
        fake::message("a@example.org", USERNAME, "Mail 2", days_ago(0), "z"),
        days_ago(0),
    );
    assert_eq!(sync(&h, owner, &id).await["message_count"], 4);
    let rows: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT folder, uidvalidity, uid FROM mails WHERE mailbox_id = $1::uuid ORDER BY folder, uid",
    )
    .bind(&id)
    .fetch_all(&h.pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![
            ("inbox".to_string(), 77, 1),
            ("inbox".to_string(), 77, 2),
            ("inbox".to_string(), 77, 3),
            ("sent".to_string(), 1, 1),
        ]
    );
    assert_eq!(fake.writes(), Vec::<String>::new());
}

#[tokio::test]
async fn a_refused_password_is_told_without_the_password_anywhere() {
    let logs = capture_logs();
    let Some(pool) = connect_pool("mailboxes_test").await else {
        return;
    };
    let fake = FakeMailbox::start(USERNAME, PASSWORD).await.unwrap();
    let h = Harness {
        cfg: config(&fake, true, true),
        pool,
    };
    let owner = seed_user(&h.pool).await;

    let (status, tested) = h
        .call(
            owner,
            Method::POST,
            "/api/mailboxes/test",
            Some(connect_body(&fake, "owner@example.org", WRONG_PASSWORD)),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        tested["data"],
        json!({ "ok": false, "error": "auth_failed" })
    );

    let (status, refused) = h
        .call(
            owner,
            Method::POST,
            "/api/mailboxes",
            Some(connect_body(&fake, "owner@example.org", WRONG_PASSWORD)),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(refused["error"]["code"], "MAILBOX_AUTH_FAILED");
    assert_eq!(
        refused["error"]["details"]["params"]["error"],
        "auth_failed"
    );
    // Neither the password nor the server's own words come back.
    for body in [&tested, &refused] {
        let text = body.to_string();
        assert!(
            !text.contains(WRONG_PASSWORD) && !text.contains("Invalid credentials"),
            "{text}"
        );
    }
    let (_, list) = h.call(owner, Method::GET, "/api/mailboxes", None).await;
    assert_eq!(list["data"], json!([]));

    // Connected, then the app password is revoked upstream.
    let id = add_mailbox(&h, owner, &fake).await;
    fake.set_password("a-new-one");
    let failed = sync(&h, owner, &id).await;
    assert_eq!(failed["status"], "error");
    assert_eq!(failed["last_error"], "auth_failed");
    assert!(!failed.to_string().contains(PASSWORD));

    // Sealed in the database, absent from every other column and from
    // the journal.
    let row: Value = sqlx::query_scalar(
        "SELECT to_jsonb(m) - 'password_sealed' FROM mailboxes m WHERE id = $1::uuid",
    )
    .bind(&id)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert!(!row.to_string().contains(PASSWORD));
    let sealed: String =
        sqlx::query_scalar("SELECT password_sealed FROM mailboxes WHERE id = $1::uuid")
            .bind(&id)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert!(sealed.starts_with("v1.") && !sealed.contains(PASSWORD));
    let journal: Vec<Value> =
        sqlx::query_scalar("SELECT details FROM audit_events WHERE object_id = $1::uuid")
            .bind(&id)
            .fetch_all(&h.pool)
            .await
            .unwrap();
    assert!(!journal.is_empty());
    assert!(!format!("{journal:?}").contains(PASSWORD));

    // The logs (everything at TRACE, the IMAP client's included) hold
    // the failure, never a password.
    let text = String::from_utf8_lossy(&logs.lock().unwrap()).to_string();
    assert!(text.contains("mailbox copy failed"), "the capture works");
    assert!(!text.contains(PASSWORD) && !text.contains(WRONG_PASSWORD));
    assert!(!logs_text().contains("Invalid credentials"));
}

/// A folder whose mark is set back to 0 (migration 050, after a change to
/// what is kept of a message) is copied again: each mail is rewritten in
/// place, same id, no duplicate, nothing written to the real mailbox.
#[tokio::test]
async fn a_folder_copied_again_rewrites_its_mails_in_place() {
    capture_logs();
    let Some(pool) = connect_pool("mailboxes_test").await else {
        return;
    };
    let fake = FakeMailbox::start(USERNAME, PASSWORD).await.unwrap();
    let h = Harness {
        cfg: config(&fake, true, true),
        pool,
    };
    let owner = seed_user(&h.pool).await;
    for n in 0..3 {
        fake.deliver(
            "INBOX",
            fake::message(
                "a@example.org",
                USERNAME,
                &format!("Mail {n}"),
                days_ago(5 - n),
                &format!("texte {n}"),
            ),
            days_ago(5 - n),
        );
    }
    let id = add_mailbox(&h, owner, &fake).await;
    assert_eq!(sync(&h, owner, &id).await["message_count"], 3);
    let before: Vec<(Uuid, i64)> =
        sqlx::query_as("SELECT id, uid FROM mails WHERE mailbox_id = $1::uuid ORDER BY uid")
            .bind(&id)
            .fetch_all(&h.pool)
            .await
            .unwrap();

    // Text kept by an older reduction, then the migration's reset.
    sqlx::query(
        "UPDATE mails SET body_text = 'stale', snippet = 'stale' WHERE mailbox_id = $1::uuid",
    )
    .bind(&id)
    .execute(&h.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE mailbox_folders SET last_uid = 0 WHERE mailbox_id = $1::uuid")
        .bind(&id)
        .execute(&h.pool)
        .await
        .unwrap();

    assert_eq!(sync(&h, owner, &id).await["message_count"], 3);
    let after: Vec<(Uuid, i64, String, String)> = sqlx::query_as(
        "SELECT id, uid, body_text, snippet FROM mails WHERE mailbox_id = $1::uuid ORDER BY uid",
    )
    .bind(&id)
    .fetch_all(&h.pool)
    .await
    .unwrap();
    assert_eq!(after.len(), 3);
    for (n, ((id_before, uid_before), (id_after, uid_after, text, snippet))) in
        before.iter().zip(&after).enumerate()
    {
        assert_eq!((id_before, uid_before), (id_after, uid_after));
        assert_eq!(text, &format!("texte {n}"));
        assert_eq!(snippet, &format!("texte {n}"));
    }
    assert_eq!(fake.writes(), Vec::<String>::new());
}

// ------------------------------------------- capture/read-mails-as-sent

/// A tiny but real PNG header, then filler: enough for the type check.
fn png_bytes(tag: u8) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
    b.extend(std::iter::repeat_n(tag, 64));
    b
}

fn wrap_base64(bytes: &[u8]) -> String {
    use base64::Engine;
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    encoded
        .as_bytes()
        .chunks(76)
        .map(|c| std::str::from_utf8(c).unwrap())
        .collect::<Vec<_>>()
        .join("\r\n")
}

/// mixed { related { alternative { text, html }, logo (cid) }, pdf }:
/// the logo is part 1.2, the PDF part 2, whichever way the copy reads it.
fn layout_mail(subject: &str, remote: &str, pdf: &[u8]) -> Vec<u8> {
    format!(
        "From: Notaire <clerc@notaire.example>\r\nTo: {USERNAME}\r\nSubject: {subject}\r\n\
Date: {}\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"m\"\r\n\r\n\
--m\r\nContent-Type: multipart/related; boundary=\"r\"\r\n\r\n\
--r\r\nContent-Type: multipart/alternative; boundary=\"a\"\r\n\r\n\
--a\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nBonjour, voici le compromis.\r\n\
--a\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
<html><head><style>.sig{{color:#036}}</style></head><body>\
<p>Bonjour, voici le <b>compromis</b>.</p>\
<img src=\"{remote}\" alt=\"banniere\"><p class=\"sig\"><img src=\"cid:logo@corp\"></p>\
<script>alert(1)</script></body></html>\r\n--a--\r\n\
--r\r\nContent-Type: image/png; name=\"image001.png\"\r\nContent-ID: <logo@corp>\r\n\
Content-Disposition: inline; filename=\"image001.png\"\r\n\
Content-Transfer-Encoding: base64\r\n\r\n{}\r\n--r--\r\n\
--m\r\nContent-Type: application/pdf; name=\"compromis.pdf\"\r\n\
Content-Disposition: attachment; filename=\"compromis.pdf\"\r\n\
Content-Transfer-Encoding: base64\r\n\r\n{}\r\n--m--\r\n",
        days_ago(1).to_rfc2822(),
        wrap_base64(&png_bytes(7)),
        wrap_base64(pdf),
    )
    .into_bytes()
}

/// One remote image, served on loopback; counts the requests it gets.
async fn image_server() -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = hits.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let _ = sock.read(&mut buf).await;
                let body = png_bytes(9);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = sock.write_all(head.as_bytes()).await;
                let _ = sock.write_all(&body).await;
            });
        }
    });
    (format!("http://{addr}/banner.png?u=42"), hits)
}

/// A mail opens with its layout (cleaned), its embedded logo read from
/// the mailbox, its PDF to open; a remote image only on request, only by
/// its number, fetched by the server. Small and large mails agree.
#[tokio::test]
async fn a_mail_shows_its_layout_logo_attachment_and_remote_image_on_request() {
    use base64::Engine;
    capture_logs();
    let Some(pool) = connect_pool("mailboxes_test").await else {
        return;
    };
    let fake = FakeMailbox::start(USERNAME, PASSWORD).await.unwrap();
    let h = Harness {
        cfg: config(&fake, true, true),
        pool,
    };
    let owner = seed_user(&h.pool).await;
    let other = seed_user(&h.pool).await;
    let (remote, hits) = image_server().await;
    let small_pdf = b"%PDF-1.4 petit".to_vec();
    // Over the whole-fetch cap: read by structure and parts.
    let mut large_pdf = b"%PDF-1.4 ".to_vec();
    large_pdf.extend((0..400 * 1024).map(|i| (i % 251) as u8));
    fake.deliver(
        "INBOX",
        layout_mail("Petit", &remote, &small_pdf),
        days_ago(1),
    );
    fake.deliver(
        "INBOX",
        layout_mail("Grand", &remote, &large_pdf),
        days_ago(1),
    );
    let mailbox = add_mailbox(&h, owner, &fake).await;
    assert_eq!(sync(&h, owner, &mailbox).await["message_count"], 2);

    let (_, list) = h
        .call(owner, Method::GET, "/api/mails?folder=inbox", None)
        .await;
    for (subject, pdf) in [("Petit", &small_pdf), ("Grand", &large_pdf)] {
        let item = list["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["subject"] == subject)
            .unwrap();
        assert_eq!(item["has_attachments"], true, "{subject}");
        let id = item["id"].as_str().unwrap();

        let paths: Value = sqlx::query_scalar("SELECT attachments FROM mails WHERE id = $1::uuid")
            .bind(id)
            .fetch_one(&h.pool)
            .await
            .unwrap();
        let parts: Vec<(String, bool)> = paths
            .as_array()
            .unwrap()
            .iter()
            .map(|a| (a["part"].as_str().unwrap().to_string(), a["inline"] == true))
            .collect();
        assert_eq!(
            parts,
            vec![("1.2".into(), true), ("2".into(), false)],
            "{subject}"
        );

        let (status, mail) = h
            .call(owner, Method::GET, &format!("/api/mails/{id}"), None)
            .await;
        assert_eq!(status, StatusCode::OK);
        let m = &mail["data"];
        let html = m["html"].as_str().unwrap();
        assert!(
            html.contains("<b>compromis</b>") && html.contains(".sig{color:#036}"),
            "{html}"
        );
        assert!(html.contains(r#"src="cid:logo@corp""#), "{html}");
        assert!(html.contains(r#"src="cid:devotion-remote-0""#), "{html}");
        assert!(
            !html.contains("127.0.0.1") && !html.contains("<script"),
            "{html}"
        );
        assert_eq!(m["remote_images"], 1);
        assert_eq!(m["inline_images"], 1);
        assert_eq!(m["images_allowed"], false);
        let att = m["attachments"].as_array().unwrap();
        assert_eq!(att.len(), 1, "the logo is no attachment: {att:?}");
        assert_eq!(att[0]["name"], "compromis.pdf");
        assert_eq!(att[0]["previewable"], true);
        assert_eq!(att[0]["readable"], true);
        assert!(m["text"].as_str().unwrap().contains("voici le compromis"));

        let (status, inline) = h
            .call(
                owner,
                Method::GET,
                &format!("/api/mails/{id}/inline-images"),
                None,
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{inline}");
        let images = inline["data"].as_array().unwrap();
        assert_eq!(images.len(), 1);
        assert_eq!(images[0]["cid"], "logo@corp");
        assert_eq!(images[0]["mime"], "image/png");
        let data = base64::engine::general_purpose::STANDARD
            .decode(images[0]["data"].as_str().unwrap())
            .unwrap();
        assert_eq!(data, png_bytes(7));

        let index = att[0]["index"].as_u64().unwrap();
        let (status, headers, bytes) = h
            .get_bytes(owner, &format!("/api/mails/{id}/attachments/{index}"))
            .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(&bytes, pdf, "{subject}");
        assert_eq!(headers["content-type"], "application/pdf");
        assert!(
            headers["content-disposition"]
                .to_str()
                .unwrap()
                .starts_with("attachment;")
        );
        assert_eq!(headers["x-content-type-options"], "nosniff");

        // Copying and opening fetched nothing remote.
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 0);

        // Another person: 404 everywhere.
        for uri in [
            format!("/api/mails/{id}/inline-images"),
            format!("/api/mails/{id}/remote-images/0"),
            format!("/api/mails/{id}/attachments/{index}"),
        ] {
            assert_eq!(
                h.get_bytes(other, &uri).await.0,
                StatusCode::NOT_FOUND,
                "{uri}"
            );
        }
        let (status, _) = h
            .call(
                other,
                Method::PUT,
                &format!("/api/mails/{id}/sender-images"),
                Some(json!({ "allowed": true })),
            )
            .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    // On request: by its number only, fetched by the server.
    let id = list["data"]["items"][0]["id"].as_str().unwrap().to_string();
    let (status, headers, bytes) = h
        .get_bytes(owner, &format!("/api/mails/{id}/remote-images/0"))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "image/png");
    assert_eq!(bytes, png_bytes(9));
    assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(
        h.get_bytes(owner, &format!("/api/mails/{id}/remote-images/1"))
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    // "Toujours pour cet expéditeur".
    let (status, _) = h
        .call(
            owner,
            Method::PUT,
            &format!("/api/mails/{id}/sender-images"),
            Some(json!({ "allowed": true })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    for item in list["data"]["items"].as_array().unwrap() {
        let (_, mail) = h
            .call(
                owner,
                Method::GET,
                &format!("/api/mails/{}", item["id"].as_str().unwrap()),
                None,
            )
            .await;
        assert_eq!(mail["data"]["images_allowed"], true);
    }

    assert_eq!(fake.writes(), Vec::<String>::new());
}

/// capture/search-mails — every word must appear, in the subject, the
/// people or the text, case and accents aside; the owner's mails only.
#[tokio::test]
async fn mails_are_found_by_any_word_without_case_or_accents() {
    capture_logs();
    let Some(pool) = connect_pool("mailboxes_test").await else {
        return;
    };
    let fake = FakeMailbox::start(USERNAME, PASSWORD).await.unwrap();
    let h = Harness {
        cfg: config(&fake, true, true),
        pool,
    };
    let owner = seed_user(&h.pool).await;
    let other = seed_user(&h.pool).await;
    for (from, subject, text) in [
        (
            "EDF <facture@edf.example>",
            "Votre facture d'Électricité",
            "Montant : 84,20 EUR.",
        ),
        (
            "Cabinet Martin <rdv@dentiste.example>",
            "Rendez-vous",
            "Mardi 13 octobre à 10 h.",
        ),
        (
            "Paul <paul@example.org>",
            "Remise 100%",
            "Une réduction de 100% sur_tout.",
        ),
    ] {
        fake.deliver(
            "INBOX",
            fake::message(from, USERNAME, subject, days_ago(2), text),
            days_ago(2),
        );
    }
    let id = add_mailbox(&h, owner, &fake).await;
    assert_eq!(sync(&h, owner, &id).await["message_count"], 3);

    let search = |user: Uuid, q: &str| {
        let uri = format!(
            "/api/mails?folder=inbox&q={}",
            url::form_urlencoded::byte_serialize(q.as_bytes()).collect::<String>()
        );
        let h = &h;
        async move {
            let (status, body) = h.call(user, Method::GET, &uri, None).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            body["data"]["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| m["subject"].as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(
        search(owner, "electricite").await,
        vec!["Votre facture d'Électricité"]
    );
    assert_eq!(
        search(owner, "FACTURE edf").await,
        vec!["Votre facture d'Électricité"]
    );
    assert_eq!(search(owner, "martin octobre").await, vec!["Rendez-vous"]);
    assert_eq!(search(owner, "dentiste.example").await, vec!["Rendez-vous"]);
    assert!(
        search(owner, "facture octobre").await.is_empty(),
        "every word must appear"
    );
    // Wildcards are literal.
    assert_eq!(search(owner, "100%").await, vec!["Remise 100%"]);
    assert_eq!(search(owner, "sur_tout").await, vec!["Remise 100%"]);
    assert!(search(owner, "%").await.len() == 1);
    assert!(search(owner, "s_r").await.is_empty());
    assert_eq!(search(owner, "  ").await.len(), 3, "no word: everything");
    assert!(search(other, "facture").await.is_empty());
}

/// capture/mark-mails-read — read state starts from the real mailbox,
/// is the person's afterwards, may turn read when read elsewhere, never
/// unread again by a copy, and never reaches the real mailbox.
#[tokio::test]
async fn read_state_comes_from_the_mailbox_then_stays_the_persons() {
    capture_logs();
    let Some(pool) = connect_pool("mailboxes_test").await else {
        return;
    };
    let fake = FakeMailbox::start(USERNAME, PASSWORD).await.unwrap();
    let h = Harness {
        cfg: config(&fake, true, true),
        pool,
    };
    let owner = seed_user(&h.pool).await;
    let other = seed_user(&h.pool).await;
    let mut uids = Vec::new();
    for n in 0..3 {
        uids.push(fake.deliver(
            "INBOX",
            fake::message(
                "a@example.org",
                USERNAME,
                &format!("Lu {n}"),
                days_ago(3 - n),
                "x",
            ),
            days_ago(3 - n),
        ));
    }
    fake.set_seen("INBOX", uids[0], true);
    let id = add_mailbox(&h, owner, &fake).await;
    assert_eq!(sync(&h, owner, &id).await["message_count"], 3);

    let state = |user: Uuid| {
        let h = &h;
        async move {
            let (_, list) = h
                .call(user, Method::GET, "/api/mails?folder=inbox", None)
                .await;
            let mut out: Vec<(String, bool)> = list["data"]["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| {
                    (
                        m["subject"].as_str().unwrap().to_string(),
                        m["seen"] == true,
                    )
                })
                .collect();
            out.sort();
            out
        }
    };
    let count = |user: Uuid| {
        let h = &h;
        async move {
            h.call(user, Method::GET, "/api/mails/unread-count", None)
                .await
                .1["data"]["count"]
                .as_i64()
                .unwrap()
        }
    };
    assert_eq!(
        state(owner).await,
        vec![
            ("Lu 0".into(), true),
            ("Lu 1".into(), false),
            ("Lu 2".into(), false)
        ]
    );
    assert_eq!(count(owner).await, 2);

    // Opened in Devotion: read.
    let (_, list) = h
        .call(owner, Method::GET, "/api/mails?folder=inbox", None)
        .await;
    let id_of = |subject: &str| {
        list["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["subject"] == subject)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let (status, _) = h
        .call(
            owner,
            Method::PUT,
            &format!("/api/mails/{}/seen", id_of("Lu 1")),
            Some(json!({ "seen": true })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    // Read elsewhere: read at the next copy.
    fake.set_seen("INBOX", uids[2], true);
    // Marked unread in Devotion, though read in the mailbox: stays unread.
    let (status, _) = h
        .call(
            owner,
            Method::PUT,
            &format!("/api/mails/{}/seen", id_of("Lu 0")),
            Some(json!({ "seen": false })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    sync(&h, owner, &id).await;
    assert_eq!(
        state(owner).await,
        vec![
            ("Lu 0".into(), false),
            ("Lu 1".into(), true),
            ("Lu 2".into(), true)
        ]
    );
    // A copy from the start keeps every choice.
    sqlx::query("UPDATE mailbox_folders SET last_uid = 0 WHERE mailbox_id = $1::uuid")
        .bind(&id)
        .execute(&h.pool)
        .await
        .unwrap();
    sync(&h, owner, &id).await;
    assert_eq!(count(owner).await, 1);
    assert_eq!(state(owner).await[1], ("Lu 1".into(), true));

    // Mails copied before the read state existed (both flags unread):
    // a pass that runs out of time on new mail still gives them the
    // mailbox's state first.
    for n in 0..30i64 {
        fake.deliver(
            "INBOX",
            fake::message(
                "b@example.org",
                USERNAME,
                &format!("Neuf {n:02}"),
                days_ago(1),
                "y",
            ),
            days_ago(1),
        );
    }
    sqlx::query("UPDATE mails SET seen = false, server_seen = false WHERE mailbox_id = $1::uuid")
        .bind(&id)
        .execute(&h.pool)
        .await
        .unwrap();
    let mut short = h.cfg.clone();
    short.manual_budget = std::time::Duration::ZERO;
    let hurried = Harness {
        cfg: short,
        pool: h.pool.clone(),
    };
    assert_eq!(sync(&hurried, owner, &id).await["status"], "pending");
    let read: Vec<(String, bool)> = sqlx::query_as(
        "SELECT subject, seen FROM mails WHERE mailbox_id = $1::uuid AND subject LIKE 'Lu %' ORDER BY subject",
    )
    .bind(&id)
    .fetch_all(&h.pool)
    .await
    .unwrap();
    assert_eq!(
        read,
        vec![
            ("Lu 0".into(), true),
            ("Lu 1".into(), false),
            ("Lu 2".into(), true)
        ]
    );

    // Another person: 404, and their count is theirs.
    let (status, _) = h
        .call(
            other,
            Method::PUT,
            &format!("/api/mails/{}/seen", id_of("Lu 1")),
            Some(json!({ "seen": false })),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(count(other).await, 0);
    assert_eq!(fake.writes(), Vec::<String>::new());
    assert!(
        fake.commands()
            .iter()
            .all(|c| !c.to_ascii_uppercase().contains("STORE"))
    );
}

// ------------------------------------------------ capture/send-mails

/// The fake mailbox, a fake sending server trusted alongside it, a
/// person with a mailbox whose sending is set.
async fn sending_setup(mode: SmtpMode) -> Option<(Harness, FakeMailbox, FakeSmtp, Uuid, String)> {
    let pool = connect_pool("mailboxes_test").await?;
    let fake = FakeMailbox::start(USERNAME, PASSWORD).await.unwrap();
    let smtp = FakeSmtp::start(mode, USERNAME, PASSWORD).await.unwrap();
    let mut cfg = config(&fake, true, true);
    cfg.dev_roots.push(smtp.ca_der());
    let h = Harness { cfg, pool };
    let owner = seed_user(&h.pool).await;
    Some((h, fake, smtp, owner, String::new()))
}

async fn set_smtp(
    h: &Harness,
    owner: Uuid,
    id: &str,
    smtp: &FakeSmtp,
    security: &str,
) -> (StatusCode, Value) {
    h.call(
        owner,
        Method::PUT,
        &format!("/api/mailboxes/{id}/smtp"),
        Some(json!({ "host": "127.0.0.1", "port": smtp.port(), "security": security })),
    )
    .await
}

/// Make a queued draft due now and run the outbox once.
async fn flush_outbox(h: &Harness) {
    sqlx::query("UPDATE mail_drafts SET send_after = now() WHERE status = 'queued'")
        .execute(&h.pool)
        .await
        .unwrap();
    run_outbox_once(&h.pool, &h.cfg).await;
}

fn raw_mail(from: &str, to: &str, cc: &str, subject: &str, message_id: &str) -> Vec<u8> {
    format!(
        "From: {from}\r\nTo: {to}\r\nCc: {cc}\r\nSubject: {subject}\r\nMessage-ID: <{message_id}>\r\n\
Date: {}\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nLe compromis est prêt.\r\n",
        days_ago(1).to_rfc2822()
    )
    .into_bytes()
}

/// A reply leaves once, after its ten seconds, from the person's
/// mailbox, in the thread, Bcc out of the headers; Devotion keeps its
/// copy until the provider files its own.
#[tokio::test]
async fn a_reply_leaves_once_in_its_thread_and_is_kept_in_sent() {
    capture_logs();
    let Some((h, fake, smtp, owner, _)) = sending_setup(SmtpMode::StartTls).await else {
        return;
    };
    fake.deliver(
        "INBOX",
        raw_mail(
            "Marie Dupont <marie@notaire.example>",
            USERNAME,
            "",
            "Compromis",
            "orig@notaire.example",
        ),
        days_ago(1),
    );
    let id = add_mailbox(&h, owner, &fake).await;
    sync(&h, owner, &id).await;
    let (status, mailbox) = set_smtp(&h, owner, &id, &smtp, "starttls").await;
    assert_eq!(status, StatusCode::OK, "{mailbox}");
    assert_eq!(mailbox["data"]["smtp"]["security"], "starttls");
    let (_, list) = h
        .call(owner, Method::GET, "/api/mails?folder=inbox", None)
        .await;
    let source = list["data"]["items"][0]["id"].as_str().unwrap().to_string();

    let (status, draft) = h
        .call(
            owner,
            Method::POST,
            "/api/mail-drafts",
            Some(json!({ "kind": "reply", "source_mail_id": source, "subject": "RE: Compromis",
                         "body": "Merci, c'est noté.\n.\nLe 1 oct., Marie a écrit :\n> Le compromis est prêt." })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let d = &draft["data"];
    assert_eq!(d["to"][0]["address"], "marie@notaire.example");
    assert_eq!(d["to"][0]["name"], "Marie Dupont");
    let draft_id = d["id"].as_str().unwrap().to_string();
    let mut edit = d.clone();
    edit["bcc"] = json!([{ "address": "archive@example.org" }]);
    let body = json!({
        "mailbox_id": edit["mailbox_id"], "to": edit["to"], "cc": edit["cc"], "bcc": edit["bcc"],
        "subject": edit["subject"], "body": edit["body"], "forward": []
    });
    let (status, _) = h
        .call(
            owner,
            Method::PUT,
            &format!("/api/mail-drafts/{draft_id}"),
            Some(body.clone()),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    // Queued: not due yet, then undone, then queued again.
    let (_, queued) = h
        .call(
            owner,
            Method::POST,
            &format!("/api/mail-drafts/{draft_id}/send"),
            None,
        )
        .await;
    assert_eq!(queued["data"]["status"], "queued", "{queued}");
    run_outbox_once(&h.pool, &h.cfg).await;
    assert!(
        smtp.sent().is_empty(),
        "nothing leaves before its ten seconds"
    );
    let (status, busy) = h
        .call(
            owner,
            Method::PUT,
            &format!("/api/mail-drafts/{draft_id}"),
            Some(body),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "a waiting draft is not edited: {busy}"
    );
    let (_, undone) = h
        .call(
            owner,
            Method::POST,
            &format!("/api/mail-drafts/{draft_id}/cancel"),
            None,
        )
        .await;
    assert_eq!(undone["data"]["status"], "draft");
    flush_outbox(&h).await;
    assert!(smtp.sent().is_empty(), "an undone mail does not leave");
    h.call(
        owner,
        Method::POST,
        &format!("/api/mail-drafts/{draft_id}/send"),
        None,
    )
    .await;
    flush_outbox(&h).await;
    run_outbox_once(&h.pool, &h.cfg).await;

    let sent = smtp.sent();
    assert_eq!(sent.len(), 1, "exactly once");
    let m = &sent[0];
    assert!(
        m.from.starts_with("owner-") && m.from.ends_with("@example.org"),
        "{}",
        m.from
    );
    assert_eq!(
        m.to,
        vec![
            "marie@notaire.example".to_string(),
            "archive@example.org".to_string()
        ]
    );
    let data = String::from_utf8_lossy(&m.data);
    assert!(
        data.contains("In-Reply-To: <orig@notaire.example>"),
        "{data}"
    );
    assert!(
        data.contains("References: <orig@notaire.example>"),
        "{data}"
    );
    assert!(!data.to_ascii_lowercase().contains("bcc:"), "{data}");
    assert!(data.contains("Subject: RE: Compromis"), "{data}");
    // The lone dot line went through dot-stuffing and came back intact.
    let parsed = mail_parser::MessageParser::default()
        .parse(&m.data)
        .unwrap();
    let text = parsed.body_text(0).unwrap().replace("\r\n", "\n");
    assert!(text.contains("noté.\n.\nLe 1 oct."), "{text:?}");

    let (status, _) = h
        .call(
            owner,
            Method::GET,
            &format!("/api/mail-drafts/{draft_id}"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a sent draft is gone");
    let sent_list = |h: &Harness| {
        let h = h.clone_ref();
        async move {
            let (_, l) = h
                .call(owner, Method::GET, "/api/mails?folder=sent", None)
                .await;
            l["data"]["items"].as_array().unwrap().clone()
        }
    };
    let copies = sent_list(&h).await;
    assert_eq!(copies.len(), 1);
    assert_eq!(copies[0]["subject"], "RE: Compromis");
    assert_eq!(copies[0]["seen"], true);

    // The provider files its own copy (same Message-ID): one mail stays.
    fake.deliver("Sent", m.data.clone(), Utc::now());
    sync(&h, owner, &id).await;
    let copies = sent_list(&h).await;
    assert_eq!(copies.len(), 1, "{copies:?}");
    let local: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM mails WHERE mailbox_id = $1::uuid AND sent_by_devotion",
    )
    .bind(&id)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(local, 0, "the provider's copy replaced Devotion's");

    let journal: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE event = 'mail_sent' AND actor_id = $1",
    )
    .bind(owner)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(journal, 1);
    assert!(
        smtp.commands().iter().any(|c| c == "AUTH PLAIN <redacted>"),
        "{:?}",
        smtp.commands()
    );
    // A provider that files its own (Gmail): Devotion files nothing.
    run_filings_once(&h.pool, &h.cfg).await;
    let filings: i64 =
        sqlx::query_scalar("SELECT count(*) FROM mail_sent_filings WHERE mailbox_id = $1::uuid")
            .bind(&id)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!(filings, 0);
    assert!(!logs_text().contains(PASSWORD));
    assert_eq!(fake.writes(), Vec::<String>::new());
}

/// A mailbox whose provider files nothing in Sent (iCloud): Devotion
/// appends the message as it left, Bcc kept, marked read, once — even
/// when the answer to its append is lost — and nothing else is written.
#[tokio::test]
async fn icloud_gets_its_sent_mail_filed_once_even_after_a_lost_answer() {
    let Some((h, fake, smtp, owner, _)) = sending_setup(SmtpMode::StartTls).await else {
        return;
    };
    fake.accept_appends(true);
    let id = add_mailbox(&h, owner, &fake).await;
    sync(&h, owner, &id).await;
    // The fake is on 127.0.0.1: mark it as a mailbox Devotion files for.
    sqlx::query("UPDATE mailboxes SET files_sent = true WHERE id = $1::uuid")
        .bind(&id)
        .execute(&h.pool)
        .await
        .unwrap();
    set_smtp(&h, owner, &id, &smtp, "starttls").await;

    let (_, d) = h
        .call(
            owner,
            Method::POST,
            "/api/mail-drafts",
            Some(json!({ "kind": "new", "mailbox_id": id })),
        )
        .await;
    let draft_id = d["data"]["id"].as_str().unwrap().to_string();
    let body = json!({ "mailbox_id": id, "to": [{ "address": "marie@notaire.example" }],
                       "bcc": [{ "address": "archive@example.org" }],
                       "subject": "Compromis signé", "body": "Ci-joint." });
    h.call(
        owner,
        Method::PUT,
        &format!("/api/mail-drafts/{draft_id}"),
        Some(body),
    )
    .await;
    h.call(
        owner,
        Method::POST,
        &format!("/api/mail-drafts/{draft_id}/send"),
        None,
    )
    .await;
    flush_outbox(&h).await;
    let sent = smtp.sent();
    assert_eq!(sent.len(), 1);
    let left = String::from_utf8_lossy(&sent[0].data).to_string();
    assert!(!left.to_ascii_lowercase().contains("bcc:"), "{left}");

    // First attempt: appended, but the answer never comes.
    fake.drop_next_append_answer();
    run_filings_once(&h.pool, &h.cfg).await;
    let filed = fake.messages("Sent");
    assert_eq!(filed.len(), 1);
    let (raw, seen) = &filed[0];
    assert!(*seen, "filed as read");
    let parsed = mail_parser::MessageParser::default().parse(raw).unwrap();
    assert_eq!(parsed.subject(), Some("Compromis signé"));
    let raw = String::from_utf8_lossy(raw).to_string();
    assert!(raw.contains("Bcc: archive@example.org"), "{raw}");
    let last_error: Option<String> =
        sqlx::query_scalar("SELECT last_error FROM mail_sent_filings WHERE mailbox_id = $1::uuid")
            .bind(&id)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert!(last_error.is_some(), "a lost answer is tried again");

    // Second attempt: the search finds it, nothing is appended again.
    sqlx::query("UPDATE mail_sent_filings SET next_attempt_at = now()")
        .execute(&h.pool)
        .await
        .unwrap();
    run_filings_once(&h.pool, &h.cfg).await;
    assert_eq!(fake.messages("Sent").len(), 1, "never two copies");
    let left_to_file: i64 =
        sqlx::query_scalar("SELECT count(*) FROM mail_sent_filings WHERE mailbox_id = $1::uuid")
            .bind(&id)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!(left_to_file, 0);
    let writes = fake.writes();
    assert_eq!(writes.len(), 1, "{writes:?}");
    assert!(
        writes[0].contains(" APPEND \"Sent\" (\\Seen) "),
        "{writes:?}"
    );

    // The next copy brings the filed mail: one mail in Sent, read.
    sync(&h, owner, &id).await;
    let (_, l) = h
        .call(owner, Method::GET, "/api/mails?folder=sent", None)
        .await;
    let items = l["data"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0]["subject"], "Compromis signé");
    assert_eq!(items[0]["seen"], true);
    let local: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM mails WHERE mailbox_id = $1::uuid AND sent_by_devotion",
    )
    .bind(&id)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(local, 0, "the filed copy replaced Devotion's");
}

/// Sending never goes in clear, never trusts bytes pushed before TLS,
/// says why it failed, and never sends twice a mail that may have left.
#[tokio::test]
async fn sending_refuses_cleartext_and_tells_why_it_failed() {
    capture_logs();
    let Some((h, fake, smtp, owner, _)) = sending_setup(SmtpMode::StartTls).await else {
        return;
    };
    let id = add_mailbox(&h, owner, &fake).await;
    let code = |v: &Value| {
        v["error"]["details"]["params"]["error"]
            .as_str()
            .unwrap_or("")
            .to_string()
    };

    smtp.set_quirks(SmtpQuirks {
        no_starttls: true,
        ..Default::default()
    });
    let (status, r) = set_smtp(&h, owner, &id, &smtp, "starttls").await;
    assert_eq!(
        (status, code(&r)),
        (StatusCode::BAD_REQUEST, "tls".into()),
        "{r}"
    );
    smtp.set_quirks(SmtpQuirks {
        inject_after_starttls: true,
        ..Default::default()
    });
    let (status, r) = set_smtp(&h, owner, &id, &smtp, "starttls").await;
    assert_eq!(
        (status, code(&r)),
        (StatusCode::BAD_REQUEST, "protocol".into()),
        "{r}"
    );
    assert!(
        !smtp.commands().iter().any(|c| c.starts_with("AUTH")),
        "no sign-in ever travelled in clear: {:?}",
        smtp.commands()
    );
    smtp.set_quirks(SmtpQuirks::default());
    smtp.set_password(WRONG_PASSWORD);
    let (status, r) = set_smtp(&h, owner, &id, &smtp, "starttls").await;
    assert_eq!(
        (status, code(&r)),
        (StatusCode::BAD_REQUEST, "auth_failed".into()),
        "{r}"
    );
    assert!(!r.to_string().contains(PASSWORD));
    smtp.set_password(PASSWORD);
    assert_eq!(
        set_smtp(&h, owner, &id, &smtp, "starttls").await.0,
        StatusCode::OK
    );

    let new_draft = |to: &'static str| {
        let h = h.clone_ref();
        let id = id.clone();
        async move {
            let (_, d) = h
                .call(
                    owner,
                    Method::POST,
                    "/api/mail-drafts",
                    Some(json!({ "kind": "new", "mailbox_id": id })),
                )
                .await;
            let draft_id = d["data"]["id"].as_str().unwrap().to_string();
            let body = json!({ "mailbox_id": id, "to": [{ "address": to }], "subject": "Bonjour", "body": "Texte" });
            h.call(
                owner,
                Method::PUT,
                &format!("/api/mail-drafts/{draft_id}"),
                Some(body),
            )
            .await;
            h.call(
                owner,
                Method::POST,
                &format!("/api/mail-drafts/{draft_id}/send"),
                None,
            )
            .await;
            draft_id
        }
    };

    smtp.set_quirks(SmtpQuirks {
        refuse_recipient: Some("nobody@example.org".into()),
        ..Default::default()
    });
    let refused = new_draft("nobody@example.org").await;
    flush_outbox(&h).await;
    let (_, d) = h
        .call(
            owner,
            Method::GET,
            &format!("/api/mail-drafts/{refused}"),
            None,
        )
        .await;
    assert_eq!(d["data"]["status"], "failed");
    assert_eq!(d["data"]["last_error"], "recipient_refused");

    smtp.set_quirks(SmtpQuirks {
        drop_after_data: true,
        ..Default::default()
    });
    let lost = new_draft("paul@example.org").await;
    flush_outbox(&h).await;
    let (_, d) = h
        .call(
            owner,
            Method::GET,
            &format!("/api/mail-drafts/{lost}"),
            None,
        )
        .await;
    assert_eq!(d["data"]["status"], "unknown", "{d}");
    assert_eq!(d["data"]["last_error"], "outcome_unknown");
    smtp.set_quirks(SmtpQuirks::default());
    flush_outbox(&h).await;
    assert!(
        smtp.sent().is_empty(),
        "a mail that may have left is never sent again on its own"
    );

    // A send cut by a stop: unknown after its lease, never resent.
    let cut = new_draft("lea@example.org").await;
    sqlx::query("UPDATE mail_drafts SET status = 'sending', claimed_at = now() - interval '10 minutes' WHERE id = $1::uuid")
        .bind(&cut)
        .execute(&h.pool)
        .await
        .unwrap();
    run_outbox_once(&h.pool, &h.cfg).await;
    let (_, d) = h
        .call(owner, Method::GET, &format!("/api/mail-drafts/{cut}"), None)
        .await;
    assert_eq!(d["data"]["status"], "unknown");
    assert!(smtp.sent().is_empty());

    // The daily cap.
    for _ in 0..100 {
        sqlx::query("INSERT INTO mail_sends (user_id, mailbox_id) VALUES ($1, $2::uuid)")
            .bind(owner)
            .bind(&id)
            .execute(&h.pool)
            .await
            .unwrap();
    }
    let capped = new_draft("max@example.org").await;
    flush_outbox(&h).await;
    let (_, d) = h
        .call(
            owner,
            Method::GET,
            &format!("/api/mail-drafts/{capped}"),
            None,
        )
        .await;
    assert_eq!(d["data"]["last_error"], "too_many_sends");
    assert!(smtp.sent().is_empty());
    assert_eq!(fake.writes(), Vec::<String>::new());
}

/// Direct TLS (Gmail's way); reply-all leaves out the person's own
/// addresses; a forward carries the original attachment, read from the
/// mailbox; another person reaches none of it.
#[tokio::test]
async fn reply_all_and_forward_over_direct_tls() {
    use mail_parser::MimeHeaders;
    capture_logs();
    let Some((h, fake, smtp, owner, _)) = sending_setup(SmtpMode::Tls).await else {
        return;
    };
    let other = seed_user(&h.pool).await;
    let id = add_mailbox(&h, owner, &fake).await;
    let (_, mb) = h.call(owner, Method::GET, "/api/mailboxes", None).await;
    let own = mb["data"][0]["address"].as_str().unwrap().to_string();
    fake.deliver(
        "INBOX",
        raw_mail(
            "Marie <marie@notaire.example>",
            &format!("{own}, Bob <bob@example.org>"),
            &format!("carol@example.org, {}", own.to_uppercase()),
            "Signature",
            "sig@notaire.example",
        ),
        days_ago(1),
    );
    fake.deliver(
        "INBOX",
        fake::message_with_attachment(
            "Marie <marie@notaire.example>",
            USERNAME,
            "Le PDF",
            days_ago(1),
            "Ci-joint.",
            "acte.pdf",
            3000,
        ),
        days_ago(1),
    );
    sync(&h, owner, &id).await;
    assert_eq!(
        set_smtp(&h, owner, &id, &smtp, "tls").await.0,
        StatusCode::OK
    );
    let (_, list) = h
        .call(owner, Method::GET, "/api/mails?folder=inbox", None)
        .await;
    let pick = |subject: &str| {
        list["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["subject"] == subject)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    };

    let (_, d) = h
        .call(
            owner,
            Method::POST,
            "/api/mail-drafts",
            Some(json!({ "kind": "reply_all", "source_mail_id": pick("Signature") })),
        )
        .await;
    let to: Vec<&str> = d["data"]["to"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["address"].as_str().unwrap())
        .collect();
    let cc: Vec<&str> = d["data"]["cc"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["address"].as_str().unwrap())
        .collect();
    assert_eq!(to, vec!["marie@notaire.example", "bob@example.org"]);
    assert_eq!(cc, vec!["carol@example.org"]);

    let (_, d) = h
        .call(owner, Method::POST, "/api/mail-drafts", Some(json!({ "kind": "forward", "source_mail_id": pick("Le PDF"), "subject": "TR: Le PDF" })))
        .await;
    let fwd = d["data"].clone();
    assert_eq!(fwd["forward"][0]["name"], "acte.pdf");
    assert!(fwd["to"].as_array().unwrap().is_empty());
    let draft_id = fwd["id"].as_str().unwrap().to_string();
    let body = json!({
        "mailbox_id": id, "to": [{ "name": "Notaire", "address": "etude@notaire.example" }],
        "subject": "TR: Le PDF", "body": "Voici l'acte.", "forward": [fwd["forward"][0]["index"]]
    });
    assert_eq!(
        h.call(
            owner,
            Method::PUT,
            &format!("/api/mail-drafts/{draft_id}"),
            Some(body)
        )
        .await
        .0,
        StatusCode::OK
    );

    // Another person: nothing.
    for (method, uri) in [
        (Method::GET, format!("/api/mail-drafts/{draft_id}")),
        (Method::POST, format!("/api/mail-drafts/{draft_id}/send")),
        (Method::POST, format!("/api/mail-drafts/{draft_id}/cancel")),
        (Method::DELETE, format!("/api/mail-drafts/{draft_id}")),
    ] {
        assert_eq!(
            h.call(other, method.clone(), &uri, None).await.0,
            StatusCode::NOT_FOUND,
            "{method} {uri}"
        );
    }
    let (status, _) = h
        .call(
            other,
            Method::POST,
            "/api/mail-drafts",
            Some(json!({ "kind": "reply", "source_mail_id": pick("Le PDF") })),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, people) = h
        .call(other, Method::GET, "/api/mail-recipients?q=marie", None)
        .await;
    assert_eq!(people["data"], json!([]));
    let (_, people) = h
        .call(owner, Method::GET, "/api/mail-recipients?q=MARIE", None)
        .await;
    assert_eq!(people["data"][0]["address"], "marie@notaire.example");

    h.call(
        owner,
        Method::POST,
        &format!("/api/mail-drafts/{draft_id}/send"),
        None,
    )
    .await;
    flush_outbox(&h).await;
    let sent = smtp.sent();
    assert_eq!(sent.len(), 1);
    let parsed = mail_parser::MessageParser::default()
        .parse(&sent[0].data)
        .unwrap();
    let att = parsed.attachments().next().expect("the PDF is attached");
    assert_eq!(att.attachment_name(), Some("acte.pdf"));
    let expected: Vec<u8> = (0..3000).map(|i| (i % 251) as u8).collect();
    assert_eq!(att.contents(), expected.as_slice());
    assert_eq!(fake.writes(), Vec::<String>::new());
}

#[tokio::test]
async fn private_addresses_and_untrusted_certificates_are_refused() {
    capture_logs();
    let Some(pool) = connect_pool("mailboxes_test").await else {
        return;
    };
    let fake = FakeMailbox::start(USERNAME, PASSWORD).await.unwrap();
    let owner = seed_user(&pool).await;

    // The guard: 127.0.0.1 is refused unless the operator allows it,
    // before any connection.
    let guarded = Harness {
        cfg: config(&fake, false, true),
        pool: pool.clone(),
    };
    let (_, tested) = guarded
        .call(
            owner,
            Method::POST,
            "/api/mailboxes/test",
            Some(connect_body(&fake, "owner@example.org", PASSWORD)),
        )
        .await;
    assert_eq!(tested["data"]["error"], "private_address");
    let (status, refused) = guarded
        .call(
            owner,
            Method::POST,
            "/api/mailboxes",
            Some(connect_body(&fake, "owner@example.org", PASSWORD)),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(refused["error"]["code"], "MAILBOX_PRIVATE_ADDRESS");
    let mut localhost = connect_body(&fake, "owner@example.org", PASSWORD);
    localhost["host"] = json!("localhost");
    let (_, tested) = guarded
        .call(owner, Method::POST, "/api/mailboxes/test", Some(localhost))
        .await;
    assert_eq!(tested["data"]["error"], "private_address");
    assert!(fake.commands().is_empty(), "never connected");

    // Private allowed, but the fake's authority not trusted: the
    // certificate check stands.
    let untrusted = Harness {
        cfg: config(&fake, true, false),
        pool: pool.clone(),
    };
    let (_, tested) = untrusted
        .call(
            owner,
            Method::POST,
            "/api/mailboxes/test",
            Some(connect_body(&fake, "owner@example.org", PASSWORD)),
        )
        .await;
    assert_eq!(tested["data"]["error"], "tls");
    assert!(
        fake.commands().is_empty(),
        "no command over an unchecked channel"
    );

    // Malformed requests never reach the network.
    let mut bad = connect_body(&fake, "not-an-address", PASSWORD);
    let (_, tested) = untrusted
        .call(
            owner,
            Method::POST,
            "/api/mailboxes/test",
            Some(bad.clone()),
        )
        .await;
    assert_eq!(tested["data"]["error"], "invalid_address");
    bad["address"] = json!("owner@example.org");
    bad["host"] = json!("imap.example.org/../x");
    let (status, refused) = untrusted
        .call(owner, Method::POST, "/api/mailboxes", Some(bad))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(refused["error"]["code"], "MAILBOX_INVALID_ADDRESS");
    // A stray field is refused, and the password is not echoed.
    let mut stray = connect_body(&fake, "owner@example.org", PASSWORD);
    stray["extra"] = json!(true);
    let (status, refused) = untrusted
        .call(owner, Method::POST, "/api/mailboxes", Some(stray))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(!refused.to_string().contains(PASSWORD));
}

#[tokio::test]
async fn one_address_once_and_ten_mailboxes_at_most() {
    capture_logs();
    let Some(pool) = connect_pool("mailboxes_test").await else {
        return;
    };
    let fake = FakeMailbox::start(USERNAME, PASSWORD).await.unwrap();
    let h = Harness {
        cfg: config(&fake, true, true),
        pool,
    };
    let owner = seed_user(&h.pool).await;
    let (status, _) = h
        .call(
            owner,
            Method::POST,
            "/api/mailboxes",
            Some(connect_body(&fake, "same@example.org", PASSWORD)),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, again) = h
        .call(
            owner,
            Method::POST,
            "/api/mailboxes",
            Some(connect_body(&fake, "SAME@example.org", PASSWORD)),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(again["error"]["code"], "MAILBOX_INVALID_ADDRESS");
    assert_eq!(
        again["error"]["details"]["params"]["reason"],
        "already_added"
    );

    for n in 1..10 {
        sqlx::query(
            "INSERT INTO mailboxes (id, user_id, address, username, host, port, password_sealed)
             VALUES (gen_random_uuid(), $1, $2, 'u', 'imap.example.org', 993, 'v1.x.y')",
        )
        .bind(owner)
        .bind(format!("box{n}@example.org"))
        .execute(&h.pool)
        .await
        .unwrap();
    }
    let (status, full) = h
        .call(
            owner,
            Method::POST,
            "/api/mailboxes",
            Some(connect_body(&fake, "eleventh@example.org", PASSWORD)),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(full["error"]["code"], "MAILBOX_TOO_MANY_MAILBOXES");
    assert_eq!(
        full["error"]["details"]["params"]["error"],
        "too_many_mailboxes"
    );
}

#[tokio::test]
async fn mails_come_newest_first_page_by_page() {
    capture_logs();
    let Some(pool) = connect_pool("mailboxes_test").await else {
        return;
    };
    let fake = FakeMailbox::start(USERNAME, PASSWORD).await.unwrap();
    let h = Harness {
        cfg: config(&fake, true, true),
        pool,
    };
    let owner = seed_user(&h.pool).await;
    // Two mails in the same second: still each on exactly one page.
    let same = days_ago(2);
    for (n, at) in [
        (1, days_ago(4)),
        (2, days_ago(3)),
        (3, same),
        (4, same),
        (5, days_ago(1)),
    ] {
        fake.deliver(
            "INBOX",
            fake::message("a@example.org", USERNAME, &format!("M{n}"), at, "x"),
            at,
        );
    }
    let id = add_mailbox(&h, owner, &fake).await;
    sync(&h, owner, &id).await;

    let mut seen = Vec::new();
    let mut uri = format!("/api/mails?mailbox_id={id}&folder=inbox&limit=2");
    loop {
        let (status, page) = h.call(owner, Method::GET, &uri, None).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        for m in page["data"]["items"].as_array().unwrap() {
            seen.push(m["subject"].as_str().unwrap().to_string());
        }
        match page["data"]["next_before"].as_str() {
            Some(before) => {
                uri = format!(
                    "/api/mails?mailbox_id={id}&folder=inbox&limit=2&before={}",
                    before.replace('+', "%2B")
                );
            }
            None => break,
        }
    }
    assert_eq!(seen.len(), 5, "{seen:?}");
    assert_eq!(seen[0], "M5");
    assert_eq!(seen[4], "M1");
    let mut unique = seen.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), 5);

    // Empty parameters mean "not given" (all mailboxes, both folders).
    let (status, all) = h
        .call(
            owner,
            Method::GET,
            "/api/mails?mailbox_id=&folder=&before=&limit=",
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{all}");
    assert_eq!(all["data"]["items"].as_array().unwrap().len(), 5);

    for bad in [
        "folder=trash",
        "limit=101",
        "limit=0",
        "limit=many",
        "before=yesterday",
        "mailbox_id=not-a-uuid",
    ] {
        let (status, _) = h
            .call(owner, Method::GET, &format!("/api/mails?{bad}"), None)
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }
}

/// Two mails with the exact same sort key (same second, UIDs a million
/// apart in two mailboxes) must both show across pages: the boundary must
/// not fall between them and drop one.
#[tokio::test]
async fn two_mails_sharing_a_sort_key_both_survive_the_page_boundary() {
    capture_logs();
    let Some(pool) = connect_pool("mailboxes_test").await else {
        return;
    };
    let fake = FakeMailbox::start(USERNAME, PASSWORD).await.unwrap();
    let h = Harness {
        cfg: config(&fake, true, true),
        pool,
    };
    let owner = seed_user(&h.pool).await;
    let id = add_mailbox(&h, owner, &fake).await;
    let mailbox = Uuid::parse_str(&id).unwrap();
    let at = Utc::now() - Duration::days(1);
    // Fresh ids, sorted so the larger (Tie-B) comes first at an equal sort
    // key in newest-first order; uids a million apart, as two mailboxes
    // could hold.
    let mut ids = [Uuid::new_v4(), Uuid::new_v4()];
    ids.sort();
    for (mid, uid, subject) in [(ids[0], 7_i64, "Tie-A"), (ids[1], 1_000_007_i64, "Tie-B")] {
        sqlx::query(
            "INSERT INTO mails (id, mailbox_id, folder, uidvalidity, uid, subject, sort_at)
             VALUES ($1, $2, 'inbox', 1, $3, $4, $5)",
        )
        .bind(mid)
        .bind(mailbox)
        .bind(uid)
        .bind(subject)
        .bind(at)
        .execute(&h.pool)
        .await
        .unwrap();
    }

    let mut seen = Vec::new();
    let mut uri = format!("/api/mails?mailbox_id={id}&limit=1");
    loop {
        let (status, page) = h.call(owner, Method::GET, &uri, None).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        for m in page["data"]["items"].as_array().unwrap() {
            seen.push(m["subject"].as_str().unwrap().to_string());
        }
        match page["data"]["next_before"].as_str() {
            Some(b) => {
                uri = format!(
                    "/api/mails?mailbox_id={id}&limit=1&before={}",
                    b.replace('+', "%2B")
                );
            }
            None => break,
        }
    }
    // Both, in order, each once.
    assert_eq!(seen, ["Tie-B", "Tie-A"]);
}

/// A first copy larger than one batch resumes after the last stored
/// message, by batches of 25, with no duplicate. While a pass is
/// interrupted the mailbox stays "pending" and stamps no copy time, so the
/// screen keeps watching instead of reading a partial pass as finished.
#[tokio::test]
async fn a_big_first_copy_resumes_by_batches_and_stays_pending_until_done() {
    capture_logs();
    let Some(pool) = connect_pool("mailboxes_test").await else {
        return;
    };
    let fake = FakeMailbox::start(USERNAME, PASSWORD).await.unwrap();
    let mut cfg = config(&fake, true, true);
    // No budget: each manual copy stores exactly one batch, then stops.
    cfg.manual_budget = std::time::Duration::ZERO;
    let h = Harness { cfg, pool };
    let owner = seed_user(&h.pool).await;
    for n in 0..60i64 {
        fake.deliver(
            "INBOX",
            fake::message(
                "a@example.org",
                USERNAME,
                &format!("M{n:02}"),
                days_ago(200 - n),
                "x",
            ),
            days_ago(200 - n),
        );
    }
    let id = add_mailbox(&h, owner, &fake).await;

    let p1 = sync(&h, owner, &id).await;
    assert_eq!(p1["message_count"], 25, "{p1}");
    assert_eq!(p1["status"], "pending", "{p1}");
    assert_eq!(p1["last_synced_at"], Value::Null, "{p1}");
    assert_eq!(sync(&h, owner, &id).await["message_count"], 50);
    assert_eq!(sync(&h, owner, &id).await["message_count"], 60);
    // A further pass finds nothing new and finishes both folders.
    let done = sync(&h, owner, &id).await;
    assert_eq!(done["message_count"], 60, "{done}");
    assert_eq!(done["status"], "ok", "{done}");
    assert!(done["last_synced_at"].is_string(), "{done}");

    let distinct: i64 =
        sqlx::query_scalar("SELECT count(DISTINCT uid) FROM mails WHERE mailbox_id = $1::uuid")
            .bind(&id)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!(distinct, 60);
}

/// A copy already in flight is never doubled, and removing a mailbox
/// mid-copy erases it and its copied mails.
#[tokio::test]
async fn a_claimed_copy_is_not_doubled_and_delete_cascades() {
    capture_logs();
    let Some(pool) = connect_pool("mailboxes_test").await else {
        return;
    };
    let fake = FakeMailbox::start(USERNAME, PASSWORD).await.unwrap();
    let mut cfg = config(&fake, true, true);
    cfg.manual_budget = std::time::Duration::ZERO;
    let h = Harness { cfg, pool };
    let owner = seed_user(&h.pool).await;
    for n in 0..30i64 {
        fake.deliver(
            "INBOX",
            fake::message(
                "a@example.org",
                USERNAME,
                &format!("N{n:02}"),
                days_ago(100),
                "x",
            ),
            days_ago(100),
        );
    }
    let id = add_mailbox(&h, owner, &fake).await;
    assert_eq!(sync(&h, owner, &id).await["message_count"], 25);

    // A fresh claim stands in for a copy in flight: a second copy must not
    // start on top of it.
    sqlx::query(
        "UPDATE mailboxes SET status = 'syncing', sync_started_at = now() WHERE id = $1::uuid",
    )
    .bind(&id)
    .execute(&h.pool)
    .await
    .unwrap();
    let blocked = sync(&h, owner, &id).await;
    assert_eq!(blocked["status"], "syncing", "{blocked}");
    assert_eq!(blocked["message_count"], 25, "{blocked}");
    sqlx::query(
        "UPDATE mailboxes SET status = 'pending', sync_started_at = NULL WHERE id = $1::uuid",
    )
    .bind(&id)
    .execute(&h.pool)
    .await
    .unwrap();

    // Remove the mailbox: it and every copied mail go; the real mailbox is
    // untouched, and a later copy finds nothing.
    let (status, _) = h
        .call(owner, Method::DELETE, &format!("/api/mailboxes/{id}"), None)
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM mails WHERE mailbox_id = $1::uuid")
        .bind(&id)
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
    let (status, _) = h
        .call(
            owner,
            Method::POST,
            &format!("/api/mailboxes/{id}/sync"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(fake.writes(), Vec::<String>::new());
}

#[tokio::test]
async fn the_server_is_guessed_for_known_providers_only() {
    let Some(pool) = connect_pool("mailboxes_test").await else {
        return;
    };
    let fake = FakeMailbox::start(USERNAME, PASSWORD).await.unwrap();
    let h = Harness {
        cfg: config(&fake, true, true),
        pool,
    };
    let owner = seed_user(&h.pool).await;
    let (status, gmail) = h
        .call(
            owner,
            Method::POST,
            "/api/mailboxes/guess",
            Some(json!({ "address": "someone@gmail.com" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        gmail["data"],
        json!({ "host": "imap.gmail.com", "port": 993, "provider": "gmail" })
    );
    let (_, free) = h
        .call(
            owner,
            Method::POST,
            "/api/mailboxes/guess",
            Some(json!({ "address": "someone@free.fr" })),
        )
        .await;
    assert_eq!(
        free["data"],
        json!({ "host": null, "port": 993, "provider": null })
    );
    let (status, _) = h
        .call(
            owner,
            Method::POST,
            "/api/mailboxes/guess",
            Some(json!({ "address": "nope" })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[test]
fn restricted_devices_never_reach_mailboxes_or_mails() {
    let id = "00000000-0000-0000-0000-000000000000";
    for (method, path) in [
        (Method::GET, "/api/mailboxes".to_string()),
        (Method::POST, "/api/mailboxes".to_string()),
        (Method::POST, "/api/mailboxes/guess".to_string()),
        (Method::POST, "/api/mailboxes/test".to_string()),
        (Method::POST, format!("/api/mailboxes/{id}/sync")),
        (Method::DELETE, format!("/api/mailboxes/{id}")),
        (Method::GET, "/api/mails".to_string()),
        (Method::GET, format!("/api/mails/{id}")),
        (Method::GET, format!("/api/mails/{id}/inline-images")),
        (Method::GET, format!("/api/mails/{id}/remote-images/0")),
        (Method::GET, format!("/api/mails/{id}/attachments/0")),
        (Method::PUT, format!("/api/mails/{id}/sender-images")),
        (Method::PUT, format!("/api/mails/{id}/seen")),
        (Method::GET, "/api/mails/unread-count".to_string()),
        (Method::POST, "/api/mail-drafts".to_string()),
        (Method::GET, format!("/api/mail-drafts/{id}")),
        (Method::PUT, format!("/api/mail-drafts/{id}")),
        (Method::DELETE, format!("/api/mail-drafts/{id}")),
        (Method::POST, format!("/api/mail-drafts/{id}/files")),
        (Method::DELETE, format!("/api/mail-drafts/{id}/files/{id}")),
        (Method::POST, format!("/api/mail-drafts/{id}/send")),
        (Method::POST, format!("/api/mail-drafts/{id}/cancel")),
        (Method::GET, "/api/mail-recipients".to_string()),
        (Method::PUT, format!("/api/mailboxes/{id}/smtp")),
    ] {
        assert_eq!(
            device_route(&method, &path),
            DeviceRoute::Hidden,
            "{method} {path}"
        );
    }
}
