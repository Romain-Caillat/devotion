//! Real-time collaborative editing via Yjs CRDT over WebSocket.
//!
//! Clients connect to `/api/collab/{page_id}` and speak the standard
//! y-sync protocol. The server holds the reference copy of the page's
//! document, persists it and derives the stored body from it: see
//! `services::live_doc_service` (editor/anchor-live-editing-server-side).
//! This module only adapts the socket.
//!
//! **Access**: joining a room takes write access on the page, checked
//! again before every change and periodically; share-link guests and
//! devices never join.

use axum::extract::{Path, State, ws::WebSocketUpgrade};
use axum::response::IntoResponse;
use futures_util::StreamExt;
use sqlx::PgPool;
use uuid::Uuid;
use yrs_axum::ws::{AxumSink, AxumStream};

use crate::services::live_doc_service::{LiveDocs, Peer};

/// Axum handler: upgrade the connection to a WebSocket and serve it as
/// a peer of the page's live document.
pub async fn collab_ws_handler(
    ws: WebSocketUpgrade,
    Path(page_id): Path<Uuid>,
    State(pool): State<PgPool>,
    access: crate::api::rest::access::Access,
    session: Option<axum::Extension<crate::services::auth::AccessSession>>,
) -> Result<axum::response::Response, crate::error::AppError> {
    access.user_id()?;
    access.linked_view_gate(&pool, page_id).await?;
    access.write(page_id).await?;
    let peer = Peer {
        caller: access.caller.clone(),
        graph: access.graph.clone(),
        session: session.map(|s| s.0),
    };
    Ok(ws
        .on_upgrade(move |socket| async move {
            let (sink, stream) = socket.split();
            let sink = AxumSink::from(sink);
            let stream = AxumStream::from(stream);
            if let Err(e) = LiveDocs::global()
                .serve(&pool, page_id, peer, sink, stream)
                .await
            {
                tracing::debug!(%page_id, "collab peer refused: {e:?}");
            }
        })
        .into_response())
}
