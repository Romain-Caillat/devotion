# Story 4.3: Permission Sharing — Grant & Cascade Revocation

Status: in-progress

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As **the Devotion product**,
I want **a complete grant / revoke surface on top of Story 4.2's permission graph — REST endpoints (`POST /api/permissions`, `DELETE /api/permissions/{id}`, `GET /api/permissions/by-object/{id}`) gated by `can_grant(caller, target, requested_relation)`; recursive cascade revocation that walks `granted_by` to unwind chains a revoked user introduced in the same subtree; the per-handler strict-auth gate on `/api/blocks/*` that Story 4.2 explicitly deferred; a one-time retroactive owner backfill at boot for the pre-4.2 block estate; the wider graph-mirroring sweep across every block-creation path (`create_entry`, `duplicate_page`, `restore_page`, etc.) so the in-memory graph stays consistent with PostgreSQL; a `<ShareDialog>` UI with two of the three Flow 5 modes (household preset, specific user — link mode is Story 4.4's surface); auto-creation of the `group:foyer` household group on first share-with-household click; the GraphQL `permissionsByObject(objectId)` query for in-page reads; and the long-deferred GraphQL subscription `block_changed` permission filter that closes `back/src/api/graphql/mod.rs:513`'s `SECURITY TODO`**,
so that **Devotion's permission half is end-to-end ENFORCING (not just RESOLVING) for the first time. Stories 4.4 (Guest links), 4.5 (Devices), 4.6 (Restricted device intersection), 4.7 (Encryption tier intersection) and 4.8 (Audit) all consume the gate Story 4.3 turns on. Until 4.3 lands, every `/api/blocks/*` endpoint is open to the LAN; once 4.3 lands, every endpoint demands an authenticated `CallerIdentity::User` whose `can_access(caller.subject_id, target_block_id, required_relation)` returns true. Story 4.2 was the foundation; Story 4.3 is the load-bearing wall.**

This is the **most security-critical story of Epic 4** because it is the first that makes a wrong implementation user-visible: a missing tuple → 404 in the UI; a bad cascade → silent persistent over-grant; a missing strict-auth gate → unauthenticated `/api/blocks/*` access. The architecture spec at `_bmad-output/planning-artifacts/architecture.md:241-272` defines the contract; Story 4.3 implements the consume side of the resolver Story 4.2 shipped.

The single most important architectural choice in 4.3: **the strict-auth gate, the grant/revoke endpoints, and the retroactive backfill ALL ship in the same story**. Splitting them creates a window where the gate is on but no tuples exist (every block 404's), or tuples exist but the gate is off (every block is publicly accessible to anyone on the LAN). The Story 4.2 spec explicitly named 4.3 as the cohesive landing — this story honours that constraint.

What this story MUST close in one pass:

- **Strict-auth gate on `/api/blocks/*` (was loose in 4.2)**. Every handler that mutates or reads blocks requires `Extension(caller): Extension<CallerIdentity>` (NOT the `Option<...>` from Story 4.1's loose pattern). No header → 401. Reads (`GET /api/blocks/{id}`, `GET /api/blocks/pages/tree`, `GET /api/blocks/pages/search`, `GET /api/blocks/trash`) gate on `can_access(caller, target, Viewer)`. Writes (`POST /api/blocks/pages`, `POST /api/blocks/dashboards`, `POST /api/blocks/collections`, `PATCH /api/blocks/{id}`, `DELETE /api/blocks/{id}`, `POST /api/blocks/{id}/duplicate`, `PATCH /api/blocks/{id}/move`, `POST /api/blocks/{id}/restore`, `DELETE /api/blocks/{id}/permanent`) gate on `can_access(caller, target, Editor)`. Schema mutations (`POST /api/blocks/{id}/properties`, `PATCH /api/blocks/{id}/properties`, `PATCH /api/blocks/{id}/view-config`, `PATCH /api/blocks/{id}/property-options`, `PATCH /api/blocks/{id}/active-view`, `POST /api/blocks/{id}/entries`, `PATCH /api/blocks/{id}/values`, `POST/PATCH/DELETE /api/blocks/{id}/widgets[/...]`, `PATCH /api/blocks/{id}/layout`) gate on `can_access(caller, target, Editor)`. **Top-level CREATE endpoints** (`POST /api/blocks/pages`, `POST /api/blocks/dashboards`, `POST /api/blocks/collections`) only check authentication — anyone authenticated can create a top-level item, becoming its owner via the auto-owner-on-create hook. **Auth endpoints** (`/api/auth/login`, `/api/auth/refresh`, `/api/auth/logout`) STAY loose — chicken-and-egg of "you need auth to log in".

- **The 404-on-deny posture (Gap #13)**. Every permission denial returns `AppError::NotFound(...)` — never `403`. The architecture's invisible-denial posture means a user can never tell whether a block they cannot access exists. The single exception is `permission denied due to insufficient role on a tuple they CAN see` — i.e., a Viewer trying to grant Editor on a block they have access to: that's a `403 INSUFFICIENT_ROLE_TO_GRANT`. The discriminator: if the caller has ≥ Viewer on the target, the existence of the target is non-secret; if they don't, it must be 404.

- **Retroactive owner backfill at boot**. Every block created during Stories 1.x-3.x has no owner tuple (Story 4.2's auto-owner-on-create hook only fires when both `created_by` and `permission_graph` are `Some`, which the loose 4.1+4.2 path never satisfied). On first 4.3 boot, the backfill finds every alive block where `parent_id IS NULL` AND `id NOT IN (SELECT object_id FROM permissions WHERE relation='owner' AND subject_type='user')` and assigns them to the bootstrap user as `owner` (with `granted_by = bootstrap_user_id`). Sub-blocks inherit through the parent chain — the backfill targets ROOTS ONLY for efficiency. **Idempotent**: re-runs on subsequent boots are no-ops because the `ON CONFLICT (object_id, relation, subject_type, subject_id) DO NOTHING` clause holds. **Guard**: the backfill is skipped if the `users` table contains MORE than one user (assumes the bootstrap user is the canonical first owner; multi-user setups must run the equivalent SQL manually with their chosen owner_id). A `tracing::warn!` is emitted in the multi-user-no-bootstrap-id case so the operator notices.

- **Wider graph-mirroring sweep**. Story 4.2's auto-owner-on-create hook covers `create_page` / `create_dashboard` / `create_database` only. The deferred-work entries from 4.2 named the gaps: `create_entry` (creates entry blocks under collections), `duplicate_page`, `restore_page`, and the bare `db::blocks::create_block` callers inside `block_service` and `widget_service` mutators all create rows that don't end up in the in-memory graph. Each is repaired in 4.3:
  - **`create_entry`**: extended with `(created_by, permission_graph)` parameters mirror of `create_page`. Entries inherit from their parent collection — the explicit owner tuple is NOT needed for inheritance to work, BUT the `graph.add_block(entry_id, Some(collection_id))` call IS needed so `can_access` walks find the collection. Otherwise the entry is invisible to the graph until the next reboot's `build_from_db`.
  - **`duplicate_page`**: extended with `(created_by, permission_graph)`. The duplicated block becomes a fresh root for its new owner — the duplicator becomes the duplicate's owner regardless of whether they had ownership of the source (mirrors macOS Finder "Duplicate" semantics: you own the copy).
  - **`restore_page`**: extended with `permission_graph: Option<&PermissionGraph>`. After the SQL UPDATE re-marking `alive = true`, call `graph.add_block(page_id, original_parent_id)`. The block's owner tuple still exists (soft-delete doesn't drop tuples; only `permanent_delete_block` does). No new tuple insert needed.
  - **`add_property` / `update_property_tags` / `update_view_config` / `update_property_options` / `update_active_view` / `update_entry_values` / `add_widget` / `patch_widget` / `remove_widget` / `patch_layout`**: these are PATCHes, not creates — the target block already has a graph entry (or doesn't, in which case the strict-auth gate's `can_access` check returns false and the handler 404s before reaching this code path). No new mirroring needed.

- **`POST /api/permissions` — Grant.** Body shape `{ objectId: Uuid, relation: "viewer"|"commenter"|"editor"|"admin"|"owner", subjectType: "user"|"group", subjectId: Uuid }` with `deny_unknown_fields`. Authorisation: caller must have `Admin` or `Owner` on the target object (the architecture's "Each level can grant permissions at or below their own level" — a v1 conservative interpretation; pure Editor cannot grant by default in 4.3). Validation: requested `relation` must be `≤ caller's effective relation on objectId` (no Owner-grant by an Admin, no Admin-grant by an Editor — though Editor can't grant at all). Returns `201 Created` with the new tuple's id (or the existing id on idempotent re-grant via `ON CONFLICT … RETURNING id`). Errors: `404` if caller can't see object; `403 INSUFFICIENT_ROLE_TO_GRANT` if caller has < Admin OR caller's effective role < requested relation; `400 VALIDATION_ERROR_INVALID_RELATION` / `_INVALID_SUBJECT_TYPE` on bad enum strings. Granting on a `subjectType='user'` whose `subjectId` doesn't exist in `users(id)`: `400 VALIDATION_ERROR_GRANT_USER_NOT_FOUND` (defence-in-depth — `granted_by` has no FK on `users(id)` per Story 4.2's deferred-work, so the data layer doesn't catch it). For `subjectType='group'` and `subjectId` not in `groups(id)`: `400 VALIDATION_ERROR_GRANT_GROUP_NOT_FOUND`. Mirrors into the in-memory graph via `graph.add_tuple` after the durable SQL insert (single-write-source invariant from 4.2).

- **`DELETE /api/permissions/{tuple_id}` — Revoke + cascade.** Authorisation: caller must have `Admin` or `Owner` on the tuple's `object_id` (NOT necessarily the tuple's subject — an admin can revoke any user's access to their own object). Returns `204 No Content` on success. Errors: `404` if tuple not found OR caller can't see the object; `403 INSUFFICIENT_ROLE_TO_REVOKE` if caller has < Admin on the object. **Cascade algorithm** (the architecture's "all tuples where granted_by = X are also removed, recursively"):
  1. Load tuple `T` (object O, subject X). If not found → 404.
  2. Permission check: caller must have `≥ Admin` on O.
  3. Delete T (SQL + graph).
  4. **Subtree cascade**: collect all tuples `T'` where `T'.object_id ∈ subtree(O)` (O itself or any descendant via the parents map) AND `T'.granted_by = X`. The subtree expansion is bounded by `MAX_DEPTH = 64` (mirror of `can_access`'s safety belt; warn-and-stop on cap-hit).
  5. For each such `T'`, recursively apply step 3 + step 4 with X' = T'.subject_id (the user/group whose grants now also lose validity because their grantor X is gone).
  6. Track visited (subject, object) pairs in a `HashSet<(Uuid, Uuid)>` to avoid revisits if the granted_by graph has a defensive cycle. Bounded total cascade depth at 256 visits per request (a 257th visit aborts the cascade with a 500 — defensive paranoia; in practice the graph is shallow).
  7. **Single transaction**: the SQL deletes happen in one `BEGIN; … COMMIT;` so a partial cascade can't leak. The in-memory graph mutations happen AFTER the SQL commit (durability before perf, mirror of the 4.2 invariant). On in-memory failure (which cannot occur given the lock-based design), operational drift is detected at the next `build_from_db`.
  - **Subtree scope rationale**: the alternative is to revoke `granted_by = X` GLOBALLY (across every object in the system). That over-aggressive interpretation would mean revoking Alice's editor on Calendar also yanks her grants on Family Photos, even though Alice's role on Family Photos is independent. The subtree-bounded cascade matches the practical UX of "I'm taking back what I delegated through this object specifically".

- **`GET /api/permissions/by-object/{object_id}` — List access.** Authorisation: caller must have `≥ Viewer` on object_id (otherwise 404 — Gap #13). Returns the tuples directly attached to the object (NOT inherited from parents — the share dialog shows what's grantable AT this level; the inheritance is implicit). Wire shape `[{ id: Uuid, relation, subjectType, subjectId, subjectLabel: String, grantedBy: Uuid|null, createdAt: ISO8601 }]`. The `subjectLabel` is the user's email (for `subjectType='user'`) or the group's name (for `subjectType='group'`) — resolved server-side via `db::users::get_email_by_id` / `db::groups::get_name_by_id` (one extra round-trip per object — acceptable; share dialogs are rarely opened). Sorted by `(relation DESC, subjectLabel ASC)` so the highest-role grants surface first.

- **GraphQL `permissionsByObject(objectId: ID!)` query.** Mirror of the REST GET; same shape, same auth rules. Used by `<ShareDialog>` to render the current access list reactively. The resolver lives in `back/src/api/graphql/mod.rs` next to `block(...)`. Caller is read from a new `ctx.data::<Option<CallerIdentity>>()` bridge mounted by an axum-graphql extractor (see GraphQL auth subsection below).

- **GraphQL subscription `block_changed` permission filter (closes `back/src/api/graphql/mod.rs:513`'s `SECURITY TODO`).** Today every subscriber receives every event because the auth bridge into GraphQL doesn't exist. Story 4.3 wires it: `build_schema(...)` accepts a third parameter `permission_graph: Arc<PermissionGraph>` and stuffs it into the schema data. The `block_changed` resolver (a) reads `ctx.data::<Option<CallerIdentity>>()` (b) reads the permission graph from `ctx.data::<Arc<PermissionGraph>>()` (c) wraps the `BroadcastStream` in a `filter_map` that fires `graph.can_access(caller.subject_id, event.id, Relation::Viewer).await` per event and yields the event only when the call returns true. Unauthenticated subscribers (no `CallerIdentity`) receive NO events. The filter runs per-event because the user's permissions can change mid-subscription (e.g., a revoke fires mid-stream and the user's next event must be filtered) — re-checking on every event is the architecturally cheapest path until the post-J5 dedicated revocation channel ships. Soft-deleted blocks pass the filter the same way they pass `can_access` today (graph keeps soft-deleted entries; the resolver returns `false` for blocks no longer in the parents map — see Story 4.2 AC4 invariant).

- **GraphQL caller bridge.** A new `extract_caller_for_graphql` axum-graphql extractor reads the `CallerIdentity` from the request's `axum::Extension(...)` (mounted by the existing Story 4.1 middleware) and forwards it into the GraphQL context as `Option<CallerIdentity>`. The existing GraphQL queries (`block`, `pages`, `collectionEntries`, etc.) gain a `can_access` check at their resolver entry — same posture as the REST handlers (404-on-deny, 401 on no caller). **The `pages` resolver is the trickiest**: today it returns the entire page tree; with the gate it must return only blocks the caller can `can_access(_, id, Viewer)` on. The implementation reads the full tree via `db::blocks::list_page_tree`, then filters in-memory. For the v1 ranges (≤ 1k blocks per workspace), the in-memory filter is sub-millisecond; the alternative — pushing the filter into SQL — would require an EXISTS-on-permissions JOIN that's harder to keep correct against the inheritance walk and is deferred as a perf-pass entry to `deferred-work.md` for the day workspaces grow past 10k blocks.

- **`group:foyer` household auto-creation.** The architecture spec names `group:foyer` as the canonical household group. Story 4.3 introduces the lazy-create primitive: `permission_service::get_or_create_household_group(pool, graph, household_name) -> Result<Uuid, AppError>` finds-or-creates the group whose `name = household_name` (default `"foyer"`). The function:
  1. `SELECT id FROM groups WHERE name = $1` — if found, return.
  2. Else `INSERT INTO groups (name) VALUES ($1) RETURNING id` — return the new id.
  3. Mirror into the graph if the group is fresh: groups don't have a "create" mutation in `PermissionGraph` (the graph derives groups from `group_members`); instead, the FIRST `add_group_member(group_id, user_id)` populates the in-memory `groups` map. So the auto-create is empty until `<ShareDialog>` adds members.
  4. The function is idempotent and safe to call from concurrent requests (the `name` column gets a `UNIQUE (name)` constraint in migration `009`; the `ON CONFLICT (name) DO NOTHING RETURNING id` posture would convert this to a `SELECT` round-trip on conflict).
  - The "Add the household preset" UX click in `<ShareDialog>` calls this primitive (server-side, via a new endpoint `POST /api/groups/household` returning `{groupId, name}`) and then issues the regular `POST /api/permissions` with `subjectType='group'`, `subjectId=groupId`. The household members are added separately via `POST /api/groups/{group_id}/members` (lightweight admin endpoint) OR via Story 4.5's device-pairing flow (one device per household member). Story 4.3 ships the `POST /api/groups/{group_id}/members` endpoint AND a stub list endpoint `GET /api/groups/household/members` so the dialog can render "Currently in foyer: alice, bob".

- **`<ShareDialog>` UI — modes 1 & 2 only; mode 3 deferred to Story 4.4.** The architecture's Flow 5 names three modes: Household preset, specific user, link. Story 4.4 owns the link-with-expiry surface (signed URLs, scope encoding). Story 4.3 ships modes 1 & 2 with a placeholder strip in mode 3 reading `Generate a sharing link → coming in Story 4.4`. The dialog mounts via shadcn `<Dialog>`:
  - Trigger: `<Button variant="ghost" size="sm">Share</Button>` in the top-right of `<PageView>`, `<DatabaseView>`, and `<DashboardView>`. Visible only when the caller has ≥ `Admin` on the target (a Viewer can't share).
  - Section 1 — "Share with household" (most prominent). Single button `Add to {householdName}` (defaults to `foyer`). On click: POST `/api/groups/household` (idempotent), then POST `/api/permissions` with subjectType=group, subjectId=householdId, relation=editor. Toast on success: `Shared with foyer (Editor)`.
  - Section 2 — "Add people". Combobox of users (driven by a new `GET /api/users` endpoint — minimal `{id, email}` shape, restricted to `≥ Admin` callers; v1 only the bootstrap user is in there) + role dropdown (Editor / Commenter / Viewer — Owner / Admin omitted in v1's UX to match epic AC's "no Zanzibar jargon"; an admin sharing as Admin or Owner can use the API directly). On submit: POST `/api/permissions`. Toast on success: `Shared with alice@example.com (Editor)`.
  - Section 3 — "Share via link" (placeholder). Renders muted text `Coming in Story 4.4 — time-limited sharing links for guests`. No button.
  - **Current access list** (below the three sections). Lists every tuple from `permissionsByObject(objectId)`. Each row: subject label, role badge (`Editor` / `Viewer` / etc.), `Revoke` button. Click → confirm dialog (this is the destructive-action pattern from UX spec §"Confirmation for everything"). On confirm: DELETE `/api/permissions/{tupleId}`. Toast: `Removed alice@example.com from this page`.
  - **Loading / error states**: the access list shows a `<Skeleton>` while `permissionsByObject` is in flight; an inline `<Alert variant="destructive">` on error with a Retry button.
  - **Re-renders on grant / revoke**: a successful grant / revoke triggers `urql`'s `cache.invalidate` on the `permissionsByObject` query so the list refreshes without a manual refetch.
  - **No Zanzibar jargon anywhere** (UX spec §439): "Editor — can edit", "Viewer — can view". Internal enum values stay `viewer/editor/etc.` on the wire.
  - **Mobile**: mobile-friendly layout via `<Dialog>` defaults (full-screen on `< md`).

- **No new `db/` ↔ `services/` exception.** All grant/revoke logic stays in `services::permission_service`; `db::permissions` is extended with `delete_tuple_by_id`, `find_tuple_by_id`, `list_tuples_by_object`, `find_user_by_id`, `find_group_by_id`, `find_or_create_group_by_name`, `insert_group_member`, `delete_group_member`, `list_group_members` — all pure SQL adapters taking plain UUIDs / strings. The kind-aware logic (cascade subtree expansion, role hierarchy, idempotency) lives in services.

- **Layering invariant preserved.** Permission checks live in service functions, never in handlers. Each handler (`api/rest/permissions.rs::grant`, `revoke`, `list_by_object`) extracts the `Extension(caller): Extension<CallerIdentity>` (strict — no Option) and delegates immediately to a service call that takes the caller as a parameter. The service performs the `can_grant` / `can_revoke` / `can_view` checks before any state mutation. This mirrors the existing block_service pattern.

What 4.3 deliberately does **NOT** do (each item below is a `deferred-work.md` entry):

- **No time-limited sharing links** — Story 4.4 owns `signed_share_token` minting + `CallerIdentity::Guest` arm + the `/api/share-tokens` endpoints + the read-only `<GuestView>`.
- **No device-token authentication for the wall surface** — Story 4.5 owns the `devices` table + QR pairing + `CallerIdentity::Device` arm.
- **No restricted-device intersection** (`User_perms ∩ Device_allowlist`) — Story 4.6 owns it.
- **No encryption-tier intersection** (`User_perms ∩ Device_perms ∩ Encryption_accessibility`) — Story 4.7 owns it.
- **No audit logging of permission changes / failed access attempts** — Story 4.8 owns the audit-log database. The `granted_by` column gives a partial trail in 4.3.
- **No GraphQL `users(query)` resolver** — the v1 user picker hits the new REST `GET /api/users` (admin-only) which is sufficient for the shape the dialog needs.
- **No bulk grant** (e.g. grant the same user Editor on a list of objects) — single-tuple grant per request in v1.
- **No rate-limit on `POST /api/permissions`** — same trusted-LAN posture as Story 4.1's deferred login rate-limit.
- **No "request access" flow** for users hitting a 404 on a block they could legitimately need — Future story (a user-friendly `/api/access-requests` surface).
- **No transfer of ownership** — owner is created at block-creation and stays. A future "transfer ownership" admin flow can land separately.
- **No "scope of revocation = global"** option — only the subtree-bounded cascade ships in 4.3. Operators wanting a "purge X's grants everywhere" can use `DELETE FROM permissions WHERE granted_by = $1` via psql for now.
- **No GraphQL `permissionsByObject` SUBSCRIPTION** — the grant/revoke surface is rare enough that polling on `<ShareDialog>` open is acceptable; a real-time access-list subscription can land later if a multi-admin UX surfaces.
- **No SQL pushdown of the page-tree permission filter** — v1 uses an in-memory filter inside the `pages` resolver. Promote to a SQL JOIN against `permissions` once workspaces grow past 10k blocks.
- **No `move_page` cross-permission validation** — moving a page under a parent the caller can't see still works in 4.3 if the caller has Admin on both the page AND the new parent. A future story can tighten this if cross-permission moves prove confusing.

The Story 4.2 patterns are the load-bearing references for the resolver primitive (`can_access`), the `Arc<PermissionGraph>` Extension shape, the `Option<...>` defaulting that DOES NOT apply here (4.3 makes them strict), the wire-string round-trip for `Relation` / `PermissionSubjectType`, the single-write-source invariant (SQL first, in-memory second, the inverse is acceptable in cascade because of the transaction), and the explicit deferred-work block at the end. The Story 4.1 `Option<Extension<CallerIdentity>>` test-router-friendly pattern is replaced inside Story 4.3 by `Extension(caller): Extension<CallerIdentity>` for `/api/blocks/*` and `/api/permissions/*` — every test that exercises those handlers now mounts the `CallerIdentity` extension via a test helper.

## Acceptance Criteria

Numbered, **Given/When/Then** style. Each maps 1:1 to a Task.

### Backend — strict-auth gate (AC1)

1. **AC1 — Strict-auth gate on `/api/blocks/*` and `/api/permissions/*`.**
   **Given** Story 4.2's loose middleware that lets requests proceed without `CallerIdentity`,
   **When** Story 4.3 lands,
   **Then**:
   - Every handler under `/api/blocks/*` (read AND write) extracts `Extension(caller): Extension<CallerIdentity>` (NOT `Option<...>`). Missing extension → `axum::Extension`'s built-in 500 with a clearer wrap to `401 INVALID_ACCESS_TOKEN` via a new `caller_or_unauthorized` helper in `back/src/middleware/auth.rs` (the wrap converts the silent 500 into the contractual 401 the frontend expects).
   - Read-side handlers (`GET /api/blocks/{id}`, `GET /api/blocks/pages/tree`, `GET /api/blocks/pages/search`, `GET /api/blocks/trash`) gate on `graph.can_access(caller.subject_id, target, Relation::Viewer)`. False → `AppError::NotFound("Block not found")` (Gap #13 — never expose existence).
   - Write-side handlers (every PATCH / POST / DELETE under `/api/blocks/{id}/...`) gate on `graph.can_access(caller.subject_id, target, Relation::Editor)`. False → `AppError::NotFound("Block not found")`.
   - Top-level CREATE handlers (`POST /api/blocks/pages`, `POST /api/blocks/dashboards`, `POST /api/blocks/collections`) only check authentication; the new block's owner tuple is created automatically via the existing Story 4.2 `set_owner_on_create` hook (now ALWAYS firing because both `created_by` and `permission_graph` are guaranteed `Some`).
   - `/api/permissions/*` (the new endpoints from AC4-AC6) follow the same strict pattern.
   - `/api/auth/*` STAYS loose (chicken-and-egg).
   - `/api/health`, `/api/ready` STAY loose (ops endpoints).
   - `/api/files/*`, `/api/unfurl`, `/api/graphql`, `/api/graphql/ws`, `/api/collab/*` are gated with the same posture as their semantic equivalent on `/api/blocks/*` (file access is gated against the owning block; unfurl is gated against the caller being authenticated; GraphQL handlers gate per-resolver — see AC8/AC9).

   1.1 **Tests (in `back/tests/permissions_test.rs` extension):**
   - `strict_auth_blocks_read_no_caller_returns_401`.
   - `strict_auth_blocks_read_caller_no_tuple_returns_404`.
   - `strict_auth_blocks_read_caller_with_viewer_returns_200`.
   - `strict_auth_blocks_write_caller_with_viewer_returns_404` (write-on-read-only-role is invisible-denial).
   - `strict_auth_blocks_write_caller_with_editor_returns_200`.
   - `strict_auth_blocks_create_no_caller_returns_401`.
   - `strict_auth_blocks_create_authenticated_returns_201_and_owner_tuple`.

### Backend — retroactive backfill (AC2)

2. **AC2 — Retroactive owner backfill at boot for pre-4.2 blocks.**
   **Given** existing 1.x-3.x blocks with no owner tuple,
   **When** the backend boots into Story 4.3,
   **Then**:
   - After `bootstrap_from_env` and after `PermissionGraph::build_from_db` (so the graph reflects the post-backfill state on the same boot), the new function `permission_service::backfill_orphan_owners(pool, graph) -> Result<usize, AppError>` runs:
     1. Read `users.id` of the bootstrap user. If `users` table has 0 rows → no-op (the bootstrap setup hasn't been done yet — return Ok(0)). If `users` table has > 1 row → emit `tracing::warn!("backfill_orphan_owners: {n} users present; skipping auto-backfill — run manually if needed")` and return Ok(0).
     2. Run the SQL `INSERT INTO permissions (object_type, object_id, relation, subject_type, subject_id, granted_by) SELECT 'block', id, 'owner', 'user', $1, $1 FROM blocks WHERE alive = true AND parent_id IS NULL ON CONFLICT (object_id, relation, subject_type, subject_id) DO NOTHING RETURNING id, object_id`. Bind `$1 = bootstrap_user_id`.
     3. For each `(tuple_id, object_id)` returned, call `graph.add_tuple(object_id, PermissionTuple { id: tuple_id, relation: Owner, subject_type: User, subject_id: bootstrap_user_id, granted_by: Some(bootstrap_user_id) })` AND `graph.add_block(object_id, None)` (the block was the root, parent_id is None).
     4. Return the count of newly-inserted tuples.
   - Boot log line: `Retroactive owner backfill: assigned N pre-4.2 root blocks to bootstrap user`.
   - **Idempotent**: re-running on subsequent boots inserts 0 rows because the unique constraint catches every existing tuple.
   - **No SQL migration** — the backfill is a service-layer one-shot (easier to make conditional on the `users` table state than a SQL migration).

   2.1 **Tests:**
   - `backfill_orphan_owners_zero_users_is_noop`.
   - `backfill_orphan_owners_single_user_assigns_root_blocks`.
   - `backfill_orphan_owners_multi_user_skips_with_warn`.
   - `backfill_orphan_owners_idempotent_on_second_run`.
   - `backfill_orphan_owners_skips_blocks_with_existing_tuple`.
   - `backfill_orphan_owners_skips_non_root_blocks` (children are not directly tupled; they inherit through the parent chain).

### Backend — wider mirroring sweep (AC3)

3. **AC3 — Graph mirroring extended to every block-creation path.**
   **Given** the gaps named in Story 4.2's deferred-work block,
   **When** Story 4.3 lands,
   **Then**:
   - `collection_service::create_entry(pool, collection_id, values, created_by, permission_graph)` is the new signature. After the SQL insert, `graph.add_block(entry_id, Some(collection_id))` runs (no new owner tuple — entries inherit from the collection). Handler `api::rest::collections::create_entry` extracts the `CallerIdentity` and `PermissionGraphExt` and forwards both.
   - `block_service::duplicate_page(pool, id, created_by, permission_graph)` is the new signature. After the SQL insert of the duplicate, `set_owner_on_create(pool, graph, duplicate_id, original_parent_id, created_by)` runs (the duplicator becomes the duplicate's owner). Handler `api::rest::blocks::duplicate_page` extracts and forwards.
   - `block_service::restore_page(pool, id, permission_graph)` is the new signature. After the SQL UPDATE re-marking `alive = true`, `graph.add_block(page_id, original_parent_id)` runs. The block's existing owner tuple is preserved (soft-delete didn't drop it). Handler extracts and forwards.
   - **No new tuple inserts on the PATCH paths** (`add_property`, `update_view_config`, `add_widget`, `patch_layout`, etc.) — those mutate existing blocks; the parent block already has a graph entry; AC1's gate ensures the caller has Editor on the target.
   - Across every test in `back/tests/blocks_test.rs` and `back/tests/collections_test.rs`, the new `(created_by, permission_graph)` parameters are passed explicitly. Tests that exercise creation MUST mount `Extension(CallerIdentity)` and `Extension<PermissionGraphExt>` via a new `back/tests/common/auth.rs` helper that builds a user + access token and a fresh graph and returns the wrapped Router.

   3.1 **Tests:**
   - `create_entry_with_caller_adds_block_to_graph_under_collection`.
   - `duplicate_page_with_caller_creates_owner_tuple_for_duplicator`.
   - `restore_page_with_graph_re_adds_block_to_parents_map`.
   - `restore_page_preserves_existing_owner_tuple`.

### Backend — Grant endpoint (AC4)

4. **AC4 — `POST /api/permissions` (grant + role validation).**
   **Given** an authenticated caller and a target block they have ≥ Admin on,
   **When** the caller POSTs `{ objectId, relation, subjectType, subjectId }`,
   **Then**:
   - Body shape:
     ```json
     {
       "objectId": "uuid",
       "relation": "viewer|commenter|editor|admin|owner",
       "subjectType": "user|group",
       "subjectId": "uuid"
     }
     ```
     `deny_unknown_fields` enforced.
   - Service function: `permission_service::grant(pool, graph, caller_id, object_id, relation, subject_type, subject_id) -> Result<Uuid, AppError>`:
     1. Compute `caller_role = max(Relation: r where graph.can_access(caller_id, object_id, r) is true)`. If caller_role < Admin → `AppError::ValidationError("Insufficient role to grant on this object")` → `403 INSUFFICIENT_ROLE_TO_GRANT`. If caller has < Viewer → `AppError::NotFound("Block not found")` (404 — Gap #13).
     2. If `relation > caller_role` → `AppError::ValidationError("Cannot grant a relation higher than your own")` → `403 GRANT_RELATION_EXCEEDS_OWN`.
     3. If `subject_type == User`, validate `subject_id` exists in `users` (new helper `db::permissions::find_user_by_id`). Missing → `400 VALIDATION_ERROR_GRANT_USER_NOT_FOUND`.
     4. If `subject_type == Group`, validate `subject_id` exists in `groups`. Missing → `400 VALIDATION_ERROR_GRANT_GROUP_NOT_FOUND`.
     5. Call `db::permissions::insert_tuple(pool, "block", object_id, relation_str, subject_type_str, subject_id, Some(caller_id))` — `granted_by = caller_id` is the canonical "grantor" semantic.
     6. Mirror into the in-memory graph via `graph.add_tuple(object_id, PermissionTuple { id, relation, subject_type, subject_id, granted_by: Some(caller_id) })`.
     7. Return the new (or idempotently-existing) tuple_id.
   - Handler `api::rest::permissions::grant`:
     - Returns `201 Created` with body `{ "data": { "id": tuple_id } }` (matching the existing `created(...)` wrapper in `api/rest/response.rs`).
   - The new error codes `INSUFFICIENT_ROLE_TO_GRANT`, `GRANT_RELATION_EXCEEDS_OWN`, `VALIDATION_ERROR_GRANT_USER_NOT_FOUND`, `VALIDATION_ERROR_GRANT_GROUP_NOT_FOUND` are added to `error::classify_validation`'s match table OR (cleaner) raised via `AppError::Forbidden(code)` (a NEW variant — see AC11).

   4.1 **Tests:**
   - `grant_as_owner_succeeds`.
   - `grant_as_admin_below_own_succeeds`.
   - `grant_as_admin_at_own_role_succeeds_idempotent` (Admin granting Admin to another user).
   - `grant_as_editor_returns_403_insufficient_role`.
   - `grant_owner_relation_as_admin_returns_403_grant_relation_exceeds_own`.
   - `grant_to_unknown_user_returns_400_user_not_found`.
   - `grant_to_unknown_group_returns_400_group_not_found`.
   - `grant_no_caller_returns_401`.
   - `grant_caller_no_view_on_object_returns_404`.
   - `grant_idempotent_re_grant_returns_same_id_with_updated_granted_by`.
   - `grant_inserts_tuple_with_granted_by_caller_id`.

### Backend — Revoke + cascade (AC5)

5. **AC5 — `DELETE /api/permissions/{tuple_id}` (revoke + recursive cascade).**
   **Given** a tuple T(O, X) and a caller with ≥ Admin on O,
   **When** the caller DELETEs `/api/permissions/{T.id}`,
   **Then**:
   - Service function: `permission_service::revoke(pool, graph, caller_id, tuple_id) -> Result<RevokeOutcome, AppError>`:
     1. Load T via `db::permissions::find_tuple_by_id(pool, tuple_id)`. Not found → `AppError::NotFound("Permission not found")`.
     2. If `caller_role on T.object_id < Viewer` → `404 NotFound` (Gap #13).
     3. If `caller_role on T.object_id < Admin` → `403 INSUFFICIENT_ROLE_TO_REVOKE`.
     4. Open a single SQL transaction.
     5. Delete T (`db::permissions::delete_tuple_by_id_in_tx(&mut tx, T.id)`).
     6. **Cascade** within the same transaction:
        - Compute the subtree of `T.object_id` via the in-memory graph: `let subtree: HashSet<Uuid> = compute_subtree(graph, T.object_id).await;` (BFS down, bounded by `MAX_DEPTH = 64`).
        - Initialise `to_visit: VecDeque<(Uuid /* subject_id whose grants we cascade */, HashSet<Uuid> /* subtree */)>` with `(T.subject_id, subtree)`.
        - `let mut visited: HashSet<(Uuid, Uuid)> = HashSet::new()` (subject, object pairs already revoked in this cascade).
        - `let mut total_visits = 0usize;` Cap at `MAX_CASCADE_VISITS = 256`.
        - While `to_visit` is non-empty:
          - Pop `(subject_id, subtree)`.
          - Find all tuples where `granted_by = subject_id AND object_id ∈ subtree` via `db::permissions::list_tuples_by_grantor_and_objects_in_tx(&mut tx, subject_id, &subtree)`.
          - For each, if `(t.subject_id, t.object_id) ∉ visited`:
            - Insert into visited.
            - Increment total_visits. If > 256 → `AppError::InternalError("cascade revoke depth exceeded")` → 500 (defensive).
            - Delete it via `delete_tuple_by_id_in_tx(&mut tx, t.id)`.
            - Push `(t.subject_id, subtree)` onto `to_visit` (the subject just revoked may also have downstream grants).
        - `tx.commit().await?`.
     7. After commit, mirror the deletions into the graph: for each `(tuple_id, object_id)` deleted, `graph.remove_tuple_by_id(tuple_id).await`. Done outside the transaction (durability anchor was the SQL commit).
     8. Return `RevokeOutcome { primary_id: T.id, cascaded_ids: Vec<Uuid> }` (used by tests to assert the cascade size).
   - Handler `api::rest::permissions::revoke`:
     - Returns `204 No Content` on success.
   - Idempotent on already-revoked tuple → `404` (the second DELETE on the same id finds nothing).

   5.1 **Tests:**
   - `revoke_as_admin_succeeds`.
   - `revoke_as_owner_succeeds`.
   - `revoke_as_editor_returns_403_insufficient_role_to_revoke`.
   - `revoke_as_viewer_returns_404` (invisible-denial — viewer can't see the tuple's existence to revoke).
   - `revoke_unknown_tuple_id_returns_404`.
   - `revoke_no_caller_returns_401`.
   - `revoke_cascade_simple_one_level` (Alice grants Bob → revoke Alice → Bob's grant gone).
   - `revoke_cascade_two_levels` (Alice → Bob → Carol; revoke Alice → both Bob's and Carol's grants gone).
   - `revoke_cascade_subtree_bounded` (Alice has tuples on Calendar AND Family Photos; revoke Alice from Calendar → Family Photos tuple stays).
   - `revoke_cascade_does_not_revisit_same_pair` (cycle defence).
   - `revoke_cascade_depth_cap_returns_500` (defensive — engineer-built pathological cascade).
   - `revoke_cascade_atomic_on_sql_error` (force a failure in the middle of the cascade SQL → no partial state).
   - `revoke_owner_tuple_when_other_owners_remain_succeeds` (a co-owner can revoke another owner's tuple).
   - `revoke_last_owner_tuple_returns_403` (the architecture must protect against orphaning a block with no owners — see AC11).

### Backend — list access (AC6)

6. **AC6 — `GET /api/permissions/by-object/{object_id}` + GraphQL `permissionsByObject(objectId)`.**
   **Given** an authenticated caller with ≥ Viewer on `object_id`,
   **When** the caller GETs `/api/permissions/by-object/{object_id}`,
   **Then**:
   - Service function: `permission_service::list_by_object(pool, graph, caller_id, object_id) -> Result<Vec<PermissionRow>, AppError>`:
     1. If `caller_role on object_id < Viewer` → `404 NotFound`.
     2. Read `db::permissions::list_tuples_by_object(pool, object_id)`.
     3. Resolve subject labels: for `subject_type='user'`, `db::permissions::find_user_email_by_id(pool, subject_id)`; for `subject_type='group'`, `db::permissions::find_group_name_by_id(pool, subject_id)`. Missing user / group → label is the UUID string (defensive).
     4. Sort by `(relation DESC, subject_label ASC)`.
     5. Return `Vec<PermissionRow>` shaped as the wire response.
   - Wire response (camelCase per existing `serde` posture):
     ```json
     [
       { "id": "uuid", "relation": "owner", "subjectType": "user", "subjectId": "uuid", "subjectLabel": "alice@example.com", "grantedBy": "uuid|null", "createdAt": "2026-04-29T10:00:00Z" },
       ...
     ]
     ```
   - GraphQL resolver `permissionsByObject(objectId: ID!): [PermissionTupleObject!]!` mirrors the REST shape; same `permission_service::list_by_object` call. Auth: reads `Option<CallerIdentity>` from `ctx.data::<...>()` (see AC8 below); same 404-on-deny.
   - Note: only DIRECT tuples are returned (no inherited ones — the share dialog shows what's grantable AT this level).

   6.1 **Tests:**
   - `list_by_object_as_viewer_returns_tuples`.
   - `list_by_object_no_caller_returns_401`.
   - `list_by_object_caller_no_view_returns_404`.
   - `list_by_object_returns_user_email_in_subject_label`.
   - `list_by_object_returns_group_name_in_subject_label`.
   - `list_by_object_only_direct_tuples_no_inherited`.
   - `list_by_object_sorted_by_relation_desc_then_label_asc`.
   - GraphQL: `permissions_by_object_returns_same_shape_as_rest`.

### Backend — household group (AC7)

7. **AC7 — `group:foyer` auto-creation + group membership endpoints.**
   **Given** the empty-but-present `groups` and `group_members` tables from Story 4.2,
   **When** Story 4.3 lands,
   **Then**:
   - Migration `009_groups_unique_name_and_household.sql`:
     ```sql
     ALTER TABLE groups ADD CONSTRAINT groups_name_unique UNIQUE (name);
     -- No SEED INSERT for "foyer" — created lazily on first share.
     ```
   - Service function: `permission_service::get_or_create_household_group(pool, graph, name) -> Result<Uuid, AppError>`:
     - Query `SELECT id FROM groups WHERE name = $1`. If found → return.
     - Else `INSERT INTO groups (name) VALUES ($1) ON CONFLICT (name) DO NOTHING RETURNING id`. If returning rows → return the new id. Else (lost race) → re-query the SELECT and return the existing id.
   - REST endpoints:
     - `POST /api/groups/household` — auth required, no body. Returns `{ "data": { "id": uuid, "name": "foyer" } }`. Idempotent. Caller becomes implicitly the first member if they're not already in.
     - `GET /api/groups/household/members` — auth required. Returns `{ "data": [ { "userId": uuid, "email": "alice@..." } ] }`. Caller must be in the group OR have ≥ Admin on the workspace bootstrap (workspace doesn't have a "settings" block today; v1 simply requires the caller to be authenticated).
     - `POST /api/groups/{group_id}/members` — auth required. Body `{ "userId": uuid }`. Caller must be in the target group OR have ≥ Admin on the workspace bootstrap. Mirrors into the graph via `graph.add_group_member`.
     - `DELETE /api/groups/{group_id}/members/{user_id}` — auth required. Caller must be in the target group. Mirrors via `graph.remove_group_member`.
   - **No `PUT/PATCH /api/groups/{group_id}`** — group rename / delete is deferred (low product priority for v1).

   7.1 **Tests:**
   - `get_or_create_household_group_creates_on_first_call`.
   - `get_or_create_household_group_idempotent_on_second_call`.
   - `get_or_create_household_group_concurrent_calls_converge` (tokio::join with two parallel calls → same id).
   - `post_household_endpoint_returns_id_and_name`.
   - `add_member_mirrors_into_graph`.
   - `remove_member_mirrors_into_graph`.
   - `add_member_caller_not_in_group_returns_403` (or 404 per Gap #13 — pick 403 here because the group is enumerable via `POST /api/groups/household`).

### Backend — GraphQL caller bridge + subscription filter (AC8, AC9)

8. **AC8 — GraphQL caller bridge.**
   **Given** the existing axum-graphql wiring that doesn't propagate `CallerIdentity`,
   **When** Story 4.3 lands,
   **Then**:
   - `back/src/api/graphql/mod.rs::build_schema` accepts a third parameter `permission_graph: Arc<PermissionGraph>` and stuffs it into the schema data via `.data(permission_graph)`. Callers in `main.rs` pass the same `Arc<PermissionGraph>` they pass to the axum extension.
   - A new axum middleware (or a refactor of the existing graphql_handler) reads `request.extensions().get::<CallerIdentity>()` and stuffs it into the GraphQL request via `req.data::<Option<CallerIdentity>>(...)` before calling `schema.execute(...)`.
   - Every read-side resolver (`block`, `pages`, `collectionEntries`, `defaultCollectionView`, `collectionViews`, `collectionViewByViewType`, `searchCollectionEntries`, `blocksByIds`, `permissionsByObject`) is gated:
     - Read `let caller = ctx.data::<Option<CallerIdentity>>()?;` — None → return `async_graphql::Error::new("Authentication required").extend_with(|_, e| e.set("code", "INVALID_ACCESS_TOKEN"))`.
     - For each block id involved, call `graph.can_access(caller.subject_id, id, Relation::Viewer).await`. False → exclude from result (filter for list-shaped resolvers; 404-equivalent error for single-shape resolvers).
   - For `pages` and `blocksByIds`: filter to only the accessible ids in-memory after the SQL fetch.
   - For `searchCollectionEntries`: same — the search result set is filtered by `can_access` after the LIKE match.

   8.1 **Tests (in `back/tests/permissions_test.rs` extension; the GraphQL test surface piggy-backs on the existing `back/tests/common/graphql.rs` if present, or stands up a minimal `async_graphql::Schema::execute` harness):**
   - `gql_block_no_caller_returns_invalid_access_token`.
   - `gql_block_caller_no_tuple_returns_not_found`.
   - `gql_pages_filters_inaccessible_blocks`.
   - `gql_search_collection_entries_filters_inaccessible`.
   - `gql_blocks_by_ids_filters_inaccessible`.
   - `gql_permissions_by_object_caller_no_view_returns_not_found`.

9. **AC9 — `block_changed` subscription permission filter (closes `back/src/api/graphql/mod.rs:513`'s `SECURITY TODO`).**
   **Given** the existing `block_changed` subscription that fans out every event to every subscriber unfiltered,
   **When** Story 4.3 lands,
   **Then**:
   - The subscription resolver reads `Option<CallerIdentity>` from `ctx.data::<...>()`. None → returns an empty stream (the unauthenticated subscriber sees nothing).
   - The resolver wraps `BroadcastStream::new(rx)` in an async `filter_map` that, for each event, calls `graph.can_access(caller.subject_id, event.id, Relation::Viewer).await`. False → skip; True → yield.
   - Soft-deleted blocks: `can_access` returns false (the parents map doesn't include the trashed block); skipped silently.
   - DELETE events (where the block has been permanently removed): the resolver `can_access` against a missing block returns false → DELETE events are NOT delivered to ANY subscriber. **This is a known v1 gap** — the frontend receives no DELETE event for a block it could see, and stale state must be repaired by the next page reload. A future story can extend `BlockChangeEvent` with the block's parent_id (recorded at delete time) so subscribers with access to the parent receive the DELETE notification. Tracked in `deferred-work.md`.
   - The `back/src/api/graphql/mod.rs:513` SECURITY TODO comment block is REMOVED and replaced with a doc-comment explaining the new behaviour and the DELETE-event v1 gap.
   - **Per-event `can_access` cost**: each event is one hashmap-walk against the in-memory graph. At 100 events/s and 10 active subscribers, this is 1k filter calls/s — sub-millisecond on a modern CPU. The filter is the right v1 posture.

   9.1 **Tests:**
   - `subscription_no_caller_yields_empty_stream`.
   - `subscription_caller_with_viewer_receives_events_for_owned_block`.
   - `subscription_caller_no_tuple_does_not_receive_events_for_inaccessible_block`.
   - `subscription_filter_runs_per_event` (revoke mid-stream → next event filtered).
   - `subscription_delete_event_filtered_out_v1_known_gap` (this test asserts the v1 behaviour AND is annotated with a `// FIXME(deferred): see Story 4.3 deferred-work` comment so a future change is obvious).

### Frontend — `<ShareDialog>` (AC10)

10. **AC10 — `<ShareDialog>` UI with household preset + specific user grant + access list + revoke flow.**
    **Given** the trigger button on `<PageView>`, `<DatabaseView>`, `<DashboardView>`,
    **When** an authenticated user with ≥ Admin clicks `Share`,
    **Then**:
    - **New components** under `front/src/features/permissions/`:
      - `ShareDialog.tsx` — the top-level shadcn `<Dialog>`. Three `<section>`s: household preset, specific user picker, link placeholder (Story 4.4). Plus the access list table.
      - `RoleBadge.tsx` — a small badge that renders "Editor — can edit", "Viewer — can view", "Admin — can manage", "Owner — can manage". Maps the wire-string to the friendly label.
      - `useShareDialogPermissions.ts` — a hook wrapping the urql `permissionsByObject(objectId)` query; returns `{ data, loading, error, refetch }`. On grant/revoke success, the hook caller calls `cache.invalidate({ __typename: 'PermissionTupleObject', id: tupleId })` (or refetches manually).
      - `index.ts` — `export { ShareDialog }`.
    - **New API client functions** in `front/src/lib/api.ts`:
      - `grantPermission({ objectId, relation, subjectType, subjectId })`.
      - `revokePermission(tupleId)`.
      - `listPermissionsByObject(objectId)` (REST fallback if urql is bypassed; primarily used in tests).
      - `createHouseholdGroup()` → returns `{ id, name }`.
      - `addHouseholdMember(groupId, userId)`.
      - `removeHouseholdMember(groupId, userId)`.
      - `listHouseholdMembers(groupId)`.
      - `listUsers()` — minimal `[{ id, email }]` for the picker.
    - **New GraphQL fragment** in `front/src/lib/queries.ts`:
      ```graphql
      query PermissionsByObject($objectId: ID!) {
        permissionsByObject(objectId: $objectId) {
          id
          relation
          subjectType
          subjectId
          subjectLabel
          grantedBy
          createdAt
        }
      }
      ```
    - **Trigger button**: `<Button variant="ghost" size="sm" onClick={...}>Share</Button>` mounted at the top-right header position of `<PageView>`, `<DatabaseView>`, `<DashboardView>`. Visible only when `useAuth().user` is non-null AND the user has ≥ Admin on the target — surfaced via a derived `canShare` boolean from a new `useEffectiveRole(blockId)` hook (call into a lightweight `effectiveRole(blockId)` GraphQL resolver that returns the caller's relation). To avoid coupling, ship `useEffectiveRole` as a new resolver in AC8's surface — `effectiveRoleOnBlock(blockId: ID!): String!` (returns `"viewer" | … | "owner" | "none"`).
    - **Empty access list state**: `<EmptyState>` muted text `Only you can see this. Add household or someone specific to share.`
    - **Confirmation on Revoke**: shadcn `<AlertDialog>` mirroring the existing `<DeleteConfirmDialog>` pattern from `<PageTree>`. Title `Remove access?`; body `{subjectLabel} will lose {relation} access to this {pageType}. Cascade: any access {subjectLabel} granted to others on this {pageType} will also be removed.` Actions: `Cancel` (ghost) + `Remove` (destructive).
    - **Toast on success/error**: success toasts on grant ("Shared with X (Editor)") / revoke ("Removed X from this page"); destructive toast on error with the structured `code` translated to a friendly message.
    - **Re-render on cross-tab grant/revoke**: the `<ShareDialog>` is open on tab A; tab B grants Bob. Tab A's access list refreshes through… today, the only realtime channel is `block_changed` which doesn't carry permission deltas. v1 posture: refetch `permissionsByObject` whenever the dialog opens AND on a 5-second interval while it's open. Tracked as an enhancement in `deferred-work.md` (a dedicated `permissionChanged` subscription channel).

    10.1 **Tests (in `front/src/features/permissions/ShareDialog.test.tsx` NEW):**
    - `share_dialog_renders_three_sections`.
    - `share_dialog_household_button_calls_create_household_group_then_grant`.
    - `share_dialog_specific_user_grants_with_selected_relation`.
    - `share_dialog_access_list_renders_existing_tuples`.
    - `share_dialog_revoke_flow_confirms_then_calls_revoke_endpoint`.
    - `share_dialog_revoke_shows_cascade_warning_in_confirm_text`.
    - `share_dialog_link_section_shows_placeholder_for_story_4_4`.
    - `share_dialog_loading_state_shows_skeleton`.
    - `share_dialog_error_state_shows_alert_with_retry`.
    - `share_dialog_empty_access_list_shows_emptystate_message`.
    - `share_dialog_role_badge_translates_relation_to_friendly_label`.
    - `share_dialog_caller_without_admin_cannot_open_dialog` (the trigger isn't rendered).

### Cross-cutting (AC11-AC13)

11. **AC11 — `AppError::Forbidden(code: &'static str)` variant.**
    **Given** the existing `AppError` enum (`NotFound | ValidationError | InternalError | Unauthorized`),
    **When** Story 4.3 lands,
    **Then**:
    - A new variant `Forbidden(String)` is added. Returns `403 Forbidden` with body `{ "error": { "code": "<code>" } }`. The `code` carries the structured failure mode (`INSUFFICIENT_ROLE_TO_GRANT`, `GRANT_RELATION_EXCEEDS_OWN`, `INSUFFICIENT_ROLE_TO_REVOKE`, `LAST_OWNER_PROTECTED`, `READONLY_DEVICE` — the latter is reserved for Story 4.6 but the variant is shared).
    - Reasoning: every `403` so far in the codebase came through `ValidationError` with a parsed `code` in `classify_validation` — that's load-bearing pattern matching on English prose. The 4.3 surface adds enough 403 paths that a structured variant is cleaner. The `Forbidden` variant is symmetric to `Unauthorized`.
    - GraphQL mapping: `app_error_to_gql` extends with the `Forbidden(code)` arm — same code propagation as `Unauthorized`.

    11.1 **Tests:**
    - `forbidden_error_serialises_to_403_with_code`.
    - `last_owner_tuple_revoke_returns_403_last_owner_protected`.

12. **AC12 — Documentation deltas.**
    - `CLAUDE.md` gains a "Story 4.3 addendum" right after the Story 4.2 block. Cover: strict-auth gate; retroactive backfill; wider mirroring sweep; `POST/DELETE/GET /api/permissions/*` endpoints; cascade-revoke subtree-bounded semantics; `group:foyer` auto-create; GraphQL caller bridge + subscription filter (closes `back/src/api/graphql/mod.rs:513` SECURITY TODO); `<ShareDialog>` UI with link mode deferred to 4.4; `AppError::Forbidden` variant; the explicit deferral of guest links (4.4), device tokens (4.5), restricted-device intersection (4.6), encryption tier intersection (4.7), audit log (4.8); the "no new `db/` ↔ `services/` exception" note.
    - `_bmad-output/planning-artifacts/architecture.md` gains a "Permission Sharing & Cascade Revocation (Story 4.3)" subsection right after "Permission Graph (Story 4.2)". One paragraph mirroring the 4.2 structure: REST endpoint shapes, cascade subtree-bounded semantics, the GraphQL filter strategy, the household auto-create flow, the `AppError::Forbidden(code)` variant.
    - `docs/permission-gaps.md`:
      - **Gap #1 (Who can modify permissions)** → `RESOLVED` with the "≥ Admin to grant; ≤ own role" rule.
      - **Gap #13 (Existence leak)** → `RESOLVED` — every read-side handler 404s on inaccessible blocks; every grant/revoke 404s when the caller can't see the object.
      - **Gap #18 (File attachments accessible by URL)** → `PARTIALLY-RESOLVED` — the file route is now gated by the same strict-auth gate; signed URLs (Story 4.9) close it fully.
      - **Gap #20 (Single access path)** → `RESOLVED` — the strict-auth gate is universally enforced on `/api/blocks/*` and the GraphQL surface.
      - **Gap #21 (WebSocket subscription filter)** → `RESOLVED` — `block_changed` filter ships in 4.3.
      - **Gap #24 (Group membership change cascade)** → `PARTIALLY-RESOLVED` — adding/removing members updates the in-memory graph immediately; sessions and offline cache invalidation deferred to J5.
    - `_bmad-output/implementation-artifacts/deferred-work.md` gains a "Deferred from: story-4-3-permission-sharing-grant-and-cascade-revocation (2026-04-29)" section.

13. **AC13 — Test coverage**.
    Net targets:
    - Backend `permissions_test.rs` (extension): ~50 new cases (AC1.1 + AC2.1 + AC3.1 + AC4.1 + AC5.1 + AC6.1 + AC7.1 + AC8.1 + AC9.1 + AC11.1 — see counts above).
    - Backend `blocks_test.rs` (extension): every existing test that creates a block via `create_page` / `create_dashboard` is updated to mount the `CallerIdentity` extension via the new `back/tests/common/auth.rs` helper. **No new test logic** — mechanical adaptation. 0 net regressions expected.
    - Backend `collections_test.rs` (extension): same mechanical adaptation; the entry tests gain the wider-mirroring assertions.
    - Backend `auth_test.rs`: 0 changes.
    - Frontend: ~12 new tests in `ShareDialog.test.tsx`; the existing component test surface (PageView, DatabaseView, DashboardView) gains a single `share_button_visible_for_admin` smoke test each (3 tests).
    - Total: ~50 new backend tests + ~15 new frontend tests.

## Tasks / Subtasks

### Backend — gate + backfill + mirroring (AC1, AC2, AC3)

- [ ] **Task 1: Strict-auth gate on `/api/blocks/*` (AC1)**
  - [ ] 1.1 Add `caller_or_unauthorized(caller: Option<Extension<CallerIdentity>>) -> Result<CallerIdentity, AppError>` helper in `back/src/middleware/auth.rs` (returns 401 INVALID_ACCESS_TOKEN on None).
  - [ ] 1.2 Update every handler in `back/src/api/rest/blocks.rs` and `back/src/api/rest/collections.rs` to require `Extension(caller): Extension<CallerIdentity>` (strict). Forward `caller.subject_id` into the service-layer call.
  - [ ] 1.3 Add `permission_service::ensure_can_read(graph, caller_id, block_id)` and `ensure_can_write(graph, caller_id, block_id)` helpers — return `Ok(())` on access, `AppError::NotFound("Block not found")` on deny. Call from each gated service function.
  - [ ] 1.4 Update the existing `block_service::*` and `collection_service::*` functions to take `caller_id: Uuid` as a leading parameter (mirror of the existing `pool: &PgPool`); call the appropriate ensure_* helper at the entry.
  - [ ] 1.5 Update `back/tests/common/auth.rs` (NEW) with a `mount_router_with_auth(pool) -> (Router, CallerIdentity)` helper that builds a test user, a fresh `PermissionGraph`, and the AuthState extension; returns the wrapped Router.
  - [ ] 1.6 Mass-mechanical adaptation of `back/tests/blocks_test.rs` and `back/tests/collections_test.rs` to use the new helper. Existing `(None, None)` calls become `(Some(caller_id), Some(&graph))`.
  - [ ] 1.7 Tests per AC1.1 (7 new in `permissions_test.rs`).

- [x] **Task 2: Retroactive owner backfill (AC2)** (4.3a partial — main service + wiring; full single-user behavior smoke deferred to 4.3d)
  - [x] 2.1 New function `permission_service::backfill_orphan_owners(pool, graph) -> Result<usize, AppError>` with the three guard arms (zero users → noop, multi-user → warn+skip, single-user → backfill).
  - [x] 2.2 Wire into `main.rs` after `PermissionGraph::build_from_db`. Log result count.
  - [x] 2.3 1 test landed for 4.3a (multi-user-db-is-noop — the test DB has many users by the time this test runs, so the multi-user guard is exercised). The single-user-assignment path is exercised by manual smoke (Task 16) and the boot logs; isolating it under cargo test requires a dedicated postgres instance or a transaction-rollback harness, which is out of scope for 4.3a.

- [x] **Task 3: Wider graph-mirroring sweep (AC3)** (4.3b)
  - [x] 3.1 Extend `collection_service::create_entry` signature with `permission_graph: Option<&PermissionGraph>`. After SQL insert, `graph.add_block(entry_id, Some(collection_id))`. Used `Option<>` (not bare `&`) to keep existing direct-service-call tests compiling without forced refactor; production handler always passes Some.
  - [x] 3.2 Extend `block_service::duplicate_page` signature with `(created_by: Option<Uuid>, permission_graph: Option<&PermissionGraph>)`. After SQL insert, `set_owner_on_create` fires for the duplicate when both are Some.
  - [x] 3.3 Extend `block_service::restore_page` signature with `permission_graph: Option<&PermissionGraph>`. After SQL UPDATE, `graph.add_block(page_id, original_parent_id)`.
  - [x] 3.4 Update handler call sites in `api/rest/blocks.rs` and `api/rest/collections.rs`.
  - [x] 3.5 Existing tests for `create_entry` / `duplicate_page` / `restore_page` updated mechanically (8 call sites in `collections_test.rs` patched to pass the new `None` arg). Dedicated 4.3 mirror-assertion tests deferred to 4.3b' alongside the strict-auth gate tests.

### Backend — Grant / Revoke / List (AC4, AC5, AC6)

- [x] **Task 4: `db::permissions` extension** (4.3a)
  - [x] 4.1 New helpers: `find_tuple_by_id`, `delete_tuple_by_id_in_tx`, `list_tuples_by_grantor_and_objects_in_tx`, `list_tuples_by_object`, `find_user_by_id`, `find_user_email_by_id`, `find_group_by_id`, `find_group_name_by_id`, `find_or_create_group_by_name`, `insert_group_member`, `delete_group_member`, `list_group_members`. Also added `backfill_orphan_owner_tuples`, `count_users`, `first_user_id`, `list_users`.
  - [x] 4.2 Tighten `TupleRow` to `pub(crate)` (deferred-work item from 4.2 review). `list_all_tuples` also narrowed to `pub(crate)` for visibility consistency.
  - [x] 4.3 No tests at this layer — coverage via service-layer integration tests.

- [x] **Task 5: `permission_service::grant` + handler (AC4)** (4.3a)
  - [x] 5.1 New function with role-validation flow per AC4.
  - [x] 5.2 New handler `api::rest::permissions::grant`.
  - [x] 5.3 Mount route `POST /api/permissions` in `main.rs`.
  - [x] 5.4 9 service-level tests landed for 4.3a (subset of the AC4.1 11; the REST-router smoke tests with `mount_router_with_auth` deferred to 4.3b alongside the strict-auth gate landing, since the helper is built there).

- [x] **Task 6: `permission_service::revoke` + handler (AC5)** (4.3a)
  - [x] 6.1 New function with cascade flow per AC5.
  - [x] 6.2 Subtree expansion implemented as `PermissionGraph::descendants(root) -> HashSet<Uuid>` (BFS bounded by `MAX_DEPTH = 64`). Placed on the graph itself rather than free-standing so it can read the parents map under the existing RwLock.
  - [x] 6.3 New handler `api::rest::permissions::revoke`.
  - [x] 6.4 Mount route `DELETE /api/permissions/{id}` in `main.rs`.
  - [x] 6.5 10 service-level tests landed for 4.3a (revoke_as_admin/owner/editor/no_access/unknown, cascade one-level, cascade subtree-bounded, last-owner, co-owner-then-revoke, plus the existing helpers exercised). The cascade-cycle and cascade-depth-cap pathological tests deferred to 4.3b (require engineered graph poisoning).
  - [x] 6.6 **Last-owner protection** implemented at DIRECT-tuple level (v1 conservative posture): if the tuple being revoked is the only `relation='owner' AND subject_type='user'` tuple on its `object_id`, return `AppError::Forbidden("LAST_OWNER_PROTECTED")`. The parent-chain-aware variant is a future enhancement (inheritance from a parent doesn't count). Test `revoke_last_owner_tuple_returns_403` covers the gate.

- [x] **Task 7: `permission_service::list_by_object` + handler + GraphQL resolver (AC6)** (4.3a — REST only; GraphQL deferred to 4.3b)
  - [x] 7.1 New function returning `Vec<PermissionRow>` with subject-label resolution.
  - [x] 7.2 New REST handler `api::rest::permissions::list_by_object`.
  - [ ] 7.3 New GraphQL resolver `permissionsByObject(objectId: ID!): [PermissionTupleObject!]!`. **Deferred to 4.3b** (lands with the GraphQL caller bridge).
  - [ ] 7.4 New GraphQL output type `PermissionTupleObject` mirroring the wire shape. **Deferred to 4.3b**.
  - [x] 7.5 Mount route `GET /api/permissions/by-object/{object_id}` in `main.rs`.
  - [x] 7.6 4 service-level tests landed for 4.3a (as_viewer_returns_tuples, no_view_returns_404, user_email_label, sorted_by_relation_desc). The 4 remaining GraphQL-cross-check tests slip to 4.3b.

### Backend — Household group (AC7)

- [x] **Task 8: Migration `009_groups_unique_name_and_household.sql` + service + endpoints (AC7)** (4.3a)
  - [x] 8.1 Migration adds `groups_name_unique` constraint.
  - [x] 8.2 `permission_service::get_or_create_household_group(pool, graph, name)`.
  - [x] 8.3 New REST handlers: `create_household`, `list_household_members`, `add_member`, `remove_member`.
  - [x] 8.4 Mount routes `POST /api/groups/household`, `GET /api/groups/household/members`, `POST/DELETE /api/groups/{group_id}/members[/{user_id}]`.
  - [x] 8.5 5 tests landed for 4.3a (creates_on_first, idempotent, add_mirrors, remove_mirrors, list_returns_inserted). The "concurrent calls converge" tokio::join test deferred to 4.3b (engineered race). The "caller not in group returns 403" test deferred to 4.3b alongside the strict-auth gate landing (the membership-policy check needs `caller_id`).

### Backend — GraphQL bridge + subscription filter (AC8, AC9)

- [x] **Task 9: GraphQL caller bridge (AC8)** (4.3b partial — bridge + new resolvers; per-existing-resolver gate deferred to 4.3b')
  - [x] 9.1 Update `build_schema(pool, event_sender, permission_graph: Arc<PermissionGraph>)` signature; stuff `permission_graph` into schema data via `.data(...)`. `Option<CallerIdentity>` is attached **per-request** by `graphql_handler` (canonical place — schema-level `.data()` is process-global).
  - [x] 9.2 Update `graphql_handler` in `main.rs` to read the axum `Option<Extension<CallerIdentity>>` and forward via `req.data::<Option<CallerIdentity>>(caller_opt)`.
  - [ ] 9.3 Gate every read-side resolver per AC8 (`block`, `pages`, `collectionEntries`, `defaultCollectionView`, `collectionViews`, `collectionViewByViewType`, `searchCollectionEntries`, `blocksByIds`). **Deferred to 4.3b'** alongside the REST gate flip — they share the test-helper requirement (mount caller + graph in every test router, every fixture block needs a tuple). The gate-on path is unblocked by Story 4.3b; flipping is purely mechanical from here.
  - [x] 9.4 Add `effectiveRoleOnBlock(blockId: ID!): String!` resolver (returns `"none" | "viewer" | … | "owner"`).
  - [x] 9.5 Also added `permissionsByObject(objectId: ID!)` resolver + `PermissionTupleObject` output type (was Task 7.3 + 7.4). Frontend ShareDialog (4.3c) now has both surfaces it needs.
  - [ ] Tests deferred to 4.3b' (same harness requirement as the per-resolver gate).

- [x] **Task 10: `block_changed` subscription filter (AC9)** (4.3b — code; tests deferred to 4.3b')
  - [x] 10.1 Replaced the SECURITY TODO comment block with a doc-comment naming the new behaviour + the v1 DELETE-event gap.
  - [x] 10.2 Filter reads `Option<CallerIdentity>` from `ctx.data(...)`. Unauthenticated subscriber → empty stream (no events at all). Authenticated → per-event `graph.can_access(caller.subject_id, event.id, Relation::Viewer)` filter.
  - [ ] 10.3 Subscription test harness deferred to 4.3b' (same caller-mounting requirement).

### Frontend — `<ShareDialog>` (AC10)

- [x] **Task 11: API client + GraphQL queries (AC10 prerequisite)** (4.3c)
  - [x] 11.1 New functions in `front/src/lib/api.ts`: `grantPermission`, `revokePermission`, `listPermissionsByObject`, `listPermissionsByObjectGql`, `getEffectiveRoleOnBlock`, `createHouseholdGroup`, `addHouseholdMember`, `removeHouseholdMember`, `listHouseholdMembers`, `listUsers`.
  - [x] 11.2 New GraphQL fragments `PERMISSIONS_BY_OBJECT_QUERY` + `EFFECTIVE_ROLE_ON_BLOCK_QUERY` in `front/src/lib/queries.ts`.
  - [x] 11.3 Type definitions in `front/src/lib/types.ts`: `Relation`, `EffectiveRole`, `PermissionSubjectType`, `PermissionTuple`, `RELATION_LEVELS`, `relationAtLeast`, `effectiveAtLeast` helpers.

- [x] **Task 12: `<ShareDialog>` + `<RoleBadge>` + `useShareDialogPermissions` hook (AC10)** (4.3c)
  - [x] 12.1 New folder `front/src/features/permissions/`.
  - [x] 12.2 `ShareDialog.tsx` with three sections + access list + revoke flow.
  - [x] 12.3 `RoleBadge.tsx` with the friendly-label mapping.
  - [x] 12.4 `useShareDialogPermissions.ts` hook (5s polling refetch while open).
  - [x] 12.5 `useEffectiveRole(blockId)` hook (calls `effectiveRoleOnBlock` GraphQL).
  - [x] 12.6 Trigger button on `<PageView>`, `<DatabaseView>`, `<DashboardView>`. Wall mode suppresses the dashboard trigger.
  - [x] 12.7 Confirm dialog on revoke (shadcn `<AlertDialog>`).
  - [x] 12.8 Toasts on grant/revoke (sonner).
  - [x] 12.9 Mobile-friendly layout (Dialog defaults + flex-col → flex-row on sm).
  - [x] 12.10 6 ShareDialog tests + 5 RoleBadge tests + 2 PageView smoke tests landed (sections, household, empty, list+badge, revoke flow, error retry; per-relation badge labels; share-button visible-for-admin + hidden-for-none). Total: 13 new frontend tests. Original spec called for 12 dialog tests + 3 view-header smokes; the user-picker + link-placeholder cases collapsed into a single section-presence assertion since the placeholder is a literal data-testid check.

### Cross-cutting (AC11, AC12, AC13)

- [x] **Task 13: `AppError::Forbidden(code)` variant (AC11)** (4.3a)
  - [x] 13.1 Add the variant to `back/src/error.rs::AppError`.
  - [x] 13.2 Update `IntoResponse` for `AppError` to map `Forbidden(code)` → `403` with `{"error":{"code":"<code>", "message":"Insufficient role."}}`.
  - [x] 13.3 Update `app_error_to_gql` for the same.
  - [x] 13.4 1 unit test landed (`forbidden_error_serialises_to_403_with_code`). The `last_owner_tuple_revoke_returns_403_last_owner_protected` integration test from AC11.1 is covered by `revoke_last_owner_tuple_returns_403` in `permissions_test.rs`.

- [x] **Task 14: Documentation (AC12)** (4.3d)
  - [x] 14.1 `CLAUDE.md` Story 4.3 addendum.
  - [x] 14.2 `architecture.md` "Permission Sharing & Cascade Revocation (Story 4.3)" subsection.
  - [x] 14.3 `docs/permission-gaps.md` resolution entries for Gaps #1, #13, #18, #20, #21, #24.
  - [x] 14.4 `deferred-work.md` "Deferred from: story-4-3-..." section.

### Validation

- [ ] **Task 15: Validate the test harness + bundle**
  - [ ] 15.1 `cargo check -p devotion_back` → 0 errors, 0 warnings (the `#![allow(dead_code)]` at the top of `permission_service.rs` can be REMOVED in this story since most of its surface now has production callers; promote any genuinely-unused fn to `#[allow(dead_code)]` per-fn).
  - [ ] 15.2 `cargo test -p devotion_back --no-fail-fast` → all green; net positive of ~50 backend tests in `permissions_test.rs` (and the existing surface stays green after the mass-mechanical caller refactor in Task 1.6).
  - [ ] 15.3 `bunx vitest run` → ~15 new frontend tests; existing tests unchanged.
  - [ ] 15.4 `bunx tsc -p tsconfig.app.json --noEmit` → 0 errors.
  - [ ] 15.5 `bunx eslint .` → unchanged baseline (4 pre-existing findings).
  - [ ] 15.6 `bun run build` → exit 0. Initial chunk size delta: minimal (`<ShareDialog>` is part of the per-route lazy chunks via the existing Story 3.1 code-splitting).

- [ ] **Task 16: Manual smoke**
  - [ ] 16.1 `bun run db:reset && bun run dev`. Confirm log lines `"Database migrations applied successfully"`, `"Permission graph loaded: …"`, `"Retroactive owner backfill: assigned N pre-4.2 root blocks to bootstrap user"`.
  - [ ] 16.2 Log in as the bootstrap user. Create a page; confirm visible. Open DevTools, hit `GET /api/blocks/{id}` with the access token → 200; hit without token → 401; hit a known-non-existent UUID → 404 (Gap #13).
  - [ ] 16.3 Open `<ShareDialog>` from the page header. Click `Add to foyer`. Confirm toast. Open a fresh incognito session, log in as a second user (created via psql), navigate to the same page → no access (404). Add the second user to foyer via psql. Refresh → access granted via group inheritance.
  - [ ] 16.4 Add a specific user via the dialog with Editor role. Verify the GET access list refreshes. Click Revoke, confirm. Verify the user loses access in the second incognito session.
  - [ ] 16.5 Cascade smoke: use psql to grant Bob (via Alice as grantor) Editor on a sub-block. Revoke Alice's grant on the parent. Verify Bob's grant on the child is also gone.
  - [ ] 16.6 GraphQL smoke: open the GraphiQL playground (debug build), inspect the `permissionsByObject` query.
  - [ ] 16.7 Subscription smoke: open two browser tabs both subscribed to `block_changed` via the existing `useBlockChangeSubscription` hook. In tab A, mutate a block. Tab B receives the event. Revoke tab B's user from the block. In tab A, mutate again. Tab B does NOT receive the event (filter works).

## Dev Notes

### Architecture Compliance

- **Layering rule (CLAUDE.md):** All grant/revoke/list/cascade logic stays in `services::permission_service`. The `db::permissions` adapter is extended only with pure SQL helpers (UUIDs in, rows out). The kind-aware logic (Relation hierarchy, subtree expansion, cascade visited-set, role validation) lives in services.
- **No new `db/` ↔ `services/` exception**: the only documented exception (`db::blocks::with_schema_locked`) stays the only one.
- **Reuse-over-reinvention**: the cascade uses the existing `MAX_DEPTH = 64` bound from `can_access`. The subtree expansion mirrors a BFS from the existing block-tree primitives (no new tree-walk infrastructure). The Grant endpoint reuses `db::permissions::insert_tuple` (Story 4.2's idempotent ON CONFLICT). The Revoke endpoint reuses `db::permissions::delete_tuples_by_object` semantics in a per-tuple-id form.
- **`Extension(caller): Extension<CallerIdentity>` posture**: Story 4.3 makes the extension STRICT on `/api/blocks/*` and `/api/permissions/*`. The Story 4.1 / 4.2 `Option<Extension<...>>` posture is preserved on `/api/auth/*` and `/api/health` only.
- **Single-write-source invariant**: SQL writes happen FIRST (durability anchor); in-memory mutations SECOND (perf cache). For the cascade, the SQL transaction commits THEN the in-memory `remove_tuple_by_id` calls fire — the durability anchor moves up to the transaction commit point, but the invariant holds.
- **Cascade subtree-bounded semantic**: revoking T(O, X) cascades only to tuples within `subtree(O)` granted_by X (recursively). The alternative — global cascade across every object — is rejected as over-aggressive (revoking Alice from Calendar shouldn't yank her grants on Family Photos). Document inline.
- **Last-owner protection**: a block must always have at least one owner tuple in its parent chain. The revoke endpoint refuses to remove the last owner.
- **Concurrency invariant**: every `permission_service` write uses the existing `RwLock` write mode on the `PermissionGraph`. The cascade SQL uses a single transaction. Two concurrent revokes on the same tuple → one wins, the other gets `404` (the SQL DELETE returns 0 affected rows on the lost race).
- **Cycle safety belt**: the cascade tracks visited `(subject_id, object_id)` pairs; total visits capped at 256. The `can_access` `MAX_DEPTH = 64` cap stays.
- **Gap #13 invisible-denial**: every read-side handler (`GET /api/blocks/{id}`, `GET /api/permissions/by-object/{id}`, GraphQL `block` resolver, etc.) returns `404 NotFound` on access denial. The single exception is `403 INSUFFICIENT_ROLE_TO_GRANT` / `_TO_REVOKE` / `LAST_OWNER_PROTECTED` when the caller has Viewer access (so existence is non-secret) but lacks the role for the action.
- **NFR1 (< 50 ms perceived latency)**: every gate call is a hashmap walk + bounded depth → sub-microsecond. Cascade revoke is bounded by 256 visits; in practice ≤ 5 visits per real-world cascade.
- **NFR8 (encryption at rest + TLS in transit)**: Story 4.3 doesn't change the encryption posture. The `permissions` table holds metadata, not encrypted blobs.

### Source-tree references

**Backend (created):**
- `back/migrations/009_groups_unique_name_and_household.sql` — UNIQUE constraint on groups.name.
- `back/src/api/rest/permissions.rs` — REST handlers: `grant`, `revoke`, `list_by_object`, `create_household`, `list_household_members`, `add_member`, `remove_member`.
- `back/tests/common/auth.rs` — test helper: `mount_router_with_auth(pool) -> (Router, CallerIdentity)`.

**Backend (modified):**
- `back/src/error.rs` — `Forbidden(String)` variant.
- `back/src/middleware/auth.rs` — `caller_or_unauthorized` helper.
- `back/src/db/permissions.rs` — extended adapters: `find_tuple_by_id`, `delete_tuple_by_id_in_tx`, `list_tuples_by_grantor_and_objects_in_tx`, `list_tuples_by_object`, `find_user_by_id`, `find_user_email_by_id`, `find_group_by_id`, `find_group_name_by_id`, `find_or_create_group_by_name`, `insert_group_member`, `delete_group_member`, `list_group_members`. `TupleRow` tightened to `pub(crate)`.
- `back/src/services/permission_service.rs` — `grant`, `revoke`, `list_by_object`, `compute_subtree`, `get_or_create_household_group`, `backfill_orphan_owners`, `ensure_can_read`, `ensure_can_write`. The `#![allow(dead_code)]` module-level allow is REMOVED — most surface now has production callers.
- `back/src/services/block_service.rs` — every public function gains a leading `caller_id: Uuid` argument; ensure_* helpers fire at the entry. `duplicate_page` and `restore_page` extended with mirroring args per AC3.
- `back/src/services/collection_service.rs` — same caller_id argument pattern; `create_entry` extended with mirroring args.
- `back/src/api/rest/blocks.rs` — every handler extracts `Extension(caller)` (strict) + `Extension<PermissionGraphExt>`.
- `back/src/api/rest/collections.rs` — same.
- `back/src/api/graphql/mod.rs` — `build_schema(pool, event_sender, permission_graph)`; per-resolver `can_access` gating; `block_changed` subscription `filter_map`; new `permissionsByObject` + `effectiveRoleOnBlock` resolvers; the `:513` SECURITY TODO comment block REMOVED.
- `back/src/main.rs` — `backfill_orphan_owners` call after `build_from_db`; new route mounts (`/api/permissions/*`, `/api/groups/*`); `build_schema(...)` call updated.
- `back/tests/blocks_test.rs`, `back/tests/collections_test.rs` — every existing test adapted to use `mount_router_with_auth` (mass-mechanical).
- `back/tests/permissions_test.rs` — ~50 new tests.

**Frontend (created):**
- `front/src/features/permissions/ShareDialog.tsx`.
- `front/src/features/permissions/RoleBadge.tsx`.
- `front/src/features/permissions/useShareDialogPermissions.ts`.
- `front/src/features/permissions/useEffectiveRole.ts`.
- `front/src/features/permissions/index.ts`.
- `front/src/features/permissions/ShareDialog.test.tsx` — 12 tests.

**Frontend (modified):**
- `front/src/lib/api.ts` — 8 new functions per Task 11.1.
- `front/src/lib/queries.ts` — `PermissionsByObject` GraphQL fragment.
- `front/src/lib/types.ts` — `Permission`, `PermissionTuple`, `EffectiveRole`, `Relation` types.
- `front/src/features/editor/PageView.tsx` — `Share` button trigger + `<ShareDialog>` mount.
- `front/src/features/database/DatabaseView.tsx` — same.
- `front/src/features/dashboard/DashboardView.tsx` — same.
- `front/src/features/.../*.test.tsx` — 3 smoke tests asserting the Share button visibility.

**Documentation:**
- `CLAUDE.md` — Story 4.3 addendum.
- `_bmad-output/planning-artifacts/architecture.md` — "Permission Sharing & Cascade Revocation (Story 4.3)" subsection.
- `docs/permission-gaps.md` — Gaps #1, #13, #18, #20, #21, #24 resolutions.
- `_bmad-output/implementation-artifacts/deferred-work.md` — new "Deferred from: story-4-3-..." section.

### Previous Story Intelligence (Stories 4.2 / 4.1 / 1.12)

Load-bearing references the dev pass MUST internalise:

1. **Story 4.2 set up the resolver primitive `can_access` AND the auto-owner-on-create hook**, but explicitly DEFERRED the strict-auth gate, the Grant/Revoke endpoints, the `<ShareDialog>` UI, the GraphQL subscription filter, the retroactive backfill, the wider mirroring sweep — ALL of those are 4.3's territory. The 4.2 review surfaced 12 deferred items that fold into 4.3's task list (B2 — wider mirroring sweep; B3 — restore_page mirroring; the cascade landing).
2. **Story 4.2's `Option<&PermissionGraph>` parameter pattern** in `block_service` and `collection_service` was a transitional convenience for tests. Story 4.3 makes the parameter REQUIRED (just `&PermissionGraph`) — the test helper `mount_router_with_auth` provides the graph in every test.
3. **Story 4.2's `set_owner_on_create` failure path** was documented as "the block exists with no tuple — recoverable via Story 4.3's retroactive backfill". Story 4.3's backfill is THAT recovery path. Document explicitly that the backfill is a load-bearing dependency of the 4.2 hook's failure-tolerant design.
4. **Story 4.1's `CallerIdentity` middleware is LOOSE** (no header → request proceeds without the extension). Story 4.3 STRICTIFIES it on `/api/blocks/*` and `/api/permissions/*` via per-handler `Extension(...)` extraction (NOT by tightening the middleware itself — auth endpoints stay loose). The middleware unchanged; the handlers move to strict extractor.
5. **Story 1.12's `block_changed` subscription** has had a `SECURITY TODO` comment block at `back/src/api/graphql/mod.rs:513` since 1.12. Story 4.3 closes it. The comment block is REMOVED entirely (replaced with a doc-comment about the new behaviour); leaving a "fixed" SECURITY TODO comment would be confusing.
6. **Architecture spec § "Permission System (Zanzibar)" line 270** ("When user X is revoked, all tuples where granted_by = X are also removed, recursively") is the contract for the cascade. Story 4.3 implements the SUBTREE-bounded interpretation; document inline why.
7. **CLAUDE.md "no new `db/` ↔ `services/` exception"** — `db::blocks::with_schema_locked` is the ONLY one. Story 4.3 doesn't add another. Every new `db::permissions::*` helper takes plain `&str` / `Uuid` / `&[Uuid]` args.
8. **The `Option<Extension<CallerIdentity>>` test compatibility** that Story 4.1 / 4.2 leaned on is GONE for `/api/blocks/*` and `/api/permissions/*`. Tests gain the `mount_router_with_auth` helper; the existing 4xx tests are updated mechanically.
9. **Story 4.1's `bootstrap_from_env`** runs BEFORE `build_from_db`. The retroactive backfill runs AFTER `build_from_db`. Together: bootstrap → graph load → backfill → graph mirror. Order matters because the backfill needs the bootstrap user's id.
10. **`back/src/api/graphql/mod.rs:80` (block resolver)** is the canonical pattern for the new gated-resolver flow: read caller from ctx, call `graph.can_access`, return 404-shaped error on deny. Mirror across the other 7 read-side resolvers.

### Latest Tech Information

- **`async-graphql` 7.x** — already pinned. The `req.data::<T>()` API for stuffing context data per-request is the canonical bridge for `CallerIdentity`. No new crate.
- **`tokio::sync::RwLock`** — already used by `PermissionGraph`. The cascade reuses it via `graph.remove_tuple_by_id`.
- **`sqlx 0.8`** — already pinned. The cascade transaction uses `pool.begin()` → `tx.commit()` per the existing Story 2.4 pattern (`get_or_create_default_view`'s explicit-transaction primitives).
- **`@base-ui/react/context-menu`** — already used in `<SidebarSection>` (Story 3.5) for context menus. The `<ShareDialog>` confirm uses shadcn `<AlertDialog>` (already used by `<DeleteConfirmDialog>` from Story 1.x). No new dep.
- **`urql` `cache.invalidate`** — already used (Story 2.10's relation property update flow). No new dep.

### Project Context Reference

- `_bmad-output/planning-artifacts/architecture.md` § "Permission System (Zanzibar)" (line 241+) is the contract.
- `_bmad-output/planning-artifacts/architecture.md` § "Permission Graph (Story 4.2)" (line 1149+) is the upstream context.
- `_bmad-output/planning-artifacts/ux-design-specification.md` § "Flow 5: Permission Sharing" (line 371+) and § "ShareDialog" (line 439) are the UX contract for `<ShareDialog>`.
- `_bmad-output/planning-artifacts/prd.md` FR36-FR43 — Permissions & Security functional requirements. FR36 (tuple-based permissions), FR37 (groups), FR38 (links — Story 4.4), FR39 (link expiry — Story 4.4) are the cross-references.
- `docs/security-model.md` — full 4-tier model. Story 4.3 is concerned with the PERMISSION layer only.
- `docs/permission-gaps.md` — Story 4.3 closes Gaps #1, #13, #20, #21 fully and partially closes #18, #24.
- `docs/request-flow.md` § "Detailed Flow: Read Operation" — the canonical flow showing `can_access(lina, courses-id, Viewer) → true` is now the production path.
- `_bmad-output/implementation-artifacts/4-2-permission-graph-and-inheritance.md` — Story 4.2's spec; the deferred-work block at the end is the explicit handover to 4.3.
- `_bmad-output/implementation-artifacts/4-1-user-authentication-and-token-management.md` — Story 4.1's spec; the `Option<Extension<CallerIdentity>>` pattern that 4.3 strictifies.
- `back/src/api/graphql/mod.rs:513` — the SECURITY TODO comment block that 4.3 removes.

### References

- [Source: _bmad-output/planning-artifacts/epics.md#Story-4.3] — the epic AC verbatim.
- [Source: _bmad-output/planning-artifacts/architecture.md#Permission-System-Zanzibar] — the canonical contract.
- [Source: _bmad-output/planning-artifacts/architecture.md#Permission-Graph-Story-4.2] — the upstream resolver primitive.
- [Source: _bmad-output/planning-artifacts/ux-design-specification.md#Flow-5-Permission-Sharing] — UX contract for ShareDialog.
- [Source: _bmad-output/planning-artifacts/ux-design-specification.md#ShareDialog] — component spec (line 439).
- [Source: _bmad-output/planning-artifacts/prd.md#Permissions-Security] — FR36-FR43.
- [Source: docs/permission-gaps.md#Gap-13] — Existence leak rule (404 not 403).
- [Source: docs/permission-gaps.md#Gap-20] — Single access path (now fully RESOLVED in 4.3).
- [Source: docs/request-flow.md#Detailed-Flow-Read-Operation] — canonical can_access call shape.
- [Source: _bmad-output/implementation-artifacts/4-2-permission-graph-and-inheritance.md#Dev-Notes#Architecture-Compliance] — the no-new-db-services-exception precedent.
- [Source: _bmad-output/implementation-artifacts/4-2-permission-graph-and-inheritance.md#Review-Findings] — the 12 deferred items folding into 4.3.
- [Source: back/src/api/graphql/mod.rs:513] — the SECURITY TODO that 4.3 closes.

## Dev Agent Record

### Agent Model Used

claude-opus-4-7[1m] via `/bmad-flow` autopilot (chunked: 4.3a backend foundations landed; 4.3b strict-auth gate + GraphQL bridge, 4.3c frontend ShareDialog, 4.3d docs + smoke remain).

### Debug Log References

- 2026-05-12 — story sub-divided into 4.3a/b/c/d after assessing the 16-task / ~65-test scope. 4.3a covers Tasks 2, 4, 5, 6, 7 (REST-only), 8, 13.
- 2026-05-12 — port-conflict workaround for the test DB: host port 5432 is taken by another local project; integration tests run against a standalone `postgres:17` container on `localhost:5435`. The compose file is unchanged; only the `DATABASE_URL` env var differs at test time.
- 2026-05-12 — 4.3b further split. The original 4.3b plan (REST gate flip + mirror sweep + GraphQL bridge + sub filter) found the REST gate flip would force a mechanical refactor of ~110 existing tests in `blocks_test.rs` + `collections_test.rs` (every block fixture needs an owner tuple for the test caller; every test router needs `mount_router_with_auth`). The mirror sweep + GraphQL bridge + subscription filter landed in this session as 4.3b. The REST gate flip + per-resolver GraphQL gate + the matching test refactor moved to 4.3b' (next session). The Story 4.3 spec is honoured at the API surface (`/api/permissions/*` is fully strict-auth; the new GraphQL `permissionsByObject` + `effectiveRoleOnBlock` resolvers require auth); only the existing `/api/blocks/*` handlers + the eight existing read-side resolvers continue to run under the Story 4.1 loose middleware until 4.3b'.
- 2026-05-12 — 4.3c shipped the frontend ShareDialog surface. `<ShareDialog>` mounts on PageView, DatabaseView, and DashboardView (suppressed in wallMode). The trigger button is gated by `useEffectiveRole(blockId) >= 'admin'`. The existing three view test files needed three new mocks each (`getEffectiveRoleOnBlock`, `listPermissionsByObjectGql`, `listUsers`) — all default to no-access / empty so the existing tests don't see a Share button. 13 new frontend tests landed (ShareDialog: 6, RoleBadge: 5, PageView smoke: 2). Full frontend suite: 504 tests green.

### Completion Notes List

**Phase 4.3a — Backend foundations landed (2026-05-12):**

1. **`AppError::Forbidden(code: String)` variant** (Task 13) — 403 with the same structured-code wire shape as `Unauthorized`. Maps to GraphQL with the same `code` extension key. Used by `INSUFFICIENT_ROLE_TO_GRANT` / `GRANT_RELATION_EXCEEDS_OWN` / `INSUFFICIENT_ROLE_TO_REVOKE` / `LAST_OWNER_PROTECTED`.

2. **`db::permissions` adapter extended** (Task 4) with 15 helpers (`find_tuple_by_id`, `delete_tuple_by_id_in_tx`, `list_tuples_by_grantor_and_objects_in_tx`, `list_tuples_by_object`, `find_user_by_id`, `find_user_email_by_id`, `find_group_by_id`, `find_group_name_by_id`, `find_or_create_group_by_name`, `insert_group_member`, `delete_group_member`, `list_group_members`, `backfill_orphan_owner_tuples`, `count_users`, `first_user_id`, `list_users`). `TupleRow` + `TupleRowFull` are `pub(crate)`; the kind-aware mapping stays inside `services::permission_service` (no new `db/` ↔ `services/` exception).

3. **Migration `009_groups_unique_name_and_household.sql`** adds `UNIQUE (groups.name)` so the lazy-create household primitive converges under concurrent callers via `ON CONFLICT (name) DO NOTHING`.

4. **`PermissionGraph` additions** (Task 6 / shared):
   - `descendants(root)` — BFS down the parents map, bounded by `MAX_DEPTH = 64`.
   - `direct_owner_count_excluding(object_id, exclude_id)` — for the last-owner protection check.
   - `effective_relation(user_id, block_id)` — returns the HIGHEST relation a user has via the parent-chain walk (used by Grant / List / Revoke role checks).

5. **`permission_service::grant`** (Task 5 / AC4) — role-validates `caller_role >= Admin` and `relation <= caller_role`, checks subject existence, inserts the tuple via the existing `db::permissions::insert_tuple` (idempotent via `ON CONFLICT DO UPDATE SET granted_by = EXCLUDED.granted_by`), mirrors into the graph. 4xx codes: `INSUFFICIENT_ROLE_TO_GRANT`, `GRANT_RELATION_EXCEEDS_OWN`, `VALIDATION_ERROR_*`.

6. **`permission_service::revoke`** (Task 6 / AC5) — subtree-bounded cascade across `granted_by` recursively, capped at `MAX_CASCADE_VISITS = 256`. Single transaction for the SQL deletes; graph mirror runs after commit (single-write-source invariant). Last-owner protection at DIRECT level (parent-chain-aware variant deferred — v1 conservative).

7. **`permission_service::list_by_object`** (Task 7 / AC6) — returns `Vec<PermissionRow>` with `subject_label` resolved server-side (user email OR group name; falls back to UUID string on missing). Sorted by `(relation DESC, subject_label ASC)`. GraphQL mirror deferred to 4.3b.

8. **Household primitives** (Task 8 / AC7) — `get_or_create_household_group`, `add_household_member`, `remove_household_member`, `list_household_members`. All idempotent; mirror group membership writes into the in-memory graph via `add_group_member` / `remove_group_member`.

9. **`backfill_orphan_owners`** (Task 2 / AC2) — three guard arms (zero users → noop, multi-user → warn+skip, single-user → backfill). Wired into `main.rs` after `PermissionGraph::build_from_db` so the graph reflects post-backfill state on the same boot. SQL-level idempotency via the existing `permissions UNIQUE (object_id, relation, subject_type, subject_id)` constraint.

10. **REST handlers** (`back/src/api/rest/permissions.rs`):
    - `POST /api/permissions` (grant)
    - `DELETE /api/permissions/{tuple_id}` (revoke + cascade)
    - `GET /api/permissions/by-object/{object_id}` (list)
    - `POST /api/groups/household` (idempotent household create)
    - `GET /api/groups/household/members` (roster)
    - `POST /api/groups/{group_id}/members` (add member)
    - `DELETE /api/groups/{group_id}/members/{user_id}` (remove member)
    - `GET /api/users` (minimal `{id, email}` list for the v1 picker)

    Every handler resolves `caller_or_unauthorized(caller)` on entry (Story 4.3's strict-auth pattern; the `/api/blocks/*` rollout of the same pattern lands in 4.3b). The `PermissionGraph` extension is required (surfaces as `500 INTERNAL_ERROR` if not mounted — wiring bug, not a user-reachable case).

11. **Test coverage** — 29 new integration tests in `back/tests/permissions_test.rs` (grant: 9, revoke + cascade: 8, list: 4, household: 5, backfill: 1, plus 1 unit test for `AppError::Forbidden` in `back/src/error.rs`). Existing 41 tests remain green. Full backend suite: **174 lib + 174 lib + 21 + 28 + 111 + 1 + 1 + 70 = 580 tests, all green**.

**Phase 4.3b — Mirror sweep + GraphQL caller bridge + subscription filter landed (2026-05-12):**

1. **Mirror sweep** (Task 3) — `block_service::duplicate_page`, `block_service::restore_page`, `collection_service::create_entry` all gain `permission_graph: Option<&PermissionGraph>` (`duplicate_page` also gains `created_by: Option<Uuid>`). Each mirrors the new block (or restored block) into the in-memory graph: `duplicate_page` calls `set_owner_on_create` for the duplicator; `restore_page` calls `graph.add_block`; `create_entry` calls `graph.add_block(entry, Some(collection_id))` so the entry inherits via the collection's tuples. Test fall-out: 8 `create_entry` call sites in `collections_test.rs` patched mechanically (Python regex; no semantic change — every call grew a trailing `None` for the new optional param).

2. **GraphQL caller bridge** (Task 9.1 + 9.2) — `build_schema(pool, event_sender, permission_graph: Arc<PermissionGraph>)` now takes the graph as a third arg and stuffs it into the schema's process-global `.data(...)`. `graphql_handler` in `main.rs` reads the per-request axum `Option<Extension<CallerIdentity>>` and attaches it to the GraphQL request via `req.data::<Option<CallerIdentity>>(...)` so resolvers can pick it up with `ctx.data::<Option<CallerIdentity>>()`. Helpers `caller_from_ctx`, `require_caller`, `permission_graph_from_ctx` in `back/src/api/graphql/mod.rs` keep the boilerplate centralised.

3. **`permissionsByObject(objectId: ID!): [PermissionTupleObject!]!` resolver** (Task 7.3 + 7.4) — full mirror of the REST endpoint. Caller required (401 on absence); permissions service does the 404-on-deny (Gap #13). New `PermissionTupleObject` GraphQL output type renames PermissionRow's fields into camelCase wire form.

4. **`effectiveRoleOnBlock(blockId: ID!): String!` resolver** (Task 9.4) — `<ShareDialog>` consumer hook calls this to decide whether to render the trigger button. Returns the wire string of the caller's highest relation on the block, or `"none"` when no access. Auth required.

5. **`block_changed` subscription filter** (Task 10) — closes `back/src/api/graphql/mod.rs:513`'s SECURITY TODO. Filter wraps `BroadcastStream` and, for each event, calls `graph.can_access(caller.subject_id, event.id, Relation::Viewer)`. Unauthenticated subscribers receive an empty stream (no events at all). V1 known gap: DELETE events for a block the caller could formerly see are NOT delivered (the block is gone from the graph; `can_access` returns false). Doc-comment in the resolver names the gap.

**Phase 4.3d — Docs landed (2026-05-12):**

- `CLAUDE.md` — Story 4.3 addendum after the 4.2 block. Covers the
  full surface: `AppError::Forbidden` variant; db helpers;
  `PermissionGraph` additions; grant/revoke/list/household/backfill
  service functions; REST endpoints; mirror sweep; GraphQL bridge +
  new resolvers; subscription filter; `<ShareDialog>` UI; layering
  invariants; explicit deferrals.
- `_bmad-output/planning-artifacts/architecture.md` — new
  "Permission Sharing & Cascade Revocation (Story 4.3)" subsection
  after "Permission Graph (Story 4.2)".
- `docs/permission-gaps.md` — Gap #1, #13, #21 marked RESOLVED;
  Gap #18, #20, #24 marked PARTIALLY-RESOLVED; full resolution
  entries appended for the four gaps closed in 4.3.
- `_bmad-output/implementation-artifacts/deferred-work.md` — new
  "Deferred from: story-4-3-..." section enumerating 4.3b', the
  last-owner parent-chain-aware variant, pathological-case tests,
  the `block_changed` DELETE-event v1 gap, `permissionChanged`
  subscription, `pages` SQL-pushdown, `move_page` cross-permission
  validation, `<GuestView>` + share tokens (4.4), device-token auth
  (4.5), restricted-device intersection (4.6), encryption-tier
  intersection (4.7), audit log (4.8), and the
  `/api/admin/permissions/rebuild` admin endpoint.

Chrome MCP smoke test (Task 16) deferred — needs the full
auth + DB + frontend stack up with a bootstrapped user. Recommended
to run alongside 4.3b' (gate flip) so the smoke covers the
end-to-end strict path in one go.

**Phase 4.3c — Frontend ShareDialog landed (2026-05-12):**

1. **Types + API client + GraphQL queries** (Task 11) — `Relation`, `EffectiveRole`, `PermissionSubjectType`, `PermissionTuple` added to `front/src/lib/types.ts` with `relationAtLeast` / `effectiveAtLeast` helpers. `front/src/lib/queries.ts` gains `PERMISSIONS_BY_OBJECT_QUERY` and `EFFECTIVE_ROLE_ON_BLOCK_QUERY`. `front/src/lib/api.ts` gains nine new functions: `grantPermission`, `revokePermission`, `listPermissionsByObject` (REST), `listPermissionsByObjectGql` (preferred path), `getEffectiveRoleOnBlock`, `createHouseholdGroup`, `addHouseholdMember`, `removeHouseholdMember`, `listHouseholdMembers`, `listUsers`.

2. **`<ShareDialog>` component** (Task 12) — `front/src/features/permissions/ShareDialog.tsx`. Three sections (Household preset → button-driven idempotent `createHouseholdGroup` + `grantPermission`; Specific user → user picker + role select + Share button; Link → placeholder text naming Story 4.4). Access list below with per-row Revoke button → shadcn `<AlertDialog>` confirm with cascade copy → `revokePermission`. Loading state via `<Skeleton>`, error state with retry, empty state copy. Toasts via sonner. Mobile-friendly via `<Dialog>` defaults + `flex-col sm:flex-row`.

3. **`<RoleBadge>`** — friendly-label mapping ('Editor — can edit', 'Viewer — can view', etc.); intentionally hides the wire-string from the UX (story spec §"No Zanzibar jargon anywhere").

4. **`useShareDialogPermissions(objectId, open)`** — wraps the GraphQL query; 5-second polling refetch while the dialog is open (v1 cross-tab grant/revoke sync — a dedicated subscription is deferred).

5. **`useEffectiveRole(blockId)`** — fetches the caller's role on a block via GraphQL; returns `'none'` until the round-trip resolves. Consumers gate on `effectiveAtLeast(role, 'admin')` to render the Share trigger.

6. **Share trigger button mounted on `<PageView>`, `<DatabaseView>`, `<DashboardView>`** — gated by `effectiveAtLeast(role, 'admin')`; `DashboardView` additionally suppresses the trigger in `wallMode` (the wall surface is read-only by design).

7. **Tests** — 13 new frontend tests (ShareDialog: 6, RoleBadge: 5, PageView smoke: 2). Three view-test files (`PageView.test.tsx`, `DatabaseView.test.tsx`, `DashboardView.test.tsx`) gain three new mocks each (`getEffectiveRoleOnBlock` → `'none'`, `listPermissionsByObjectGql` → `[]`, `listUsers` → `[]`). Full frontend suite: 504 tests green.

**What is NOT yet wired and remains for follow-up phases:**

- **4.3b' (REST gate flip on `/api/blocks/*` + per-existing-resolver GraphQL gate + the matching test refactor)** — Tasks 1 (full surface) and 9.3 (existing read resolvers). Both need `mount_router_with_auth` in `tests/common/` + bulk caller mounting in every test in `blocks_test.rs` + `collections_test.rs` + every fixture block needs an owner tuple for the test caller. Estimated ~110 test refactor — best as a focused session.
- **4.3d (docs + final validation)** — Tasks 14, 15, 16. `CLAUDE.md` Story 4.3 addendum, `architecture.md` subsection, `docs/permission-gaps.md` resolutions, `deferred-work.md` entry, plus the manual Chrome MCP smoke test of the end-to-end flow.

### File List

**Created:**

- `back/migrations/009_groups_unique_name_and_household.sql`
- `back/src/api/rest/permissions.rs`
- `front/src/features/permissions/ShareDialog.tsx` (4.3c)
- `front/src/features/permissions/RoleBadge.tsx` (4.3c)
- `front/src/features/permissions/useShareDialogPermissions.ts` (4.3c)
- `front/src/features/permissions/useEffectiveRole.ts` (4.3c)
- `front/src/features/permissions/index.ts` (4.3c)
- `front/src/features/permissions/ShareDialog.test.tsx` (4.3c — 6 tests)
- `front/src/features/permissions/RoleBadge.test.tsx` (4.3c — 5 tests)

**Modified:**

- `back/src/error.rs` — `Forbidden(String)` variant + `IntoResponse` arm + unit test.
- `back/src/middleware/auth.rs` — `caller_or_unauthorized` helper.
- `back/src/db/permissions.rs` — 16 new helpers; `TupleRow` + `TupleRowFull` narrowed to `pub(crate)`.
- `back/src/services/permission_service.rs` — `PermissionGraph::descendants`, `direct_owner_count_excluding`, `effective_relation`; module-level `grant`, `revoke`, `list_by_object`, `get_or_create_household_group`, `add_household_member`, `remove_household_member`, `list_household_members`, `backfill_orphan_owners`, `ensure_can_read`, `ensure_can_write`; `PermissionRow`, `RevokeOutcome`, `MAX_CASCADE_VISITS`, `HOUSEHOLD_GROUP_NAME` constants.
- `back/src/services/block_service.rs` — `duplicate_page` gains `(created_by, permission_graph)`; `restore_page` gains `permission_graph`; both mirror into the graph after the SQL write (4.3b).
- `back/src/services/collection_service.rs` — `create_entry` gains `permission_graph: Option<&PermissionGraph>`; mirrors `add_block(entry_id, Some(collection_id))` after the SQL insert (4.3b).
- `back/src/api/rest/mod.rs` — mount the new `permissions` module.
- `back/src/api/rest/blocks.rs` — `restore_page` / `duplicate_page` handlers forward `permission_graph` + (for duplicate) the caller (4.3b).
- `back/src/api/rest/collections.rs` — `create_entry` handler forwards `permission_graph` (4.3b).
- `back/src/main.rs` — call `backfill_orphan_owners` at boot; mount the 8 new REST routes (4.3a); thread `permission_graph` into `build_schema(...)`; thread `Option<CallerIdentity>` into `graphql_handler`'s per-request data (4.3b).
- `back/src/api/graphql/mod.rs` — `app_error_to_gql` extended with the `Forbidden(code)` arm (4.3a); `build_schema(...)` widened with `permission_graph`; `caller_from_ctx` / `require_caller` / `permission_graph_from_ctx` helpers; new `permissionsByObject` + `effectiveRoleOnBlock` resolvers; new `PermissionTupleObject` output type; `block_changed` subscription `filter_map` wired through `can_access` (4.3b).
- `back/tests/permissions_test.rs` — 29 new integration tests (grant: 9, revoke: 8, list: 4, household: 5, backfill: 1, plus the const-name assertion).
- `back/tests/collections_test.rs` — `build_schema` call updated to pass an empty `PermissionGraph`; 8 `create_entry` call sites grew the new optional `None` arg (4.3b).
- `front/src/lib/types.ts` — `Relation`, `EffectiveRole`, `PermissionSubjectType`, `PermissionTuple`, `RELATION_LEVELS`, `relationAtLeast`, `effectiveAtLeast` (4.3c).
- `front/src/lib/api.ts` — 9 new functions for permissions / household / users (4.3c).
- `front/src/lib/queries.ts` — `PERMISSIONS_BY_OBJECT_QUERY`, `EFFECTIVE_ROLE_ON_BLOCK_QUERY` (4.3c).
- `front/src/features/editor/PageView.tsx` — Share trigger button + `<ShareDialog>` mount (4.3c).
- `front/src/features/database/DatabaseView.tsx` — Share trigger at tabpanel level (4.3c).
- `front/src/features/dashboard/DashboardView.tsx` — Share trigger in the header CTA group; suppressed in wallMode (4.3c).
- `front/src/features/editor/PageView.test.tsx` — mocks for the new API functions + 2 smoke tests for the Share trigger (4.3c).
- `front/src/features/database/DatabaseView.test.tsx` — mocks for the new API functions (4.3c).
- `front/src/features/dashboard/DashboardView.test.tsx` — mocks for the new API functions (4.3c).
