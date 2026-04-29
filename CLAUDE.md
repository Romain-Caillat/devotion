# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Vision

**Devotion** is a self-hosted, AI-native personal life platform — a sovereign personal database with a Notion-like core (databases + documents with multi-property support) extended through domain-specific plugins. It replaces fragmented tools with one unified hub covering finances, admin/legal, home automation, health, media, and personal projects.

### Core Values (non-negotiable)

1. **Mental serenity** — offload cognitive burden, never forget anything
2. **Data sovereignty** — self-hosted, user owns everything, no opaque SaaS
3. **Minimal effort** — "you live your life, the tool follows"; passive capture, voice, photo/scan
4. **Reliability over automation** — AI organizes when confident, asks via simple pipeline when in doubt
5. **Full visibility** — single dashboard across all life domains
6. **Ease of use** — if it's complicated, it dies; simplicity is existential

### Architecture Strategy

- **Core** = relational database engine with documents, properties, views, filters (Notion-like)
- **AI layer** = plugged into the core (not plugins), understands everything natively
- **Security layer** = tiered encryption (zero-knowledge for critical data, granular access control)
- **Capture layer** = omnivore pipeline feeding the core (photo, voice, API sync, email forward, background watch)
- **Domain plugins** = Finances, Admin, IoT/Home, Health, Social, Media, Projects — each = views + business logic + API connectors

## Tech Stack

- **Desktop/Mobile shell**: Tauri 2.x (Rust) — macOS, Windows, Linux, iOS, Android
- **Frontend**: React 19 + TypeScript + Vite 8 + urql (GraphQL client)
- **Backend**: Rust + Axum 0.8 (async, tokio-based)
- **Database**: PostgreSQL 17 (JSONB, LISTEN/NOTIFY, pgvector)
- **UI System**: shadcn/ui (cli v4) + Tailwind CSS v4 (dark/light theme)
- **Editor**: ProseMirror (low-level, custom blocks)
- **GraphQL**: async-graphql (server) + urql (client) + GraphQL Subscriptions (real-time)
- **DB access**: sqlx 0.8 (compile-time checked queries)
- **Package manager**: Bun (frontend + scripts), Cargo (Rust workspace)
- **Deployment**: Docker Compose (Axum server + PostgreSQL)
- **License**: GPL v3

## Data Model

Unified block architecture — everything is a block (pages, text, databases, entries, views).
Single `blocks` table with JSONB `properties`. Derived semantic index for cross-database queries.
See `_bmad-output/planning-artifacts/architecture.md` for full details.

### Layering rule (and the one documented exception)

The backend is organized by layer: `api/` → `services/` → `db/`. Business
rules (type checks, validation, permission checks, cross-record
constraints) live in `services/`. The `db/` layer is supposed to be a
thin SQL adapter that knows nothing about block kinds.

**Documented exception — `db::blocks::with_schema_locked`.** This
helper performs a `block_type == BlockType::Collection` check inside
the `db/` layer, after a `SELECT ... FOR UPDATE` row lock. The check
*has* to live there because:

  1. Collection schema mutations need a transactional read-modify-write
     under `FOR UPDATE` to close the lost-update race.
  2. Pulling the type check up to `services/` would require a separate
     read before the transaction, re-introducing a TOCTOU window where
     a concurrent block-type change (or a soft-delete + re-insert as a
     different type — hypothetical, but exactly the sort of thing the
     lock is supposed to prevent) could let a non-collection slip past.
  3. The Story 2.1 review (3 reviewers, unanimous) confirmed: keep the
     check inside the locked transaction; do not refactor.

If you're tempted to "clean up" this exception by hoisting the type
check into `collection_service`, **don't**. Read the rationale in
`back/src/db/blocks.rs::with_schema_locked` first. Any new locked
read-modify-write helpers should follow the same pattern (locked check
co-located with the lock) and document the rationale inline.

**Story 2.4 addendum — explicit-transaction primitives
(`lock_block_in_tx`, `create_block_in_tx`,
`find_first_collection_view_in_tx`).** The `get_or_create_default_view`
race is covered by three small primitives in `db/blocks.rs` that each
take `&mut Transaction<'_, Postgres>` — the caller
(`view_service::get_or_create_default_view`) owns the transaction and
commits once the compose-and-check is done. Same safety guarantees as
`with_schema_locked` (type check is inside the locked tx, TOCTOU window
closed), but no closure wrapper. The closure form
`with_block_locked(pool, id, expected_type, mutate)` was attempted
first and abandoned because binding the mutate closure to
`sqlx::Transaction<'_, Postgres>` required `unsafe { mem::transmute }`
on the tx lifetime. Prefer the explicit-tx primitives for any new
locked read-modify-write that is not a schema mutation.

**Story 2.9 addendum — per-viewType lazy-create primitives
(`find_collection_view_by_view_type_in_tx`,
`get_or_create_collection_view_by_view_type`,
`set_collection_active_view_type`).** Story 2.9 splits the single
`collection-view` per collection into one per (collection × viewType).
The lazy-create flow reuses Story 2.4's locked-tx pattern: the parent
collection's row is `lock_block_in_tx`-locked, then the matching
view block is searched and lazily inserted under the same lock. The
db-layer helpers take a `view_type: &str` (canonical wire string —
`"table"` / `"kanban"` / etc.) so the layer stays kind-agnostic; the
`ViewType` enum to wire-string mapping lives in
`view_service::view_type_wire_str`. **No new `db/` ↔ `services/`
exception introduced** — the only kind-aware check is still in
`lock_block_in_tx`, which already documents the rationale. The
companion REST endpoint `PATCH /api/blocks/{collectionId}/active-view`
strip-then-merges `activeViewType` on the parent collection (mirror
of Story 2.4's `set_view_config` strip rule); preserve every other
key on `properties` or you risk silent data loss on schema/title.

**Story 2.10 addendum — Relation property `target_collection_id` +
batched id-resolution (`search_collection_entries`, `list_blocks_by_ids`).**
Story 2.10 adds the `target_collection_id: Option<Uuid>` field to
`Property` (`skip_serializing_if = "Option::is_none"` so non-Relation
properties round-trip bit-identically). Validation in
`validate_new_property` rejects the (relation, None) and
(non-relation, Some) tuples; target existence is checked via
`verify_relation_target` (lock-free `db::blocks::get_block` read) which
emits the message `Relation target collection {id} not found` —
`error::classify_validation` promotes that to
`VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND` so the frontend can
distinguish it from the generic VALIDATION_ERROR. Re-targeting a
Relation property is intentionally NOT supported on `PATCH /properties` —
`UpdatePropertyTagsBody` keeps `deny_unknown_fields`, so a client
sending `targetCollectionId` gets a hard 400 (the safer failure mode
while no UX exists for the destructive cell-orphan flow). Cells store
the target's UUID as a string (no schema change to entry values);
read-time resolution batches via the GraphQL `blocksByIds(ids: [ID!]!)`
resolver (server caps at 200 ids per request) so a TableView fires ONE
round-trip per visible-relation-set change instead of N per-cell
queries. The `searchCollectionEntries` resolver mirrors `db::blocks::search_pages`'s
LIKE-escape verbatim (`\`, `%`, `_` escaped via `ESCAPE '\'`); a `100%`
user query matches a literal-`%` row instead of widening the match.
**No new `db/` ↔ `services/` exception introduced** — both new db
helpers are pure SQL adapters taking `&str` / `&[Uuid]` args.

**Story 3.1 addendum — `BlockType::Dashboard` + route-level
code-splitting + `contain: layout paint` foundation.** Story 3.1
introduces the `Dashboard` variant on `BlockType` with default
properties `{ title: "Untitled dashboard", layout: [] }`. The `layout`
field is a JSON array reserved for the future `WidgetLayoutEntry`
shape (Stories 3.2 / 3.4) and is intentionally `[]` from creation so
the round-trip stays stable from day one. Dashboards live in the
unified `blocks` table — `db::blocks::list_page_tree` widens its
`type IN (...)` filter to include `'dashboard'`, and the existing
soft-delete / realtime / sidebar plumbing covers them with no
parallel storage. The new `block_service::create_dashboard` mirrors
`create_page` (single line wrapper). PATCH validation in
`block_service.rs` extends to `layout` via the same `validate_*`
trio that already gates `level`/`language`/`content`: `layout` is
allowed in `validate_property_keys`, restricted to `BlockType::Dashboard`
in `validate_type_constraints`, and shape-checked (must be a JSON
array) in `validate_field_values`. **No new `db/` ↔ `services/`
exception introduced** — the kind-aware check sits in services next
to the existing family. The frontend sets the perf foundation NFR7
relies on for the rest of Epic 3: `React.lazy` + `<Suspense>` on the
four heaviest routes (`/page/:id`, `/database/:id`, `/dashboard/:id`,
`/trash`) with a 100 ms-delayed `<RouteFallback>` skeleton, and an
inline `style={{ contain: 'layout paint' }}` on `EditorContainer`
(`PlateEditor.tsx`) and `DashboardGrid` so layout/paint recalc stays
scoped to those surfaces. Tailwind v4 ships no `contain-*` utility
so the inline `style` is intentional, not a TODO. Plate plugin
lazy-loading is OUT OF SCOPE for 3.1 (architectural blocker: editor
schema is plugin-set-dependent at construction time); see
`deferred-work.md` for the audit notes.

**Story 3.2 addendum — `WidgetLayoutEntry` + per-widget endpoints +
`merge_block_properties_in_tx`.** Story 3.2 fills out Story 3.1's
reserved `properties.layout` array. The canonical entry struct lives
in `shared/src/models/widget.rs` (`WidgetLayoutEntry { id, type
(WidgetType: list/metrics/calendar/text), dataSourceId: Option<Uuid>,
x, y, w, h }`, camelCase wire). Three sibling endpoints under
`/api/blocks/{id}/widgets[/{widget_id}]` — POST appends, PATCH
reconfigures the `dataSourceId` (re-typing is destroy-and-recreate by
design), DELETE removes — each running inside a transaction that
locks the dashboard row via the Story 2.4 `lock_block_in_tx`
primitive and re-merging the new layout via the new kind-agnostic
`db::blocks::merge_block_properties_in_tx` helper. Widget ids are
minted server-side (`Uuid::new_v4()`); `AddWidgetBody` /
`PatchWidgetBody` carry `deny_unknown_fields` so a stray client field
hits 400 instead of being silently dropped. Per-(widget_type,
data_source_id) validation lives in `widget_service::validate_new_widget`
and uses the lock-free `db::blocks::get_block` posture
(`collection_service::verify_relation_target` is the canonical
mirror); a missing target collection emits a structured
`VALIDATION_ERROR_WIDGET_DATA_SOURCE_INVALID` code via
`error::classify_validation` (alongside `_FORBIDDEN`, `_TYPE`,
`WIDGET_NOT_FOUND`, `LAYOUT_ENTRY_SHAPE`, `LAYOUT_ENTRY_GEOMETRY`,
`LAYOUT_DUPLICATE_ID`). `block_service::validate_field_values`
tightens its `layout` check from "must be an array" to a per-entry
`Vec<WidgetLayoutEntry>` shape + per-entry geometry/tuple checks +
duplicate-id detection (defence-in-depth on the generic PATCH).
**Wire posture** — `WIDGET_NOT_FOUND` returns HTTP 400 + structured
code (matches `VALIDATION_ERROR_RELATION_TARGET_NOT_FOUND`'s
posture); the original spec annotation ("HTTP 404") was harmonised at
implementation time to the relation-target precedent so a single
error variant covers the family. **No new `db/` ↔ `services/`
exception introduced** — `merge_block_properties_in_tx` is a verbatim
mirror of `merge_block_properties` minus the pool argument; the
kind-aware check lives in `widget_service`'s validation pass + the
`BlockType::Dashboard` argument to `lock_block_in_tx`. Frontend gets
a typed `WidgetLayoutEntry` interface in `lib/types.ts` (mirror of
the `PROPERTY_TYPE_DEFS` SOURCE-OF-TRUTH pattern), a
`parseDashboardLayout` graceful-degradation accessor, four new
components in `features/dashboard/` (`WidgetFrame`, `WidgetPicker`,
`WidgetConfigDialog`, `CollectionListPicker`), and three new API
client functions (`addWidget`, `patchWidget`, `removeWidget`).
`DashboardView` resolves data-source titles via the Story 2.10
`blocksByIds` batched resolver (one round-trip per visible-set
change) and subscribes to `BlockChangeEvent.UPDATE` for cross-tab
widget sync.

**Story 3.3 addendum — `WidgetLayoutEntry.config` + per-type body
dispatch + per-source subscriptions.** Story 3.3 fills `<WidgetFrame>`'s
body slot Story 3.2 left as the literal string `"Configured"`. The
shared `WidgetLayoutEntry` gains a `config: serde_json::Value` field
(`#[serde(default = "empty_object")]` so legacy 3.2 rows still
deserialise) plus per-type seeds via `default_config_for(...)` and
per-type default geometry via `default_geometry(...)` (Text 2×2, List
2×3, Metrics 1×2, Calendar 4×4 — 1 unit `w` = 3 grid columns at
render time). `widget_service::validate_new_widget` now takes a
`config: &serde_json::Value` fourth arg and enforces the per-type
schemas (text → `{markdown}` ≤ 10 000 chars; list → `{}`; metrics →
`{aggregate, property}` with `count`/non-`count` rule + Number column
existence on the source; calendar → `{dateProperty}` with Date
column existence on the source). The column-type-mismatch case
(Metrics on Text, Calendar on Select) **reuses** the existing
`VALIDATION_ERROR_WIDGET_DATA_SOURCE_TYPE` code; new arms cover
`WIDGET_CONFIG_TEXT` / `_LIST` / `_METRICS` / `_CALENDAR`.
`block_service::validate_layout_value` mirrors the per-type config
shape (no DB lookup — defence-in-depth on the generic PATCH).
`add_widget` / `patch_widget` thread `config: Option<serde_json::Value>`;
`patch_widget` re-validates the EFFECTIVE
`(widget_type, new_or_existing_data_source, new_or_existing_config)`
tuple as ONE call (mirror of Story 2.4 `set_view_config`).
**No new `db/` ↔ `services/` exception introduced** — the column-
existence lookup is a lock-free `db::blocks::get_block` +
`collection_service::parse_schema` (mirror of Story 2.10
`verify_relation_target`). Frontend ships four new body components
(`ListWidgetBody`, `MetricsWidgetBody`, `CalendarWidgetBody`,
`TextWidgetBody`) wired through a 4-arm dispatcher in
`<WidgetFrame>`. Each non-Text body fetches via the existing Story
2.4 `listFilteredCollectionEntries` resolver (no new GraphQL
resolver) and subscribes to `BlockChangeEvent` filtered to its OWN
`dataSourceId` — per-source subscriptions are owned by each body, NOT
fanned through `<DashboardView>` (which still subscribes per-dashboard
for layout sync only). Bodies are wrapped in `React.memo` keyed on
`(entry, dataSource?.id)` so Story 3.4's drag-resize ticks won't
re-render unrelated widget bodies. `<WidgetConfigDialog>` extends
with per-type panels (text textarea + 10 000-char counter; metrics
aggregate + property selects; calendar dateProperty select; list
source-only); the kebab "Change source" menu item is renamed to
`"Configure"` (single umbrella entry per widget). Save sends
`{ dataSourceId?, config? }` only with the keys that changed —
omitting `config` preserves the existing one server-side (cascade
rule, AC2.3). **`<CalendarGrid>` gains an additive `density?:
'standard' | 'compact'` prop** (default `'standard'` keeps Story 2.6
callers behaviour-identical; `'compact'` caps chips at 1 per cell and
shrinks padding for the widget body — no fork). Aggregation for
`<MetricsWidgetBody>` is **client-side at v1** with a soft cap of
1 000 entries (the `dashboardData(id)` batched resolver + SQL
aggregate pushdown is the perf-pass deferred to Story 3.4 per
`epics.md:790-794`). `<TextWidgetBody>` ships a minimal in-tree
markdown renderer (paragraphs, h1-h3, bold/italic, inline code, code
blocks, lists, links with `javascript:` allowlist filtering) — the
spec called for `@platejs/markdown`'s static editor, but constructing
a Plate static instance per widget drags in the editor kit and
testing it in jsdom is finicky; the Plate path is tracked in
`deferred-work.md` for the day a Text widget actually needs tables/
footnotes. Editing happens through the dialog (read-only body).

**Story 3.4 addendum — bulk layout PATCH endpoint + edit-mode
state machine + `validate_geometry_fields` shared helper.** Story 3.4
adds the `PATCH /api/blocks/{id}/layout` endpoint (geometry-only —
`dataSourceId` / `config` stay on the per-widget PATCH per Story 3.3
contract). Body shape `{ widgets: [{ id, x, y, w, h }, ...] }` with
`deny_unknown_fields` per-entry; service `widget_service::patch_layout`
acquires `lock_block_in_tx` exactly once (NOT the double-lock smell
from `add_widget`), validates body-side via the new shared helper
`block_service::validate_geometry_fields(x, y, w, h, index)`
(`pub(crate)` — single source of truth for the per-axis caps), applies
each patch in-place via `read_layout` → mutate → `validate_layout_value`
defence-in-depth → `write_layout_in_tx` strip-then-merge. The
`validate_geometry_fields` helper tightens caps to **`w ≤ 4 && h ≤ 4`**
(epic AC "1×1 to 4×4") AND **fixes the `x + w*3 ≤ 12` boundary** (the
historical `x + w ≤ 12` rule was inconsistent with Story 3.3's
3-col-unit rendering — under the legacy rule a `(x=5, w=4)` widget
passed validation yet rendered at columns 6..18, off-grid by 6). The
fix is in scope here because 3.4 is the first story where user-driven
`x` becomes a real input. **No new error code arms** — the existing
`VALIDATION_ERROR_LAYOUT_ENTRY_GEOMETRY` / `_LAYOUT_DUPLICATE_ID` /
`_WIDGET_NOT_FOUND` cover everything the bulk endpoint can reject.
**No new `db/` ↔ `services/` exception introduced** — `patch_layout`
calls existing kind-agnostic primitives (`lock_block_in_tx`,
`read_layout`, `merge_block_properties_in_tx`). The locked-tx +
strip-then-merge posture means concurrent `patch_layout` ↔
`add_widget` ↔ `properties.title` PATCH all compose correctly
(integration tests gate `patch_layout_concurrent_with_add_widget_serializes`
+ `patch_layout_preserves_concurrent_title_patch`).

Frontend: `<WidgetFrame>` switches to **explicit
`gridColumnStart` / `gridRowStart`** (with a defensive `colSpan` clamp
on stale `(x + w*3 > 12)` rows) — Story 3.3 only set spans, so 3.4 is
the first time `entry.x` / `entry.y` actually position widgets.
`<DashboardGrid>` mounts a `<DndContext>` (5px PointerSensor + a
KeyboardSensor for a11y completeness; the AC9 keyboard arrow handlers
live at the `<WidgetFrame>` level via `onKeyDown`, NOT through
`<DndContext>`'s built-in keyboard nav) and sets
`gridAutoRows: ${ROW_HEIGHT_PX}px` (= 120 px shared constant) so the
snap math in `useGridGeometry::snapDragDelta` and the visual grid
agree. The new pure-fn `snapDragDelta(delta, geometry, current,
'move' | 'resize')` is the canonical drag/resize math — clamps `w`/`h`
to 1..=4 and respects the corrected `x + w*3 ≤ 12` boundary.
`<WidgetFrame editMode>` toggles a drag handle (`GripVertical`) +
resize corner (`absolute bottom-1 right-1 cursor-se-resize`), HIDES
the kebab menu (no double-affordance during layout edit), wraps the
body slot in `pointer-events: none + aria-hidden="true"` (resolves
Story 3.3's deferred "drag-to-reschedule on Calendar widget" gesture
conflict — the body is frozen while edit-mode is on), and wires
arrow-key + Shift+arrow handlers per AC9. `<EditLayoutToolbar>` is a
pure presentational shell (`Done` primary + `Cancel` ghost +
`role="toolbar"` keyboard hint); visibility owned by `<DashboardView>`.
`<DashboardView>` adds `editMode` / `editingDraft` state, snapshots
`entries` into the draft on enter, calls `patchLayout(...)` on Done +
`applyServerBlock` on success, **pauses** the per-dashboard realtime
subscription via `editModeRef` so cross-tab UPDATEs do not clobber the
user's edits, and surfaces `VALIDATION_ERROR_WIDGET_NOT_FOUND` (cross-
tab race recovery — exit edit-mode + refetch) and
`VALIDATION_ERROR_LAYOUT_ENTRY_GEOMETRY` (out-of-bounds — stay in
edit-mode for retry) with distinct toast copy. The "Edit layout"
trigger uses `hidden md:inline-flex` (mobile gating — drag/resize is
unreachable below 768 px since the dashboard collapses to a single
column per Story 3.1 AC5).

**Story 3.5 addendum — multi-dashboard navigation surface +
`SidebarSection` per-row context menu + `handleRenamePage` dispatch
fix.** Story 3.5 turns the sidebar `Dashboards` section into the
canonical multi-dashboard discovery surface. Three frontend deltas, no
new backend code paths:
1. **`<SidebarSection>` widens its contract.** A new optional prop
   `onCreate?: () => void` mints a section-level `+` icon button next
   to the title (aria-label `New {singular}`, derived from the plural
   `title` prop — deliberately distinct from the global dropdown's
   `Create new dashboard` menuitem so tests disambiguate by accessible
   name). When `onCreate` is provided, the section header stays
   visible **even with zero items** — the empty `<ul>` is suppressed
   but the header + `+` affordance remain reachable. Sections without
   `onCreate` (Favorites / Recent) keep the Story 1.x hide-when-empty
   posture. Per-row `<ContextMenu>` mirrors `PageTree.tsx:262-345`:
   `Rename` / favorite-toggle / `Copy link` / `Delete`. **No
   `Duplicate`** for dashboards (backend `duplicate_page` rejects
   non-page kinds; surfacing a menu item that always errors is worse
   than no item).
2. **`Sidebar.tsx` removes the `dashboardIds.length > 0` gate around
   the `Dashboards` section instance** and forwards the per-row
   callbacks (`onRenamePage`, `onToggleFavorite`, `isFavorite`,
   `onDeletePage`) plus `onCreate={onCreateDashboard}`. The
   between-sections divider keeps its `dashboardIds.length > 0` check
   so a divider doesn't render above an empty dashboards section.
3. **`App.tsx::handleRenamePage` dispatches by block type via
   `blockRoutePath(block)`** (mirror of `handleSelectPage`'s posture).
   Pre-3.5 the handler hard-coded `/page/{id}` which 404'd dashboards
   and silently mis-routed collections (latent Story 1.x bug). Fallback
   to `/page/{id}` covers the not-found edge case. `<DashboardView>`
   already reads `location.state.focusTitle` so no consumer change.
   `<DatabaseView>` does NOT yet read `focusTitle` — exposed as a
   latent gap in `deferred-work.md`. **No new `db/` ↔ `services/`
   exception introduced** — Story 3.5 is frontend-only at the
   implementation layer; the only backend change is one new contract
   integration test (`two_dashboards_have_independent_layouts`) that
   gates per-dashboard layout isolation against any future shared-cache
   regression. `useFavorites` stays block-id-agnostic so favoriting a
   dashboard is identical to favoriting a page (the dashboard then
   appears in BOTH the `Favorites` AND the `Dashboards` sections, same
   posture as a favorited page in the page tree). Mobile / touch is
   covered by `@base-ui/react/context-menu`'s built-in long-press
   gesture (no per-platform code needed). Drag-reorder of dashboards in
   the sidebar is intentionally still deferred (cross-cutting with
   collections — `App.tsx::handleMovePage` continues to bail with
   `Dashboards cannot be moved yet`); that lands together with the
   collection drag-reorder in a future top-level reorder story.

**Story 4.1 addendum — `users` + `sessions` tables + `CallerIdentity`
middleware (loose by default) + `/login` route + `<RequireAuth>` guard.**
Story 4.1 is the foundation of Epic 4 — it ships the auth half (login
/ refresh / logout / CallerIdentity extraction) without a per-endpoint
strict-auth gate, so the existing 3.x test surface (489 tests, with
+19 from 4.1) keeps passing while Stories 4.2-4.6 incrementally tighten
the gate. **Schema (migration 007)**: `users(id, email, password_hash,
created_at, updated_at)` with a `LOWER(email)` expression index for
case-insensitive lookup; `sessions(id, user_id, refresh_token_hash,
access_token_hash, refresh_expires_at, access_expires_at, revoked_at,
last_used_at, created_at)` with partial indexes on the active set
(`WHERE revoked_at IS NULL`). Tokens are stored as **HMAC-SHA256
hashes** (key from `DEVOTION_TOKEN_HMAC_KEY` env, or per-process random
+ warning if missing) so a DB dump never yields raw tokens. Passwords
are **argon2id** (RFC 9106 / OWASP 2025 recommendation). **Bootstrap
from env**: on first boot of an empty `users` table, if
`DEVOTION_BOOTSTRAP_USER_EMAIL` + `DEVOTION_BOOTSTRAP_USER_PASSWORD`
are set, create one user; idempotent on re-boot. **Three REST endpoints**
under `/api/auth/{login,refresh,logout}` — login returns
`{ user, access_token, refresh_token, access_expires_at }` and sets
`Set-Cookie: refresh_token=…; HttpOnly; Secure; SameSite=Lax;
Max-Age=7776000` (90 days) for browsers + the same token in the JSON
body for Tauri / native clients that can't read HttpOnly cookies.
Refresh is **single-use rotation under transaction** (revoke old +
insert new in one tx) — defends against refresh-token theft. Logout
revokes the matching session, returns 204, idempotent. Login uses
**constant-time** argon2id verify even on unknown-email path (dummy
verify against a stub hash) — no user-enumeration via timing.
**`CallerIdentity` middleware**: mounted on the top-level Router; reads
`Authorization: Bearer …` if present, looks up the matching unrevoked
session, injects `axum::Extension(CallerIdentity)`. **LOOSE BY
DEFAULT** — no header → request proceeds without the extension; bad /
expired / revoked token → hard 401. Stories 4.2+ add the strict gate
on specific handlers via `Extension(caller): Extension<CallerIdentity>`.
**Frontend `<AuthProvider>` + `useAuth()` + `<RequireAuth>` + `<LoginRoute>`**:
provider mounted between `<UrqlProvider>` and `<App />` in `main.tsx`;
silent refresh on mount populates the user when the cookie is still
valid; `accessToken` is in **memory only** (refs, never localStorage —
XSS protection); `apiFetch` (the existing `request<T>` helper) is
enriched with auto-`Authorization` + transparent 401 refresh-and-
retry-once via the `registerAuthBridge` indirection (avoids the
`api.ts` ↔ `lib/auth.tsx` import cycle). `<RequireAuth>` wraps every
editing route in `<Layout>` (`/`, `/page/:id`, `/database/:id`,
`/dashboard/:id`, `/trash`); the wall route `/wall/:id` and `/login`
itself stay public (the wall route gets device-token auth in Story
4.5, NOT user-token auth). The `/login` route is registered as a
**SIBLING of `/*`** in `<App>` (mirror of Story 3.6 `/wall/:id`), so
`<Layout>`'s sidebar / search palette / Cmd+/+K key handlers never
mount on the login surface. **Explicit cross-cutting deferrals**:
signup UI, password reset, 2FA / WebAuthn / passkey, biometric unlock
(Tauri keychain), `CallerIdentity::Device` + `::Guest` arms (4.4 / 4.5),
per-endpoint strict-auth gate (4.2-4.6), audit log of auth events,
rate-limiting on login, sessions UI, GraphQL urql `authExchange`. The
auth endpoints THEMSELVES use `Option<Extension<CallerIdentity>>` to
avoid the chicken-and-egg of "you need auth to log in"; `logout`
optionally reads it to identify which session to revoke.

**Story 3.6 addendum — `/wall/:id` chromeless surface + `wallMode`
prop chain + `html.wall { font-size: 24px }` global scale.** Story 3.6
ships the household-facing wall display mode: a dedicated `<WallView>`
component mounted at `/wall/:id` as a SIBLING of the catch-all `/*`
route in `<App>` (NOT nested under `<Layout>`), so `<Sidebar>` /
`<SearchPalette>` / Cmd+/+K key handlers never mount. This is the
structural promise of "no chrome" — not a per-component conditional.
`<WallView>` mounts a `<WallClock>` (live HH:mm + french date,
per-minute aligned ticks via a single boundary `setTimeout` then
`setInterval(60_000)`) above `<DashboardView wallMode />` and toggles
`<html class="wall">` on mount/unmount via `useEffect`. The class is
the ONE viable lever for global Tailwind v4 rem scaling: `index.css`
adds `html.wall { font-size: 24px }` (1.5x default 16 px) so every
rem-based utility (text, padding, gap, min-h) inflates 1.5x, hitting
NFR23 readability + UX spec line 320's 66 px touch targets without
per-element overrides. **Additive `wallMode?: boolean` prop chain**
mirrors Story 3.3's `<CalendarGrid density>` precedent: default
`false`, propagated from `<DashboardView>` → `<DashboardGrid>` →
`<WidgetFrame>` → `<CalendarWidgetBody>` / `<ListWidgetBody>` /
`<QuickAddInput>` (and `<DashboardEmptyState>` for the read-only
"Add some from the editing dashboard" message variant). When
`wallMode === true`: title `<input>` becomes a static `<h1>`; the
`+ Widget` / `Edit layout` chrome is suppressed; the `focusTitle`
effect and the title autosave debounce both early-return; the kebab
menu (Configure / Remove) on each `<WidgetFrame>` is suppressed; the
`<CalendarWidgetBody>` chip click handler and the `<ListWidgetBody>`
row click handler both no-op (without device-token gating, navigate
to `/page/{id}` would dump the household member out of the kiosk —
read-only is the conservative v1 posture); `<QuickAddInput>`'s
`<input>` gains a wall-only `min-h-[66px]` class. The sidebar's
`<SidebarSection>` per-row context menu (Story 3.5) gains an
`Open in wall mode` item gated on `page.type === 'dashboard'` (the
PageTree menu does NOT — pages and collections are not wall-suitable).
**Auto-refresh** is fully inherited from Stories 3.2 (per-dashboard
`useBlockChangeSubscription`) and 3.3 (per-source widget body
subscriptions); `wallMode` does not touch the subscription pipe.
**Explicit Epic 4 deferral** — the epic AC mentioned device-token
auto-auth + restricted-device `allowed_dashboards` enforcement, but
the `devices` table + `CallerIdentity::DeviceLevel::Restricted` +
`subscribeBlockChanged` permission filtering all live in Epic 4
(`back/src/api/graphql/mod.rs:513` SECURITY TODO already names
Epic 4 as the home). The current posture (anyone with the URL
renders the dashboard read-only) is the same as the rest of the
unauthenticated API surface and is explicitly accepted for v1; the
deferred-work entry slots Epic 4 in cleanly. **No new backend code
paths**, **no new `db/` ↔ `services/` exception** — Story 3.6 is
frontend-only at the implementation layer.

## Security Model

4-tier encryption (Vault/YubiKey → Zero-knowledge/biometrics → Server-encrypted → At-rest).
Zanzibar-style permissions (custom Rust, in-memory graph). Device management (trusted/restricted/guest).
See `docs/security-model.md`, `docs/permission-gaps.md`, `docs/request-flow.md`.

## Project Structure

```
front/          # React frontend (Vite dev server on :3334)
back/           # Rust/Axum backend (server on :3333)
src-tauri/      # Tauri 2.x shell (desktop/mobile app)
shared/         # Shared Rust crate (models, crypto, events)
docs/           # Architecture reference docs (security, permissions, request flow)
_bmad/          # BMad agent configuration & skills
_bmad-output/   # Generated artifacts (PRD, architecture, brainstorming)
```

## Development Commands

All commands run from the project root via `bun run`.

### Dev (launches services)

```bash
bun run dev              # PostgreSQL + backend + frontend (browser on :3334)
bun run dev:tauri        # PostgreSQL + backend + Tauri desktop window
bun run dev:ios          # PostgreSQL + backend + Tauri iOS simulator
bun run dev:android      # PostgreSQL + backend + Tauri Android emulator
bun run dev:back         # Backend only (needs DB running)
bun run dev:front        # Frontend only (needs backend running)
```

### Build (production)

```bash
bun run build            # Build backend (release) + frontend
bun run build:back       # Rust release build only
bun run build:front      # TypeScript check + Vite build only
bun run build:tauri      # Build Tauri desktop app (all platforms)
```

### Test

```bash
bun run test             # All tests (Rust + Frontend)
bun run test:back        # Rust tests only (cargo test)
bun run test:front       # Vitest frontend tests only
```

### Database

```bash
bun run db:start         # Start PostgreSQL (idempotent — safe if already running)
bun run db:stop          # Stop PostgreSQL
bun run db:reset         # Drop volumes + restart (WARNING: deletes all data)
```

### Notes

- `db:start` is idempotent: re-running it when PostgreSQL is already up is a no-op.
- Backend dev uses **bacon** (hot-reload): auto-recompiles and restarts on file changes in `back/src/` and `shared/src/`.
- Run `bacon` interactively for TUI mode (switch between run/test/clippy with keyboard shortcuts).
- Tauri commands (`dev:tauri`, `dev:ios`, `dev:android`) automatically launch Vite via `beforeDevCommand`.
- First Tauri/iOS/Android build is slow (~5-10 min), subsequent builds are incremental.
- Mobile dev requires the backend reachable: simulator uses localhost, physical devices need your LAN IP.
- Backend needs `DATABASE_URL` env var — copy `.env.example` to `.env` on first setup.

## Communication

- All conversations and documents with the user should be in **French**
- Document output (code comments, commit messages, technical docs) in **English**
