use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use sqlx::postgres::PgListener;
use tokio::sync::broadcast;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockChangeEvent {
    pub id: String,
    pub event_type: String,
    pub block_type: String,
}

/// Spawns a background task that LISTENs on the `block_changes` PostgreSQL channel
/// and broadcasts received events through the broadcast::Sender.
pub fn spawn_block_change_listener(pool: PgPool) -> broadcast::Sender<BlockChangeEvent> {
    let (tx, _rx) = broadcast::channel::<BlockChangeEvent>(256);
    let tx_clone = tx.clone();

    tokio::spawn(async move {
        loop {
            match PgListener::connect_with(&pool).await {
                Ok(mut listener) => {
                    if let Err(e) = listener.listen("block_changes").await {
                        tracing::error!("Failed to LISTEN on block_changes: {e}");
                        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                        continue;
                    }
                    tracing::info!("Listening on block_changes");
                    loop {
                        match listener.recv().await {
                            Ok(notification) => {
                                match serde_json::from_str::<BlockChangeEvent>(notification.payload()) {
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
                    tracing::error!("Failed to connect PgListener: {e}");
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
    });

    tx
}
