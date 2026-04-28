use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use sqlx::postgres::PgListener;
use std::time::Duration;
use tokio::sync::broadcast;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockChangeEvent {
    pub id: String,
    pub event_type: String,
    pub block_type: String,
    /// Story 2.9 — the changed block's `parent_id`. `None` for top-level
    /// pages (parent_id NULL). `Option` so a pre-migration NOTIFY
    /// payload (before `006_block_notify_parent_id.sql` lands on the
    /// live PG) still deserializes — backwards-compat under hot
    /// migration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    /// Story 2.9 — the enclosing collection's ID. Resolved by the
    /// trigger function: own id when `block_type=collection`; parent_id
    /// when the parent is itself an alive collection; `None` otherwise.
    /// Lets clients filter `blockChanged` events at the source instead
    /// of refetching every open view on every cross-database write.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection_id: Option<String>,
}

/// Broadcast channel capacity. Sized to comfortably absorb bursts of chatty
/// content edits (e.g. a user holding down a key with autosave firing every
/// 500 ms) without lagging receivers. 1024 messages ≈ several minutes of
/// sustained activity; slow consumers still drop messages but recover via
/// y-sync resync on the next message.
const BROADCAST_CAPACITY: usize = 1024;

/// Initial backoff delay before retrying a failed PgListener connection.
const RECONNECT_BACKOFF_MIN: Duration = Duration::from_millis(500);

/// Maximum backoff between reconnect attempts. Capped so operators see
/// failures promptly after a transient DB outage clears.
const RECONNECT_BACKOFF_MAX: Duration = Duration::from_secs(30);

/// Spawns a background task that LISTENs on the `block_changes` PostgreSQL
/// channel and broadcasts received events through the returned sender.
///
/// On connection failure the listener retries with exponential backoff
/// (500ms → 1s → 2s → … → 30s cap) to avoid log spam during sustained DB
/// outages. The backoff resets to its minimum as soon as a connection is
/// successfully established.
pub fn spawn_block_change_listener(pool: PgPool) -> broadcast::Sender<BlockChangeEvent> {
    let (tx, _rx) = broadcast::channel::<BlockChangeEvent>(BROADCAST_CAPACITY);
    let tx_clone = tx.clone();

    tokio::spawn(async move {
        let mut backoff = RECONNECT_BACKOFF_MIN;
        loop {
            match PgListener::connect_with(&pool).await {
                Ok(mut listener) => {
                    if let Err(e) = listener.listen("block_changes").await {
                        tracing::error!(
                            "Failed to LISTEN on block_changes: {e} (retry in {:?})",
                            backoff
                        );
                        tokio::time::sleep(backoff).await;
                        backoff = next_backoff(backoff);
                        continue;
                    }
                    tracing::info!("Listening on block_changes");
                    // Reset backoff — we're connected.
                    backoff = RECONNECT_BACKOFF_MIN;
                    loop {
                        match listener.recv().await {
                            Ok(notification) => {
                                match serde_json::from_str::<BlockChangeEvent>(
                                    notification.payload(),
                                ) {
                                    Ok(event) => {
                                        let _ = tx_clone.send(event);
                                    }
                                    Err(e) => {
                                        tracing::warn!(
                                            "Failed to parse NOTIFY payload: {e} payload={}",
                                            notification.payload()
                                        );
                                    }
                                }
                            }
                            Err(e) => {
                                tracing::error!("PgListener recv error: {e}");
                                break;
                            }
                        }
                    }
                }
                Err(e) => {
                    tracing::error!("Failed to connect PgListener: {e} (retry in {:?})", backoff);
                }
            }
            tokio::time::sleep(backoff).await;
            backoff = next_backoff(backoff);
        }
    });

    tx
}

/// Double the current backoff, capped at RECONNECT_BACKOFF_MAX.
fn next_backoff(current: Duration) -> Duration {
    let doubled = current.saturating_mul(2);
    if doubled > RECONNECT_BACKOFF_MAX {
        RECONNECT_BACKOFF_MAX
    } else {
        doubled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_until_cap() {
        let mut d = RECONNECT_BACKOFF_MIN;
        let mut seen = vec![d];
        for _ in 0..20 {
            d = next_backoff(d);
            seen.push(d);
        }
        assert_eq!(seen[0], Duration::from_millis(500));
        assert_eq!(seen[1], Duration::from_secs(1));
        assert_eq!(seen[2], Duration::from_secs(2));
        assert_eq!(seen[3], Duration::from_secs(4));
        // Eventually plateaus at the cap
        assert_eq!(*seen.last().unwrap(), RECONNECT_BACKOFF_MAX);
    }

    #[test]
    fn backoff_saturates_at_cap() {
        let capped = next_backoff(RECONNECT_BACKOFF_MAX);
        assert_eq!(capped, RECONNECT_BACKOFF_MAX);
    }

    /// Story 2.9 — pre-migration NOTIFY payloads (before
    /// `006_block_notify_parent_id.sql` lands on the live PG) carry
    /// only the original three fields. They MUST still deserialize so
    /// the listener doesn't panic during the brief window where the
    /// trigger function is being replaced. New fields default to None
    /// via `serde(default)`.
    #[test]
    fn block_change_event_deserializes_with_optional_parent_id_and_collection_id() {
        // Old (pre-2.9) shape — no parentId / collectionId.
        let pre_29_payload = r#"{
            "id": "11111111-1111-1111-1111-111111111111",
            "eventType": "INSERT",
            "blockType": "page"
        }"#;
        let parsed: BlockChangeEvent = serde_json::from_str(pre_29_payload).unwrap();
        assert_eq!(parsed.id, "11111111-1111-1111-1111-111111111111");
        assert_eq!(parsed.event_type, "INSERT");
        assert_eq!(parsed.block_type, "page");
        assert!(parsed.parent_id.is_none());
        assert!(parsed.collection_id.is_none());

        // New (post-2.9) shape — includes both extras.
        let post_29_payload = r#"{
            "id": "22222222-2222-2222-2222-222222222222",
            "eventType": "UPDATE",
            "blockType": "page",
            "parentId": "33333333-3333-3333-3333-333333333333",
            "collectionId": "44444444-4444-4444-4444-444444444444"
        }"#;
        let parsed: BlockChangeEvent = serde_json::from_str(post_29_payload).unwrap();
        assert_eq!(
            parsed.parent_id.as_deref(),
            Some("33333333-3333-3333-3333-333333333333")
        );
        assert_eq!(
            parsed.collection_id.as_deref(),
            Some("44444444-4444-4444-4444-444444444444")
        );

        // Null collectionId (e.g. a top-level page write) must parse as None.
        let no_collection_payload = r#"{
            "id": "55555555-5555-5555-5555-555555555555",
            "eventType": "INSERT",
            "blockType": "page",
            "parentId": null,
            "collectionId": null
        }"#;
        let parsed: BlockChangeEvent = serde_json::from_str(no_collection_payload).unwrap();
        assert!(parsed.parent_id.is_none());
        assert!(parsed.collection_id.is_none());
    }
}
