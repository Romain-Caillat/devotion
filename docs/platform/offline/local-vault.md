# Local vault

**State** : settled · 2026-09-28

**Resolves** : [A device keeps only what it may](../../rules/offline/a-device-keeps-only-what-it-may.md), [Devotion works without the network](../../rules/offline/works-without-the-network.md)

**Solution** : One encrypted store per account, with one ordered write chain.

**Diagram** :

```text
outbox | kept | live_docs | blocks | queries | meta
```

**How** : (platform/work-offline, client half, `front/src/lib/offline/store.ts`.)

**The cache key survives every wipe but revocation.** It sits in `meta` under a reserved id that `get`/`list`/`clear` skip: clearing `meta` with it would leave the outbox, kept versions and pending bodies sealed under a key that no longer exists, with no error.

**One write chain per vault; after a failed write, deletes are withheld.** A kept version always lands before the queue deletes its own copy (the kept.ts invariant, now async). A copy may be left twice, never lost.

**Queues hydrate before their user is set** (`vaultSession.activateAccount`). A replay against an empty mirror writes an empty copy back.

**Held vs pending page bodies.** A confirmed body stays in `live_docs` as a held copy (`pending: false`): it opens the page offline, and is never merged into the server's document on reconnect (only pending copies are; merging a held copy into a regenerated server doc would double the text). The `'never'` chokepoint refuses held copies, never pending ones.

**Replays ask the server, not the vault** (`fetchPage`, not `getPage`): deciding a conflict on a cached block keeps a version for nothing.

**Two writers share the `outbox` store.** The engine (`outbox.ts`) owns numeric ids, the save queue owns `setTitle:<id>` / `setBody:<id>`. Each lists the store and must skip the other's ids: both use the kind `setTitle` with different payloads, and a crossed read sends an empty title.

**One write chokepoint for screens** (`features/offline/writes.ts`): a write goes to the outbox offline *and* whenever the outbox still holds an op on that block; a direct call would overtake it (older value wins) or 404 on a block whose create is still queued. Saves and body pushes of a page created offline wait for `onCreateSent`.

**Title bases are sent parsed.** The save queue stores `base` in its `serializeField` form (a quoted JSON string); `replayTitle` needs the raw title, or every save comes back `superseded`.

**Tickets** : [`platform/work-offline`](../../tickets/platform/work-offline.md), [`trials/try-two-devices`](../../tickets/trials/try-two-devices.md)
