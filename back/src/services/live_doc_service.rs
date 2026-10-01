//! editor/anchor-live-editing-server-side — the server holds the
//! reference copy of every page body being edited live.
//!
//! **One write source.** Once a page has a live document (a row in
//! `page_live_doc_updates`), its body changes only through that
//! document: editors send Yjs updates over the WebSocket, and every
//! other writer (a REST `content` PATCH, an import, a history restore
//! sent over REST, a client pushing what it typed offline) is turned
//! into a Yjs update applied to the same document. `blocks.properties
//! .content` is *derived*: each save window writes the document's
//! updates and the body read back from it in one transaction, with the
//! page history recorded as before.
//!
//! **What a REST `content` PATCH does on a live page.** A writer that
//! sends the body it started from (`base`, the editor's REST autosave
//! does) has only its own changes merged in: a three-way merge of the
//! top-level blocks, so blocks it did not touch keep whatever others
//! typed since; where both changed the same block, the REST writer's
//! version wins. Without a base (an import, an API client), the body is
//! taken as is: the document is patched to hold exactly it. Either way
//! the patch touches as little as possible: a changed paragraph is
//! patched character by character, anything else is replaced. A page
//! never edited live keeps the plain write path; its first opening
//! converts the stored body once.
//!
//! **Rooms.** One in-memory room per page with at least one peer (an
//! open editor, or a REST write in progress). Opening a room loads the
//! stored updates under the page's row lock, or seeds the document
//! from the stored body — deterministically, never from whichever
//! client arrives first. The last peer out saves and drops the room;
//! a room is only dropped with nothing left to save, so the next one
//! always loads everything.
//!
//! **Untrusted updates.** yrs panics on some malformed updates it
//! decodes without complaint. Every incoming update is therefore tried
//! first on a *shadow* copy of the document, kept in step with the real
//! one; only an update the shadow took is applied for real. A refused
//! update cuts its sender off (socket) or is answered 400 (REST); the
//! room and everyone else carry on.
//!
//! **Permissions** are those of the page: joining takes write access,
//! and it is checked again before every incoming change and every few
//! seconds, so a revoked editor is disconnected. The periodic check also
//! ends a socket whose sign-in is over (signed out, device revoked,
//! refresh token expired); a token renewal does not end it.

use std::collections::HashSet;
use std::mem::ManuallyDrop;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use std::time::Duration;

use dashmap::DashMap;
use futures_util::{Sink, SinkExt, Stream, StreamExt};
use serde_json::Value as Json;
use sqlx::PgPool;
use tokio::sync::broadcast;
use uuid::Uuid;
use yrs::sync::{Awareness, AwarenessUpdate, Message, SyncMessage};
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::{Doc, ReadTxn, StateVector, TextRef, Transact, Update};

use crate::db::blocks::{self, BlockRow};
use crate::db::live_docs;
use crate::error::AppError;
use crate::services::auth::{AccessSession, CallerIdentity};
use crate::services::history_service;
use crate::services::live_doc_convert as convert;
use crate::services::permission_service::{self, PermissionGraph, Relation};
use devotion_shared::models::block::BlockType;

/// Tuning of the live documents.
#[derive(Clone, Debug)]
pub struct LiveConfig {
    /// How long typing accumulates before it is saved.
    pub save_delay: Duration,
    /// Past this many stored updates, a page's rows are merged into one.
    pub compact_after: i64,
    /// How often a connected peer's write access is checked again.
    pub recheck_every: Duration,
}

impl Default for LiveConfig {
    fn default() -> Self {
        Self {
            save_delay: Duration::from_secs(1),
            compact_after: 64,
            recheck_every: Duration::from_secs(5),
        }
    }
}

/// Who is on the other end of a connection, and how to check they may
/// still write.
#[derive(Clone)]
pub struct Peer {
    pub caller: CallerIdentity,
    pub graph: Arc<PermissionGraph>,
    /// The sign-in session the socket was opened with, when it was
    /// opened with an access token.
    pub session: Option<AccessSession>,
}

impl Peer {
    /// Checked before every change: write access, and credentials that
    /// have not expired. Cheap (in memory). A socket opened with an
    /// access token outlives the token (15 minutes): its sign-in is
    /// followed instead, by `still_allowed`.
    async fn may_write(&self, page_id: Uuid) -> bool {
        if self.session.is_none()
            && self
                .caller
                .expires_at
                .is_some_and(|at| at <= chrono::Utc::now())
        {
            return false;
        }
        permission_service::ensure_role(&self.graph, &self.caller, page_id, Relation::Editor)
            .await
            .is_ok()
    }

    /// Checked every few seconds: `may_write`, and a sign-in that was
    /// neither signed out nor revoked (token renewals keep it; see
    /// `AccessSession`).
    async fn still_allowed(&self, pool: &PgPool, page_id: Uuid) -> bool {
        if !self.may_write(page_id).await {
            return false;
        }
        match &self.session {
            None => true,
            Some(session) => session.is_live(pool).await.unwrap_or_else(|e| {
                // A failed lookup does not cut anyone off; the next
                // check decides.
                tracing::warn!(%page_id, "live peer session check failed: {e:?}");
                true
            }),
        }
    }
}

/// The registry of open rooms. The server uses [`LiveDocs::global`];
/// tests build their own to play a restarted server.
pub struct LiveDocs {
    rooms: DashMap<Uuid, Arc<Slot>>,
    config: LiveConfig,
}

struct Slot {
    peers: AtomicUsize,
    room: tokio::sync::OnceCell<Arc<Room>>,
}

impl LiveDocs {
    pub fn new(config: LiveConfig) -> Self {
        Self {
            rooms: DashMap::new(),
            config,
        }
    }

    /// The server's registry.
    pub fn global() -> &'static LiveDocs {
        static GLOBAL: OnceLock<LiveDocs> = OnceLock::new();
        GLOBAL.get_or_init(|| LiveDocs::new(LiveConfig::default()))
    }

    #[allow(dead_code)] // integration tests
    pub fn is_open(&self, page_id: Uuid) -> bool {
        self.rooms.contains_key(&page_id)
    }

    /// Attach a peer to the page's room, opening it if needed. Every
    /// successful `join` must be paired with a `leave`.
    pub async fn join(&self, pool: &PgPool, page_id: Uuid) -> Result<Arc<Room>, AppError> {
        // Counted under the shard lock, so a concurrent last `leave`
        // cannot drop the room between lookup and increment.
        let slot = {
            let entry = self.rooms.entry(page_id).or_insert_with(|| {
                Arc::new(Slot {
                    peers: AtomicUsize::new(0),
                    room: tokio::sync::OnceCell::new(),
                })
            });
            entry.peers.fetch_add(1, Ordering::SeqCst);
            entry.clone()
        };
        let opened = slot
            .room
            .get_or_try_init(|| Room::open(pool.clone(), page_id, self.config.clone()))
            .await
            .cloned();
        match opened {
            // A closed room (page deleted for good, or a document that
            // became unusable) takes nobody new: it is dropped once its
            // last peer is out.
            Ok(room) if room.is_closed() => {
                self.leave(page_id).await;
                Err(AppError::NotFound("Block not found".into()))
            }
            Err(e) => {
                self.leave(page_id).await;
                Err(e)
            }
            ok => ok,
        }
    }

    /// Detach a peer. The last one out saves, and the room is dropped
    /// once nothing is left to save.
    pub async fn leave(&self, page_id: Uuid) {
        let Some(slot) = self.rooms.get(&page_id).map(|s| s.clone()) else {
            return;
        };
        if slot.peers.fetch_sub(1, Ordering::SeqCst) != 1 {
            return;
        }
        let Some(room) = slot.room.get() else {
            self.rooms.remove_if(&page_id, |_, s| {
                Arc::ptr_eq(s, &slot) && s.peers.load(Ordering::SeqCst) == 0
            });
            return;
        };
        let _saving = room.save_lock.lock().await;
        if let Err(e) = room.save_locked().await {
            // Kept in memory (the room stays) and retried.
            tracing::warn!(%page_id, "live document not saved on close: {e:?}");
            room.clone().schedule_save();
        }
        // Removed under the save lock and only when nothing is pending:
        // a room opened right after must find everything in the database.
        let drained = room.pending_is_empty() || room.is_closed();
        self.rooms.remove_if(&page_id, |_, s| {
            Arc::ptr_eq(s, &slot) && s.peers.load(Ordering::SeqCst) == 0 && drained
        });
    }

    /// Save now whatever an open room has not saved yet (no-op when
    /// the page is not open). For readers that copy a body.
    pub async fn save_if_open(&self, page_id: Uuid) -> Result<(), AppError> {
        let room = self.rooms.get(&page_id).and_then(|s| s.room.get().cloned());
        match room {
            Some(room) => room.save().await,
            None => Ok(()),
        }
    }

    /// access/enforce-encryption-tiers — save every open room now, for a
    /// reader that must see every page as typed (erasing a file: a copy
    /// pasted a moment ago, not saved yet, must count).
    pub async fn save_all_open(&self) -> Result<(), AppError> {
        let rooms: Vec<Arc<Room>> = self
            .rooms
            .iter()
            .filter_map(|slot| slot.value().room.get().cloned())
            .collect();
        for room in rooms {
            room.save().await?;
        }
        Ok(())
    }

    /// A body written by anything else than a live editor (REST PATCH,
    /// import). `base` is the body the writer started from, when it says
    /// so. See the module doc for what it does on a live page.
    pub async fn write_body(
        &self,
        pool: &PgPool,
        page_id: Uuid,
        base: Option<&[Json]>,
        nodes: &[Json],
        author: Uuid,
    ) -> Result<BlockRow, AppError> {
        let mut tx = pool.begin().await?;
        let before = blocks::lock_block_in_tx(&mut tx, page_id, BlockType::Page).await?;
        if !live_docs::has_any_in_tx(&mut tx, page_id).await? {
            // Never edited live: the stored body is the reference; the
            // first opening converts it (under this same row lock).
            let updated = blocks::merge_block_properties_in_tx(
                &mut tx,
                page_id,
                serde_json::json!({ "content": nodes }),
            )
            .await?;
            history_service::record_in_tx(&mut tx, &before, &updated.properties, author).await?;
            tx.commit().await?;
            return Ok(updated);
        }
        tx.rollback().await?;
        let room = self.join(pool, page_id).await?;
        room.patch_body(author, base, nodes);
        let saved = room.save().await;
        self.leave(page_id).await;
        saved?;
        blocks::get_block(pool, page_id).await
    }

    /// access/enforce-encryption-tiers — change a page's body, alive or
    /// trashed, and keep nothing of what the change removed in its stored
    /// document. `rewrite` gets the body as the document holds it and
    /// returns the new one (`None`: nothing to change). The change goes
    /// through the room like any server write (merged against that body,
    /// so typing in between is kept, and broadcast to open editors); then
    /// the stored updates are replaced by the document's own state, from
    /// which yrs has dropped deleted content: the appended rows would
    /// otherwise keep the old text for good. False for a page never
    /// edited live (its stored body is all there is; the caller writes it).
    pub async fn rewrite_and_compact(
        &self,
        pool: &PgPool,
        page_id: Uuid,
        author: Uuid,
        rewrite: impl Fn(&[Json]) -> Option<Vec<Json>>,
    ) -> Result<bool, AppError> {
        let mut tx = pool.begin().await?;
        let live = live_docs::has_any_in_tx(&mut tx, page_id).await?;
        tx.rollback().await?;
        if !live {
            return Ok(false);
        }
        let room = self.join(pool, page_id).await?;
        let body = room.body();
        if let Some(nodes) = rewrite(&body) {
            room.patch_body(author, Some(&body), &nodes);
        }
        let compacted = room.compact().await;
        self.leave(page_id).await;
        compacted.map(|()| true)
    }

    /// Merge a Yjs update into the page's document and save it before
    /// returning: what a client typed offline, or everything it holds
    /// when it needs its edits stored now. Idempotent: an update the
    /// server already has changes nothing. A trashed page takes it too:
    /// what an editor typed before it noticed the trash is there again
    /// when the page is restored.
    pub async fn push_update(
        &self,
        pool: &PgPool,
        page_id: Uuid,
        update: &[u8],
        author: Uuid,
    ) -> Result<(), AppError> {
        let unreadable = || AppError::ValidationError("Not a document update".into());
        if decode(update).is_none() {
            return Err(unreadable());
        }
        let room = self.join(pool, page_id).await?;
        if !room.apply(SERVER_ORIGIN, Some(author), update) {
            self.leave(page_id).await;
            return Err(unreadable());
        }
        let saved = room.save().await;
        self.leave(page_id).await;
        saved
    }

    /// Run one live-editing connection until it ends. Speaks y-sync:
    /// the server opens with its state vector, so a reconnecting client
    /// answers with everything it typed offline.
    pub async fn serve<Si, St, E>(
        &self,
        pool: &PgPool,
        page_id: Uuid,
        peer: Peer,
        mut sink: Si,
        mut stream: St,
    ) -> Result<(), AppError>
    where
        Si: Sink<Vec<u8>> + Unpin,
        St: Stream<Item = Result<Vec<u8>, E>> + Unpin,
    {
        if !peer.may_write(page_id).await {
            return Err(AppError::NotFound("Block not found".into()));
        }
        // A trashed page is not edited live (a room a push opened on it
        // must not let an editor in).
        blocks::get_block(pool, page_id).await?;
        let room = self.join(pool, page_id).await?;
        run_peer(&room, &peer, &mut sink, &mut stream, &self.config).await;
        self.leave(page_id).await;
        Ok(())
    }
}

/// Origin of a change applied by the server itself (not a connection).
const SERVER_ORIGIN: u64 = 0;

fn next_peer_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// A message for the room's connections; `from` is skipped on send.
#[derive(Clone)]
struct Outgoing {
    from: u64,
    msg: Arc<Vec<u8>>,
}

#[derive(Default)]
struct Pending {
    updates: Vec<Vec<u8>>,
    authors: Vec<Uuid>,
}

/// Who is applying a change right now (read by the update observer,
/// which runs inside the apply).
#[derive(Default, Clone, Copy)]
struct Origin {
    peer: u64,
    author: Option<Uuid>,
    /// The change was already applied to the shadow (it was tried
    /// there first).
    shadowed: bool,
}

/// Decode an update, treating a panic in the decoder as garbage.
fn decode(bytes: &[u8]) -> Option<Update> {
    catch_unwind(|| Update::decode_v1(bytes).ok())
        .ok()
        .flatten()
}

/// Apply `update` to `doc`; false when yrs panicked. The transaction is
/// only committed if the apply went through: committing (in its `Drop`)
/// while unwinding would half-apply the update, or abort the process on
/// a second panic. After a false, `doc` must be thrown away.
fn try_apply(doc: &Doc, update: Update) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        let mut txn = ManuallyDrop::new(doc.transact_mut());
        txn.apply_update(update);
        drop(ManuallyDrop::into_inner(txn));
    }))
    .is_ok()
}

/// A document holding exactly what `doc` holds (the shadow).
fn copy_of(doc: &Doc) -> Result<Doc, AppError> {
    let state = doc
        .transact()
        .encode_state_as_update_v1(&StateVector::default());
    let copy = convert::new_doc(None);
    let update = decode(&state)
        .ok_or_else(|| AppError::internal("live document copy", "unreadable state"))?;
    if !try_apply(&copy, update) {
        return Err(AppError::internal("live document copy", "state refused"));
    }
    Ok(copy)
}

/// One page being edited live.
pub struct Room {
    page_id: Uuid,
    pool: PgPool,
    config: LiveConfig,
    state: Mutex<Awareness>,
    /// Same content as the document; untrusted updates are tried here
    /// first. Only locked while `state` is held.
    shadow: Mutex<Doc>,
    root: TextRef,
    origin: Mutex<Origin>,
    pending: Mutex<Pending>,
    /// What the stored rows hold: each save stores the document's
    /// changes since, read from the document itself (so text typed and
    /// deleted within one save window is not stored, the document
    /// having dropped it), not the raw updates received.
    saved: Mutex<StateVector>,
    save_scheduled: AtomicBool,
    save_lock: tokio::sync::Mutex<()>,
    out: broadcast::Sender<Outgoing>,
    closed: tokio::sync::watch::Sender<bool>,
    _doc_sub: yrs::Subscription,
}

// The awareness (and the document it owns) is only touched under
// `state`; the root handle is only used under it too.
unsafe impl Send for Room {}
unsafe impl Sync for Room {}

impl Room {
    async fn open(pool: PgPool, page_id: Uuid, config: LiveConfig) -> Result<Arc<Room>, AppError> {
        let mut tx = pool.begin().await?;
        let row = live_docs::lock_row_in_tx(&mut tx, page_id)
            .await?
            // A trashed page opens too, for the pushes of editors it cut
            // off (their offline copy must be kept until it is restored);
            // editors themselves are refused by `serve`.
            .filter(|r| r.block_type == BlockType::Page)
            .ok_or_else(|| AppError::NotFound("Block not found".into()))?;
        let mut stored = live_docs::list_in_tx(&mut tx, page_id).await?;
        if stored.is_empty() {
            let seed = convert::seed_update(page_id, row.properties.get("content"));
            live_docs::append_in_tx(&mut tx, page_id, &seed).await?;
            stored.push(seed);
        }
        tx.commit().await?;

        let doc = convert::new_doc(None);
        let root = convert::root(&doc);
        for bytes in &stored {
            let update = decode(bytes)
                .ok_or_else(|| AppError::internal("stored live document update", "unreadable"))?;
            if !try_apply(&doc, update) {
                return Err(AppError::internal(
                    "stored live document update",
                    "refused by yrs",
                ));
            }
        }
        let shadow = copy_of(&doc)?;
        let saved = doc.transact().state_vector();
        let (out, _) = broadcast::channel(512);
        let (closed, _) = tokio::sync::watch::channel(false);
        Ok(Arc::new_cyclic(|weak: &Weak<Room>| {
            let weak = weak.clone();
            let sub = doc
                .observe_update_v1(move |_txn, event| {
                    if let Some(room) = weak.upgrade() {
                        room.on_update(event.update.clone());
                    }
                })
                .expect("fresh document is not borrowed");
            Room {
                page_id,
                pool,
                config,
                state: Mutex::new(Awareness::new(doc)),
                shadow: Mutex::new(shadow),
                root,
                origin: Mutex::new(Origin::default()),
                pending: Mutex::new(Pending::default()),
                saved: Mutex::new(saved),
                save_scheduled: AtomicBool::new(false),
                save_lock: tokio::sync::Mutex::new(()),
                out,
                closed,
                _doc_sub: sub,
            }
        }))
    }

    /// Runs inside every change of the document.
    fn on_update(self: Arc<Self>, update: Vec<u8>) {
        let origin = *self.origin.lock().unwrap_or_else(PoisonError::into_inner);
        if !origin.shadowed {
            // A change the server made itself (a body patch): the shadow
            // follows. Our own update never fails; if it did, the shadow
            // is rebuilt at the next untrusted update.
            let shadow = self.shadow.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(u) = decode(&update)
                && !try_apply(&shadow, u)
            {
                tracing::warn!(page_id = %self.page_id, "live document shadow fell out of step");
            }
        }
        let msg = Message::Sync(SyncMessage::Update(update.clone())).encode_v1();
        let _ = self.out.send(Outgoing {
            from: origin.peer,
            msg: Arc::new(msg),
        });
        {
            let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
            pending.updates.push(update);
            if let Some(author) = origin.author
                && !pending.authors.contains(&author)
            {
                pending.authors.push(author);
            }
        }
        self.schedule_save();
    }

    fn schedule_save(self: Arc<Self>) {
        if self.save_scheduled.swap(true, Ordering::SeqCst) {
            return;
        }
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            self.save_scheduled.store(false, Ordering::SeqCst);
            return;
        };
        let weak = Arc::downgrade(&self);
        let delay = self.config.save_delay;
        handle.spawn(async move {
            tokio::time::sleep(delay).await;
            let Some(room) = weak.upgrade() else { return };
            room.save_scheduled.store(false, Ordering::SeqCst);
            if let Err(e) = room.save().await {
                tracing::warn!(page_id = %room.page_id, "live document save failed, retrying: {e:?}");
                room.clone().schedule_save();
            }
        });
    }

    /// Apply a change made by `peer` (credited to `author`). False when
    /// the bytes are not an update, or one yrs cannot take: then nothing
    /// changed.
    fn apply(&self, peer: u64, author: Option<Uuid>, update: &[u8]) -> bool {
        let (Some(trial), Some(update)) = (decode(update), decode(update)) else {
            return false;
        };
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        {
            let mut shadow = self.shadow.lock().unwrap_or_else(PoisonError::into_inner);
            if !try_apply(&shadow, trial) {
                tracing::warn!(page_id = %self.page_id, peer, "live document update refused (malformed)");
                // The shadow may be half-changed, or still borrowed by
                // the transaction left behind: start it again.
                match copy_of(state.doc()) {
                    Ok(copy) => *shadow = copy,
                    Err(e) => {
                        tracing::error!(page_id = %self.page_id, "shadow rebuild failed: {e:?}")
                    }
                }
                return false;
            }
        }
        *self.origin.lock().unwrap_or_else(PoisonError::into_inner) = Origin {
            peer,
            author,
            shadowed: true,
        };
        let applied = try_apply(state.doc(), update);
        *self.origin.lock().unwrap_or_else(PoisonError::into_inner) = Origin::default();
        if !applied {
            // Cannot happen (the shadow holds the same state), and would
            // leave the document unusable: disconnect everyone; the
            // next opening reloads what is stored.
            tracing::error!(page_id = %self.page_id, "live document refused an update its shadow took");
            self.close();
        }
        applied
    }

    /// Make the document hold `nodes`, or bring in the changes from
    /// `base` to `nodes` (see the module doc).
    fn patch_body(&self, author: Uuid, base: Option<&[Json]>, nodes: &[Json]) {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        *self.origin.lock().unwrap_or_else(PoisonError::into_inner) = Origin {
            peer: SERVER_ORIGIN,
            author: Some(author),
            shadowed: false,
        };
        {
            let mut txn = state.doc().transact_mut();
            match base {
                Some(base) => convert::merge_body(&mut txn, &self.root, base, nodes),
                None => convert::patch_body(&mut txn, &self.root, nodes),
            }
        }
        *self.origin.lock().unwrap_or_else(PoisonError::into_inner) = Origin::default();
    }

    /// The body as the document holds it now.
    #[allow(dead_code)] // integration tests
    pub fn body(&self) -> Vec<Json> {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let txn = state.doc().transact();
        convert::read_body(&txn, &self.root)
    }

    fn pending_is_empty(&self) -> bool {
        self.pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .updates
            .is_empty()
    }

    fn is_closed(&self) -> bool {
        *self.closed.borrow()
    }

    /// Store what is pending: the updates, the body derived from them
    /// and the page history, in one transaction.
    pub async fn save(&self) -> Result<(), AppError> {
        let _saving = self.save_lock.lock().await;
        self.save_locked().await
    }

    async fn save_locked(&self) -> Result<(), AppError> {
        // Taken together under the document lock: the derived body is
        // exactly the state of the changes being stored.
        let (updates, authors, body, changes, full, now) = {
            let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
            // Closed: the page is gone, or the document is unusable
            // (its peers resend their edits to the next room).
            if pending.updates.is_empty() || self.is_closed() {
                return Ok(());
            }
            let txn = state.doc().transact();
            let body = convert::read_body(&txn, &self.root);
            let saved = self
                .saved
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            let changes = txn.encode_state_as_update_v1(&saved);
            let full = txn.encode_state_as_update_v1(&StateVector::default());
            let now = txn.state_vector();
            let taken = std::mem::take(&mut *pending);
            (taken.updates, taken.authors, body, changes, full, now)
        };
        match self.persist(&authors, body, &changes, &full).await {
            Ok(()) => {
                *self.saved.lock().unwrap_or_else(PoisonError::into_inner) = now;
                Ok(())
            }
            Err(e) => {
                // Put them back in front of anything newer; the next
                // save stores everything since the last stored state.
                let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
                let newer = std::mem::replace(&mut pending.updates, updates);
                pending.updates.extend(newer);
                for a in authors {
                    if !pending.authors.contains(&a) {
                        pending.authors.push(a);
                    }
                }
                Err(e)
            }
        }
    }

    async fn persist(
        &self,
        authors: &[Uuid],
        body: Vec<Json>,
        changes: &[u8],
        full: &[u8],
    ) -> Result<(), AppError> {
        let mut tx = self.pool.begin().await?;
        let Some(before) = live_docs::lock_row_in_tx(&mut tx, self.page_id).await? else {
            // Deleted for good: nothing left to save into.
            self.close();
            return Ok(());
        };
        live_docs::append_in_tx(&mut tx, self.page_id, changes).await?;
        if live_docs::count_in_tx(&mut tx, self.page_id).await? > self.config.compact_after {
            live_docs::replace_all_in_tx(&mut tx, self.page_id, full).await?;
        }
        let body = Json::Array(body);
        if before.properties.get("content") != Some(&body) {
            let after = live_docs::set_content_in_tx(&mut tx, self.page_id, &body).await?;
            history_service::record_by_in_tx(&mut tx, &before, &after.properties, authors).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Store what is pending, then replace the page's stored updates by
    /// the document's state alone (what `persist` does past
    /// `compact_after`, on demand). The state of a garbage-collected
    /// document holds no deleted content.
    async fn compact(&self) -> Result<(), AppError> {
        let _saving = self.save_lock.lock().await;
        self.save_locked().await?;
        if self.is_closed() {
            return Ok(());
        }
        let (full, now) = {
            let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            let txn = state.doc().transact();
            (
                txn.encode_state_as_update_v1(&StateVector::default()),
                txn.state_vector(),
            )
        };
        let mut tx = self.pool.begin().await?;
        if live_docs::lock_row_in_tx(&mut tx, self.page_id)
            .await?
            .is_none()
        {
            return Ok(());
        }
        live_docs::replace_all_in_tx(&mut tx, self.page_id, &full).await?;
        tx.commit().await?;
        // Anything that came in meanwhile is in `full`; its pending entry
        // still derives the body at the next save.
        *self.saved.lock().unwrap_or_else(PoisonError::into_inner) = now;
        Ok(())
    }

    /// Disconnect everyone (the page is gone).
    fn close(&self) {
        let _ = self.closed.send(true);
    }
}

async fn send<Si: Sink<Vec<u8>> + Unpin>(sink: &mut Si, msg: Vec<u8>) -> bool {
    sink.send(msg).await.is_ok()
}

/// One connection, until it closes, is revoked or the page is deleted.
async fn run_peer<Si, St, E>(
    room: &Arc<Room>,
    peer: &Peer,
    sink: &mut Si,
    stream: &mut St,
    config: &LiveConfig,
) where
    Si: Sink<Vec<u8>> + Unpin,
    St: Stream<Item = Result<Vec<u8>, E>> + Unpin,
{
    let id = next_peer_id();
    let author = peer.caller.subject_id;
    let mut out = room.out.subscribe();
    let mut closed = room.closed.subscribe();
    let mut my_clients: HashSet<u64> = HashSet::new();

    let opening = {
        let state = room.state.lock().unwrap_or_else(PoisonError::into_inner);
        let sv = state.doc().transact().state_vector();
        let mut msgs = vec![Message::Sync(SyncMessage::SyncStep1(sv)).encode_v1()];
        if let Ok(update) = state.update()
            && !update.clients.is_empty()
        {
            msgs.push(Message::Awareness(update).encode_v1());
        }
        msgs
    };
    for msg in opening {
        if !send(sink, msg).await {
            return;
        }
    }

    let mut recheck = tokio::time::interval(config.recheck_every);
    recheck.tick().await;
    loop {
        tokio::select! {
            incoming = stream.next() => {
                let Some(Ok(bytes)) = incoming else { break };
                let Ok(msg) = Message::decode_v1(&bytes) else { break };
                let reply = match msg {
                    Message::Sync(SyncMessage::SyncStep1(sv)) => {
                        let state = room.state.lock().unwrap_or_else(PoisonError::into_inner);
                        let update = state.doc().transact().encode_state_as_update_v1(&sv);
                        Some(Message::Sync(SyncMessage::SyncStep2(update)).encode_v1())
                    }
                    Message::Sync(SyncMessage::SyncStep2(bytes) | SyncMessage::Update(bytes)) => {
                        // Checked before every change: a peer whose
                        // write access was revoked is cut off.
                        if !peer.may_write(room.page_id).await {
                            break;
                        }
                        if !room.apply(id, Some(author), &bytes) {
                            break;
                        }
                        None
                    }
                    Message::Awareness(update) => {
                        my_clients.extend(update.clients.keys().copied());
                        apply_awareness(room, update);
                        None
                    }
                    Message::AwarenessQuery => {
                        let state = room.state.lock().unwrap_or_else(PoisonError::into_inner);
                        state.update().ok().map(|u| Message::Awareness(u).encode_v1())
                    }
                    Message::Auth(_) | Message::Custom(..) => None,
                };
                if let Some(reply) = reply
                    && !send(sink, reply).await
                {
                    break;
                }
            }
            msg = out.recv() => match msg {
                Ok(Outgoing { from, msg }) => {
                    if from != id && !send(sink, (*msg).clone()).await {
                        break;
                    }
                }
                // Too far behind to catch up message by message: drop
                // the connection, the client resyncs on reconnect.
                Err(_) => break,
            },
            _ = recheck.tick() => {
                if !peer.still_allowed(&room.pool, room.page_id).await {
                    break;
                }
            }
            _ = closed.changed() => break,
        }
    }
    let _ = sink.close().await;
    remove_awareness(room, id, &my_clients);
}

fn apply_awareness(room: &Room, update: AwarenessUpdate) {
    let clients: Vec<u64> = update.clients.keys().copied().collect();
    let mut state = room.state.lock().unwrap_or_else(PoisonError::into_inner);
    if state.apply_update(update).is_err() {
        return;
    }
    // Echoed to the sender too: y-websocket reconnects after 30 s
    // without a message, and a lone editor's awareness renewal (every
    // 15 s) coming back is what keeps its socket alive.
    if let Ok(update) = state.update_with_clients(clients) {
        let _ = room.out.send(Outgoing {
            from: SERVER_ORIGIN,
            msg: Arc::new(Message::Awareness(update).encode_v1()),
        });
    }
}

/// A closed connection's cursors disappear for the others.
fn remove_awareness(room: &Room, from: u64, clients: &HashSet<u64>) {
    if clients.is_empty() {
        return;
    }
    let mut state = room.state.lock().unwrap_or_else(PoisonError::into_inner);
    for client in clients {
        state.remove_state(*client);
    }
    if let Ok(update) = state.update_with_clients(clients.iter().copied()) {
        let _ = room.out.send(Outgoing {
            from,
            msg: Arc::new(Message::Awareness(update).encode_v1()),
        });
    }
}

/// Compile-time check: the connection and write paths can run on the
/// multi-threaded runtime (axum requires `Send` futures).
#[allow(dead_code)]
fn _assert_send(pool: PgPool, peer: Peer) {
    fn is_send<T: Send>(_: T) {}
    is_send(LiveDocs::global().push_update(&pool, Uuid::nil(), &[], Uuid::nil()));
    is_send(LiveDocs::global().write_body(&pool, Uuid::nil(), None, &[], Uuid::nil()));
    let stream = futures_util::stream::empty::<Result<Vec<u8>, std::io::Error>>();
    is_send(LiveDocs::global().serve(
        &pool,
        Uuid::nil(),
        peer,
        futures_util::sink::drain(),
        stream,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_saves_within_a_few_seconds() {
        let c = LiveConfig::default();
        assert!(c.save_delay <= Duration::from_secs(2));
        assert!(c.compact_after > 1);
    }

    #[test]
    fn peer_ids_are_never_the_server_origin() {
        assert_ne!(next_peer_id(), SERVER_ORIGIN);
    }
}
