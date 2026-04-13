# Deferred work — items intentionally postponed to a later epic

This file tracks findings from the Epic 1 code review that are
intentionally deferred rather than patched in place. Each section lists
the target epic and the items that should be revisited when that epic
starts.

## Epic 2 — Structured Databases & Views

### Pagination on list endpoints

**Issue ID from review**: Bloc 3.5

**Where**:
- `back/src/db/blocks.rs::list_children`
- `back/src/db/blocks.rs::list_pages`
- `back/src/db/blocks.rs::list_page_tree`
- `back/src/db/blocks.rs::list_trashed_pages`
- `back/src/db/comments.rs::list_comments_for_block`

**Problem**: these endpoints return unbounded lists. In single-user
self-hosted usage each is capped by real-world constraints (< 500 pages,
< 100 trashed, < 50 comments per block), so the MVP is safe. But at
multi-user scale or for power users with thousands of pages, full
serialization of every row becomes expensive.

**Required fix (Epic 2)**:
1. Epic 2's table / kanban / list views need cursor-based pagination
   anyway — introduce a common `Pagination { cursor, limit }` shape
   once and apply it to every list endpoint uniformly.
2. The sidebar page tree can't paginate naively (it needs the full
   hierarchy). Switch to lazy expansion: load root pages at boot, load
   children on chevron open.
3. `search_pages` already has `LIMIT 50` — generalize to the same
   pagination shape so the frontend handles one model.

Each affected function has an inline `PAGINATION TODO (Epic 2):` note
pointing back to this section.

---

# Deferred to Epic 4 — Permissions, Sharing & Device Management

This section tracks security and permission-related findings from the
Epic 1 review that are intentionally deferred until Epic 4 lands
authentication, permissions, and device management.

Epic 4 covers:
- **FRs**: FR36-FR40, FR42, FR43, FR76-FR78
- **ARs**: AR4, AR5, AR11, AR12
- **Milestone**: J1

When Epic 4 work begins, revisit every item below and either implement
the protection or reclassify with a new decision.

---

## 1. GraphQL subscription `blockChanged` — no permission filtering

**Issue ID from review**: Bloc 1.5

**Where**:
- `back/src/api/graphql/mod.rs` — `SubscriptionRoot::block_changed`
- `back/src/events.rs` — `spawn_block_change_listener` broadcast

**Problem**: Story 1.12 AC #2 specifies *"only clients with permission
receive updates"*. The current subscription sends every event to every
subscriber without filtering. Today this is trivially satisfied because
there's no user identity, but as soon as auth exists it becomes a
confidentiality leak: an unauthorized client subscribing to the stream
could enumerate private blocks by their IDs appearing in events.

**Required fix (Epic 4)**:
1. Inject authenticated `User` into GraphQL `ctx.data` via an auth extension.
2. In `block_changed`, `filter_map` events through
   `permissions.can_read(user, event.id)` before they reach the client.
3. On permission revocation, either tear down the subscription or
   re-check on every event (v1 can accept per-event check).
4. Optionally: filter at the broadcast layer to avoid sending events
   into channels that will 100% drop them (future optimization once
   the user → block subscription mapping is known).

---

## 2. No authentication system

**Issue ID from review**: Bloc 2.1

**Where**: every REST/GraphQL endpoint in `back/src/api/`.

**Problem**: No login, no session, no JWT, no token — all API endpoints
are anonymous. Single-user self-hosted is safe by default, but any
multi-user or LAN-exposed deployment is trivially compromised.

**Required fix (Epic 4)**:
1. Choose and document an auth mechanism (JWT? session cookies?
   OIDC? local password? YubiKey?).
2. Middleware layer that injects `User` into Axum request extensions.
3. Extract `User` in every handler that needs authorization.
4. GraphQL extension that injects `User` into ctx data.
5. CSRF protection for cookie-based auth if chosen.

---

## 3. `encryption_tier` column never enforced

**Issue ID from review**: Bloc 2.2

**Where**: `back/src/db/blocks.rs` — `BlockRow.encryption_tier` column
exists but is never read or used to gate access.

**Problem**: The architecture specifies a 4-tier encryption model:
1. Vault/YubiKey (most sensitive)
2. Zero-knowledge (biometric-unlocked, server can't decrypt)
3. Server-encrypted (TLS + server key)
4. At-rest (default, server can decrypt)

None of this is implemented. The column is just a hint.

**Required fix (Epic 4)**:
1. Implement at-rest encryption as a baseline (disk-level or column-level
   with a server-held key).
2. Implement server-encrypted tier with per-block or per-database keys.
3. Document when the zero-knowledge tier requires client-side crypto
   (Tauri + native secure enclave) and defer if not ready.
4. Vault/YubiKey integration as a later story within Epic 4 or deferred.

See `docs/security-model.md` for the full design intent.

---

## 4. Zanzibar permissions absent

**Issue ID from review**: Bloc 2.3

**Where**: nowhere — no permission code exists.

**Problem**: The architecture describes a Zanzibar-style relationship-based
permission system (user → relation → object → block) running in-memory
as a Rust graph. Not implemented. Every endpoint currently trusts the
caller completely.

**Required fix (Epic 4)**:
1. Design the permission graph schema (relations: owner, editor,
   viewer, shared-with, household-member, guest, etc.).
2. Storage: in-memory graph hydrated from PostgreSQL tables at boot,
   kept in sync via NOTIFY.
3. Check function: `permissions.check(user, relation, object) -> bool`.
4. Hook into REST middleware and GraphQL resolvers.
5. See `docs/permission-gaps.md` for the existing gap analysis.

---

## 5. Device management (trusted / restricted / guest) absent

**Issue ID from review**: Bloc 2.4

**Where**: nowhere — no device registry exists.

**Problem**: The architecture mentions device tiers:
- **Trusted**: user's primary devices (full access)
- **Restricted**: temporary or shared devices (reduced scope)
- **Guest**: household visitors, wall-display kiosks (read-only or scoped)

Not implemented.

**Required fix (Epic 4)**:
1. Device registration flow (QR code pairing? token exchange?).
2. `devices` table with id, user_id, trust_level, last_seen, ...
3. Session tied to device (not just user) — revoke per-device.
4. UX flows for wall-display kiosk mode, household shared tablet, etc.

---

## 6. Error code taxonomy

**Issue ID from review**: Bloc 7.4

**Where**: `back/src/error.rs`.

**Problem**: Only three codes today — `NOT_FOUND`, `VALIDATION_ERROR`,
`INTERNAL_ERROR`. Once auth lands, clients need to distinguish:
- **401 UNAUTHORIZED**: not logged in
- **403 FORBIDDEN**: logged in but lacks permission
- **409 CONFLICT**: unique/optimistic-lock violations

**Required fix (Epic 4)**: extend `AppError` with `Unauthorized`,
`Forbidden`, and `Conflict` variants and map them to 401/403/409 in
`IntoResponse`.

---

## Check when starting Epic 4

- [ ] Re-read this file
- [ ] Re-read `docs/security-model.md`
- [ ] Re-read `docs/permission-gaps.md`
- [ ] Decide which items land in Epic 4 vs split into follow-up epics
- [ ] Remove items from this file as they're resolved (with a commit
      reference in the commit message)
