# Catch-up and walls

**State** : settled · 2026-09-28

**Resolves** : [A device keeps only what it may](../../rules/offline/a-device-keeps-only-what-it-may.md)

**Solution** : On reconnection the device asks its kept questions again. A wall has its own vault.

**Diagram** :

```text
reconnect -> same requests -> kept answers replaced
```

**How** : (platform/work-offline, `front/src/lib/offline/sync.ts`.)

**Offline database reads come from `queries`, not `blocks`.** A view's entries are one kept answer keyed by hash(name, text, variables); updating `blocks` alone leaves the table stale offline. Every kept GraphQL answer carries its `request` (sealed), so the catch-up asks it again and filters/sort stay the server's; in-place patching (replace by id, drop gone ids) is only the stopgap.

**Same text, same key.** The catch-up builds its reads with `requestOf` (the `queries.ts` document through `createRequest`) and `filteredEntriesVariables`, exactly what the screens send; any other spelling writes an answer no screen will ever find.

**A stale copy of a database resets its policy.** `noteBlocks` trusts whatever copy it is fed; on a switch to "never", the database's own records go first (`forgetCollection`), then `purgeNever`.

**Reconcile and trash never remove pending work** (queued op, pending title, pending page body).

**A paired wall owns the tab's vault slot** (`deviceVault.ts`, `store.setDeviceSlot`, `vaultSession.holdAccountVault`). While it is on screen, `currentVault()` is the device vault or null, never an account's, and `activateAccount` is only remembered (replayed when the wall goes); the outbox and kept versions run under the device key `device-<id>`. Anything that starts the account outbox must not start it while `deviceSlotActive()`. The device vault's door keeps only its scope (allowed dashboards, their widgets' databases, what sits under them) and refuses any record holding an envelope.

**Only `INVALID_DEVICE_TOKEN` wipes a wall's vault**, and a refusal (any status but 502/503/504) is never covered by a kept answer: `vaultExchange` falls back only when the server gave no answer.

**Tickets** : [`platform/work-offline`](../../tickets/platform/work-offline.md)
