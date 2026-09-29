//! editor/anchor-live-editing-server-side — the server holds the
//! reference copy of a page edited live. Each test plays real y-sync
//! peers (yrs documents on in-memory channels) against
//! `LiveDocs::serve`, the same loop the WebSocket route runs.

use std::sync::Arc;
use std::time::Duration;

use devotion_back::services::auth::AccessSession;
use devotion_back::services::block_service;
use devotion_back::services::live_doc_convert as convert;
use devotion_back::services::live_doc_service::{LiveConfig, LiveDocs, Peer};
use devotion_back::services::permission_service::{
    self, PermissionGraph, PermissionSubjectType, Relation,
};
use serde_json::{Value as Json, json};
use sqlx::PgPool;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use uuid::Uuid;
use yrs::sync::awareness::AwarenessUpdateEntry;
use yrs::sync::{AwarenessUpdate, Message, SyncMessage};
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::{Doc, ReadTxn, StateVector, Transact, Update};

mod common;
use common::{connect_pool, create_user, user_identity};

fn p(text: &str) -> Json {
    json!({ "type": "p", "children": [{ "text": text }] })
}

fn config() -> LiveConfig {
    LiveConfig {
        save_delay: Duration::from_millis(30),
        compact_after: 64,
        recheck_every: Duration::from_millis(50),
    }
}

async fn user(pool: &PgPool) -> Uuid {
    create_user(pool, &format!("live-{}@test.local", Uuid::new_v4()), false).await
}

/// A page owned by `owner`, holding `body` (written the ordinary way:
/// the page was never edited live).
async fn page_with(pool: &PgPool, graph: &PermissionGraph, owner: Uuid, body: &[Json]) -> Uuid {
    let page = block_service::create_page(pool, owner, graph)
        .await
        .unwrap();
    block_service::update_block_properties(pool, page.id, json!({ "content": body }), owner)
        .await
        .unwrap();
    page.id
}

async fn stored_body(pool: &PgPool, page: Uuid) -> Json {
    let (props,): (Json,) = sqlx::query_as("SELECT properties FROM blocks WHERE id = $1")
        .bind(page)
        .fetch_one(pool)
        .await
        .unwrap();
    props["content"].clone()
}

async fn stored_rows(pool: &PgPool, page: Uuid) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM page_live_doc_updates WHERE page_id = $1")
        .bind(page)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A browser tab: its own document, and (while connected) a y-sync
/// connection to the server.
struct Client {
    doc: Doc,
    conn: Option<Conn>,
}

struct Conn {
    to_server: mpsc::UnboundedSender<Result<Vec<u8>, std::io::Error>>,
    from_server: mpsc::UnboundedReceiver<Vec<u8>>,
    task: JoinHandle<()>,
    /// Set when the server hung up on us.
    closed: bool,
    /// Awareness (cursor) messages received.
    awareness: usize,
    /// The server answered our opening state vector: we hold its
    /// document. Until then a quiet socket is a slow server, not a
    /// settled one (the real editor stays read-only until this point).
    synced: bool,
}

impl Client {
    fn new() -> Self {
        Self {
            doc: convert::new_doc(None),
            conn: None,
        }
    }

    fn connect(&mut self, docs: &Arc<LiveDocs>, pool: &PgPool, page: Uuid, peer: Peer) {
        let (to_server, server_in) = mpsc::unbounded_channel::<Result<Vec<u8>, std::io::Error>>();
        let (server_out, from_server) = mpsc::unbounded_channel::<Vec<u8>>();
        let sink = Box::pin(futures_util::sink::unfold(
            server_out,
            |tx, msg: Vec<u8>| async move {
                tx.send(msg)
                    .map_err(|_| std::io::Error::other("client gone"))?;
                Ok::<_, std::io::Error>(tx)
            },
        ));
        let stream = tokio_stream::wrappers::UnboundedReceiverStream::new(server_in);
        let docs = docs.clone();
        let pool = pool.clone();
        let task = tokio::spawn(async move {
            let _ = docs.serve(&pool, page, peer, sink, stream).await;
        });
        // Like y-websocket on open: our state vector first.
        let sv = self.doc.transact().state_vector();
        to_server
            .send(Ok(Message::Sync(SyncMessage::SyncStep1(sv)).encode_v1()))
            .unwrap();
        self.conn = Some(Conn {
            to_server,
            from_server,
            task,
            closed: false,
            awareness: 0,
            synced: false,
        });
    }

    /// Close the connection cleanly (the tab goes offline).
    async fn disconnect(&mut self) {
        if let Some(conn) = self.conn.take() {
            drop(conn.to_server);
            let _ = conn.task.await;
        }
    }

    /// The server dies under us: nothing it held in memory survives.
    fn cut(&mut self) {
        if let Some(conn) = self.conn.take() {
            conn.task.abort();
        }
    }

    /// Handle everything the server sends until it goes quiet, never
    /// before the first sync (a loaded machine can take longer than the
    /// quiet window to answer).
    async fn settle(&mut self) {
        let Some(conn) = self.conn.as_mut() else {
            return;
        };
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        loop {
            match tokio::time::timeout(Duration::from_millis(300), conn.from_server.recv()).await {
                Err(_) if !conn.synced && tokio::time::Instant::now() < deadline => continue,
                Err(_) => return,
                Ok(None) => {
                    conn.closed = true;
                    return;
                }
                Ok(Some(bytes)) => match Message::decode_v1(&bytes).unwrap() {
                    Message::Sync(SyncMessage::SyncStep1(sv)) => {
                        let diff = self.doc.transact().encode_state_as_update_v1(&sv);
                        let _ = conn
                            .to_server
                            .send(Ok(Message::Sync(SyncMessage::SyncStep2(diff)).encode_v1()));
                    }
                    Message::Sync(SyncMessage::SyncStep2(u)) => {
                        self.doc
                            .transact_mut()
                            .apply_update(Update::decode_v1(&u).unwrap());
                        conn.synced = true;
                    }
                    Message::Sync(SyncMessage::Update(u)) => {
                        self.doc
                            .transact_mut()
                            .apply_update(Update::decode_v1(&u).unwrap());
                    }
                    Message::Awareness(_) => conn.awareness += 1,
                    _ => {}
                },
            }
        }
    }

    /// Announce our cursor, like the browser does every 15 s.
    fn send_awareness(&self, client_id: u64, clock: u32) {
        let mut clients = std::collections::HashMap::new();
        clients.insert(
            client_id,
            AwarenessUpdateEntry {
                clock,
                json: "{\"user\":{}}".into(),
            },
        );
        let msg = Message::Awareness(AwarenessUpdate { clients }).encode_v1();
        let _ = self.conn.as_ref().unwrap().to_server.send(Ok(msg));
    }

    fn awareness_received(&self) -> usize {
        self.conn.as_ref().map_or(0, |c| c.awareness)
    }

    fn server_closed(&self) -> bool {
        self.conn.as_ref().is_none_or(|c| c.closed)
    }

    /// Type: make the body hold `nodes`; sent at once when connected.
    fn edit(&mut self, nodes: &[Json]) {
        let before = self.doc.transact().state_vector();
        {
            let root = convert::root(&self.doc);
            let mut txn = self.doc.transact_mut();
            convert::patch_body(&mut txn, &root, nodes);
        }
        let update = self.doc.transact().encode_state_as_update_v1(&before);
        if let Some(conn) = &self.conn {
            let _ = conn
                .to_server
                .send(Ok(Message::Sync(SyncMessage::Update(update)).encode_v1()));
        }
    }

    fn body(&self) -> Vec<Json> {
        let root = convert::root(&self.doc);
        convert::read_body(&self.doc.transact(), &root)
    }

    fn state(&self) -> Vec<u8> {
        self.doc
            .transact()
            .encode_state_as_update_v1(&StateVector::default())
    }
}

fn peer(graph: &Arc<PermissionGraph>, user: Uuid) -> Peer {
    Peer {
        caller: user_identity(user),
        graph: graph.clone(),
        session: None,
    }
}

async fn setup(body: &[Json]) -> Option<(PgPool, Arc<PermissionGraph>, Uuid, Uuid)> {
    let pool = connect_pool("live_docs").await?;
    let graph = Arc::new(PermissionGraph::empty());
    let owner = user(&pool).await;
    let page = page_with(&pool, &graph, owner, body).await;
    Some((pool, graph, owner, page))
}

async fn editor(
    pool: &PgPool,
    graph: &PermissionGraph,
    owner: Uuid,
    page: Uuid,
    role: Relation,
) -> (Uuid, Uuid) {
    let someone = user(pool).await;
    let tuple = permission_service::grant(
        pool,
        graph,
        owner,
        page,
        role,
        PermissionSubjectType::User,
        someone,
    )
    .await
    .unwrap();
    (someone, tuple)
}

#[tokio::test]
async fn first_open_converts_the_stored_body_once() {
    let Some((pool, graph, owner, page)) = setup(&[p("hello"), p("world")]).await else {
        return;
    };
    assert_eq!(
        stored_rows(&pool, page).await,
        0,
        "a page never edited live has no document"
    );
    let docs = Arc::new(LiveDocs::new(config()));
    let mut a = Client::new();
    a.connect(&docs, &pool, page, peer(&graph, owner));
    a.settle().await;
    assert_eq!(a.body(), vec![p("hello"), p("world")]);
    assert_eq!(
        stored_rows(&pool, page).await,
        1,
        "the conversion is stored at once"
    );

    // A second client, and a restarted server, see the same document:
    // nothing is seeded again, so nothing is doubled.
    let mut b = Client::new();
    b.connect(&docs, &pool, page, peer(&graph, owner));
    b.settle().await;
    a.disconnect().await;
    b.disconnect().await;
    let restarted = Arc::new(LiveDocs::new(config()));
    let mut c = Client::new();
    c.connect(&restarted, &pool, page, peer(&graph, owner));
    c.settle().await;
    c.disconnect().await;
    assert_eq!(c.body(), vec![p("hello"), p("world")]);
    assert_eq!(stored_rows(&pool, page).await, 1);
    assert_eq!(
        stored_body(&pool, page).await,
        json!([p("hello"), p("world")])
    );
}

#[tokio::test]
async fn two_peers_typing_at_once_merge() {
    let Some((pool, graph, owner, page)) = setup(&[p("one"), p("two")]).await else {
        return;
    };
    let (bob, _) = editor(&pool, &graph, owner, page, Relation::Editor).await;
    let docs = Arc::new(LiveDocs::new(config()));
    let (mut a, mut b) = (Client::new(), Client::new());
    a.connect(&docs, &pool, page, peer(&graph, owner));
    b.connect(&docs, &pool, page, peer(&graph, bob));
    a.settle().await;
    b.settle().await;

    // Both type before seeing the other's change.
    a.edit(&[p("one, by A"), p("two")]);
    b.edit(&[p("one"), p("two, by B")]);
    a.settle().await;
    b.settle().await;
    let merged = vec![p("one, by A"), p("two, by B")];
    assert_eq!(a.body(), merged);
    assert_eq!(b.body(), merged);

    // The stored body is derived from the document: the same value.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(stored_body(&pool, page).await, json!(merged));
    a.disconnect().await;
    b.disconnect().await;
    assert!(!docs.is_open(page), "the last one out closes the room");

    // Both are credited in the page history.
    let authors: Vec<Uuid> =
        sqlx::query_scalar("SELECT unnest(authors) FROM block_revisions WHERE block_id = $1")
            .bind(page)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(
        authors.contains(&owner) && authors.contains(&bob),
        "{authors:?}"
    );
}

#[tokio::test]
async fn a_server_cut_mid_typing_keeps_both_texts_after_restart() {
    let Some((pool, graph, owner, page)) = setup(&[p("start")]).await else {
        return;
    };
    let (bob, _) = editor(&pool, &graph, owner, page, Relation::Editor).await;
    // Saves are slow enough that the cut loses the server's memory.
    let slow = LiveConfig {
        save_delay: Duration::from_secs(30),
        ..config()
    };
    let docs = Arc::new(LiveDocs::new(slow));
    let (mut a, mut b) = (Client::new(), Client::new());
    a.connect(&docs, &pool, page, peer(&graph, owner));
    b.connect(&docs, &pool, page, peer(&graph, bob));
    a.settle().await;
    b.settle().await;
    a.edit(&[p("start"), p("A before the cut")]);
    a.settle().await;
    b.settle().await;

    // The server dies; both keep typing offline.
    a.cut();
    b.cut();
    drop(docs);
    a.edit(&[p("start"), p("A before the cut"), p("A offline")]);
    b.edit(&[p("start, B offline"), p("A before the cut")]);

    let restarted = Arc::new(LiveDocs::new(config()));
    a.connect(&restarted, &pool, page, peer(&graph, owner));
    b.connect(&restarted, &pool, page, peer(&graph, bob));
    for _ in 0..2 {
        a.settle().await;
        b.settle().await;
    }
    let merged = vec![p("start, B offline"), p("A before the cut"), p("A offline")];
    assert_eq!(a.body(), merged);
    assert_eq!(b.body(), merged);
    a.disconnect().await;
    b.disconnect().await;
    assert_eq!(stored_body(&pool, page).await, json!(merged));

    // And it is all in the database: a third server start sees it.
    let again = Arc::new(LiveDocs::new(config()));
    let mut c = Client::new();
    c.connect(&again, &pool, page, peer(&graph, owner));
    c.settle().await;
    assert_eq!(c.body(), merged);
    c.disconnect().await;
}

#[tokio::test]
async fn a_stale_offline_client_merges_instead_of_overwriting() {
    let Some((pool, graph, owner, page)) = setup(&[p("shared"), p("list")]).await else {
        return;
    };
    let (bob, _) = editor(&pool, &graph, owner, page, Relation::Editor).await;
    let docs = Arc::new(LiveDocs::new(config()));
    let (mut a, mut b) = (Client::new(), Client::new());
    a.connect(&docs, &pool, page, peer(&graph, owner));
    a.settle().await;
    a.disconnect().await;

    // A edits offline for a long time; meanwhile B's work is saved.
    a.edit(&[p("shared"), p("list"), p("A's offline note")]);
    b.connect(&docs, &pool, page, peer(&graph, bob));
    b.settle().await;
    b.edit(&[p("shared, rewritten by B"), p("list")]);
    b.settle().await;
    b.disconnect().await;
    assert_eq!(
        stored_body(&pool, page).await,
        json!([p("shared, rewritten by B"), p("list")])
    );

    // A comes back with its old copy: B's words stay, A's are added.
    a.connect(&docs, &pool, page, peer(&graph, owner));
    a.settle().await;
    let merged = vec![
        p("shared, rewritten by B"),
        p("list"),
        p("A's offline note"),
    ];
    assert_eq!(a.body(), merged);
    a.disconnect().await;
    assert_eq!(stored_body(&pool, page).await, json!(merged));
}

#[tokio::test]
async fn pushing_a_state_the_server_holds_changes_nothing() {
    let Some((pool, graph, owner, page)) = setup(&[p("x")]).await else {
        return;
    };
    let docs = Arc::new(LiveDocs::new(config()));
    let mut a = Client::new();
    a.connect(&docs, &pool, page, peer(&graph, owner));
    a.settle().await;
    a.disconnect().await;
    a.edit(&[p("x"), p("typed offline, tab closed")]);

    // The tab's saved copy is pushed over REST, twice.
    for _ in 0..2 {
        docs.push_update(&pool, page, &a.state(), owner)
            .await
            .unwrap();
    }
    assert_eq!(
        stored_body(&pool, page).await,
        json!([p("x"), p("typed offline, tab closed")])
    );
    assert!(
        docs.push_update(&pool, page, b"not an update", owner)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_rest_body_write_reaches_every_peer_like_a_history_restore() {
    let old = vec![p("version 1")];
    let Some((pool, graph, owner, page)) = setup(&old).await else {
        return;
    };
    let (bob, _) = editor(&pool, &graph, owner, page, Relation::Editor).await;
    let docs = Arc::new(LiveDocs::new(config()));
    let (mut a, mut b) = (Client::new(), Client::new());
    a.connect(&docs, &pool, page, peer(&graph, owner));
    b.connect(&docs, &pool, page, peer(&graph, bob));
    a.settle().await;
    b.settle().await;
    a.edit(&[p("version 2"), p("more")]);
    a.settle().await;
    b.settle().await;

    // A restore (or any REST body write) goes through the document.
    let row = docs.write_body(&pool, page, None, &old, bob).await.unwrap();
    assert_eq!(row.properties["content"], json!(old));
    a.settle().await;
    b.settle().await;
    assert_eq!(a.body(), old);
    assert_eq!(b.body(), old);
    a.disconnect().await;
    b.disconnect().await;
    assert_eq!(stored_body(&pool, page).await, json!(old));
}

#[tokio::test]
async fn a_rest_patch_goes_through_the_live_document_once_there_is_one() {
    let Some((pool, _graph, owner, page)) = setup(&[p("a")]).await else {
        return;
    };
    // Never edited live: the plain write, no document created.
    block_service::update_block_properties(
        &pool,
        page,
        json!({ "content": [p("b")], "title": "T" }),
        owner,
    )
    .await
    .unwrap();
    assert_eq!(stored_rows(&pool, page).await, 0);

    let docs = LiveDocs::global();
    let pool2 = pool.clone();
    let room = docs.join(&pool2, page).await.unwrap();
    assert_eq!(room.body(), vec![p("b")]);
    // With the page open, a PATCH is merged into the document.
    let row = block_service::update_block_properties(
        &pool,
        page,
        json!({ "content": [p("b"), p("c")] }),
        owner,
    )
    .await
    .unwrap();
    assert_eq!(row.properties["content"], json!([p("b"), p("c")]));
    assert_eq!(row.properties["title"], json!("T"), "other keys are kept");
    assert_eq!(room.body(), vec![p("b"), p("c")]);
    docs.leave(page).await;
    assert!(stored_rows(&pool, page).await >= 2);
}

#[tokio::test]
async fn a_read_only_peer_is_refused_and_a_revoked_one_is_cut_off() {
    let Some((pool, graph, owner, page)) = setup(&[p("text")]).await else {
        return;
    };
    let docs = Arc::new(LiveDocs::new(config()));

    // Viewer: never joins.
    let (viewer, _) = editor(&pool, &graph, owner, page, Relation::Viewer).await;
    let stream = futures_util::stream::empty::<Result<Vec<u8>, std::io::Error>>();
    assert!(
        docs.serve(
            &pool,
            page,
            peer(&graph, viewer),
            futures_util::sink::drain(),
            stream
        )
        .await
        .is_err()
    );

    // Editor, revoked while connected and idle: disconnected.
    let (bob, tuple) = editor(&pool, &graph, owner, page, Relation::Editor).await;
    let mut b = Client::new();
    b.connect(&docs, &pool, page, peer(&graph, bob));
    b.settle().await;
    assert!(!b.server_closed());
    permission_service::revoke(&pool, &graph, owner, tuple)
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    b.settle().await;
    assert!(b.server_closed(), "a revoked editor is disconnected");

    // Editor demoted to viewer, then types: the change is refused.
    let (carol, tuple) = editor(&pool, &graph, owner, page, Relation::Editor).await;
    let slow_recheck = Arc::new(LiveDocs::new(LiveConfig {
        recheck_every: Duration::from_secs(60),
        ..config()
    }));
    let mut c = Client::new();
    c.connect(&slow_recheck, &pool, page, peer(&graph, carol));
    c.settle().await;
    permission_service::revoke(&pool, &graph, owner, tuple)
        .await
        .unwrap();
    permission_service::grant(
        &pool,
        &graph,
        owner,
        page,
        Relation::Viewer,
        PermissionSubjectType::User,
        carol,
    )
    .await
    .unwrap();
    c.edit(&[p("text"), p("sneaky")]);
    c.settle().await;
    assert!(c.server_closed());
    c.disconnect().await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(stored_body(&pool, page).await, json!([p("text")]));
}

#[tokio::test]
async fn many_saves_are_compacted_and_reload_identically() {
    let Some((pool, graph, owner, page)) = setup(&[p("")]).await else {
        return;
    };
    let tight = LiveConfig {
        compact_after: 5,
        ..config()
    };
    let docs = Arc::new(LiveDocs::new(tight));
    let mut a = Client::new();
    a.connect(&docs, &pool, page, peer(&graph, owner));
    a.settle().await;
    let mut text = String::new();
    for i in 0..12 {
        text.push_str(&i.to_string());
        a.edit(&[p(&text)]);
        a.settle().await; // longer than the save delay: one save each
    }
    a.disconnect().await;
    assert!(
        stored_rows(&pool, page).await <= 6,
        "rows are merged past the threshold"
    );
    let restarted = Arc::new(LiveDocs::new(config()));
    let mut b = Client::new();
    b.connect(&restarted, &pool, page, peer(&graph, owner));
    b.settle().await;
    b.disconnect().await;
    assert_eq!(b.body(), vec![p(&text)]);
}

#[tokio::test]
async fn deleting_the_page_for_good_disconnects_its_editors() {
    let Some((pool, graph, owner, page)) = setup(&[p("bye")]).await else {
        return;
    };
    let docs = Arc::new(LiveDocs::new(config()));
    let mut a = Client::new();
    a.connect(&docs, &pool, page, peer(&graph, owner));
    a.settle().await;
    sqlx::query("DELETE FROM blocks WHERE id = $1")
        .bind(page)
        .execute(&pool)
        .await
        .unwrap();
    a.edit(&[p("bye"), p("into the void")]);
    tokio::time::sleep(Duration::from_millis(200)).await;
    a.settle().await;
    assert!(a.server_closed());
    a.disconnect().await;
    assert!(!docs.is_open(page));
}

#[tokio::test]
async fn a_lone_editor_hears_its_own_cursor_back_and_stays_connected() {
    // y-websocket drops a socket that received nothing for 30 s; the
    // echo of its own 15 s cursor renewal is what a lone editor gets.
    let Some((pool, graph, owner, page)) = setup(&[p("solo")]).await else {
        return;
    };
    let docs = Arc::new(LiveDocs::new(config()));
    let mut a = Client::new();
    a.connect(&docs, &pool, page, peer(&graph, owner));
    a.settle().await;
    let before = a.awareness_received();
    a.send_awareness(4242, 1);
    a.settle().await;
    a.send_awareness(4242, 2);
    a.settle().await;
    assert_eq!(a.awareness_received(), before + 2);
    assert!(!a.server_closed());
    a.disconnect().await;
}

#[tokio::test]
async fn typing_into_a_trashed_page_is_there_again_after_restore() {
    let Some((pool, graph, owner, page)) = setup(&[p("draft")]).await else {
        return;
    };
    let docs = Arc::new(LiveDocs::new(config()));
    let mut a = Client::new();
    a.connect(&docs, &pool, page, peer(&graph, owner));
    a.settle().await;
    a.disconnect().await;

    block_service::delete_block(&pool, page).await.unwrap();
    // An editor cut off by the trash keeps typing locally.
    a.edit(&[p("draft"), p("typed while it was trashed")]);
    let stream = futures_util::stream::empty::<Result<Vec<u8>, std::io::Error>>();
    assert!(
        docs.serve(
            &pool,
            page,
            peer(&graph, owner),
            futures_util::sink::drain(),
            stream
        )
        .await
        .is_err(),
        "a trashed page opens for no editor"
    );
    // Its copy is sent back while the page is still in the trash (the
    // tab comes back online): it is kept, not refused.
    docs.push_update(&pool, page, &a.state(), owner)
        .await
        .unwrap();
    assert!(!docs.is_open(page));
    block_service::restore_page(&pool, page, &graph)
        .await
        .unwrap();
    let merged = json!([p("draft"), p("typed while it was trashed")]);
    assert_eq!(stored_body(&pool, page).await, merged);

    let mut b = Client::new();
    b.connect(
        &Arc::new(LiveDocs::new(config())),
        &pool,
        page,
        peer(&graph, owner),
    );
    b.settle().await;
    b.disconnect().await;
    assert_eq!(json!(b.body()), merged);
}

/// Client `client` inserts "x" at the start of the body (clock 0).
fn legit_x(client: u64) -> Vec<u8> {
    let doc = convert::new_doc(Some(client));
    let root = convert::root(&doc);
    {
        use yrs::Text;
        let mut txn = doc.transact_mut();
        root.insert(&mut txn, 0, "x");
    }
    doc.transact()
        .encode_state_as_update_v1(&StateVector::default())
}

/// A hand-made update yrs decodes but panics on: an item at
/// (client, 1) whose parent is (client, 0), a string, not a shared type.
fn evil(client: u64) -> Vec<u8> {
    fn varuint(mut n: u64, out: &mut Vec<u8>) {
        while n >= 0x80 {
            out.push((n as u8 & 0x7f) | 0x80);
            n >>= 7;
        }
        out.push(n as u8);
    }
    let mut b = vec![1, 1];
    varuint(client, &mut b);
    b.extend([1, 4, 0]);
    varuint(client, &mut b);
    b.extend([0, 1, b'y', 0]);
    b
}

#[tokio::test]
async fn a_malformed_update_is_refused_and_the_page_stays_writable() {
    let Some((pool, graph, owner, page)) = setup(&[p("safe")]).await else {
        return;
    };
    let (bob, _) = editor(&pool, &graph, owner, page, Relation::Editor).await;
    let docs = Arc::new(LiveDocs::new(config()));
    // Opened live once, so later pushes go through the document.
    let mut a = Client::new();
    a.connect(&docs, &pool, page, peer(&graph, owner));
    a.settle().await;

    docs.push_update(&pool, page, &legit_x(777), bob)
        .await
        .unwrap();
    let refused = docs.push_update(&pool, page, &evil(777), bob).await;
    assert!(
        refused.is_err(),
        "the malformed update is refused, not applied"
    );

    // Over the socket too: the sender is cut off, the others stay.
    let mut b = Client::new();
    b.connect(&docs, &pool, page, peer(&graph, bob));
    b.settle().await;
    let _ = b
        .conn
        .as_ref()
        .unwrap()
        .to_server
        .send(Ok(Message::Sync(SyncMessage::Update(evil(777))).encode_v1()));
    b.settle().await;
    assert!(
        b.server_closed(),
        "the sender of a malformed update is disconnected"
    );
    a.settle().await;
    assert!(!a.server_closed(), "the other editors stay connected");

    // The owner still writes, live and over REST.
    docs.push_update(&pool, page, &legit_x(888), owner)
        .await
        .unwrap();
    a.settle().await;
    a.edit(&[p("safe"), p("still writable")]);
    a.settle().await;
    a.disconnect().await;
    b.disconnect().await;
    assert_eq!(
        stored_body(&pool, page).await,
        json!([p("safe"), p("still writable")])
    );
    let row = block_service::update_block_properties(
        &pool,
        page,
        json!({ "content": [p("rest")] }),
        owner,
    )
    .await
    .unwrap();
    assert_eq!(row.properties["content"], json!([p("rest")]));
}

#[tokio::test]
async fn a_socket_ends_with_its_sign_in_session() {
    let Some((pool, graph, owner, page)) = setup(&[p("text")]).await else {
        return;
    };
    let docs = Arc::new(LiveDocs::new(config()));

    // Credentials that expire while connected: cut off, edit refused.
    let mut short = user_identity(owner);
    short.expires_at = Some(chrono::Utc::now() + chrono::Duration::milliseconds(2000));
    let mut a = Client::new();
    a.connect(
        &docs,
        &pool,
        page,
        Peer {
            caller: short,
            graph: graph.clone(),
            session: None,
        },
    );
    a.settle().await;
    assert!(!a.server_closed());
    tokio::time::sleep(Duration::from_millis(2200)).await;
    a.edit(&[p("text"), p("written after expiry")]);
    a.settle().await;
    assert!(a.server_closed(), "an expired caller is disconnected");
    a.disconnect().await;

    // A socket opened with an access token outlives the token: token
    // renewals (this tab's or another's) keep it; sign-out ends it.
    let key = b"live-docs-test-key".to_vec();
    let login = devotion_back::services::auth::open_session(&pool, &key, owner, None)
        .await
        .unwrap();
    let session = AccessSession::of(&key, &login.access_token);
    let mut b = Client::new();
    b.connect(
        &docs,
        &pool,
        page,
        Peer {
            caller: user_identity(owner),
            graph: graph.clone(),
            session: Some(session),
        },
    );
    b.settle().await;
    assert!(!b.server_closed(), "a live sign-in keeps its socket");
    let renewed = devotion_back::services::auth::refresh(&pool, &key, &login.refresh_token)
        .await
        .unwrap();
    // Distinct transaction timestamps between renewals.
    tokio::time::sleep(Duration::from_millis(20)).await;
    let renewed = devotion_back::services::auth::refresh(&pool, &key, &renewed.refresh_token)
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    b.settle().await;
    assert!(
        !b.server_closed(),
        "renewing the token does not end the socket"
    );
    devotion_back::services::auth::logout(&pool, &key, &renewed.access_token)
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    b.settle().await;
    assert!(b.server_closed(), "a signed-out session is disconnected");
    b.disconnect().await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(stored_body(&pool, page).await, json!([p("text")]));
}

#[tokio::test]
async fn text_deleted_before_a_save_is_not_kept_in_the_stored_document() {
    let Some((pool, graph, owner, page)) = setup(&[p("hello")]).await else {
        return;
    };
    // A save window long enough to type and delete inside it.
    let docs = Arc::new(LiveDocs::new(LiveConfig {
        save_delay: Duration::from_secs(30),
        ..config()
    }));
    let mut a = Client::new();
    a.connect(&docs, &pool, page, peer(&graph, owner));
    a.settle().await;
    a.edit(&[p("hello"), p("pw=HUNTER2SECRET")]);
    a.settle().await;
    a.edit(&[p("hello")]);
    a.settle().await;
    a.disconnect().await;
    assert_eq!(stored_body(&pool, page).await, json!([p("hello")]));
    let kept: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM page_live_doc_updates WHERE page_id = $1 AND position('HUNTER2SECRET'::bytea in data) > 0",
    )
    .bind(page)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        kept, 0,
        "deleted text must not survive in the stored updates"
    );

    // What is stored still reloads to the same body.
    let mut b = Client::new();
    b.connect(
        &Arc::new(LiveDocs::new(config())),
        &pool,
        page,
        peer(&graph, owner),
    );
    b.settle().await;
    b.disconnect().await;
    assert_eq!(b.body(), vec![p("hello")]);
}

#[tokio::test]
async fn a_stale_rest_body_only_brings_the_writers_own_changes() {
    let base = vec![p("one"), p("two"), p("three")];
    let Some((pool, graph, owner, page)) = setup(&base).await else {
        return;
    };
    let (bob, _) = editor(&pool, &graph, owner, page, Relation::Editor).await;
    let docs = Arc::new(LiveDocs::new(config()));
    let mut b = Client::new();
    b.connect(&docs, &pool, page, peer(&graph, bob));
    b.settle().await;
    b.edit(&[p("one"), p("two, by B"), p("three"), p("four, by B")]);
    b.settle().await;

    // A never saw B's edits (its editor fell back to the REST autosave):
    // it sends its whole body, with the one it started from.
    let row = docs
        .write_body(
            &pool,
            page,
            Some(&base),
            &[p("zero, by A"), p("one, by A"), p("two"), p("three")],
            owner,
        )
        .await
        .unwrap();
    let merged = vec![
        p("zero, by A"),
        p("one, by A"),
        p("two, by B"),
        p("three"),
        p("four, by B"),
    ];
    assert_eq!(row.properties["content"], json!(merged));
    b.settle().await;
    assert_eq!(b.body(), merged);

    // Both changed the same paragraph: the REST writer's version wins.
    let row = docs
        .write_body(
            &pool,
            page,
            Some(&merged),
            &[
                p("zero, by A"),
                p("one, by A"),
                p("two, by A"),
                p("three"),
                p("four, by B"),
            ],
            owner,
        )
        .await
        .unwrap();
    assert_eq!(row.properties["content"][2], p("two, by A"));
    b.disconnect().await;

    // Without a base (an import, an API client), the body is taken as is.
    let row = docs
        .write_body(&pool, page, None, &[p("replaced")], owner)
        .await
        .unwrap();
    assert_eq!(row.properties["content"], json!([p("replaced")]));
}
