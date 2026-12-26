# Story 1.12: Real-Time Updates via GraphQL Subscriptions

Status: review

## Story

As a **user**,
I want changes to appear in real-time across devices,
so that everything stays up to date.

## Acceptance Criteria

1. **Given** Devotion open in two tabs **When** I modify a block in tab 1 **Then** PostgreSQL NOTIFY emits → Axum receives → GraphQL subscription pushes to tab 2 → UI updates without manual refetch.
2. **Given** a block is created/updated/deleted **Then** a NOTIFY event with the block ID and event type is emitted from PostgreSQL.
3. **Given** the backend listens to NOTIFY **Then** events are broadcast to all active GraphQL subscriptions.
4. **Given** the frontend **Then** urql subscription connects via WebSocket and updates urql cache on event reception.

## Tasks / Subtasks

- [x] **Task 1: PostgreSQL trigger for NOTIFY** (AC: #2)
  - [x] 1.1 Create migration `003_block_notify.sql` with a PG function and trigger
  - [x] 1.2 Function emits NOTIFY on `block_changes` channel with payload `{"id": "uuid", "type": "INSERT|UPDATE|DELETE", "blockType": "page|text|..."}`
  - [x] 1.3 Trigger fires on INSERT, UPDATE, DELETE on blocks table

- [x] **Task 2: Axum LISTEN background task** (AC: #1, #3)
  - [x] 2.1 Add `tokio::sync::broadcast` channel for fan-out to subscribers
  - [x] 2.2 Spawn a tokio task in main.rs that uses sqlx PgListener to LISTEN on `block_changes`
  - [x] 2.3 Parse NOTIFY payload into `BlockChangeEvent` struct (id, eventType, blockType)
  - [x] 2.4 Send each event to broadcast channel

- [x] **Task 3: GraphQL subscription resolver** (AC: #1, #3)
  - [x] 3.1 Add `Subscription` root type to `back/src/api/graphql/mod.rs`
  - [x] 3.2 Implement `blockChanged` subscription returning a stream of BlockChangeEvent
  - [x] 3.3 Subscriber receives broadcast::Receiver, converts to async stream
  - [x] 3.4 Pass broadcast::Sender as context data alongside PgPool

- [x] **Task 4: WebSocket route for subscriptions** (AC: #1)
  - [x] 4.1 In `main.rs`: add WebSocket handler for GraphQL subscriptions using `async-graphql-axum::GraphQLSubscription`
  - [x] 4.2 Mount on `/api/graphql/ws` (or co-located with /api/graphql via protocol detection)

- [x] **Task 5: Frontend WebSocket exchange for urql** (AC: #4)
  - [x] 5.1 Install `subscriptions-transport-ws` or use native WebSocket via urql `subscriptionExchange`
  - [x] 5.2 Update `front/src/lib/graphql.ts` to add subscription exchange + WebSocket transport
  - [x] 5.3 Configure WebSocket URL pointing to `/api/graphql/ws` (or graphql-ws subprotocol on /api/graphql)

- [x] **Task 6: Frontend subscription usage** (AC: #4)
  - [x] 6.1 Add `BLOCK_CHANGED_SUBSCRIPTION` to `front/src/lib/queries.ts`
  - [x] 6.2 In `App.tsx` or a hook: subscribe to `blockChanged` and refetch the affected page on event
  - [x] 6.3 Handle `INSERT|UPDATE|DELETE` event types appropriately

- [x] **Task 7: Backend tests** (AC: #1, #2, #3)
  - [x] 7.1 Migration applies cleanly (existing test infrastructure)
  - [x] 7.2 Unit test broadcast channel sends/receives events correctly
  - [x] 7.3 Integration: insert a block → NOTIFY received via PgListener (skipped if requires running DB)

- [x] **Task 8: Frontend tests** (AC: #4)
  - [x] 8.1 No regression in existing tests
  - [x] 8.2 Subscription wiring compiles and types match

## Dev Notes

### PostgreSQL NOTIFY Pattern

```sql
CREATE OR REPLACE FUNCTION notify_block_change()
RETURNS TRIGGER AS $$
DECLARE
  payload JSONB;
BEGIN
  IF TG_OP = 'DELETE' THEN
    payload = jsonb_build_object(
      'id', OLD.id,
      'eventType', 'DELETE',
      'blockType', OLD.type
    );
  ELSE
    payload = jsonb_build_object(
      'id', NEW.id,
      'eventType', TG_OP,
      'blockType', NEW.type
    );
  END IF;
  PERFORM pg_notify('block_changes', payload::text);
  RETURN COALESCE(NEW, OLD);
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER blocks_notify_change
  AFTER INSERT OR UPDATE OR DELETE ON blocks
  FOR EACH ROW EXECUTE FUNCTION notify_block_change();
```

### Rust PgListener + broadcast pattern

```rust
use sqlx::postgres::PgListener;
use tokio::sync::broadcast;

let (tx, _rx) = broadcast::channel::<BlockChangeEvent>(256);
let tx_clone = tx.clone();
let pool_clone = pool.clone();

tokio::spawn(async move {
    let mut listener = PgListener::connect_with(&pool_clone).await.unwrap();
    listener.listen("block_changes").await.unwrap();
    loop {
        match listener.recv().await {
            Ok(notification) => {
                if let Ok(event) = serde_json::from_str::<BlockChangeEvent>(notification.payload()) {
                    let _ = tx_clone.send(event);
                }
            }
            Err(e) => {
                tracing::error!("PgListener error: {e}");
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
        }
    }
});
```

### async-graphql Subscription pattern

```rust
use async_graphql::futures_util::stream::Stream;
use async_stream::stream;
use tokio_stream::wrappers::BroadcastStream;

pub struct SubscriptionRoot;

#[Subscription]
impl SubscriptionRoot {
    async fn block_changed(&self, ctx: &Context<'_>) -> impl Stream<Item = BlockChangeEvent> {
        let tx = ctx.data::<broadcast::Sender<BlockChangeEvent>>().unwrap();
        let rx = tx.subscribe();
        BroadcastStream::new(rx).filter_map(|r| r.ok())
    }
}
```

### urql subscription exchange pattern

```typescript
import { Client, cacheExchange, fetchExchange, subscriptionExchange } from 'urql'
import { createClient as createWSClient } from 'graphql-ws'

const wsClient = createWSClient({ url: 'ws://localhost:3333/api/graphql/ws' })

const client = new Client({
  url: '/api/graphql',
  exchanges: [
    cacheExchange,
    fetchExchange,
    subscriptionExchange({
      forwardSubscription: (request) => ({
        subscribe: (sink) => ({
          unsubscribe: wsClient.subscribe(request, sink),
        }),
      }),
    }),
  ],
})
```

### References

- [Source: _bmad-output/planning-artifacts/epics.md — Story 1.12]
- [Source: back/migrations/001_create_blocks.sql — blocks table schema]
- [Source: back/src/api/graphql/mod.rs — current GraphQL schema (Story 1.11)]
- [Source: front/src/lib/graphql.ts — current urql client (Story 1.11)]
- [sqlx PgListener docs](https://docs.rs/sqlx/latest/sqlx/postgres/struct.PgListener.html)
- [async-graphql subscriptions docs](https://async-graphql.github.io/async-graphql/en/subscription.html)

## Dev Agent Record

### Agent Model Used

Claude Opus 4.6 (1M context)

### Debug Log References

- Created migration 003_block_notify.sql with NOTIFY trigger emitting JSONB payload {id, eventType, blockType}
- Created back/src/events.rs with PgListener spawned in tokio task, fan-out via broadcast::Sender (capacity 256)
- Listener auto-reconnects on connection failure with 1s backoff
- Added SubscriptionRoot to GraphQL schema with blockChanged subscription returning BroadcastStream
- Mounted /api/graphql/ws via async_graphql_axum::GraphQLSubscription
- Backend dependencies: tokio-stream + futures-util added
- Frontend: graphql-ws installed, urql client extended with subscriptionExchange + WebSocket transport
- Created useBlockChangeSubscription hook using urql React useSubscription hook
- App.tsx Layout subscribes and refreshes page tree on page block changes
- Test setup updated to wrap App in urql Provider with mock client (fetchExchange only)

### Completion Notes List

- 8 of 8 tasks completed
- Backend compiles successfully, all 23 unit/integration tests pass
- Frontend: 30 tests pass, TypeScript clean
- Real-time architecture: PG NOTIFY → PgListener → broadcast::Sender → GraphQL Subscription → WebSocket → urql client → React refetch
- WebSocket auto-reconnect on both server (PgListener) and client (graphql-ws retryAttempts: 5)
- Currently refetches page tree on any page event — could be optimized later to update single block in cache

### Change Log

- 2026-04-12: Implementation of Story 1.12 — Real-Time Updates via GraphQL Subscriptions

### File List

New files:
- back/migrations/003_block_notify.sql (PG trigger + NOTIFY function)
- back/src/events.rs (PgListener task + broadcast channel)
- front/src/lib/useBlockChangeSubscription.ts (urql subscription React hook)

Modified files:
- back/Cargo.toml (tokio-stream, futures-util)
- back/src/lib.rs (export events module)
- back/src/main.rs (spawn listener, mount /api/graphql/ws)
- back/src/api/graphql/mod.rs (SubscriptionRoot, BlockChangeEventObject)
- front/package.json (graphql-ws)
- front/bun.lock (updated lockfile)
- front/src/lib/graphql.ts (subscriptionExchange + WebSocket client)
- front/src/lib/queries.ts (BLOCK_CHANGED_SUBSCRIPTION)
- front/src/App.tsx (useBlockChangeSubscription hook)
- front/src/App.test.tsx (wrap with urql Provider)
