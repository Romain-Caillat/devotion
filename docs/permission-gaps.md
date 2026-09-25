# Permission & Security Gaps Registry

**Version:** 1.0
**Date:** 2026-04-11
**Status:** Living document — gaps resolved before each milestone

This document tracks all identified permission and security gaps. Before starting each milestone (J1-J7), the relevant gaps MUST be resolved and their solutions documented here.

**Note:** This list is not exhaustive. Before each milestone, actively search for additional gaps related to the features being built.

---

## Gap Status Legend

- **OPEN** — Identified, not yet resolved
- **RESOLVED** — Solution defined and documented
- **IMPLEMENTED** — Solution coded and tested
- **DEFERRED** — Explicitly postponed to a later milestone

---

## Gaps by Milestone

### J1 — Core Editor (RESOLVE BEFORE IMPLEMENTATION)

| # | Gap | Criticality | Status |
|---|-----|-------------|--------|
| 1 | Who can modify permissions on an object | High | RESOLVED (Story 4.3) |
| 13 | Error messages reveal existence of hidden objects | Low | RESOLVED (Story 4.3) |
| 18 | File attachments accessible by URL without permission check | High | PARTIALLY-RESOLVED (Story 4.3 + 4.9) |
| 20 | Two access paths (Tauri commands vs HTTP) must enforce permissions identically | High | PARTIALLY-RESOLVED (Story 4.3) |

### J2 — Global Views + CalDAV/CardDAV

| # | Gap | Criticality | Status |
|---|-----|-------------|--------|
| 5 | Cross-database relations: visibility of links to inaccessible objects | Medium | RESOLVED (access/hide-inaccessible-objects) |
| 12 | Formulas/rollups that aggregate across permission boundaries | Medium | OPEN |
| 15 | CalDAV/CardDAV: identity model for external clients | Medium | OPEN |

### J3 — Finance Plugin + Capture Pipeline

| # | Gap | Criticality | Status |
|---|-----|-------------|--------|
| 4 | Capture pipeline: ownership attribution and write permission checks | Medium | OPEN |
| 7 | Plugins: Zanzibar identity, scope, and sandboxed permissions | High | OPEN |
| 16 | Export: bypasses encryption and permissions — needs specific rights and audit | High | OPEN |

### J4 — AI + Automations

| # | Gap | Criticality | Status |
|---|-----|-------------|--------|
| 2 | Workflow/automation identity: whose permissions does a workflow run with | High | OPEN |
| 3 | LLM: write permissions and cross-user data correlation rules | High | OPEN |
| 6 | Event bus: events must be filtered by receiver's permissions | High | OPEN |
| 14 | Notifications: content must be generated per-receiver based on permissions | High | OPEN |
| 19 | Scheduled jobs (daily briefing, bank sync): identity and permissions | Medium | OPEN |
| 23 | LLM vector embeddings: semantic leakage of encrypted content | Medium | OPEN |

### J5 — Offline & Multi-device Sync

| # | Gap | Criticality | Status |
|---|-----|-------------|--------|
| 17 | Offline cache: ghost data after permission revocation, cache purge on sync | High | OPEN |
| 21 | WebSocket/SSE subscriptions: filter by permissions, invalidate on permission change | Medium | RESOLVED (Story 4.3) |
| 24 | Group membership change: immediate cascade to graph, sessions, subscriptions, cache | High | PARTIALLY-RESOLVED (Story 4.3) |

### J6 — Domain Plugins + Dashboards

| # | Gap | Criticality | Status |
|---|-----|-------------|--------|
| 7 | (Expanded) Plugin permission escalation and manifest validation | High | OPEN |

### Cross-Milestone (resolve incrementally)

> **Story 4.4 — guest links (2026-05-28):** Guest read access via signed
> `share_tokens` is scope-gated through `can_guest_access` on the GraphQL
> read surface (anchor + descendants only; out-of-scope → 404, Gap #13).
> Guest **file/attachment** access remains URL-open until **Gap #18 /
> Story 4.9** (signed URLs) — a shared page's image attachment is not yet
> permission-checked for guests. Guest writes are blocked by UX + the
> `ensure_can_write`-returns-404-for-guests gate; server-side write
> hardening on `/api/blocks/*` is the Story 4.3b' REST gate flip.

| # | Gap | Criticality | Status |
|---|-----|-------------|--------|
| 8 | Audit log: who can read it, visibility of other users' actions | Low | OPEN |
| 9 | Structural operations: move/duplicate/delete permission rules, encryption tier changes | Medium | OPEN |
| 10 | Multi-admin and recovery: what if the sole admin loses access | Medium | OPEN |
| 11 | Version history: filtered by permissions at consultation time, not creation time | Medium | OPEN |
| 22 | Trash/archive: permissions on deleted items, restore rights, permanent purge | Low | OPEN |

---

## Resolution Template

When resolving a gap, document the solution using this format:

```markdown
### Gap #N: [Title]

**Milestone:** JX
**Status:** RESOLVED
**Date resolved:** YYYY-MM-DD

**Problem:**
[What could go wrong without this being addressed]

**Solution:**
[The rule/mechanism that solves it]

**Zanzibar check:**
[The specific permission check(s) needed]

**Implementation notes:**
[Any technical details for the developer]
```

---

## Resolved Gaps

### Gap #20: Single access path enforces permissions identically (Tauri vs HTTP)

**Milestone:** J1
**Status:** PARTIALLY-RESOLVED
**Date resolved:** 2026-04-29 (Story 4.2)

**Problem:**
The architecture allows two access paths to data: HTTP (used by the
React frontend, the Tauri webview, and the wall display) and (in
the original design) Tauri commands. If permission checks lived only
in HTTP handlers, a Tauri command path could bypass them.

**Solution (partial):**
Story 4.2 establishes the resolver primitive
`permission_service::can_access(user_id, block_id, required)` and
mounts the in-memory `PermissionGraph` as `axum::Extension`. The
service layer is the single permission check point per the
architecture's "thin handlers, fat services" rule.
`docs/request-flow.md` already commits to a single HTTP path (no
Tauri commands bypass), so the architectural risk is closed.

**Remaining work:** Story 4.3 wires the per-handler strict-auth
gate (`Extension(caller): Extension<CallerIdentity>` + `can_access`
call) on `/api/blocks/*`; Story 4.6 adds the device-allowlist
intersection; Story 4.7 adds the encryption-tier intersection.

**Zanzibar check:**
`graph.can_access(caller.subject_id, target_block_id, required_relation)`
called from the service layer. Stories 4.3+ wire the call site into
each handler.

**Implementation notes:**
The graph is built from PostgreSQL at boot; service-layer hooks
(`block_service` + `permission_service::set_owner_on_create`) keep
it in sync incrementally. Single-write-source invariant: SQL writes
durably first, in-memory mutations second.


### Gap #1: Who can modify permissions on an object

**Milestone:** J1
**Status:** RESOLVED
**Date resolved:** 2026-05-12 (Story 4.3)

**Problem:**
The architecture allows any logged-in user to call the grant/revoke
endpoints. Without a role gate, a Viewer could escalate any subject
to Owner, defeating the entire permission system.

**Solution:**
`permission_service::grant` requires `caller_role >= Admin` on the
target object (the architecture's "Each level can grant permissions
at or below their own level" — conservative v1 interpretation). The
grantee `relation` is additionally capped at `<= caller_role` so an
Admin cannot mint an Owner. `permission_service::revoke` requires
`caller_role >= Admin` on the tuple's object. Last-owner protection
refuses to remove the only User-Owner tuple directly attached to a
block (`AppError::Forbidden("LAST_OWNER_PROTECTED")`).

**Zanzibar check:**
`graph.effective_relation(caller.subject_id, object_id) >= Admin`
AND (for grant) `requested_relation <= caller_role`.

**Implementation notes:**
The structured 403 codes (`INSUFFICIENT_ROLE_TO_GRANT`,
`GRANT_RELATION_EXCEEDS_OWN`, `INSUFFICIENT_ROLE_TO_REVOKE`,
`LAST_OWNER_PROTECTED`) flow through the new
`AppError::Forbidden(code)` variant and the GraphQL
`app_error_to_gql` mapping. Tests in `back/tests/permissions_test.rs`
gate each branch (`grant_as_editor_returns_403_insufficient_role`,
`grant_owner_relation_as_admin_returns_403_grant_relation_exceeds_own`,
`revoke_as_editor_returns_403_insufficient_role`,
`revoke_last_owner_tuple_returns_403`, etc.).

### Gap #13: Error messages reveal existence of hidden objects

**Milestone:** J1
**Status:** RESOLVED
**Date resolved:** 2026-05-12 (Story 4.3)

**Problem:**
A `403 Forbidden` response on a read of a block a user cannot access
leaks the block's existence. A user could probe UUID space and infer
which ids correspond to real blocks even when they have no access.

**Solution:**
Every read-side handler and resolver returns `404 Not Found` on
permission denial (`AppError::NotFound("Block not found")`). The
single exception is `403 INSUFFICIENT_ROLE_TO_GRANT` /
`INSUFFICIENT_ROLE_TO_REVOKE` / `LAST_OWNER_PROTECTED` when the
caller has Viewer-or-above access (the target's existence is then
non-secret). The discriminator: if the caller has `>= Viewer`, the
existence is non-secret; below Viewer, every failure path is a 404.

**Zanzibar check:**
`graph.effective_relation(caller.subject_id, object_id)`. None →
404. Some(role) AND `role < required` for the action → 403 with a
structured code.

**Implementation notes:**
`permission_service::grant` / `revoke` / `list_by_object` all
implement the discriminator inline. The GraphQL `permissionsByObject`
and `effectiveRoleOnBlock` resolvers gate identically.

### Gap #5: Cross-database relations: visibility of links to inaccessible objects

**Milestone:** J2 (delivered ahead of schedule)
**Status:** RESOLVED
**Date resolved:** 2026-09-25 (access/hide-inaccessible-objects)

**Problem:**
A block the caller may read can point at one they may not: an entry's
Relation cell, a Relation column's target database, a page link or a
mention in a document, a dashboard widget's source. Returning the
pointer, a stale title, or a greyed "Unresolved" chip tells the caller
something exists behind it.

**Solution:** an inaccessible object is *absent*, never greyed out.
- Server (`services/visibility_service.rs`): every response that
  carries blocks (REST through `Access::hide`/`hide_one`, GraphQL
  through `hide_unreadable`) drops Relation values naming an
  unreadable block and a Relation column's `targetCollectionId` when
  the target database is unreadable. Filters and sorts on a Relation
  column treat such a link as an empty cell (the SQL builder masks the
  hidden values), so `is_not_empty` / `equals <id>` cannot probe it.
- Stripping is output-only: entry values are merged per key and the
  generic PATCH refuses `values` / `schema`, so an echoed row cannot
  erase the owner's link.
- Page search filters by read access before capping at 50 results.
- Creating a Relation column towards an unreadable database fails with
  the same `VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND` as a missing one.
- Client: page links, mentions, synced blocks and inline databases
  resolve their target through the read-filtered `blocksByIds` /
  `GET` and render nothing when it is absent; a widget whose source
  resolved to nothing is left out of the dashboard (edit mode keeps it
  so an editor can remove it).

**Remaining work:** documents are shared verbatim, so a page link's or
mention's *stored* title stays in the page content (visible only to
someone reading the raw payload). Dashboard layouts and saved view
filters keep the raw id of an unreadable source or filter value
(an opaque UUID, never a title); redacting them would let a second
editor's save wipe the owner's configuration.

**Zanzibar check:**
`permission_service::ensure_can_read(graph, caller, target)` per
distinct target, memoised per request; guests go through their share
scope like everywhere else.

### Gap #21: WebSocket/SSE subscriptions: filter by permissions

**Milestone:** J5 (delivered ahead of schedule in Story 4.3)
**Status:** RESOLVED
**Date resolved:** 2026-05-12 (Story 4.3)

**Problem:**
The `block_changed` GraphQL subscription was unfiltered: every
subscriber received every event for every block, regardless of
access. Story 1.12's resolver carried a `SECURITY TODO` comment
block at `back/src/api/graphql/mod.rs:513` naming this as the
canonical gap.

**Solution:**
The subscription resolver now reads `Option<CallerIdentity>` from
the GraphQL request context (attached per-request by
`graphql_handler` in `main.rs`) and the `Arc<PermissionGraph>` from
the schema data. It wraps the `BroadcastStream` in a `filter_map`
that calls `graph.can_access(caller.subject_id, event.id, Viewer)`
per event. Unauthenticated subscribers (no `CallerIdentity`)
receive an empty stream — no events at all.

**Zanzibar check:**
`graph.can_access(caller.subject_id, event.id, Relation::Viewer)`
per event.

**Implementation notes:**
The filter is per-event (not per-subscription-establishment) so a
mid-stream permission revocation immediately stops further events
to the affected subscriber. The 1.12 `SECURITY TODO` comment block
was removed entirely (a "fixed-then-stale" TODO is worse than a
doc-comment). **Known v1 gap**: DELETE events for a block the
caller could formerly see are NOT delivered (the block is gone
from the graph; `can_access` returns false). A future story can
extend the event with `parent_id` so the parent's viewers still
receive the DELETE notification.

### Gap #24: Group membership change: immediate cascade

**Milestone:** J5
**Status:** PARTIALLY-RESOLVED
**Date resolved:** 2026-05-12 (Story 4.3)

**Problem:**
When a user is added to or removed from a group, the change must
propagate to the in-memory permission graph, active sessions, live
subscriptions, and offline caches. Without that, a removed member
keeps seeing data through stale state.

**Solution (partial):**
Story 4.3 covers the graph + live-subscription arms:
`permission_service::add_household_member` /
`remove_household_member` mirror the SQL insert/delete into the
in-memory `groups` map via `graph.add_group_member` /
`graph.remove_group_member`. The subscription filter re-evaluates
`can_access` on every event, so the next event after a membership
change reflects the new state.

**Remaining work:** Sessions are not refreshed on membership
change (a logged-in member who just got kicked out of `foyer` still
holds a valid access token; the token isn't tied to group state).
Offline cache invalidation lands in J5 alongside the offline sync
story.

**Zanzibar check:**
`graph.can_access` re-reads the groups map on every call, so the
next call after `remove_group_member` returns the updated result.

**Implementation notes:**
The graph mutations happen AFTER the SQL write
(single-write-source invariant). A concurrent `can_access` call
during a `remove_group_member` is safe because both go through
the `tokio::sync::RwLock` on `PermissionGraph`.
