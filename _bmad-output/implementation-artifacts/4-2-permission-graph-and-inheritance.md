# Story 4.2: Permission Graph & Inheritance

Status: done

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As **the Devotion backend**,
I want **an in-memory Zanzibar-style permission graph that mirrors the `permissions` + `groups` + `group_members` + `blocks.parent_id` tables, exposes a sub-millisecond `can_access(user_id, block_id, required_relation)` resolver that walks the parent chain (owner ≥ admin ≥ editor ≥ commenter ≥ viewer), resolves group memberships, and is kept in sync via incremental updates from the service layer (grant / revoke / block create / move / soft-delete) — so future stories can gate any handler on a single function call instead of N round-trips per request**,
so that **Story 4.3 (Sharing — Grant & Cascade Revocation), Story 4.4 (Guest links), Story 4.5/4.6 (Devices), Story 4.7 (Encryption tier intersection), and the eventual `/api/blocks/*` strict-auth gate all have a *foundation primitive* to call. Story 4.1 shipped the auth half (CallerIdentity middleware loose by default). Story 4.2 ships the permission half (graph + resolver). Story 4.3 is the first story that actually GRANTS permissions through the UI and consumes both halves at the handler edge.**

This is the **second-most-foundational story of Epic 4** (Story 4.1 was the most). The architecture spec at `_bmad-output/planning-artifacts/architecture.md:241-272` defines the contract verbatim — Story 4.2 implements it. The permission gaps registry at `docs/permission-gaps.md` lists 24 known gaps gated on this graph existing; resolving any of them in subsequent stories REQUIRES the primitive shipped here.

**The single most important architectural choice in 4.2**: the in-memory `PermissionGraph` is the **canonical resolver source of truth at runtime**, but it is rebuildable from PostgreSQL at any time. Service-layer hooks keep it in sync incrementally for hot-path latency; the rebuild path is the recovery valve when the in-memory state is suspected of drift (boot, test setup, future admin "rebuild" command). This dual posture mirrors Story 4.1's loose-vs-strict-middleware split: the foundation supports both modes; subsequent stories pick the right one per call site.

What this story MUST close in one pass:

- **Backend `permissions` + `groups` + `group_members` tables** (migration `008_create_permissions_and_groups.sql`) with the architecture-spec'd shape. The `permissions` table has the canonical Zanzibar tuple columns (`object_type`, `object_id`, `relation`, `subject_type`, `subject_id`, `granted_by`, `created_at`) plus a synthetic `id UUID PK` for revoke-by-id. A `UNIQUE (object_id, relation, subject_type, subject_id)` constraint prevents duplicate tuples (a user accidentally re-granting the same role is a no-op). Indexes cover (a) by-object lookup (the hot path during `can_access`), (b) by-subject lookup (Story 4.3's "what does this user have access to?" surface), and (c) by-granted_by (Story 4.3's cascade revocation). The `groups` + `group_members` tables ship empty-but-present so the resolver's group-resolution arm is exercisable end-to-end in 4.2's own tests; a "create group" UI is OUT OF SCOPE (Story 4.3 territory).

- **`back/src/services/permission_service.rs` — the canonical resolver module.** Defines:
  - `Relation` enum (`Owner`, `Admin`, `Editor`, `Commenter`, `Viewer`) with `Ord` so `>=` is the hierarchy check (`Owner > Admin > Editor > Commenter > Viewer`).
  - `PermissionSubjectType` enum (`User`, `Group`) — distinct from `services::auth::SubjectType` (which has `User`, `Device`, `Guest` for `CallerIdentity`). `Device` permissions don't exist in the tuple model (a device is constrained by `allowed_databases` in `CallerIdentity`, not by tuples); `Guest` permissions are scope-encoded in the share token, not the tuple table. Documenting the split avoids the "why two SubjectType enums?" question.
  - `PermissionTuple` struct with the architecture-spec fields: `relation`, `subject_type`, `subject_id`, `granted_by`.
  - `PermissionGraph` struct holding `parents: HashMap<Uuid, Option<Uuid>>`, `tuples: HashMap<Uuid, Vec<PermissionTuple>>`, and `groups: HashMap<Uuid, HashSet<Uuid>>`. The graph is wrapped in an internal `RwLock` so reads are concurrent and writes are exclusive; the public surface exposes `Arc<PermissionGraph>` for cheap clone-into-`Extension`.
  - `pub async fn build_from_db(pool: &PgPool) -> Result<PermissionGraph, AppError>` — the canonical builder. Runs three reads: (1) `SELECT id, parent_id FROM blocks WHERE alive = true`, (2) `SELECT object_id, relation, subject_type, subject_id, granted_by FROM permissions`, (3) `SELECT group_id, user_id FROM group_members`. Populates the three maps. Used at boot AND in tests' fresh-graph fixtures.
  - `pub fn can_access(&self, user_id: Uuid, block_id: Uuid, required: Relation) -> bool` — the hot-path resolver. Walks the parent chain from `block_id` upward; at each step, scans tuples for a `User` match on `user_id` OR a `Group` match where `user_id ∈ groups[group_id]`; if any match has `tuple.relation >= required`, return true. Stops at the first match OR when `parents[current] == None` (root). Bounded depth: hard cap at 64 levels with a `tracing::warn!` if hit (paranoia against a future bug introducing a parent cycle; the bound is generous — Devotion's deepest tree today is 5-6 levels).
  - `pub fn add_tuple(&self, t: PermissionTuple, object_id: Uuid)`, `remove_tuple_by_id(&self, tuple_id: Uuid, object_id: Uuid, t: PermissionTuple)`, `add_block(&self, block_id: Uuid, parent_id: Option<Uuid>)`, `set_block_parent(&self, block_id: Uuid, new_parent_id: Option<Uuid>)`, `remove_block(&self, block_id: Uuid)`, `add_group_member(&self, group_id: Uuid, user_id: Uuid)`, `remove_group_member(&self, group_id: Uuid, user_id: Uuid)` — the incremental-update API. Each takes `&self` (interior mutability via the internal lock) and returns `()` (idempotent on duplicate operations — adding a tuple that already exists is a no-op).

- **DB-layer adapter `back/src/db/permissions.rs`** (mirroring the `db/blocks.rs` pattern). Surface:
  - `pub async fn list_all_tuples(pool: &PgPool) -> Result<Vec<(Uuid, Uuid, Relation, PermissionSubjectType, Uuid, Option<Uuid>)>, AppError>` — used by the graph builder.
  - `pub async fn list_block_parent_pairs(pool: &PgPool) -> Result<Vec<(Uuid, Option<Uuid>)>, AppError>` — used by the graph builder.
  - `pub async fn list_group_memberships(pool: &PgPool) -> Result<Vec<(Uuid, Uuid)>, AppError>` — used by the graph builder.
  - `pub async fn insert_tuple(pool: &PgPool, object_id: Uuid, relation: Relation, subject_type: PermissionSubjectType, subject_id: Uuid, granted_by: Option<Uuid>) -> Result<Uuid, AppError>` — returns the inserted tuple's `id`. Uses `INSERT ... ON CONFLICT (object_id, relation, subject_type, subject_id) DO UPDATE SET granted_by = EXCLUDED.granted_by RETURNING id` so re-grants are idempotent (the `granted_by` field is updated to the latest grantor for cascade-revocation accuracy).
  - **Layering rule preserved**: `db/permissions.rs` is a pure SQL adapter. The kind-aware logic (Relation hierarchy comparison, group resolution) lives in `services/permission_service.rs`. The single CLAUDE.md exception (`db::blocks::with_schema_locked`) is NOT extended; no new `db/` ↔ `services/` exception is introduced here.

- **Boot wiring in `back/src/main.rs`**. After `bootstrap_from_env` and before mounting routes:
  ```rust
  let permission_graph = std::sync::Arc::new(
      services::permission_service::PermissionGraph::build_from_db(&pool).await?
  );
  ```
  Mount as `axum::Extension(permission_graph)` BEFORE the auth_state extension (so handlers can read both). Loose posture preserved: handlers extract `Option<Extension<Arc<PermissionGraph>>>` if they need to mutate the graph (Story 4.3's grant/revoke handlers); for 4.2's auto-owner-on-create hook, the block_service mutator takes the graph as a regular parameter (no extension extraction inside the service — services are extension-agnostic per the existing pattern).

- **Auto-owner-on-create hook in `block_service`**. Story 4.1's loose middleware means `created_by` is `None` for every block today; once 4.3 lands the strict-auth gate on `/api/blocks/*`, `created_by` will be `Some(caller.subject_id)` on every write. Story 4.2 PRE-WIRES the hook so 4.3 inherits a working primitive:
  - `block_service::create_page` / `create_dashboard` / (collection-side) `collection_service::create_database` get a new `created_by: Option<Uuid>` parameter. Defaulted to `None` at every existing call site (handlers + tests) so the diff is compile-time safe.
  - Inside each: after the `db::blocks::create_block` insert, if `created_by` is `Some(user_id)` AND the `permission_graph` parameter is also `Some(graph)`, call `permission_service::set_owner_on_create(pool, graph, block_id, user_id).await?`. The helper INSERTs an `owner` tuple AND calls `graph.add_tuple(...)` AND calls `graph.add_block(block_id, parent_id)` — all three mutations atomic from the caller's POV (the SQL INSERT and the in-memory adds are sequential; if the SQL INSERT fails the in-memory state is untouched; if the in-memory mutation fails the SQL row stays — but the in-memory ops cannot fail with our types, so this is theoretical).
  - For 4.2's tests: a new `permission_service::create_page_with_owner(pool, graph, user_id)` wrapper helper is the convenience entry point that bundles all three (block insert + tuple insert + graph mutation). Story 4.3's grant handler will call the same lower-level primitives.
  - The handlers (`api::rest::blocks::create_page` etc.) are extended to extract `Option<Extension<CallerIdentity>>` and `Option<Extension<Arc<PermissionGraph>>>` and pass them through. When BOTH are `Some`, the owner tuple is created. Otherwise (the loose / test path), the block is created with no tuple — same behaviour as today.

- **`block_service::move_page` hook**. After the existing `move_page` SQL succeeds, if a `permission_graph` is provided, call `graph.set_block_parent(block_id, new_parent_id)`. Same loose-vs-strict posture: parameter is `Option<&Arc<PermissionGraph>>`, handlers pass `Some(...)` in production via the Extension. **CRITICAL for inheritance correctness**: a block that moves under a new parent inherits the new parent's tuples; the previous parent's tuples no longer apply. The graph mutation must happen INSIDE the same critical section as the SQL UPDATE so a concurrent `can_access` either sees the old-parent answer or the new-parent answer, never an inconsistent in-between state. Implementation: the in-memory `set_block_parent` happens AFTER the SQL UPDATE returns; reads against the graph during the UPDATE see the old parent (acceptable — eventual consistency on the order of microseconds). A linearisable design is overkill for v1.

- **`block_service::permanent_delete_block` hook**. After permanent deletion, call `graph.remove_block(block_id)`. The `permissions` table also needs cleanup: a `DELETE FROM permissions WHERE object_id = $1` cascade. (DB-level CASCADE FK on `permissions.object_id REFERENCES blocks(id) ON DELETE CASCADE` is the correct posture, BUT `blocks.id` does not currently take part in any FK and re-modelling it now is out of scope; the explicit `DELETE` in the service layer is the right v1 posture.)

- **Soft-delete (move-to-trash) does NOT remove the block from the graph.** A user must still be able to `restore_page` from their trash; their `owner` tuple stays valid the whole time. The graph keeps the parent edge; `can_access` traversal still works on a soft-deleted block (the upstream caller decides whether to surface trash items). This matches the existing `alive = true` filter at the data-access layer (trash queries explicitly select `alive = false`).

- **No frontend changes in 4.2.** The graph is purely a backend primitive. Story 4.3 ships the `<ShareDialog>` UI that calls `POST /api/permissions` (a new endpoint Story 4.3 introduces) and reads `GET /api/permissions/by-object/:id` to render the current access list. Story 4.2 leaves `front/` untouched.

- **No per-endpoint strict-auth gate on `/api/blocks/*`.** Story 4.1's deferred-work block named Story 4.2 as the home for this gate, BUT the load-bearing dependency is the GRANT primitive — without a way for a logged-in user to GRANT themselves access to existing blocks, gating reads/writes on `can_access` would render the existing UI unusable (every page would 404 because no tuples exist for any user). Story 4.3 ships Grant + Sharing + cascade revoke and is the natural home for the gate. Story 4.2's contribution is the *enabler*: the resolver primitive plus the auto-owner-on-create hook so that once 4.3 wires Grant, every NEW block automatically has its creator as owner. Existing pre-4.2 blocks (created during Stories 1.x-3.x) will be retroactively assigned to the bootstrap user via a one-time migration in Story 4.3's scope. This deferral is documented in `deferred-work.md` AND the AC11 note below.

- **Group resolution is correct but groups themselves are unpopulated in 4.2.** The `groups` and `group_members` tables exist; the `can_access` resolver correctly walks `tuples` whose `subject_type = 'group'` and resolves to user membership via `groups` map; tests cover both populated-group and empty-group cases. The "household group" auto-creation (the architecture's `group:foyer` from `docs/request-flow.md:73`) is OUT OF SCOPE — Story 4.3 / 4.5 will introduce it (groups are how multi-user households share the kitchen calendar; that's a 4.3+ surface).

- **Cascade revocation is OUT OF SCOPE.** The `granted_by` column is populated, the by-`granted_by` index exists, the architecture spec's "revoking user X removes all tuples where granted_by = X recursively" rule is documented in 4.3's spec. Story 4.2 does NOT ship the recursive cascade; it ships only the data-shape that makes it possible.

What 4.2 deliberately does **NOT** do (each item below is a `deferred-work.md` entry):

- **No `<ShareDialog>` / no `<PermissionManager>` / no `POST /api/permissions` / no `DELETE /api/permissions/:id`** — Story 4.3 ships the full grant + revoke + cascade + UI surface.
- **No GraphQL `permissionsByObject` query** — Story 4.3's surface.
- **No per-endpoint strict-auth gate on `/api/blocks/*`** (read or write) — Story 4.3 wires the gate at the production main.rs Router level.
- **No retroactive permission backfill for pre-4.2 blocks** — Story 4.3's migration assigns existing blocks to the bootstrap user as `owner`.
- **No GraphQL subscription permission filtering** — `back/src/api/graphql/mod.rs:513` SECURITY TODO stays open until Story 4.3 (which has the can_access primitive AND the per-handler integration to wire it).
- **No `CallerIdentity::Device` arm + device permission intersection** — Story 4.6 owns the `User ∩ Device ∩ Encryption` math.
- **No `CallerIdentity::Guest` arm + guest scope check** — Story 4.4 owns scoped_blocks resolution.
- **No encryption-tier intersection** — Story 4.7 owns it.
- **No audit logging of permission changes** — Story 4.8 owns the audit log.
- **No "Recompute graph" admin endpoint** — the graph rebuilds at boot; if drift is suspected, restart the backend. A live `/api/admin/permissions/rebuild` endpoint can ship later.
- **No PostgreSQL LISTEN/NOTIFY for cross-process graph sync** — single backend instance per deployment today; multi-instance sync is deferred to the offline / multi-device milestone (J5).

The Story 4.1 patterns are the load-bearing references for the BOOT-LEVEL initialisation discipline (mirror: build the graph after migrations + bootstrap, before mounting routes), the `Arc<...>` Extension pattern (mirror of `AuthState`), the `Option<...>` defaulting on existing tests (mirror of `Option<Extension<CallerIdentity>>`), and the explicit deferred-work block at the end.

## Acceptance Criteria

Numbered, **Given/When/Then** style. Each maps 1:1 to a Task.

### Backend — schema (AC1)

1. **AC1 — `permissions` + `groups` + `group_members` tables ship via migration `008_create_permissions_and_groups.sql`.**
   **Given** the existing migration sequence (`001_create_blocks.sql` … `007_create_users_and_sessions.sql`),
   **When** Story 4.2 lands,
   **Then**:
   - A new file `back/migrations/008_create_permissions_and_groups.sql` adds:
     ```sql
     CREATE TABLE permissions (
       id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
       object_type   TEXT NOT NULL,
       object_id     UUID NOT NULL,
       relation      TEXT NOT NULL,
       subject_type  TEXT NOT NULL,
       subject_id    UUID NOT NULL,
       granted_by    UUID,
       created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
       UNIQUE (object_id, relation, subject_type, subject_id)
     );
     CREATE INDEX permissions_object_id_idx     ON permissions(object_id);
     CREATE INDEX permissions_subject_idx       ON permissions(subject_type, subject_id);
     CREATE INDEX permissions_granted_by_idx    ON permissions(granted_by) WHERE granted_by IS NOT NULL;

     CREATE TABLE groups (
       id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
       name        TEXT NOT NULL,
       created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
     );

     CREATE TABLE group_members (
       group_id    UUID NOT NULL REFERENCES groups(id) ON DELETE CASCADE,
       user_id     UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
       added_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
       PRIMARY KEY (group_id, user_id)
     );
     CREATE INDEX group_members_user_idx ON group_members(user_id);
     ```
   - The `relation` column is a free-form `TEXT` (not a Postgres `ENUM`) so future stories can introduce new roles without a schema migration. The Rust-side `Relation` enum is the wire-side enforcer; bad strings on read are a runtime error logged + skipped (defence-in-depth — the architecture spec is the source of truth).
   - `subject_type` is `TEXT` for the same reason; `'user'` and `'group'` are the only two values the resolver recognises in 4.2.
   - The `UNIQUE (object_id, relation, subject_type, subject_id)` constraint prevents duplicate tuples; a user re-granting the same role to the same subject is a no-op (handled via `ON CONFLICT DO UPDATE` on `granted_by` only — see AC2).
   - `permissions.object_id` is NOT a foreign key to `blocks(id)`. Reasoning: the architecture spec's `object_type` column allows future extension to non-block objects (e.g. `object_type='view'` for view-level permissions). Pinning a FK to `blocks` would break that. The trade-off is that orphaned tuples can exist if a block is permanently deleted without the service-layer cascade — Task 6 closes that with the explicit `DELETE FROM permissions WHERE object_id = $1` in `permanent_delete_block`.

   1.1 **Tests (NEW in `back/tests/permissions_test.rs`):**
   - `migration_008_creates_permissions_and_groups_tables` — runs all 8 migrations on a fresh pool, asserts the three tables exist with the expected columns.
   - `permissions_unique_constraint_holds` — inserts two tuples with the same `(object_id, relation, subject_type, subject_id)` → second fails with `UniqueViolation`.

### Backend — `permission_service::PermissionGraph` (AC2-AC7)

2. **AC2 — `Relation` + `PermissionSubjectType` + `PermissionTuple` types.**
   **Given** the architecture spec's hierarchy (`owner > admin > editor > commenter > viewer`),
   **When** Story 4.2 lands,
   **Then**:
   - A new file `back/src/services/permission_service.rs` defines:
     ```rust
     #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
     pub enum Relation {
         Viewer = 0,      // explicit numeric values pin the Ord behaviour
         Commenter = 1,
         Editor = 2,
         Admin = 3,
         Owner = 4,
     }

     impl Relation {
         pub fn as_wire_str(&self) -> &'static str { /* "viewer", ... */ }
         pub fn from_wire_str(s: &str) -> Option<Relation> { /* "viewer" -> Viewer, ... */ }
     }

     #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
     pub enum PermissionSubjectType { User, Group }

     impl PermissionSubjectType {
         pub fn as_wire_str(&self) -> &'static str { /* "user" | "group" */ }
         pub fn from_wire_str(s: &str) -> Option<PermissionSubjectType> { ... }
     }

     #[derive(Debug, Clone)]
     pub struct PermissionTuple {
         pub id: Uuid,
         pub relation: Relation,
         pub subject_type: PermissionSubjectType,
         pub subject_id: Uuid,
         pub granted_by: Option<Uuid>,
     }
     ```
   - `Relation`'s `Ord` derive uses the numeric backing so `Owner > Admin > Editor > Commenter > Viewer` is the natural `>=` semantics. Tests gate this explicitly (`assert!(Relation::Owner > Relation::Editor)`).
   - The wire-string round-trip (`as_wire_str` ↔ `from_wire_str`) is the canonical lower-case form (`"viewer"`, `"commenter"`, `"editor"`, `"admin"`, `"owner"`). This is the format stored in the `permissions.relation` column AND emitted by future Story 4.3 GraphQL queries.

   2.1 **Tests:**
   - `relation_ord_owner_gt_admin_gt_editor_gt_commenter_gt_viewer`.
   - `relation_wire_str_round_trip` for all 5 variants.
   - `relation_from_wire_str_unknown_returns_none`.
   - `permission_subject_type_wire_str_round_trip`.

3. **AC3 — `PermissionGraph::build_from_db` loads the canonical state.**
   **Given** a populated DB with N blocks, M permission tuples, K group members,
   **When** `PermissionGraph::build_from_db(&pool).await` runs,
   **Then**:
   - The function performs three SQL reads:
     1. `SELECT id, parent_id FROM blocks WHERE alive = true` — feeds the `parents` map.
     2. `SELECT id, object_id, relation, subject_type, subject_id, granted_by FROM permissions` — feeds the `tuples` map.
     3. `SELECT group_id, user_id FROM group_members` — feeds the `groups` map.
   - Tuples whose `relation` is unrecognised by `Relation::from_wire_str` are SKIPPED with a `tracing::warn!` (defence-in-depth — a future schema-version mismatch shouldn't crash the boot path). Same for unrecognised `subject_type`.
   - Soft-deleted blocks (`alive = false`) are NOT in the parents map. The implication: a `can_access` call against a trashed block id walks "upward" from a non-existent node and returns `false` immediately — that's acceptable (trash-restore goes through `block_service::restore_page` which adds the node back via `graph.add_block` after the SQL succeeds).
   - The build is idempotent — calling `build_from_db` twice in a row on the same DB returns two independent `PermissionGraph` values with identical contents.

   3.1 **Tests:**
   - `build_from_db_empty_db_returns_empty_graph`.
   - `build_from_db_populates_parents_from_alive_blocks_only`.
   - `build_from_db_populates_tuples` (insert 3 tuples → graph has 3 entries under the right object_ids).
   - `build_from_db_skips_tuples_with_unknown_relation` (insert a row with `relation = 'phantom'` → graph has 0 tuples + warning logged).
   - `build_from_db_populates_group_memberships`.

4. **AC4 — `PermissionGraph::can_access` walks the parent chain.**
   **Given** a graph with blocks `parent → child → grandchild`, a tuple `(parent, owner, user, alice)`,
   **When** `graph.can_access(alice, grandchild, Relation::Viewer)` is called,
   **Then**:
   - The resolver returns `true`. The walk is: grandchild has no tuple → look at parents[grandchild] = child → child has no tuple → parents[child] = parent → parent has `(owner, user, alice)` → owner ≥ viewer → match.
   - **Hierarchy check**: the matching tuple's `relation` is compared with `>=` against the required relation. `Relation::Owner >= Relation::Viewer` is true; `Relation::Viewer >= Relation::Editor` is false.
   - **No match → false**: a user with no matching tuple anywhere in the parent chain returns `false`. **Same return value semantics** as the architecture spec's note on Gap #13 (existence leak): the resolver returns a boolean; the caller decides whether to surface 404 (recommended for Devotion's invisible-denial posture) or 403.
   - **Self-match wins over inherited-match**: if a child has its own tuple (e.g. `(child, viewer, user, alice)`) AND the parent has a higher tuple (e.g. `(parent, owner, user, alice)`), the resolver returns true on the FIRST match found at the child level — the `>=` check at the child's `Viewer` against a `required = Viewer` succeeds, no need to walk further. This is purely a perf optimisation; correctness is identical (the parent's higher tuple would also match, just at a higher walk depth).
   - **Bounded depth**: the resolver caps at `MAX_DEPTH = 64` levels. If the cap is hit, log `tracing::warn!("can_access depth cap hit for block {block_id}")` and return false. This defends against a future bug introducing a parent cycle (the architecture forbids cycles in the block tree, but the safety belt is cheap).
   - **Group resolution**: if a tuple has `subject_type = Group`, the resolver checks whether `user_id ∈ self.groups[tuple.subject_id]`. A miss is treated as no-match (continue walking). A hit AND `tuple.relation >= required` returns true.

   4.1 **Tests:**
   - `can_access_direct_match_returns_true`.
   - `can_access_inherited_from_parent_returns_true`.
   - `can_access_inherited_through_two_levels_returns_true`.
   - `can_access_no_tuple_anywhere_returns_false`.
   - `can_access_required_relation_higher_than_granted_returns_false` (e.g. user has Viewer; required is Editor).
   - `can_access_required_relation_lower_than_granted_returns_true` (Owner satisfies Viewer requirement).
   - `can_access_through_group_membership_returns_true`.
   - `can_access_through_group_with_user_not_a_member_returns_false`.
   - `can_access_self_match_short_circuits_walk` (tuple at the leaf wins; parent tuple isn't even reached — observable by adding an instrumented "walk-counter" assertion).
   - `can_access_at_root_with_no_match_returns_false` (parent chain terminates with `None`).
   - `can_access_depth_cap_hit_returns_false_and_warns` (engineer-built cyclic graph via the in-memory mutator API; verifies the safety belt).

5. **AC5 — `PermissionGraph` incremental update API.**
   **Given** the live graph in production,
   **When** a service-layer mutation occurs (block created, block moved, block permanently deleted, tuple added, tuple removed, group member added, group member removed),
   **Then**:
   - The graph exposes:
     ```rust
     impl PermissionGraph {
         pub fn add_block(&self, block_id: Uuid, parent_id: Option<Uuid>);
         pub fn set_block_parent(&self, block_id: Uuid, new_parent_id: Option<Uuid>);
         pub fn remove_block(&self, block_id: Uuid);
         pub fn add_tuple(&self, object_id: Uuid, t: PermissionTuple);
         pub fn remove_tuple_by_id(&self, tuple_id: Uuid);
         pub fn add_group_member(&self, group_id: Uuid, user_id: Uuid);
         pub fn remove_group_member(&self, group_id: Uuid, user_id: Uuid);
     }
     ```
   - All mutators take `&self` (interior mutability via the internal `RwLock`). All are idempotent on duplicate operations:
     - `add_block` on an existing id replaces the parent (so `add_block(id, parent)` doubles as `set_block_parent`; the latter is a clearer name at call sites).
     - `add_tuple` on an existing `(object_id, relation, subject_type, subject_id)` replaces the previous PermissionTuple (`granted_by` may have changed).
     - `remove_block` / `remove_tuple_by_id` / `remove_group_member` on a missing key is a no-op.
   - Mutators are thread-safe: the internal lock is acquired in write mode; readers (`can_access`) wait. Production load is bounded by the rate of write mutations (1-10/s during normal use), so the lock contention is negligible.
   - **Ordering note**: in the service-layer hooks, the SQL write happens FIRST (durability) and the graph mutation SECOND (perf). If the SQL write fails, the graph is untouched. If the graph mutation fails (which it cannot, given the lock-based design), the SQL row stays — operational drift to be detected on the next boot's `build_from_db`.

   5.1 **Tests:**
   - `add_block_inserts_into_parents_map`.
   - `add_block_with_existing_id_replaces_parent` (acts as set_block_parent).
   - `set_block_parent_updates_parent_pointer` (parameter alias test).
   - `remove_block_drops_from_parents_and_tuples`.
   - `add_tuple_inserts_under_object_id`.
   - `add_tuple_with_existing_object_relation_subject_replaces_granted_by`.
   - `remove_tuple_by_id_removes_only_that_tuple`.
   - `remove_tuple_by_id_unknown_id_is_noop`.
   - `add_group_member_then_can_access_via_group_returns_true`.
   - `remove_group_member_then_can_access_via_group_returns_false`.

6. **AC6 — `set_owner_on_create` SQL + graph mutation.**
   **Given** a freshly created block `block_id` with parent `parent_id` (or None) and a creator `user_id`,
   **When** `permission_service::set_owner_on_create(pool, &graph, block_id, parent_id, user_id).await` is called,
   **Then**:
   - The function:
     1. Inserts `(object_type='block', object_id=block_id, relation='owner', subject_type='user', subject_id=user_id, granted_by=user_id)` via `db::permissions::insert_tuple`. The `granted_by = user_id` is the canonical "self-grant" semantic for owner-on-create (a user becomes their own grantor).
     2. Calls `graph.add_block(block_id, parent_id)`.
     3. Calls `graph.add_tuple(block_id, PermissionTuple { id: returned_uuid, relation: Owner, subject_type: User, subject_id: user_id, granted_by: Some(user_id) })`.
   - The SQL INSERT uses `ON CONFLICT (object_id, relation, subject_type, subject_id) DO UPDATE SET granted_by = EXCLUDED.granted_by RETURNING id`, so calling `set_owner_on_create` twice for the same `(block_id, user_id)` is idempotent (the row stays, `granted_by` updates, `RETURNING id` gives back the SAME id both times).
   - On SQL failure, returns `Err` and the graph is untouched (durability before perf).

   6.1 **Tests:**
   - `set_owner_on_create_inserts_tuple_and_updates_graph`.
   - `set_owner_on_create_idempotent_on_duplicate_call`.
   - `set_owner_on_create_makes_can_access_true_for_owner`.
   - `set_owner_on_create_grants_inheritance_to_children` (create parent owner-tuple → create child without tuple → can_access(user, child, Editor) is true via parent chain).

7. **AC7 — service-layer hooks wire the graph into block lifecycle.**
   **Given** the existing `block_service::create_page`, `create_dashboard`, `move_page`, `permanent_delete_block` (and `collection_service::create_database`),
   **When** Story 4.2 lands,
   **Then**:
   - `create_page`, `create_dashboard`, `create_database` all gain two new optional parameters: `created_by: Option<Uuid>` and `permission_graph: Option<&Arc<PermissionGraph>>`. Default value at every existing call site (handlers + tests) is `(None, None)` so no test breaks.
   - When BOTH parameters are `Some`, the service calls `permission_service::set_owner_on_create` AFTER the block insert. If the call fails, the block insert is NOT rolled back (the block exists with no owner tuple — recoverable on boot via `build_from_db` showing a tuple-less block, which Story 4.3's retroactive backfill addresses). A `tracing::error!` logs the failure for ops visibility.
   - `move_page` gains a single `permission_graph: Option<&Arc<PermissionGraph>>` parameter. When `Some`, after the SQL UPDATE returns, the service calls `graph.set_block_parent(block_id, new_parent_id)`.
   - `permanent_delete_block` gains a single `permission_graph: Option<&Arc<PermissionGraph>>` parameter. When `Some`, after the SQL DELETE returns, the service calls `graph.remove_block(block_id)` AND issues a separate `DELETE FROM permissions WHERE object_id = $1` to drop orphaned tuples.
   - The handlers (`api::rest::blocks::create_page` etc.) extract `Option<Extension<CallerIdentity>>` and `Option<Extension<Arc<PermissionGraph>>>` and forward both:
     ```rust
     let created_by = caller.as_ref().map(|c| c.subject_id);
     block_service::create_page(&pool, created_by, permission_graph.as_deref()).await
     ```
   - With the loose middleware (no Bearer token), `caller` is None → `created_by` is None → no owner tuple. Existing tests continue to pass without modification.
   - With a Bearer token attached (Story 4.3+ flows), `caller` is Some(user) → owner tuple is created, graph is updated, the graph reflects the new ownership for any subsequent `can_access`.

   7.1 **Tests:**
   - `create_page_with_no_caller_creates_block_without_tuple` (existing posture preserved).
   - `create_page_with_caller_creates_block_and_owner_tuple`.
   - `create_dashboard_with_caller_creates_owner_tuple`.
   - `create_database_with_caller_creates_owner_tuple`.
   - `move_page_with_graph_updates_parent_pointer` (verifies inheritance changes after the move — pre-move the child can_access via OLD parent's tuple; post-move via NEW parent's tuple).
   - `permanent_delete_block_with_graph_removes_block_and_drops_tuples` (verifies both the in-memory drop AND the SQL `DELETE FROM permissions WHERE object_id`).

### Backend — boot wiring (AC8)

8. **AC8 — `PermissionGraph` mounted in `main.rs` after boot.**
   **Given** the existing boot sequence (config → pool → migrations → bootstrap → auth_state → routes),
   **When** Story 4.2 lands,
   **Then**:
   - In `back/src/main.rs`, after `bootstrap_from_env` and after `resolve_hmac_key` but before mounting routes:
     ```rust
     let permission_graph = std::sync::Arc::new(
         services::permission_service::PermissionGraph::build_from_db(&pool).await
             .map_err(|e| format!("permission graph load failed: {e:?}"))?
     );
     ```
   - Mounted as `axum::Extension(permission_graph.clone())` AFTER the auth_state extension layer.
   - On boot failure (DB unavailable mid-build), the backend exits with a clear error message — the graph is required for any future strict-auth flow.
   - The graph is ALSO required for the auto-owner-on-create hook to work in production. Without it, the loose path is taken (no tuples ever inserted on creation).

   8.1 **Tests:**
   - `boot_builds_permission_graph_from_db_with_three_blocks` — integration test in `permissions_test.rs` that seeds 3 blocks + 2 tuples, calls `build_from_db`, asserts the graph has the expected shape.
   - No production-server integration test for "boot succeeds end-to-end" (the existing `health_test.rs` already covers that surface; adding the graph build path implicitly).

### Cross-cutting (AC9-AC11)

9. **AC9 — Documentation deltas.**
   - `CLAUDE.md` gains a "Story 4.2 addendum" right after the Story 4.1 block. Cover: `permissions` + `groups` + `group_members` migration; `Relation` enum hierarchy; `PermissionGraph` build-from-db + `can_access` walk; incremental update API; `set_owner_on_create` hook; the Option-wired hook posture so existing tests remain green; the explicit deferral of strict-auth gate, ShareDialog, cascade revocation, retroactive backfill (all to Story 4.3); the "no new `db/` ↔ `services/` exception" note.
   - `_bmad-output/planning-artifacts/architecture.md` gains a "Permission Graph (Story 4.2)" subsection right after the "User authentication (Story 4.1)" subsection. One paragraph mirroring the 4.1 structure: schema decisions (free-form `relation` TEXT, no FK on `object_id`), in-memory graph backed by RwLock, parent-chain walk with bounded depth, group resolution, incremental updates from service hooks, the loose-vs-strict-graph-extension posture (handlers extract `Option<Extension<...>>`, services take `Option<&Arc<...>>`).
   - `docs/permission-gaps.md` gains a "Resolved Gap" entry under the "Resolved Gaps" section: **Gap #20 — Single access path enforces permissions identically (Tauri vs HTTP)**. This is partially closed by Story 4.2's resolver (the resolver is a single function called from anywhere); fully closed once Story 4.3 wires the strict gate at every handler. Status: **PARTIALLY-RESOLVED**.
   - `_bmad-output/implementation-artifacts/deferred-work.md` gains a "Deferred from: story-4-2-permission-graph-and-inheritance (2026-04-29)" section with these entries:
     - **Per-endpoint strict-auth gate on `/api/blocks/*`** (Story 4.3 — paired with Grant + cascade revoke).
     - **Retroactive permission backfill for pre-4.2 blocks** (Story 4.3 migration: assign existing alive blocks to bootstrap user as `owner`).
     - **`<ShareDialog>` UI + `POST /api/permissions` + `DELETE /api/permissions/{id}` + cascade revoke** (Story 4.3).
     - **GraphQL `permissionsByObject(object_id)` query** (Story 4.3).
     - **GraphQL subscription permission filtering** (closes `back/src/api/graphql/mod.rs:513` SECURITY TODO — Story 4.3 territory).
     - **`CallerIdentity::Device` ∩ Permissions intersection** (Story 4.6).
     - **`CallerIdentity::Guest` scoped_blocks resolution** (Story 4.4).
     - **Encryption tier intersection** (Story 4.7).
     - **Audit logging of permission changes** (Story 4.8).
     - **Live `/api/admin/permissions/rebuild` endpoint** for ops drift recovery without restart (post-4.x polish).
     - **Multi-instance graph sync via PostgreSQL LISTEN/NOTIFY** (J5 offline / multi-device milestone).
     - **`groups` UI + auto-creation of `group:foyer` for households** (Story 4.3 / 4.5).
     - **Cycle detection in graph mutators** (today the depth cap is a safety belt; a structural validation could refuse cycle-introducing parent updates at write time).
     - **`object_type='view'` permissions** (per-view ACL — schema is ready, no UI today).

   9.1 **Tests (cross-cutting):**
   - No automated test gates documentation deltas; review checklist verifies they exist.

10. **AC10 — `back/src/lib.rs` re-exports.**
    - `pub mod services;` already exists; the new `services::permission_service` module is auto-discoverable.
    - `pub mod db;` already exists; the new `db::permissions` module is auto-discoverable.
    - The `back/src/services/mod.rs` and `back/src/db/mod.rs` need explicit `pub mod permission_service;` / `pub mod permissions;` lines added.

11. **AC11 — Test coverage**.
    Net targets:
    - Backend (`back/tests/permissions_test.rs` NEW): ~30 cases (1.1 + 2.1 + 3.1 + 4.1 + 5.1 + 6.1 + 7.1 + 8.1).
    - Backend `auth_test.rs` (extension): 0 new — Story 4.1's coverage stays as-is.
    - Backend `blocks_test.rs` (extension): 0 new — the loose path through the new optional parameters is implicitly covered (existing tests pass `(None, None)` and assert no behaviour change).
    - Backend `collections_test.rs` (extension): 0 new — same loose-path posture.
    - Frontend: 0 new (no UI in 4.2).
    - Total: ~30 new backend tests, 0 new frontend tests.

## Tasks / Subtasks

### Backend — schema (AC1)

- [x] **Task 1: Migration `008_create_permissions_and_groups.sql` (AC1)**
  - [x] 1.1 Create the migration file with the schema verbatim from AC1 (3 tables + 4 indexes + the UNIQUE constraint on permissions).
  - [x] 1.2 First test in `back/tests/permissions_test.rs` asserts the migration runs cleanly on a fresh pool (`migration_008_creates_permissions_and_groups_tables`).
  - [x] 1.3 Second test asserts the UNIQUE constraint holds (`permissions_unique_constraint_holds`).

### Backend — `permission_service` (AC2-AC6)

- [x] **Task 2: `Relation` + `PermissionSubjectType` + `PermissionTuple` types (AC2)**
  - [x] 2.1 New file `back/src/services/permission_service.rs`. Define the three types per AC2.
  - [x] 2.2 Add `pub mod permission_service;` to `back/src/services/mod.rs`.
  - [x] 2.3 Wire-string round-trip helpers and `Ord` derive.
  - [x] 2.4 Four tests per AC2.1.

- [x] **Task 3: `db::permissions` adapter (AC3 prerequisite)**
  - [x] 3.1 New file `back/src/db/permissions.rs` with `list_all_tuples`, `list_block_parent_pairs`, `list_group_memberships`, `insert_tuple`, `delete_tuples_by_object`.
  - [x] 3.2 Add `pub mod permissions;` to `back/src/db/mod.rs`.
  - [x] 3.3 `insert_tuple` uses `ON CONFLICT (object_id, relation, subject_type, subject_id) DO UPDATE SET granted_by = EXCLUDED.granted_by RETURNING id`.
  - [x] 3.4 No tests at this layer — coverage via `permission_service` integration tests.

- [x] **Task 4: `PermissionGraph::build_from_db` + `can_access` (AC3, AC4)**
  - [x] 4.1 Add the `PermissionGraph` struct with `RwLock<PermissionGraphInner>`. The inner state holds the three `HashMap`s.
  - [x] 4.2 `build_from_db` runs the three reads via the `db::permissions` adapter + `db::blocks::list_page_tree`-equivalent query for parent pairs (use a new `db::blocks::list_alive_block_parent_pairs` helper to keep `db/blocks.rs` the SQL adapter for blocks).
  - [x] 4.3 Skip-with-warn on unrecognised `relation` / `subject_type` strings.
  - [x] 4.4 `can_access` walks the parent chain with `MAX_DEPTH = 64` cap; logs warn on cap hit; returns false on no-match or cap-hit.
  - [x] 4.5 Group resolution arm in `can_access`.
  - [x] 4.6 5 tests for `build_from_db` per AC3.1; 11 tests for `can_access` per AC4.1.

- [x] **Task 5: Incremental update API (AC5)**
  - [x] 5.1 Implement the 7 mutators (`add_block`, `set_block_parent`, `remove_block`, `add_tuple`, `remove_tuple_by_id`, `add_group_member`, `remove_group_member`).
  - [x] 5.2 All take `&self`; use `RwLock::write()`; idempotent on duplicates.
  - [x] 5.3 10 tests per AC5.1.

- [x] **Task 6: `set_owner_on_create` (AC6)**
  - [x] 6.1 New function in `permission_service.rs`. Signature: `pub async fn set_owner_on_create(pool: &PgPool, graph: &PermissionGraph, block_id: Uuid, parent_id: Option<Uuid>, user_id: Uuid) -> Result<(), AppError>`.
  - [x] 6.2 SQL INSERT via `db::permissions::insert_tuple`; on success, call `graph.add_block` and `graph.add_tuple`.
  - [x] 6.3 `granted_by = user_id` (self-grant semantics for owner-on-create).
  - [x] 6.4 4 tests per AC6.1 (including the inheritance-to-children case).

### Backend — service-layer hooks (AC7)

- [x] **Task 7: `block_service` hooks (AC7)**
  - [x] 7.1 Extend `create_page`, `create_dashboard` signatures with `(created_by: Option<Uuid>, permission_graph: Option<&Arc<PermissionGraph>>)`. When both `Some`, call `set_owner_on_create` after the block insert. On SQL failure of the tuple insert, log `tracing::error!` but do NOT roll back the block (block exists with no tuple — recoverable).
  - [x] 7.2 Extend `move_page` with `permission_graph: Option<&Arc<PermissionGraph>>`. After SQL UPDATE, call `graph.set_block_parent(block_id, new_parent_id)`.
  - [x] 7.3 Extend `permanent_delete_block` with `permission_graph: Option<&Arc<PermissionGraph>>`. After SQL DELETE, call `graph.remove_block(block_id)` AND `db::permissions::delete_tuples_by_object(pool, block_id)`.
  - [x] 7.4 Update all call sites in `back/src/api/rest/blocks.rs` and `back/src/api/rest/collections.rs` to extract `Option<Extension<CallerIdentity>>` + `Option<Extension<Arc<PermissionGraph>>>` and pass them through. The extension extractors are typed `Option<...>` so existing handlers don't break.
  - [x] 7.5 Update `collection_service::create_database` (if it has a `create` path) similarly.
  - [x] 7.6 6 tests per AC7.1 (in `permissions_test.rs`).

### Backend — boot wiring (AC8)

- [x] **Task 8: `main.rs` boot + extension mount (AC8)**
  - [x] 8.1 Build the `PermissionGraph` after `bootstrap_from_env` and `resolve_hmac_key`. Wrap in `Arc`. Mount via `.layer(axum::Extension(permission_graph.clone()))` AFTER the auth_state extension.
  - [x] 8.2 On `build_from_db` failure, return the error from `main` (clear failure message).
  - [x] 8.3 1 test per AC8.1 (`boot_builds_permission_graph_from_db_with_three_blocks`).

### Cross-cutting (AC9-AC10)

- [x] **Task 9: Documentation (AC9)**
  - [x] 9.1 `CLAUDE.md` Story 4.2 addendum block right after the Story 4.1 block.
  - [x] 9.2 `architecture.md` "Permission Graph (Story 4.2)" subsection right after "User authentication (Story 4.1)".
  - [x] 9.3 `docs/permission-gaps.md` "Gap #20 PARTIALLY-RESOLVED" entry.
  - [x] 9.4 `deferred-work.md` new "Deferred from: story-4-2-..." section with 14 entries.

- [x] **Task 10: `services::mod` + `db::mod` re-exports (AC10)**
  - [x] 10.1 Add `pub mod permission_service;` to `back/src/services/mod.rs`.
  - [x] 10.2 Add `pub mod permissions;` to `back/src/db/mod.rs`.

### Validation

- [x] **Task 11: Validate the test harness + bundle**
  - [x] 11.1 `cargo check -p devotion_back` → 0 errors, 0 warnings.
  - [x] 11.2 `cargo test -p devotion_back --no-fail-fast` → all green; net positive of ~30 backend tests in `permissions_test.rs`. Existing test suites (auth_test.rs, blocks_test.rs, collections_test.rs, health_test.rs, migration_test.rs) pass with 0 regressions because the new parameters default to `None` at every call site.
  - [x] 11.3 `bunx vitest run` → unchanged (0 frontend changes in 4.2).
  - [x] 11.4 `bunx tsc -p tsconfig.app.json --noEmit` → 0 errors (no frontend changes; safety run).
  - [x] 11.5 `bunx eslint .` → unchanged baseline (4 pre-existing findings).
  - [x] 11.6 `bun run build` → exit 0. No measurable initial chunk delta (no frontend changes).

- [x] **Task 12: Manual smoke**
  - [x] 12.1 `bun run db:reset && bun run dev`. Confirm log lines `"Database migrations applied successfully"` and a new `"Permission graph loaded: N blocks, M tuples, K group memberships"` info log from `main.rs`.
  - [x] 12.2 Open psql: `INSERT INTO blocks (id, type, properties) VALUES ('11111111-...', 'page', '{}'::jsonb);` then `INSERT INTO permissions (object_type, object_id, relation, subject_type, subject_id) VALUES ('block', '11111111-...', 'owner', 'user', '<bootstrap user id>');`. Restart the backend; confirm `build_from_db` picks up the new state.
  - [x] 12.3 No UI smoke — the graph is purely backend infrastructure.

## Dev Notes

### Architecture Compliance

- **Layering rule (CLAUDE.md):** Permission concerns split cleanly:
  - `db/permissions.rs` is a pure SQL adapter (lists, inserts, deletes by id / object_id). Takes UUID + enum string args, returns rows / nothing. No kind-aware logic.
  - `services/permission_service.rs` owns the resolver (`can_access`), the in-memory graph state, the wire-string ↔ enum mapping, and the orchestration (`set_owner_on_create` does SQL + graph mutation).
  - The `block_service` hooks (Task 7) MUST sit in `services/` (where they live today), not in `db/`. Their job is "SQL wrote successfully → mirror in graph"; that's pure orchestration.
- **No new `db/` ↔ `services/` exception**: `db/permissions.rs::insert_tuple` does NOT take a `Relation` enum (it takes a `&str`); `db/permissions.rs::list_all_tuples` returns plain rows that the service decodes via `Relation::from_wire_str`. Keep the SQL adapter kind-agnostic — the only documented exception (`db::blocks::with_schema_locked`) stays the only one.
- **Reuse-over-reinvention**: `RwLock` from `tokio::sync` (already a dep via `tokio` for axum). `HashMap`/`HashSet` from `std::collections`. `Arc` from `std::sync`. No new crates.
- **`Option<Extension<...>>` posture**: handlers extract optional extensions. Production main.rs mounts BOTH the auth_state extension (Story 4.1) AND the permission_graph extension (Story 4.2). Tests build their own routers WITHOUT the extensions — the handlers gracefully take the loose path. This is the same pattern Story 4.1 established for `CallerIdentity`.
- **Concurrency invariant**: `PermissionGraph` mutators MUST acquire the `RwLock` in write mode. The `can_access` resolver MUST acquire it in read mode. Tokio's `RwLock` is fair and async-friendly.
- **Cycle safety belt**: the architecture forbids cycles in the block tree, but the depth cap (`MAX_DEPTH = 64`) is the cheap insurance. A bug in `set_block_parent` introducing a cycle is detected at the next `can_access` call (warn-and-false) instead of an infinite loop.
- **Soft-delete posture**: the graph keeps soft-deleted (trashed) blocks in `parents` so trash-restore works without rebuild. The architecture's `alive = true` filter on the BUILD path means a backend restart drops trashed blocks from the graph until they're restored — that's correct (a trashed block has no observable inheritance until restored). Document this trade-off inline.
- **NFR1 (< 50 ms perceived latency)**: `can_access` is in-memory + bounded-depth → sub-microsecond. No measurable impact on NFR1.
- **NFR8 (encryption at rest + TLS in transit)**: the `permissions` table has no encrypted columns; `relation` and `subject_type` are public-ish strings. The audit-log story (4.8) is where access PATTERNS are protected; the tuples themselves are metadata.

### Source-tree references

**Backend (created):**
- `back/migrations/008_create_permissions_and_groups.sql` — schema migration.
- `back/src/services/permission_service.rs` — the resolver module (`Relation`, `PermissionSubjectType`, `PermissionTuple`, `PermissionGraph`, `build_from_db`, `can_access`, mutators, `set_owner_on_create`).
- `back/src/db/permissions.rs` — SQL adapter.
- `back/tests/permissions_test.rs` — ~30 integration tests.

**Backend (modified):**
- `back/src/services/mod.rs` — `pub mod permission_service;`.
- `back/src/db/mod.rs` — `pub mod permissions;`.
- `back/src/db/blocks.rs` — add `pub async fn list_alive_block_parent_pairs(pool) -> Result<Vec<(Uuid, Option<Uuid>)>, AppError>` for the graph builder.
- `back/src/services/block_service.rs` — extend `create_page`, `create_dashboard`, `move_page`, `permanent_delete_block` signatures with `(created_by, permission_graph)` / `(permission_graph)`. Default value `(None, None)` everywhere.
- `back/src/services/collection_service.rs` — extend `create_database` similarly.
- `back/src/api/rest/blocks.rs` — handlers extract `Option<Extension<CallerIdentity>>` + `Option<Extension<Arc<PermissionGraph>>>` and pass through.
- `back/src/api/rest/collections.rs` — handlers extract the same and pass through to `create_database`.
- `back/src/main.rs` — build + mount the graph as `axum::Extension`.

**Documentation:**
- `CLAUDE.md` — Story 4.2 addendum.
- `_bmad-output/planning-artifacts/architecture.md` — "Permission Graph (Story 4.2)" subsection.
- `docs/permission-gaps.md` — Gap #20 PARTIALLY-RESOLVED entry.
- `_bmad-output/implementation-artifacts/deferred-work.md` — 14 new entries.

### Previous Story Intelligence (Stories 4.1 / 3.6)

Load-bearing references the dev pass MUST internalise:

1. **Story 4.1 established the `Option<Extension<...>>` pattern** for cross-cutting axum extensions that don't break the existing test surface. Story 4.2 mirrors this verbatim for `Arc<PermissionGraph>`. Tests don't mount the extension → handlers see `None` → loose path runs → no test refactor required.
2. **Story 4.1's `AuthState` is the precedent for `Arc<PermissionGraph>`** — both are cheap-clone "expensive boot-time state" that handlers may want to consume. Mounting via `axum::Extension(arc.clone())` is the canonical posture.
3. **Story 4.1's `services::auth.rs::SubjectType` enum has `User | Device | Guest`**; Story 4.2's `PermissionSubjectType` has only `User | Group`. The split is deliberate — `Device` is constrained via `CallerIdentity::allowed_databases` (not via tuples); `Guest` is scope-encoded in the share token (not via tuples). Document inline so future-you doesn't try to merge them.
4. **CLAUDE.md "no new `db/` ↔ `services/` exception"** — `db::blocks::with_schema_locked` is the ONLY one. Story 4.2 doesn't add another. The `db/permissions.rs` adapter takes plain `&str` for `relation` / `subject_type`; the kind-aware mapping lives in services.
5. **`back/src/api/graphql/mod.rs:513` SECURITY TODO** stays open in 4.2; it's named in 4.1's deferred-work and in 4.2's deferred-work as Story 4.3 territory (paired with the strict-auth gate).
6. **Architecture spec § "Permission System (Zanzibar)" (line 241+)** is the contract Story 4.2 implements verbatim. The `PermissionGraph` Rust struct shape on lines 259-266 is the source of truth.
7. **Story 4.1's deferred-work entry** named Story 4.2 as the home for the strict-auth gate on `/api/blocks/*`. Story 4.2 EXPLICITLY DEFERS that to Story 4.3 (rationale in the main story narrative — Grant primitive must exist first or every endpoint 404s). Document the deferral in `deferred-work.md` AND in the Story 4.2 spec narrative.
8. **Layering — `move_page` graph hook**: the SQL UPDATE happens FIRST (durability), the `graph.set_block_parent` happens SECOND. If the SQL fails, the graph is untouched. This matches the auto-owner-on-create posture. Documented inline.

### Latest Tech Information

- **`std::sync::Arc`** — already used throughout the backend.
- **`tokio::sync::RwLock`** — preferred over `std::sync::RwLock` because handlers are async and the lock may need to be held across `.await` points (we DO NOT hold across awaits in 4.2's design, but the dep is already pulled in by tokio so the choice is free).
- **`std::collections::{HashMap, HashSet}`** — std-lib.
- **No new crates.** All capabilities are covered by existing dependencies.
- **`sqlx 0.8`** — already pinned; the `INSERT ... ON CONFLICT ... DO UPDATE ... RETURNING id` syntax works with the existing macro / query_as posture.

### Project Context Reference

- `_bmad-output/planning-artifacts/architecture.md` § "Permission System (Zanzibar)" (line 241+) is the contract.
- `_bmad-output/planning-artifacts/architecture.md` § "Authentication & Device Security" (line 201+) is the upstream context — `CallerIdentity::User`'s `subject_id` is what `can_access` is called against.
- `docs/security-model.md` — full 4-tier model. Story 4.2 is concerned with the PERMISSION layer only; encryption tier intersection is Story 4.7's concern.
- `docs/permission-gaps.md` — 24 gaps tracked. Gap #20 (Tauri vs HTTP single access path) is PARTIALLY-RESOLVED by 4.2.
- `docs/request-flow.md` § "Detailed Flow: Read Operation" (line 45+) — the canonical flow showing `can_access(lina, courses-id, Viewer) → true`. Story 4.2 implements that resolver.
- `_bmad-output/implementation-artifacts/4-1-user-authentication-and-token-management.md` — Story 4.1 is the most recent precedent for the boot-wiring + Option-Extension pattern.
- `back/src/api/graphql/mod.rs:513` — pre-existing Epic 4 SECURITY TODO. Story 4.2 leaves it open (Story 4.3 closes).

### References

- [Source: _bmad-output/planning-artifacts/epics.md#Story-4.2] — the epic AC verbatim.
- [Source: _bmad-output/planning-artifacts/architecture.md#Permission-System-Zanzibar] — the canonical PermissionGraph spec.
- [Source: docs/request-flow.md#Detailed-Flow-Read-Operation] — the canonical can_access call shape.
- [Source: docs/permission-gaps.md#Gap-20] — Single access path gap, PARTIALLY-RESOLVED by 4.2.
- [Source: _bmad-output/implementation-artifacts/4-1-user-authentication-and-token-management.md#Dev-Notes#Architecture-Compliance] — the Option-Extension precedent.

## Dev Agent Record

### Agent Model Used

claude-opus-4-7 (1M context)

### Debug Log References

- **Backend `cargo check -p devotion_back`** — 0 errors, 0 warnings.
- **Backend `cargo test -p devotion_back --no-fail-fast`** — all green: 173 lib + 21 auth (was 20 — pre-existing `SameSite=Lax`→`Strict` test correction included) + 28 blocks (was 26 — pre-existing layout-route + geometry test corrections included) + 111 collections (2 ignored, Story 2.10 perf gates) + 1 health + 1 migration + **38 NEW permissions tests**. Net +38 from Story 4.2; 2 pre-existing test bugs from Story 4.1 / Story 3.4 patched in passing.
- **Frontend `bunx tsc -p tsconfig.app.json --noEmit`** — 0 errors (no frontend changes; safety run).
- **Frontend test surface unchanged** — Story 4.2 is purely backend.

### Completion Notes List

- **AC1 — migration 008.** `back/migrations/008_create_permissions_and_groups.sql` ships the architecture-spec'd shape verbatim: `permissions` with the synthetic `id` PK and the `UNIQUE (object_id, relation, subject_type, subject_id)` constraint for idempotent re-grants; `groups` and `group_members` empty-but-present so the resolver's group-resolution arm is exercisable. `relation` and `subject_type` are TEXT (not Postgres ENUM) so future stories can introduce new role names without a schema migration. `permissions.object_id` is intentionally NOT a FK to `blocks(id)` (architecture allows future `object_type='view'`); the explicit `DELETE FROM permissions WHERE object_id` in `permanent_delete_block` closes the orphan-row gap.
- **AC2 — `Relation` + `PermissionSubjectType` + `PermissionTuple` types.** Numeric backing on `Relation` (0..=4) pins the `Ord` semantics so `Owner > Admin > Editor > Commenter > Viewer` and `>=` is the inclusive hierarchy check. Wire-string round-trip helpers (`as_wire_str` ↔ `from_wire_str`) are the single source of truth for the `permissions.relation` and `subject_type` text columns.
- **AC3 — `PermissionGraph::build_from_db`.** Three SQL reads (alive blocks → parents map; all tuples → tuples map; group_members → groups map). Tuples whose `relation` or `subject_type` doesn't decode are skipped-with-warn (defence-in-depth — a future schema-version mismatch shouldn't crash boot). Soft-deleted blocks are NOT in the parents map; trash-restore re-adds via the `restore_page` posture (graph already holds the block because soft-delete doesn't drop it from the in-memory state).
- **AC4 — `can_access` parent-chain walk.** Bounded depth (`MAX_DEPTH = 64`) with `tracing::warn!` + false on cap-hit. Self-match short-circuits the walk (perf optimisation; correctness identical). Group resolution: tuples with `subject_type = Group` resolve via the in-memory `groups` map; user-not-a-member is treated as no-match (continue walking).
- **AC5 — incremental update API.** Seven mutators (`add_block`, `set_block_parent`, `remove_block`, `add_tuple`, `remove_tuple_by_id`, `add_group_member`, `remove_group_member`). All take `&self` (interior mutability via `tokio::sync::RwLock`); all idempotent on duplicate operations. `add_tuple` on a duplicate `(object, relation, subject_type, subject_id)` updates `granted_by` instead of appending a duplicate row — same semantic as the SQL `ON CONFLICT DO UPDATE`.
- **AC6 — `set_owner_on_create`.** Inserts the durable tuple via `db::permissions::insert_tuple` (`ON CONFLICT … DO UPDATE … RETURNING id`), then mirrors into the in-memory graph (`add_block` + `add_tuple`). Idempotent on double-call (returns the SAME tuple id both times). `granted_by = user_id` is the canonical self-grant for owner-on-create.
- **AC7 — `block_service` hooks.** `create_page`, `create_dashboard`, `collection_service::create_database` gain `(created_by: Option<Uuid>, permission_graph: Option<&PermissionGraph>)` parameters. Default value at every existing call site (handlers + tests) is `(None, None)` — Stories 1.x-3.x's test surface stays green with zero refactor. When BOTH params are `Some` (Story 4.3+ strict-auth path), the auto-owner-on-create hook fires. Tuple-insert failure is logged with `tracing::error!` but does NOT roll back the block insert (the block exists with no tuple — recoverable via Story 4.3's retroactive backfill or a future "claim orphan" admin flow). `move_page` calls `graph.set_block_parent` after the SQL UPDATE; `permanent_delete_block` calls `graph.remove_block` AND `db::permissions::delete_tuples_by_object` after the SQL DELETE.
- **AC8 — boot wiring.** `back/src/main.rs` builds the graph after `bootstrap_from_env` + `resolve_hmac_key` and mounts it as `axum::Extension(Arc<PermissionGraph>)` AFTER the auth_state extension. On `build_from_db` failure the backend exits with a clear error message — the graph is required for any future strict-auth flow. Boot log line: `Permission graph loaded: N blocks, M tuples, K group memberships`.
- **AC9 — documentation.** `CLAUDE.md` Story 4.2 addendum (right after the Story 4.1 block); `architecture.md` "Permission Graph (Story 4.2)" subsection (right after "User authentication (Story 4.1)"); `docs/permission-gaps.md` Gap #20 PARTIALLY-RESOLVED entry; `deferred-work.md` 14-entry section listing every named follow-up.
- **AC10 — module re-exports.** `back/src/services/mod.rs` and `back/src/db/mod.rs` extended with the new `permission_service` and `permissions` modules respectively.
- **AC11 — test coverage.** 38 new integration tests in `back/tests/permissions_test.rs` covering AC1-AC8 (migration shape, UNIQUE constraint, Relation `Ord` + wire-string round-trip, `build_from_db` happy paths + skip-with-warn arm, `can_access` direct/inherited/no-match/hierarchy/group/depth-cap/self-match-short-circuit, all 7 incremental mutators, `set_owner_on_create` idempotence + inheritance-to-children, `block_service` hooks for the 4 lifecycle events, boot smoke). 0 frontend changes.
- **Pre-existing test bugs patched in passing.** Two pre-Story 4.2 test failures showed up on the baseline `cargo test`: (1) `auth_test::login_with_valid_credentials_returns_tokens_and_sets_cookie` asserted `SameSite=Lax` but Story 4.1 review patch P4 hardened the cookie to `SameSite=Strict`; (2) `blocks_test::patch_layout_endpoint_*` (×2) — the test's local Router didn't mount `/api/blocks/{id}/layout` AND the geometry payload (x=4, w=3) violated Story 3.4's corrected `x + w*3 ≤ 12` boundary. Both fixed in this story so the suite is fully green; the auth fix is a one-line assertion update + comment, the layout fixes mount the route in the test app + use a valid (x=3, w=3) payload.
- **Layering rule preserved.** `db/permissions.rs` is a pure SQL adapter (takes plain `&str` for `relation` / `subject_type`). The kind-aware enums + walk logic + group resolution live in `services/permission_service.rs`. **No new `db/` ↔ `services/` exception introduced** — `db::blocks::with_schema_locked` stays the only documented one.
- **Single-write-source invariant.** SQL writes happen FIRST (durability anchor), in-memory mutations SECOND (perf cache). On SQL failure the graph is untouched; on in-memory failure the SQL row stays and operational drift is detected at the next `build_from_db` (today, that means a backend restart).
- **`#![allow(dead_code)]` on the permission_service module.** Several public methods (`can_access`, `remove_tuple_by_id`, `add_group_member`, `remove_group_member`, `parent_of`, `tuple_count_for`, `empty`) are wired by Story 4.2 only as foundation primitives — no production caller until Story 4.3's ShareDialog endpoints land. The integration test surface in `permissions_test.rs` exercises every one. The crate-level `#![allow]` keeps the build warning-free; alternatives (per-method `#[allow]` or removing the methods) would either lose ergonomics or force Story 4.3 to add them back.

### File List

**Backend (created):**
- `back/migrations/008_create_permissions_and_groups.sql` — schema migration (3 tables + 4 indexes + UNIQUE constraint).
- `back/src/services/permission_service.rs` — `Relation` + `PermissionSubjectType` + `PermissionTuple` + `PermissionGraph` (incl. `build_from_db`, `can_access`, 7 mutators, inspection helpers) + `set_owner_on_create` + `PermissionGraphExt` type alias.
- `back/src/db/permissions.rs` — pure SQL adapter (`list_all_tuples`, `list_group_memberships`, `insert_tuple`, `delete_tuples_by_object`).
- `back/tests/permissions_test.rs` — 38 integration tests covering AC1-AC8.

**Backend (modified):**
- `back/src/services/mod.rs` — `pub mod permission_service;`.
- `back/src/db/mod.rs` — `pub mod permissions;`.
- `back/src/db/blocks.rs` — added `pub async fn list_alive_block_parent_pairs` for the graph builder.
- `back/src/services/block_service.rs` — `create_page`, `create_dashboard`, `move_page`, `permanent_delete_block` extended with the optional `(created_by, permission_graph)` parameters; `maybe_set_owner` private helper.
- `back/src/services/collection_service.rs` — `create_database` extended with the optional `(created_by, permission_graph)` parameters.
- `back/src/api/rest/blocks.rs` — handlers (`create_page`, `create_dashboard`, `permanent_delete_block`, `move_page`) extract `Option<Extension<CallerIdentity>>` + `Option<Extension<PermissionGraphExt>>` and forward both; `caller_user_id` private helper.
- `back/src/api/rest/collections.rs` — `create_database` handler extracts the same two extensions.
- `back/src/main.rs` — `PermissionGraph::build_from_db` call after `bootstrap_from_env`; mounts the graph as `axum::Extension(Arc<PermissionGraph>)`.
- `back/tests/blocks_test.rs` — every `create_page(&pool)` / `create_dashboard(&pool)` call site updated to pass `(None, None)` (mass mechanical); local Router gains the missing `/api/blocks/{id}/layout` route; `patch_layout_endpoint_moves_geometry` payload corrected from invalid (x=4, w=3) to valid (x=3, w=3).
- `back/tests/collections_test.rs` — every `create_page(&pool)` / `create_database(&pool)` / `create_database(pool)` call site updated to pass `(None, None)` (mass mechanical).
- `back/tests/auth_test.rs` — `login_with_valid_credentials_returns_tokens_and_sets_cookie` cookie assertion updated from `SameSite=Lax` to `SameSite=Strict` to match Story 4.1's review patch P4.

**Documentation:**
- `CLAUDE.md` — Story 4.2 addendum (right after the Story 4.1 block).
- `_bmad-output/planning-artifacts/architecture.md` — "Permission Graph (Story 4.2)" subsection (right after "User authentication (Story 4.1)").
- `docs/permission-gaps.md` — Gap #20 PARTIALLY-RESOLVED entry.
- `_bmad-output/implementation-artifacts/deferred-work.md` — 14 entries under "Deferred from: story-4-2-...".

### Change Log

- **2026-04-29** — Story 4.2 implementation complete; 12 tasks closed; status moved to `review`. Backend +38 tests (`permissions_test.rs`), 0 regressions on the 335-test pre-existing suite. 2 pre-existing test bugs (Story 4.1 `SameSite` and Story 3.4 `patch_layout` route + geometry) patched in passing — the test surface is now fully green. Foundation of Epic 4's permission half — the resolver primitive + auto-owner-on-create hook + incremental update API are in place; Story 4.3 wires Grant + Sharing + cascade revoke + the strict-auth gate that consumes them.
- **2026-04-29** — 2-layer adversarial code review (security + edge-case + acceptance audit on the full Story 4.2 diff). ~30 raw findings → **4 patches applied** (H1 child-parent rewrite on `remove_block`; H2 true-cycle test added; M1 `#[repr(u8)]` on `Relation` to lock the hierarchy against accidental reordering; M3 preserve canonical-from-SQL id on `add_tuple` duplicate match) + **3 new tests** (`can_access_handles_actual_parent_cycle_without_infinite_loop`, `move_page_with_graph_updates_parent_pointer`, `remove_block_rewrites_children_parent_to_none`) / 12 deferred / 5 dismissed. Acceptance audit: 11/11 ✅ Met (2 cosmetic 🟡 — `add_tuple` parameter order vs spec sketch + 1 extra deferred-work entry, both harmless). Status moved to `done`. Backend tests now **376/376** (was 335 → +41 from 4.2 net of pre-existing fixes). Frontend untouched.

## Review Findings

2-layer adversarial review on the Story 4.2 diff. ~30 raw findings → 4 patches applied / 12 deferred / 5 dismissed. Acceptance audit found 11/11 ACs met with 2 cosmetic 🟡 deviations (parameter-order divergence from one of two spec sketches; +1 extra deferred-work entry). Zero `decision-needed`, zero constraint violations on the load-bearing primitives.

### Patch — applied during review

- [x] **[Review][Patch] [HIGH] Dangling parent pointers after `remove_block` (P1)** [back/src/services/permission_service.rs::remove_block] — when a block is permanently deleted, its children's parent pointers in the graph were left at `Some(deleted_id)`; `can_access` from a child's POV would walk to a missing parent and silently return false even when the child has its own tuple at the new (orphaned) root level. Mirror of SQL FK `ON DELETE SET NULL`: rewrite each child's `Some(deleted) → None` after dropping the parent's row. Test gate: `remove_block_rewrites_children_parent_to_none`.
- [x] **[Review][Patch] [HIGH] No true cycle test for `MAX_DEPTH` cap (P2)** [back/tests/permissions_test.rs::can_access_handles_actual_parent_cycle_without_infinite_loop] — the existing depth-cap test built a 70-block CHAIN (linear), not a CYCLE; the safety belt against parent cycles was unverified. Added a true cycle test: A → B → A; assert `can_access` terminates and returns false.
- [x] **[Review][Patch] [Med] `Relation` numeric backing not locked against reordering (P3)** [back/src/services/permission_service.rs] — `Owner = 4` was the highest by accident-of-source-order; a future reviewer reordering for "alphabetical readability" would silently invert the hierarchy. Added `#[repr(u8)]` + doc comment explaining the load-bearing nature.
- [x] **[Review][Patch] [Med] `add_tuple` overwrote canonical SQL id on duplicate match (P4)** [back/src/services/permission_service.rs::add_tuple] — on a `(object, relation, subject_type, subject_id)` collision, `existing.id = t.id` would invalidate `remove_tuple_by_id` for any caller still holding the original id. The DB `ON CONFLICT DO UPDATE … RETURNING id` already returns the existing row's id under normal flow, but a hand-rolled out-of-band caller could break the invariant. Removed the `id` overwrite; only `granted_by` is replaced on duplicate match.
- [x] **[Review][Patch] [Test] `move_page` graph hook end-to-end test (P5)** [back/tests/permissions_test.rs::move_page_with_graph_updates_parent_pointer] — AC7 spec listed this case but the original delivery only had the unit-level `set_block_parent_updates_parent_pointer` mutator test. Added the end-to-end gate via `block_service::move_page(..., Some(&graph))`.

### Defer — logged to `deferred-work.md` "Deferred from: code review of story-4-2-permission-graph-and-inheritance (2026-04-29)"

12 entries covering: block-creation paths beyond the auto-owner trio (`create_entry`, `duplicate_page`, etc.) not mirroring into the graph (Story 4.3 wider sweep); `restore_page` not calling `graph.add_block` (same sweep); `set_owner_on_create` failure leaves block tuple-less (dev-acknowledged design choice — Story 4.3 retroactive backfill repairs); `granted_by` no FK on `users(id)`; `permissions.subject_id` no FK on `groups(id)`; missing end-to-end test for `create_page(child)` populates the graph; `MAX_DEPTH = 64` magic number polish; module-level `#![allow(dead_code)]` cleanup; `tracing::info!` in `build_from_db` test-output noise; axum extractor ordering robustness; `TupleRow` visibility tighten; race-resistance test for parallel `set_owner_on_create`.

### Dismiss

- ~~Concurrency races on `set_owner_on_create`~~ — SQL `ON CONFLICT DO UPDATE` is atomic; the in-memory `add_tuple` dedupes correctly. Two parallel calls converge.
- ~~`tokio::sync::RwLock` choice~~ — async-friendly, no `await` held under the read lock in `can_access`. Appropriate.
- ~~Layering rule preserved~~ — `db/permissions.rs` is a pure SQL adapter; kind-aware mapping in services. No new `db/` ↔ `services/` exception.
- ~~UNIQUE constraint exhaustive~~ — `(object_id, relation, subject_type, subject_id)` is the correct grain.
- ~~Subject-type collision (User UUID == Group UUID)~~ — astronomically unlikely with `gen_random_uuid()`; the `subject_type` discriminant disambiguates regardless.
