# Deferred Work — Post-MVP / Future Epics

Items identified during Epic 1 gap analysis (2026-04-11) that are deferred to later milestones.

## Deferred from: code review of story-2-6-calendar-view (2026-04-25)

- **Calendar viewType + `groupBy: null` passes backend validation** — intentional carve-out: the frontend's auto-pick or empty-state UI handles the no-Date case; the backend can't know if a Date property exists yet. Document in `validate_group_by` service-layer comment, not a fix. [back/src/services/view_service.rs::validate_group_by]
- **`groupBy` stored by canonical property NAME is fragile to rename** — pre-existing pattern called out in Story 2.5's deferred work; Calendar inherits the same exposure. Revisit with the property-id system.
- **Optimistic insert phantom on view-type switch during in-flight `createEntry`** — if the user clicks an empty cell, the request is sent, the user switches to Table view before the response, the server creates the entry but the user is never navigated to it; the optimistic UI never lands. Out of scope for v1; revisit with the sharing/concurrency epic. [front/src/features/database/CalendarView.tsx::handleCellClick]
- **`currentMonth` derived from UTC, not user local time** — users in negative-UTC offsets (or just past midnight in positive zones) see "today" highlighted on the wrong-side-of-midnight day relative to their wall clock. Intentional per Dev Notes "UTC-vs-local matching"; per-user timezone setting is deferred to architecture J3+.
- **`parseISO` accepts truncated / malformed ISO fragments and silently mis-buckets** — e.g., `'2026-04-15'` (no `Z`, no time) is treated as local-midnight by `parseISO`, then `getUTCDate()` shifts by the local offset sign. `DateCell.tsx` always emits canonical `Z`-terminated form, so no live data triggers this. Theoretical risk; tighten parsing only when shown to fail. [front/src/features/database/CalendarGrid.tsx::entriesByDay]
- **`viewType` missing on the wire defaults serde to `Table`** — a Calendar PATCH that omits `viewType` would be validated as Table semantics, rejecting valid Date `groupBy`. Frontend always sends `viewType` (Story 2.5 wire-discipline gate); document the contract. [back/src/services/view_service.rs, front/src/lib/api.ts::updateViewConfig]
- **6-row CalendarGrid renders 2 fully-muted rows when the visible month is short** — e.g., February 2026 starts Sunday → cells 28-41 are next month → 2 grey rows. UX polish; consider dynamic 5/6-row layout (Notion does this).
- **`title=` hint on Calendar / Kanban radios invisible to keyboard + screen-reader users** — pre-existing pattern from Story 2.5; needs proper `aria-disabled` + `aria-describedby` overhaul. Inherited.
- **`DatabaseToolbar` disabled fallback renders 6 sibling spans (no nested radiogroup) — ARIA tree mismatch with the live toolbar** — pre-existing Story 2.5 pattern.
- **No backend integration test for Calendar auto-pick path (Calendar viewType + single Date property + `groupBy: null`)** — acknowledged in Story 2.6 Completion Notes; current unit tests cover the validation contract by construction.

## Deferred from: code review of story-2-5-kanban-view (2026-04-25)

- **PATCH `/property-options` has no auth check** — pre-existing cross-cutting auth gap (Epic 4). Same pattern as every other REST mutation in the project.
- **No CSRF protection on REST mutation endpoints** — pre-existing across all REST routes; closes with the auth epic.
- **`to_lowercase()` is locale-blind / Unicode NFC vs NFD normalization** — pre-existing pattern across `find_property`, option-name canonicalization, and entry-value matching. Revisit when user-facing i18n lands.
- **Validator misses Unicode C1 controls (U+0080-U+009F)** in option names — spec is silent; the byte-scan only rejects ASCII control bytes. C1 chars survive but render as visually-invisible separators. Defer.
- **`groupBy` stored by canonical property name (not id)** — fragile to property rename; spec explicitly chose name in Data Model section ("Why `groupBy` is stored by canonical property name"). Property-id system would reshape every prior story.
- **Rename cascade is N+1 sequential UPDATEs per renamed option** — spec §Scope Boundaries: "No performance gate for Kanban." Revisit if multi-rename perf becomes a real complaint.
- **`handleDragEnd` no version token / last-writer-wins on concurrent drag** — no version system in app yet; revisit with the auth/sharing epic.
- **`crypto.randomUUID()` polyfill missing for older WebViews** — Tauri ships a modern WebView; defer until shown to fail in the field.
- **`localDirty.current` permanent block on repeated PATCH failure** — pre-existing Story 2.4 pattern; would require a retry/recovery UX.
- **`KanbanCard` — same `<button>` for drag listener + navigation; touch heuristic unreliable** — touch is out of scope per spec §Scope Boundaries.
- **DatabaseView silently falls back to Table on `getDefaultCollectionView` failure** — pre-existing flaky-network pattern across the dispatch layer.
- **`KanbanColumn` orphan dnd-kit id collision risk** on identical labels — extremely unlikely; the `col-orphan-static-` prefix mitigates the realistic case (and orphans are no longer droppable, so even a collision is harmless).
- **`updatePropertyOptions` API client trusts caller (no client-side cap)** — server validates with the new deserialize-time + service-layer caps; defer the client mirror.
- **Dual fetch of `getDefaultCollectionView` (DatabaseView preloads + KanbanView/TableView re-fetch on mount)** — fix would require restructuring data ownership and inverting the children's `localDirty` ref pattern. The N+1 subscription storm (the worse half of the issue) is closed by the M10 fix. Revisit when the multi-view + tabbed switcher (Story 2.9) reshapes the data flow.

## Deferred from: code review of story-2-4-table-view-filter-sort-group (2026-04-24)

- **Groupby case-drift between schema casing and entry-value casing** — two-pass re-check (2026-04-24 Round 2 review). When entries store property values under a different casing than the schema declares (e.g. schema `Status`, rows persisted via raw SQL under `status`), the server-side ORDER BY groups them together but the frontend's forward-walk aggregation (`TableView.tsx`) emits two distinct group rows because `last.value === label` compares the raw key. Triggered only by external/raw-SQL writes outside the REST path. Revisit with i18n / case-normalization story. [front/src/features/database/TableView.tsx::group-aggregation loop]
- **Items re-raised but matching prior deferrals (no new scope)** — view-config PATCH lacks ETag check, `useDebouncedEffect` reset-on-render, JSON `f64` precision loss, `blockChanged` has no `parent_id`, `COLLATE "C"` missing on text sort — all already in the 2026-04-20 deferred-work section; noted here for review traceability only, no new action.

## Deferred from: code review of story-2-4-table-view-filter-sort-group (2026-04-20)

- **Multi-tab lost-update γ on concurrent PATCH (decision 2c accepted the risk)** — two tabs PATCHing `view-config` in the same <100ms window can silently lose the earlier write. `update_view_config` has no `expected_version` check, and the REST body schema does not accept one. Rare in single-user usage, but the fix is an API contract change best bundled with the auth/sharing epic that re-opens the PATCH semantics. See review finding *"`update_view_config` has no version/ETag check"* in the 2-4 story file. [back/src/services/view_service.rs, back/src/db/blocks.rs::set_view_config, back/src/api/rest/collections.rs]
- **`useDebouncedEffect` timer resets on every parent re-render** — the `effect` callback is a fresh closure each render, which reschedules the timer even for re-renders unrelated to the deps. The dirty-flag pattern in `TableView.tsx` masks this (every tick without a user edit short-circuits), but new consumers with different semantics may re-surface the bug. Fix when a second consumer appears, not before. [front/src/lib/useDebouncedEffect.ts]
- **`collection.id` swap mid-load can stash the wrong view block** — the existing `cancelled` unmount guard in `TableView.tsx` covers route-away navigation but not an in-place `collection.id` prop swap. No current UX flow triggers it; revisit when sidebar drag-reorder (which can swap the active collection without remount) lands. [front/src/features/database/TableView.tsx]
- **`update_view_config` has no permission check (Gap #13)** — the REST PATCH route and service layer accept any caller who knows the view id. Explicitly deferred to the auth epic per the spec's scope guard. [back/src/services/view_service.rs, back/src/api/rest/collections.rs]
- **`blockChanged` subscription event has no `parent_id`** — every page/entry change anywhere triggers a refetch on every open TableView (N×M fan-out). Pre-existing architectural limitation consumed by 2.4, not introduced by it. [back/src/api/graphql/mod.rs]
- **`find_property` uses ASCII `to_lowercase` for case-insensitive match** — Turkish `İ`/`i` and German `ß`/`SS` don't fold as expected; `validate_new_property` rejects case collisions at create-time so the blast radius is tiny. Revisit if/when user-facing i18n lands. [back/src/db/blocks.rs:477-480]
- **Soft-deleted default view → second view created on next access; stale id returns 404 on PATCH** — rare edge; user-visible flows don't soft-delete views. Decide policy (undelete in tx vs surface warning) when multi-view support ships. [back/src/services/view_service.rs:41-73]
- **JSON integer > 2^53 silent `f64` precision loss in Number filter bind** — pre-existing `serde_json::Value::as_f64` coercion used across the codebase. Fix once, crate-wide, not per-site. [back/src/db/blocks.rs:~572-578]
- **`parseViewConfig` silently drops malformed filter/sort entries** — graceful degradation is acceptable for 2.4; add a UI warning (toast: "N filters from saved view were dropped as invalid") in a future polish pass. [front/src/lib/types.ts]
- **`COLLATE "C"` missing on text-column sort** — spec mentioned case-sensitive deterministic ordering; current impl uses server locale. Acceptable for 2.4; revisit if locale-dependent ordering surfaces in QA. [back/src/db/blocks.rs:~838-852]
- **`#[ignore]`-gated perf test is not wired into CI** — spec explicitly chose manual gating ("CI stays fast"). Add to a nightly perf job when one exists. [back/tests/collections_test.rs:~2227-2279]

## Deferred from: code review of story-2-2-semantic-tags-decorators-behavioral-tags (2026-04-16)

- **All REST endpoints (pages, blocks, collections, files, properties) are unauthenticated — IDOR risk** — no auth infrastructure exists. Creating properties/tags requires no session/token. Applies to ALL routes, not just Story 2.2. Requires a dedicated auth epic (JWT/session extractor + middleware + user model). [back/src/main.rs, all REST handlers]
- **Controlled `<details>` race + `onToggle` stray events on popover unmount** — React 19 controlled `<details>` is fragile; the current `advancedOpen` state + `onToggle` workaround is acknowledged in Dev Notes. No concrete reproduction yet; revisit if test flakes appear. [front/src/features/database/PropertyEditor.tsx:243-250, 1536-1543]
- **`TagChipField` `onChange(next)` cannot use functional updater — stale closure on rapid back-to-back chip toggles** — speculative under React 19 batching; convert `onChange` to accept `(prev) => next` if a real-world drop-tag bug surfaces. [front/src/features/database/TagChipField.tsx:35-41]
- **Mid-air collision: another tab deletes/renames a property while `editingProperty` is open → 404 with no UI affordance to recover** — multi-tab concurrency outside MVP scope; today the popover stays open and Save 404s repeatedly. Belongs with the broader optimistic-concurrency story. [front/src/features/database/PropertyEditor.tsx:148-156, TableView.tsx]
- **No optimistic-concurrency token (ETag/version) on schema mutations** — cross-cutting concern broader than this story; the same gap exists for Story 2.1's POST. Add when sharing/multi-tab editing arrives. [back/src/api/rest/collections.rs]
- **Removing `tabIndex={0}` from `<th>` regresses Story 2.1's "header reachable for read-only screen-reader scan"** — every column header now promises an Edit action via the new `<button>`; users wanting to just read the column name still have to tab through the action button. Needs UX/a11y design discussion. [front/src/features/database/TableView.tsx]
- **`<legend>` inside `border-0` fieldset may be inconsistently announced by some AT despite axe-core passing** — speculative; revisit if VoiceOver QA surfaces it. [front/src/features/database/TagChipField.tsx:44]
- **No `max-h` / overflow on the chip flex container — overflows the popover when FR74 plugin tags arrive** — paired with FR74 (plugin-contributed tags), itself deferred. Add when the plugin-tag epic lands. [front/src/features/database/TagChipField.tsx:46]

## Deferred from: code review of story-2-1-create-database-with-schema (2026-04-13)

- **Rename `db::list_page_tree` to reflect that it returns pages AND collections** — the function name is acknowledged-wrong in its own doc comment. Renaming touches the REST handler, GraphQL resolver, frontend client, and several tests. File when the next refactor sweep on the sidebar tree happens.
- **Real concurrency test for `add_property`** — the current `add_property_round_trip_preserves_order` test runs sequential `oneshot` calls. A genuine race test needs `tokio::join!` with two parallel adds against the same collection. Belongs with whichever fix lands for the schema race window decision item.
- **Byte-length cap on property names (currently character cap only)** — `chars().count() > 128` accepts up to ~512 bytes for wide codepoints. No current downstream byte-length constraint, so this is purely future-proofing. Add when we ship CSV/iCal export or any text-typed downstream that cares about byte length.

## Page Features (post-MVP)

- **Page history / version history** — timestamped snapshots, browse & restore previous versions. Requires backend versioning infrastructure (append-only log or snapshot table). Target: J3+ milestone.
- **Page analytics** — word count, view count, last viewed/edited timestamps. Requires analytics tracking infrastructure. Target: post-MVP.
- **Full-width / small text toggle** — per-page setting to toggle between narrow (720px) and full-width content layout, and between normal and small font size. Minor UX polish.
- **Font selection** — per-page font choice (Default/Serif/Mono). Minor UX polish.

## Multi-User Features (requires auth system)

- **@mention person** — `@name` inline mention that notifies the mentioned user. Requires user authentication and notification system (Epic 3+).
- **Real-time collaboration cursors** — show other users' cursor positions. Plate CursorOverlayKit is installed but needs Yjs backend. Target: Story 1.12 + Yjs infrastructure.
- **Sharing & permissions** — share pages with specific users, permission levels, public sharing. Requires Zanzibar permission system (architecture spec). Target: J2 milestone.
- **Page lock** — prevent accidental edits. Requires permission system.

## Infrastructure (future milestones)

- **Web clipper** — browser extension to clip web pages into Devotion. Requires browser extension development. Target: post-MVP.
- **Mobile-specific UI** — bottom nav, FAB capture, swipe actions, simplified toolbar. Target: J3 (mobile milestone).
- **Notion-style automations** — database triggers + actions. Target: J5+ (automation milestone).
- **Connections / integrations** — Slack, GitHub, Google Drive, etc. Target: post-MVP plugin system.
