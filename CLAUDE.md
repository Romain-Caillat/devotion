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

**Story 4.2 addendum — `permissions` + `groups` + `group_members`
tables + in-memory `PermissionGraph` + auto-owner-on-create hook.**
Story 4.2 ships the permission half of Epic 4 (Story 4.1 was the auth
half). Migration `008_create_permissions_and_groups.sql` introduces
the canonical Zanzibar tuple table (`permissions(id, object_type,
object_id, relation, subject_type, subject_id, granted_by, created_at)`
with `UNIQUE (object_id, relation, subject_type, subject_id)` so
re-grants are idempotent) plus the empty-but-present `groups` /
`group_members` tables so the resolver's group-resolution arm is
exercisable end-to-end. `relation` and `subject_type` are TEXT (not
ENUM) — future stories can add new role names without a schema
migration; the Rust-side `Relation` (`Owner > Admin > Editor >
Commenter > Viewer` via numeric `Ord`) and `PermissionSubjectType`
(`User | Group` only — `Device` and `Guest` from
`services::auth::SubjectType` are constrained outside the tuple
model) are the runtime enforcers, with `from_wire_str` skip-with-warn
on unknown values. **`back/src/services/permission_service.rs`** is
the canonical resolver module: `PermissionGraph` wraps an internal
`tokio::sync::RwLock<PermissionGraphInner>` with three maps —
`parents: HashMap<Uuid, Option<Uuid>>`, `tuples: HashMap<Uuid,
Vec<PermissionTuple>>`, `groups: HashMap<Uuid, HashSet<Uuid>>`. The
hot path `can_access(user_id, block_id, required) -> bool` walks the
parent chain from `block_id` upward (bounded by `MAX_DEPTH = 64`
with warn-and-false on cap-hit — the safety belt against a future
parent cycle), checking tuples for a `User` match OR a `Group` match
resolved through the in-memory groups map; returns true on the first
`tuple.relation >= required` match. **`build_from_db`** rebuilds the
graph at boot (3 SQL reads: alive blocks → parents, all tuples,
group_members → groups) and is idempotent so callers can re-issue
it (future `/api/admin/permissions/rebuild` hook). Mounted as
`axum::Extension(Arc<PermissionGraph>)` in `main.rs` AFTER `auth_state`
so handlers can read both. **Auto-owner-on-create hook**:
`block_service::create_page`, `create_dashboard`, and
`collection_service::create_database` gain
`(created_by: Option<Uuid>, permission_graph: Option<&PermissionGraph>)`
parameters. When BOTH are `Some` (production path under Story 4.3+),
the freshly-created block gets a `(block, owner, user, creator)`
tuple inserted via `db::permissions::insert_tuple` (`ON CONFLICT
(object_id, relation, subject_type, subject_id) DO UPDATE SET
granted_by = EXCLUDED.granted_by RETURNING id` — idempotent
re-grants) AND mirrored into the in-memory graph (`add_block` +
`add_tuple`). When EITHER is `None` (test routers, or the loose
production path while the strict-auth gate is not yet wired), the
block is created with no tuple — same posture as Stories 1.x-3.x;
**no test refactor required**. `move_page` and `permanent_delete_block`
gain `permission_graph: Option<&PermissionGraph>` for `set_block_parent`
/ `remove_block` mirroring (the latter ALSO issues `DELETE FROM
permissions WHERE object_id = $1` to drop orphaned tuples — there's
no FK CASCADE because the architecture allows future `object_type='view'`
permissions which would break the FK). Handlers extract
`Option<Extension<CallerIdentity>>` AND
`Option<Extension<PermissionGraphExt>>` and forward both — the
loose Option pattern from Story 4.1 is the precedent. **Layering
rule preserved**: `db/permissions.rs` is a pure SQL adapter (takes
plain `&str` for `relation` / `subject_type`); the kind-aware enums
+ resolver logic live in `services/permission_service.rs`. **No
new `db/` ↔ `services/` exception introduced** —
`db::blocks::with_schema_locked` stays the only documented one. The
single most important resolver invariant: SQL writes happen FIRST
(durability), in-memory mutations SECOND (perf cache). On SQL
failure the graph is untouched. On in-memory failure the SQL row
stays and operational drift is detected at the next `build_from_db`.
**Explicit deferrals to Story 4.3+**: per-endpoint strict-auth gate
on `/api/blocks/*` (paired with Grant + cascade revoke in 4.3 — the
gate without grants would 404 every existing block); `<ShareDialog>`
UI + `POST /api/permissions` + cascade revoke (4.3); GraphQL
`permissionsByObject` query + subscription permission filtering
(4.3, closes the `back/src/api/graphql/mod.rs:513` SECURITY TODO);
retroactive permission backfill for pre-4.2 blocks (4.3 migration);
`CallerIdentity::Device` ∩ Permissions (4.6); `CallerIdentity::Guest`
scope (4.4); encryption-tier intersection (4.7); audit log (4.8).
Frontend untouched in 4.2 (resolver is purely backend infrastructure).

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

**Story 4.3 addendum — Grant + cascade-revoke + household + GraphQL
bridge + subscription filter + `<ShareDialog>` UI.** Story 4.3 ships
the consume half of the permission system Story 4.2 established
(resolver + auto-owner-on-create). Migration `009_groups_unique_name_and_household.sql`
adds `UNIQUE (groups.name)` so the lazy-create household primitive
(`permission_service::get_or_create_household_group`) converges
under concurrent callers via `ON CONFLICT (name) DO NOTHING`. No
seed insert for `'foyer'` — the row is created on the first user
click. **`AppError::Forbidden(code: String)`** is the new 403 variant:
symmetric to `Unauthorized` (same structured-code wire shape; the
GraphQL mapping in `app_error_to_gql` extends with the same arm).
Used by `INSUFFICIENT_ROLE_TO_GRANT`, `GRANT_RELATION_EXCEEDS_OWN`,
`INSUFFICIENT_ROLE_TO_REVOKE`, `LAST_OWNER_PROTECTED`,
`READONLY_DEVICE` (reserved for Story 4.6).

**`db::permissions` extension**: 15 new pure-SQL adapters
(`find_tuple_by_id`, `delete_tuple_by_id_in_tx`,
`list_tuples_by_grantor_and_objects_in_tx` — the
`= ANY($2::uuid[])` shape, `list_tuples_by_object`, `find_user_by_id`,
`find_user_email_by_id`, `find_group_by_id`, `find_group_name_by_id`,
`find_or_create_group_by_name`, `insert_group_member`,
`delete_group_member`, `list_group_members`,
`backfill_orphan_owner_tuples`, `count_users`, `first_user_id`,
`list_users`). `TupleRow` + `TupleRowFull` are `pub(crate)` — the
kind-aware mapping stays in `services::permission_service` (no new
`db/` ↔ `services/` exception).

**`PermissionGraph` additions**:
- `descendants(root) -> HashSet<Uuid>` — BFS down the parents map,
  bounded by `MAX_DEPTH = 64` (same cap as `can_access`). Used by
  the cascade-revoke subtree expansion.
- `direct_owner_count_excluding(object_id, exclude_id)` — for the
  last-owner protection check.
- `effective_relation(user_id, block_id) -> Option<Relation>` —
  returns the HIGHEST role a user has via the parent-chain walk.
  Used by Grant / Revoke role checks AND by the new
  `effectiveRoleOnBlock` GraphQL resolver.

**`permission_service::grant`** — role-validation flow:
1. `caller_role = effective_relation(caller_id, object_id)`. None →
   `404 NotFound` (Gap #13). `< Admin` →
   `403 INSUFFICIENT_ROLE_TO_GRANT`.
2. `relation > caller_role` → `403 GRANT_RELATION_EXCEEDS_OWN`.
3. Subject existence check (user OR group). Missing →
   `400 VALIDATION_ERROR` (defence-in-depth — `granted_by` has no
   FK on `users(id)` per the 4.2 deferred-work).
4. `db::permissions::insert_tuple` with `granted_by = caller_id`
   (idempotent via `ON CONFLICT DO UPDATE SET granted_by =
   EXCLUDED.granted_by RETURNING id`).
5. Mirror into the in-memory graph via `add_tuple`.

**`permission_service::revoke`** — subtree-bounded cascade per the
architecture spec's "all tuples where granted_by = X are also
removed, recursively":
1. Load tuple T. Not found → `404`.
2. `caller_role on T.object_id`: missing → `404`; `< Admin` →
   `403 INSUFFICIENT_ROLE_TO_REVOKE`.
3. **Last-owner protection (direct level — v1 conservative
   posture)**: if T is the only User-Owner tuple on T.object_id
   → `403 LAST_OWNER_PROTECTED`. The parent-chain-aware variant
   ("any owner anywhere up the chain") is a future enhancement;
   inheritance from a parent does NOT count for protection at v1.
4. Compute `subtree = graph.descendants(T.object_id)`.
5. Open SQL transaction; delete T.
6. BFS-like cascade: for each grantor X (starting with T.subject_id),
   find every tuple `T'` where `T'.granted_by = X AND T'.object_id
   ∈ subtree`; delete each; recurse on `T'.subject_id`. Visited
   `(subject_id, object_id)` pairs tracked in a `HashSet` to avoid
   revisits if the granted_by graph has a defensive cycle. Total
   visits capped at `MAX_CASCADE_VISITS = 256` (defensive paranoia;
   real-world cascades ≤ 5).
7. `tx.commit()` (durability anchor).
8. Mirror deletions into the graph via `remove_tuple_by_id` AFTER
   commit (single-write-source invariant).

**`permission_service::list_by_object`** — returns
`Vec<PermissionRow>` with `subject_label` resolved server-side
(user email OR group name; falls back to UUID string on missing).
Sorted by `(relation DESC, subject_label ASC)`. Caller must have
`≥ Viewer` on the target; otherwise `404` (Gap #13).

**Household primitives** — `get_or_create_household_group`,
`add_household_member`, `remove_household_member`,
`list_household_members`. All idempotent; mirror group membership
writes into the in-memory graph via `add_group_member` /
`remove_group_member`. Canonical household name is `"foyer"`.

**`backfill_orphan_owners`** — three guard arms:
1. `count_users == 0` → noop (bootstrap not done yet).
2. `count_users > 1` → `tracing::warn!` + skip (multi-user setup
   must run the equivalent SQL manually with a chosen owner_id).
3. `count_users == 1` → SQL: `INSERT INTO permissions ... SELECT
   'block', b.id, 'owner', 'user', $1, $1 FROM blocks WHERE alive
   = true AND parent_id IS NULL ON CONFLICT DO NOTHING RETURNING
   id, object_id`. Each returned (tuple_id, object_id) is mirrored
   into the graph. Sub-blocks inherit through the parent chain —
   targeting ROOTS ONLY for efficiency.

Wired into `main.rs` AFTER `PermissionGraph::build_from_db` so the
graph reflects the post-backfill state on the same boot. Idempotent
across reboots (SQL `ON CONFLICT DO NOTHING` catches existing
tuples).

**REST endpoints** (`back/src/api/rest/permissions.rs`):
- `POST /api/permissions` — grant
- `DELETE /api/permissions/{tuple_id}` — revoke + cascade
- `GET /api/permissions/by-object/{object_id}` — list
- `POST /api/groups/household` — idempotent create
- `GET /api/groups/household/members` — roster
- `POST /api/groups/{group_id}/members` — add member
- `DELETE /api/groups/{group_id}/members/{user_id}` — remove member
- `GET /api/users` — minimal `{id, email}` list for the v1 picker

Every handler resolves `caller_or_unauthorized(caller)` on entry
(strict-auth — missing header → `401 INVALID_ACCESS_TOKEN`). The
`PermissionGraph` extension is required (surfaces as
`500 INTERNAL_ERROR` if not mounted — wiring bug, not user-reachable).

**`caller_or_unauthorized` helper** in `back/src/middleware/auth.rs`
— converts `Option<Extension<CallerIdentity>>` (from Story 4.1's
loose middleware) into the required identity. The handlers stay
on `Option<Extension<...>>` for ergonomics; the helper does the
401 conversion. Same pattern as `permissions.rs`; flips to every
`/api/blocks/*` handler in 4.3b' (deferred — needs the mechanical
refactor of ~110 existing tests in `blocks_test.rs` +
`collections_test.rs`).

**Wider graph-mirroring sweep**: `block_service::duplicate_page` +
`block_service::restore_page` + `collection_service::create_entry`
all gain `permission_graph: Option<&PermissionGraph>`
(`duplicate_page` also gains `created_by: Option<Uuid>`). Each
mirrors the new (or restored) block into the in-memory graph:
- `duplicate_page` calls `set_owner_on_create` for the duplicator
  (mirror of macOS Finder "Duplicate" semantics: you own the copy
  regardless of source ownership).
- `restore_page` calls `graph.add_block` (the block's existing
  owner tuple is preserved — soft-delete doesn't drop tuples).
- `create_entry` calls `graph.add_block(entry, Some(collection_id))`
  so `can_access` walks find the parent collection's tuples (no
  explicit owner tuple — entries inherit by design).

**GraphQL caller bridge** —
`build_schema(pool, event_sender, permission_graph: Arc<PermissionGraph>)`
now takes the graph as a third arg and stuffs it into the schema's
process-global `.data(...)`. `graphql_handler` in `main.rs` reads
the per-request `Option<Extension<CallerIdentity>>` and attaches it
to the GraphQL request via `req.data::<Option<CallerIdentity>>(...)`.
Helpers `caller_from_ctx`, `require_caller`,
`permission_graph_from_ctx` in `back/src/api/graphql/mod.rs`
centralise the boilerplate. New resolvers:
- `permissionsByObject(objectId: ID!): [PermissionTupleObject!]!`
  — auth required, 404-on-deny.
- `effectiveRoleOnBlock(blockId: ID!): String!` — returns the
  wire string of the caller's highest relation or `"none"`.

The per-existing-resolver gating (`block`, `pages`, etc.) is
deferred to 4.3b' alongside the REST gate flip — they share the
test-helper requirement.

**`block_changed` subscription filter** — closes the Story 1.12
`SECURITY TODO` at `back/src/api/graphql/mod.rs:513`. Filter wraps
the `BroadcastStream` and, per event, calls
`graph.can_access(caller.subject_id, event.id, Relation::Viewer)`.
Unauthenticated subscribers (no `CallerIdentity` in the GraphQL
context) receive an empty stream — no events at all. **Known v1
gap**: DELETE events for a block the caller could formerly see
are NOT delivered (the block is gone from the graph;
`can_access` returns false). Frontend recovers via the next page
reload. A future story can carry the block's `parent_id` inside
the event so the parent's caller still sees the DELETE.

**Frontend `<ShareDialog>` UI** (4.3c) — `front/src/features/permissions/`:
- `ShareDialog.tsx` — three sections (Household preset →
  `createHouseholdGroup` then `grantPermission` with
  `subjectType=group, relation=editor`; Specific user → user picker
  + role select; Link → placeholder for Story 4.4) plus the current
  access list with per-row Revoke + shadcn `<AlertDialog>` confirm
  copy mentioning the subtree cascade.
- `RoleBadge.tsx` — friendly-label mapping (`"Editor — can edit"`,
  etc.); intentionally hides the wire string from the UX (UX spec
  §"No Zanzibar jargon anywhere").
- `useShareDialogPermissions(objectId, open)` — 5s polling refetch
  while dialog open (v1 cross-tab grant/revoke sync — a dedicated
  `permissionChanged` subscription is deferred).
- `useEffectiveRole(blockId)` — fetches the caller's role via the
  new GraphQL resolver; consumers gate on
  `effectiveAtLeast(role, 'admin')` to render the trigger.
- Share trigger button mounts on `<PageView>`, `<DatabaseView>`
  (tabpanel header), `<DashboardView>` (CTA group; suppressed in
  `wallMode`).

**Layering rule (CLAUDE.md) preserved** — all grant/revoke/list/cascade
logic lives in `services::permission_service`. `db::permissions` is a
pure SQL adapter (plain `&str` / `Uuid` / `&[Uuid]` args). The single
documented `db/` ↔ `services/` exception (`db::blocks::with_schema_locked`)
stays the only one. **Single-write-source invariant** — SQL writes
happen FIRST (durability anchor); in-memory mutations SECOND (perf
cache). For the cascade, the SQL transaction commits THEN the
in-memory `remove_tuple_by_id` calls fire.

**Explicit deferrals from 4.3** (each tracked in `deferred-work.md`):
- **4.3b' — REST gate flip on `/api/blocks/*`** + per-existing-resolver
  GraphQL gate. Both need `mount_router_with_auth` in `tests/common/`
  + bulk caller mounting in `blocks_test.rs` + `collections_test.rs`
  + every fixture block needs an owner tuple for the test caller.
  The `ensure_can_read` / `ensure_can_write` service helpers ship in
  4.3 flagged `#[allow(dead_code)]` until 4.3b' wires them.
- **Time-limited sharing links + `<GuestView>`** — Story 4.4.
- **Device-token auth for the wall + `CallerIdentity::Device`** —
  Story 4.5.
- **Restricted-device intersection** — Story 4.6.
- **Encryption-tier intersection** — Story 4.7.
- **Audit log of permission changes** — Story 4.8.
- **Permission-change subscription channel** — frontend
  cross-tab share-dialog refresh is on a 5s poll until then.
- **`block_changed` DELETE-event v1 gap** — once the event carries
  `parent_id` the filter can keep delivering DELETEs to parent
  viewers after the child is gone.
- **SQL pushdown of the `pages` resolver permission filter** —
  in-memory filter is fine until workspaces grow past ~10k blocks.
- **`move_page` cross-permission validation** — moving a page
  under a parent the caller can't see still works today.

**Story 4.4 addendum — guest sharing links: `share_tokens` table +
`CallerIdentity::Guest` arm + `can_guest_access` scope-walk + `<GuestView>`
chromeless read-only surface.** Story 4.4 ships the third `<ShareDialog>`
mode (the "Link" placeholder Story 4.3 left) and the FIRST non-user
authentication path. **The token IS the grant**: a guest has no
`users(id)` row, no `permissions` tuple — read authorization is the
share token's `scoped_blocks` list resolved through
`PermissionGraph::can_guest_access(scoped_blocks, target)` (a sibling of
`can_access` that walks the SAME `parents` map but checks scope
membership instead of tuples; true iff `target` is a scoped block OR a
descendant of one, bounded by `MAX_DEPTH = 64`).

**Schema (migration 010)** — `share_tokens(id, object_id, scoped_blocks
UUID[], relation TEXT DEFAULT 'viewer', created_by, token_hash,
expires_at, revoked_at, last_used_at, created_at)`. The raw token is
NEVER stored — only its **HMAC-SHA256 hash** (same
`DEVOTION_TOKEN_HMAC_KEY` + `auth::hmac_token`/`auth::random_token`
helpers as Story 4.1 sessions, both promoted to `pub(crate)`). Partial
index `idx_share_tokens_active_hash ... WHERE revoked_at IS NULL` is the
validation hot path. **No FK on `object_id`** (mirror of `permissions`);
`block_service::permanent_delete_block` drops dangling links via a
best-effort sequential `db::share_tokens::delete_by_object_or_scope`
(NOT a tx — mirrors the existing `delete_tuples_by_object` posture).

**`db::share_tokens`** is a pure SQL adapter (`insert_share_token`,
`find_active_by_hash`, `touch_last_used`, `list_by_object`, `find_by_id`,
`revoke_by_id`, `delete_by_object_or_scope`; `ShareTokenRow` is
`pub(crate)`). **`services::share_token_service`** owns the kind-aware
logic: `mint` (caller `>= Admin` via `effective_relation` else
`403 INSUFFICIENT_ROLE_TO_SHARE` / `404` below Viewer; scope must be
anchor-or-descendant via `descendants` else
`400 VALIDATION_ERROR_SHARE_SCOPE_ESCAPES_ANCHOR`; TTL ∈ [300s, 90d]
else `400 VALIDATION_ERROR_SHARE_TTL_OUT_OF_RANGE`; empty scope →
`[object_id]`; raw token returned ONCE), `validate` (hash lookup +
`expires_at <= now() → Ok(None)` + best-effort `touch_last_used`),
`list_by_object` / `revoke` (both `>= Admin`; revoke idempotent;
`403 INSUFFICIENT_ROLE_TO_REVOKE_SHARE`). **No new `db/` ↔ `services/`
exception** — `db::blocks::with_schema_locked` stays the only one.

**`CallerIdentity::Guest`** — `auth::caller_identity_for_share_token`
synthesises `{ subject_id: share_token_id, subject_type: Guest,
device_level: Guest, scoped_blocks: Some(..), expires_at: Some(..) }`
(the token id IS the guest's pseudo-identity). The Story 4.1 middleware
gains a fallback branch: after the Bearer-User path, a `?st=<raw>` query
param (so a pasted URL works) OR an `X-Share-Token` header (SPA fetch/WS)
resolves the guest. **Bearer-User wins** if both present;
present-but-invalid share token → `401 INVALID_SHARE_TOKEN`; absent →
loose pass.

**Gate branching** — `permission_service::ensure_can_read` now takes
`&CallerIdentity` and branches: `User` → `can_access(.., Viewer)`;
`Guest` → `can_guest_access(scoped_blocks, id)` AND a defence-in-depth
`expires_at > now()` re-check; `Device` → fail-closed (4.5).
`ensure_can_write` returns 404 for ANY guest (read-only, FR38).
404-on-deny throughout (Gap #13 — a guest out of scope sees the same
404 a stranger sees).

**GraphQL** — new `shareTokenContext` query (resolves the anchor's
`{objectId, blockType, scopedBlocks, expiresAt}` from the token row
keyed by the guest's `subject_id`; non-guest errors). The
`<GuestView>`-consumed read resolvers (`block`, `pages`,
`collectionEntries`, `collectionViews`, `collectionViewByViewType`,
`defaultCollectionView`, `searchCollectionEntries`, `blocksByIds`) gain
a `guest_gate_single` / `guest_filter_blocks` pass that is a NO-OP for
`User`/unauthenticated callers (the full User-path gate is still Story
4.3b') and enforces scope for guests. `block_changed` extends its
`filter_map` to branch on `subject_type` (Guest → `can_guest_access`).

**REST** — `POST /api/share-tokens` (User-only, `>= Admin`; returns
`{id, url, expiresAt}` — URL built from `DEVOTION_FRONTEND_ORIGIN`,
defaulting to the first `ALLOWED_ORIGINS`), `GET
/api/share-tokens/by-object/{id}`, `DELETE /api/share-tokens/{id}`. A
guest token is rejected at these endpoints (`require_user` → 401).

**Frontend** — `<GuestView>` mounts at `/share/:token` (+ nested
`/share/:token/block/:blockId`) as a PUBLIC sibling-of-`/*` route
(mirror of `/wall/:id`, `/login`), so `<Layout>`/`<Sidebar>`/`<RequireAuth>`
never mount. It `registerGuestToken(token)` (threads `X-Share-Token`
to REST via `rawFetch` + the urql `fetchOptions` + the WS `?st=` upgrade
param), resolves `getShareTokenContext()`, and dispatches by block type
to a read-only view: page → `<PageView readOnly />`, collection →
`<DatabaseView readOnly />`, dashboard → `<DashboardView wallMode />`
(reuses the Story 3.6 wall posture). New additive `readOnly?: boolean`
prop on `<PageView>`/`<DatabaseView>` + a `blockId?` override (the guest
routes carry no `:id` param) + `readOnly` threaded into all 5 DB view
children (TableView fully — inline-add hidden, cell-commit guarded;
Kanban/Calendar/Gallery/Timeline guard their create/drag handlers).
`<PlateEditor>` gains `readOnly` (disables collab/persistence). Expiry/
revocation mid-session → `<GuestLinkExpired>`; out-of-scope nav →
`<GuestNotFound>`. The `<ShareDialog>` "Link" section replaces the
placeholder with an expiry-preset `<Select>` (default 48h), `Generate
link` → one-time URL + copy, and an active-links list with per-row
revoke confirm.

**Audit** — partial in 4.4: `share_tokens.last_used_at` +
`tracing::info!` (`share_token.minted/.access/.rejected/.revoked`). The
first-class audit-log database is Story 4.8.

**Explicit deferrals** (each in `deferred-work.md`): granular
entry-level scope picker UI (backend `scoped_blocks` already supports
multi-block scope); custom expiry date-picker; commenter/editor share
links (`relation` column carries the value); full audit log (4.8);
`/api/blocks/*` REST strict-auth gate flip (still 4.3b'); guest file/
signed-URL access (4.9); rate-limit on `POST /api/share-tokens`;
in-flight guest-subscription kill on revoke (the next HTTP query 401s
and tears down the page); device-token auth (4.5); encryption-tier
intersection (4.7); deep per-cell read-only enforcement across the 4
non-Table DB views (the robust fix is the 4.3b' REST write gate, which
404s guest writes server-side regardless of UI).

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
