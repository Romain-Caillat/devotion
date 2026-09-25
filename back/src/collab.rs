//! Real-time collaborative editing via Yjs CRDT over WebSocket.
//!
//! This module hosts one [`BroadcastGroup`] per active page. Clients connect
//! to `/api/collab/{page_id}` and speak the standard y-sync protocol; updates
//! are fanned out to every connected peer, with Yjs CRDT guaranteeing
//! conflict-free merge across concurrent edits.
//!
//! **Persistence**: the YDoc lives only in RAM. Durability is provided by the
//! existing REST autosave (`PATCH /api/blocks/{id}`) which fires 500ms after
//! each client edit. When the last peer disconnects from a room, the room
//! is dropped from the hub; at the next connect a fresh empty Doc is created
//! and the client's initial Yjs sync message seeds it from its local state
//! (which was loaded via REST `getPage`). In single-user multi-tab and
//! normal multi-user usage this works because at least one client always
//! holds the authoritative state while editing.
//!
//! **Access**: joining a room takes write access on the page (see
//! `collab_ws_handler`).
//!
//! **Not yet**: server-side persistence of the YDoc state
//! (`editor/anchor-live-editing-server-side`).

use axum::extract::{
    Path, State,
    ws::{WebSocket, WebSocketUpgrade},
};
use axum::response::IntoResponse;
use dashmap::DashMap;
use futures_util::StreamExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::sync::{Mutex, RwLock};
use uuid::Uuid;
use yrs::Doc;
use yrs::sync::Awareness;
use yrs_axum::AwarenessRef;
use yrs_axum::broadcast::BroadcastGroup;
use yrs_axum::ws::{AxumSink, AxumStream};

/// One live page: its broadcast group and how many peers are attached.
struct Room {
    bcast: Arc<BroadcastGroup>,
    peers: AtomicUsize,
}

/// Hub that owns one y-sync broadcast group per active page.
///
/// Rooms are created on first connect and dropped when their last peer
/// leaves. Keeping an empty room would be worse than useless: an edit
/// saved over REST while nobody is connected (an offline edit replayed
/// later) would be hidden by the room's older state at the next open,
/// then overwritten by the next autosave.
#[derive(Clone)]
pub struct CollabHub {
    rooms: Arc<DashMap<Uuid, Arc<Room>>>,
}

impl CollabHub {
    pub fn new() -> Self {
        Self {
            rooms: Arc::new(DashMap::new()),
        }
    }

    /// Attach a peer to the room for `page_id`, creating the room if
    /// needed. Every `join` must be paired with a `leave`.
    async fn join(&self, page_id: Uuid) -> Arc<BroadcastGroup> {
        if let Some(existing) = self.rooms.get(&page_id) {
            existing.peers.fetch_add(1, Ordering::SeqCst);
            return existing.bcast.clone();
        }

        // Create a fresh Awareness wrapping a new empty Doc.
        let awareness: AwarenessRef = Arc::new(RwLock::new(Awareness::new(Doc::new())));
        // Buffer up to 256 outgoing messages per room; chatty typing will
        // slightly exceed this briefly but broadcast::Sender handles overflow
        // by dropping the oldest for lagging receivers, who then recover via
        // y-sync's step 1 resync on next message.
        let candidate = Arc::new(Room {
            bcast: Arc::new(BroadcastGroup::new(awareness, 256).await),
            peers: AtomicUsize::new(0),
        });

        // Insert or pick up whatever another task inserted in the meantime.
        // The count is bumped under the shard lock so a concurrent `leave`
        // cannot drop the room between lookup and increment.
        let room = self.rooms.entry(page_id).or_insert(candidate);
        room.peers.fetch_add(1, Ordering::SeqCst);
        room.bcast.clone()
    }

    /// Detach a peer; the last one out drops the room.
    fn leave(&self, page_id: Uuid) {
        self.rooms
            .remove_if(&page_id, |_, room| room.peers.fetch_sub(1, Ordering::SeqCst) == 1);
    }
}

impl Default for CollabHub {
    fn default() -> Self {
        Self::new()
    }
}

/// Axum handler: upgrade the connection to a WebSocket and subscribe it to
/// the room for the given page. Joining a room means reading the page
/// live AND writing to it (the owner's client autosaves what peers type),
/// so it takes write access; share-link guests never join.
pub async fn collab_ws_handler(
    ws: WebSocketUpgrade,
    Path(page_id): Path<Uuid>,
    State(hub): State<CollabHub>,
    access: crate::api::rest::access::Access,
) -> Result<axum::response::Response, crate::error::AppError> {
    access.user_id()?;
    access.write(page_id).await?;
    // Join inside the upgrade so a failed handshake never leaves a peer
    // counted.
    Ok(ws
        .on_upgrade(move |socket| async move {
            let bcast = hub.join(page_id).await;
            peer(socket, bcast).await;
            hub.leave(page_id);
        })
        .into_response())
}

/// Runs one peer: splits the socket into sink/stream, subscribes it to the
/// broadcast group, and awaits until the client disconnects.
async fn peer(ws: WebSocket, bcast: Arc<BroadcastGroup>) {
    let (sink, stream) = ws.split();
    let sink = Arc::new(Mutex::new(AxumSink::from(sink)));
    let stream = AxumStream::from(stream);
    let sub = bcast.subscribe(sink, stream);
    match sub.completed().await {
        Ok(_) => tracing::debug!("collab peer disconnected cleanly"),
        Err(e) => tracing::warn!("collab peer disconnected with error: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn hub_creates_room_lazily() {
        let hub = CollabHub::new();
        let page_id = Uuid::new_v4();
        assert!(hub.rooms.get(&page_id).is_none());
        let _ = hub.join(page_id).await;
        assert!(hub.rooms.get(&page_id).is_some());
    }

    #[tokio::test]
    async fn hub_reuses_existing_room() {
        let hub = CollabHub::new();
        let page_id = Uuid::new_v4();
        let a = hub.join(page_id).await;
        let b = hub.join(page_id).await;
        // Same underlying Arc — both handles point to the same broadcast group
        assert!(Arc::ptr_eq(&a, &b));
    }

    #[tokio::test]
    async fn hub_keeps_rooms_isolated_by_page_id() {
        let hub = CollabHub::new();
        let page_a = Uuid::new_v4();
        let page_b = Uuid::new_v4();
        let a = hub.join(page_a).await;
        let b = hub.join(page_b).await;
        assert!(!Arc::ptr_eq(&a, &b));
    }

    #[tokio::test]
    async fn room_lives_until_its_last_peer_leaves() {
        let hub = CollabHub::new();
        let page_id = Uuid::new_v4();
        let first = hub.join(page_id).await;
        let _ = hub.join(page_id).await;
        hub.leave(page_id);
        assert!(hub.rooms.get(&page_id).is_some(), "one peer is still editing");
        hub.leave(page_id);
        assert!(hub.rooms.get(&page_id).is_none(), "an empty room is dropped");
        let fresh = hub.join(page_id).await;
        assert!(!Arc::ptr_eq(&first, &fresh), "the next visitor starts from the saved page");
    }
}
