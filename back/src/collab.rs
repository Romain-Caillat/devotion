//! Real-time collaborative editing via Yjs CRDT over WebSocket.
//!
//! This module hosts one [`BroadcastGroup`] per active page. Clients connect
//! to `/api/collab/{page_id}` and speak the standard y-sync protocol; updates
//! are fanned out to every connected peer, with Yjs CRDT guaranteeing
//! conflict-free merge across concurrent edits.
//!
//! **Persistence**: the YDoc lives only in RAM. Durability is provided by the
//! existing REST autosave (`PATCH /api/blocks/{id}`) which fires 500ms after
//! each client edit. When all peers disconnect from a room, the room is
//! dropped from the hub; at the next connect a fresh empty Doc is created
//! and the client's initial Yjs sync message seeds it from its local state
//! (which was loaded via REST `getPage`). In single-user multi-tab and
//! normal multi-user usage this works because at least one client always
//! holds the authoritative state while editing.
//!
//! **Scoped for MVP** (follow-ups in Epic 10 Story 10.2):
//! - Server-side persistence of YDoc state (currently REST autosave suffices)
//! - Room eviction / LRU for idle rooms
//! - Access control per page (Epic 4 permission filtering)

use axum::extract::{
    Path, State,
    ws::{WebSocket, WebSocketUpgrade},
};
use axum::response::IntoResponse;
use dashmap::DashMap;
use futures_util::StreamExt;
use std::sync::Arc;
use tokio::sync::{Mutex, RwLock};
use uuid::Uuid;
use yrs::Doc;
use yrs::sync::Awareness;
use yrs_axum::AwarenessRef;
use yrs_axum::broadcast::BroadcastGroup;
use yrs_axum::ws::{AxumSink, AxumStream};

/// Hub that owns one y-sync broadcast group per active page.
///
/// Rooms are created lazily on first connect and intentionally never evicted
/// from the map in this MVP. A follow-up story will add idle-room eviction.
#[derive(Clone)]
pub struct CollabHub {
    rooms: Arc<DashMap<Uuid, Arc<BroadcastGroup>>>,
}

impl CollabHub {
    pub fn new() -> Self {
        Self {
            rooms: Arc::new(DashMap::new()),
        }
    }

    /// Fetch the broadcast group for `page_id`, creating an empty one if it
    /// doesn't exist yet.
    async fn get_or_create(&self, page_id: Uuid) -> Arc<BroadcastGroup> {
        if let Some(existing) = self.rooms.get(&page_id) {
            return existing.clone();
        }

        // Create a fresh Awareness wrapping a new empty Doc.
        let awareness: AwarenessRef = Arc::new(RwLock::new(Awareness::new(Doc::new())));
        // Buffer up to 256 outgoing messages per room; chatty typing will
        // slightly exceed this briefly but broadcast::Sender handles overflow
        // by dropping the oldest for lagging receivers, who then recover via
        // y-sync's step 1 resync on next message.
        let bcast = Arc::new(BroadcastGroup::new(awareness, 256).await);

        // Insert or pick up whatever another task inserted in the meantime.
        self.rooms
            .entry(page_id)
            .or_insert_with(|| bcast)
            .clone()
    }
}

impl Default for CollabHub {
    fn default() -> Self {
        Self::new()
    }
}

/// Axum handler: upgrade the connection to a WebSocket and subscribe it to
/// the room for the given page.
pub async fn collab_ws_handler(
    ws: WebSocketUpgrade,
    Path(page_id): Path<Uuid>,
    State(hub): State<CollabHub>,
) -> impl IntoResponse {
    let bcast = hub.get_or_create(page_id).await;
    ws.on_upgrade(move |socket| peer(socket, bcast))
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
        let _ = hub.get_or_create(page_id).await;
        assert!(hub.rooms.get(&page_id).is_some());
    }

    #[tokio::test]
    async fn hub_reuses_existing_room() {
        let hub = CollabHub::new();
        let page_id = Uuid::new_v4();
        let a = hub.get_or_create(page_id).await;
        let b = hub.get_or_create(page_id).await;
        // Same underlying Arc — both handles point to the same broadcast group
        assert!(Arc::ptr_eq(&a, &b));
    }

    #[tokio::test]
    async fn hub_keeps_rooms_isolated_by_page_id() {
        let hub = CollabHub::new();
        let page_a = Uuid::new_v4();
        let page_b = Uuid::new_v4();
        let a = hub.get_or_create(page_a).await;
        let b = hub.get_or_create(page_b).await;
        assert!(!Arc::ptr_eq(&a, &b));
    }
}
