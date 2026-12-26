# Session renewal

**State** : settled · 2026-09-10

**Resolves** : [A session survives an outage](../../rules/sign-in/a-session-survives-an-outage.md)

**Solution** : Refresh tokens rotate at each use, with a short grace for tabs that share one.

**Diagram** :

```text
old token -> new token
old token again < 60 s -> new token
```

**How** : Refresh rotates under one transaction: revoke old + insert new. Defends against refresh-token theft. **Consequence:** any code path that can fire two concurrent refreshes will log the user out — see the React StrictMode trap below.

A token rotated less than `REFRESH_REUSE_GRACE_SECONDS` (60 s) ago still renews: it rotates the live end of its chain (tabs sharing the cookie, a response lost while the server went down). Past the window it is a replay and ends the sign-in. A chain ended by sign-out or a revoked device gets no grace.

Client side, only a **401 on refresh** signs out. A refresh with no answer (network, 502/503/504) is retried with backoff inside the one shared `refreshSession`; a request that still cannot renew fails with 503 `SESSION_UNAVAILABLE`; the restore on load waits for an answer. Refreshes are serialised across tabs (Web Locks) and a tab hands its new access token to the others (BroadcastChannel): each rotation revokes the access token it replaces, so without that the tabs ping-pong 401s.

*React StrictMode ↔ single-use refresh tokens*

StrictMode double-invokes mount effects in dev. Two concurrent refresh calls means the first rotates the cookie and the second — on the now-stale token — 401s and clobbers the good session with a logged-out state. A `cancelled` flag is **not** enough: the request is already in flight. Guard with a ref that survives the fake unmount/remount pair, so only the first invocation ever sends.

**A signed-in route never answers 401 for a refused check** (a bad passkey, a spent ceremony): the client reads 401 as an expired session, refreshes, retries and signs the user out. Use 403 with a code.

**Tickets** : none open
