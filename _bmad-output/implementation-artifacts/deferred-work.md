# Deferred Work — Post-MVP / Future Epics

Items identified during Epic 1 gap analysis (2026-04-11) that are deferred to later milestones.

## Plate.js v53 migration analysis (added 2026-04-27)

**Current**: `platejs@52.3.21`, `@platejs/yjs@52.3.10` — **Latest**: `53.0.0` (published 2026-04-23, 48 packages bumped together).

### Net-new features in v53 (worth tracking)

- **`@platejs/tabbable` (new plugin)** — Tab navigation into/out of void nodes. Would improve a11y for our custom inline blocks (DateCell, page-link, mention chip) where Tab currently doesn't escape cleanly.
- **`@platejs/footnote` (new plugin)** — `FootnoteReferencePlugin` + `FootnoteDefinitionPlugin` + `FootnoteInputPlugin`, with inline `[^` combobox insertion. Out of scope today; relevant if we ship knowledge-base pages.
- **`@platejs/code-drawing` (new plugin)** — PlantUML / Graphviz / Flowchart / Mermaid via codemirror. Could make the editor a credible spot for inline tech-note diagrams; revisit during Story 1.15 (media-and-embeds) follow-up.
- **`@platejs/toc` active section state** — `useTocElementState` exposes the heading currently in viewport; our TOC plugin could underline the active section without custom scroll-spy code.
- **`@platejs/core` `lift` rule action + `useNavigationHighlight(path)`** — finer-grained break/delete rules on blocks, plus a hook for navigation-feedback highlights.

### Breaking changes (the actual migration cost)

- **`@platejs/autoformat` deprecated.** Markdown shortcuts now live as `inputRules` on each feature plugin; `AutoformatPlugin` becomes an inert stub. **Forces a rewrite of `front/src/components/editor/plugins/autoformat-kit.tsx`** — every rule deménages vers le plugin propriétaire (basic-blocks, list, etc.). Migration is documented but non-trivial. **Single biggest cost item.**
- **`@platejs/markdown` round-trip changes.** Blockquotes serialize as nested block children (paragraphs, lists) instead of `\n`-packed flat text; bare URL links serialize as bare URLs not `[url](url)`; image `title` derives from `node.title`; footnotes round-trip as real nodes. Will break our markdown serialization snapshots (`PlateEditor.tsx::valueToHtml` is hand-rolled and unaffected, but `MarkdownPlugin.markdown.serialize()` callers are).
- **`@platejs/table`** — second `Cmd+A` in a table now selects the whole document (Notion-like, probably desired).
- **`@platejs/code-block`** — Backspace at start of first code line stays in block; empty inner line merges instead of unwrapping. Trivial UX hardening.
- **`@platejs/date`** — canonical `YYYY-MM-DD` storage with legacy text fallback. We currently store ISO-8601 with `Z` suffix; needs a round-trip test before upgrading.

### What did NOT change materially

- **`@platejs/yjs`** — tarball 43.66KB → 43.65KB, identical deps (`yjs`, `y-protocols`, `@slate-yjs/core`). The "Yjs (New)" badge on platejs.org documents the existing plugin, not a release. Our `CollabKit.tsx` Custom Provider remains the right architecture (Hocuspocus is Node-based and conflicts with our self-hosted Rust mono-stack core value).
- `@platejs/ai`, `/callout`, `/dnd`, `/emoji`, `/floating`, `/indent`, `/mention`, `/selection` — version bumped, content unchanged.

### Recommendation

**Defer to a dedicated story `1.x: Plate v53 migration`**, scheduled when we already touch kits/UI (likely alongside Story 1.16 "Advanced Blocks" polish or whenever Plate publishes 54). Migration order:

1. Bump all 48 `@platejs/*` packages + `platejs` to `53.x` in lockstep (they share a release graph; mixing majors is unsupported).
2. Rewrite `autoformat-kit.tsx` — port each rule to its owning plugin's `inputRules`.
3. Re-baseline markdown snapshots (`MarkdownPlugin` round-trip on fixtures).
4. Smoke-test Yjs collab (no API change expected, but the upstream Slate bump in `@platejs/slate` is a regression vector).
5. Add `TabbableKit` to `DevotionEditorKit` — a11y win, low risk.

**Do not migrate piecemeal.** Plate releases the whole graph as one major; a partial bump leaves stale peer ranges and breaks at runtime.

## Performance quick-wins (added 2026-04-27 — perf review, story-independent)

These are low-cost optimisations that don't need a dedicated story; pick them up during any polish window. Larger perf items are inlined into the relevant upcoming stories (2.9 subscription parent_id, 2.10 TableView virtualisation, 3.1-3.3 code-splitting + query batching, 8.1 SSE streaming, 10.1 IndexedDB Yjs).

- **`network-only` → `cache-and-network` GraphQL request policy.** Already noted in Calendar review deferrals; the current pin trades stale-after-back-navigation for an extra round-trip on every page mount. Long-term: keep `cache-first` (or `cache-and-network`) and invalidate touched typenames in a custom urql exchange after each REST mutation. [front/src/lib/api.ts:228-368]
- **`React.memo` on per-row/per-card view children.** `KanbanCard`, `GalleryCard`, `EntryChip` (CalendarGrid), and Timeline bars all re-render whenever their parent re-renders, even when their props are reference-stable. Wrap in `React.memo` with a shallow prop check; gain is largest on Kanban with many cards visible.
- **CSS `contain: layout paint` on view containers.** Free, supported everywhere; prevents browser-side recalc cascades when a single cell or chip mutates. Apply to `.view-container`, `.kanban-column`, `.calendar-cell`, `.editor-container`.
- **Plate plugin lazy-loading audit.** `front/src/features/editor/plate-editor-kit.ts` imports ~30 `@platejs/*` plugins eagerly. Heavy/rare ones (math, table, toc, mention, synced-block, template-button, bookmark) can be loaded on first slash-menu open. Bundle the audit with Story 3.1 code-splitting work.
- **Editor architecture context for Plate work.** The runtime is 100% upstream Plate (`platejs` + `@platejs/*` packages, never forked); the customisation surface is `front/src/components/editor/plugins/` (53 kit files, glue between Plate plugins and UI) and `front/src/components/ui/` (108 components, scaffolded from Plate's shadcn registry per `front/components.json`'s `@platejs` registry → `https://platejs.org/r/{name}`, then owned). When upgrading Plate, expect churn in kits/UI but not in business logic.


## Deferred from: code review (2026-04-26 — Calendar Notion-style + cross-cutting fixes)

- **Drag-and-drop reschedule has no keyboard alternative** [front/src/features/database/CalendarGrid.tsx::EntryChip] — pointer-only path; mouse-only users get a feature their keyboard peers cannot use (WCAG 2.1.1 Keyboard, 2.5.7 Dragging Movements AAA). Add a "Move…" affordance reachable via Enter that opens a date-picker, or arrow-key day shift with `aria-grabbed` + live region announcements. Out of scope for this pass; non-trivial UX flow.
- **`network-only` GraphQL request policy is a blanket fix; should be cache-and-network with typename-based invalidation** [front/src/lib/api.ts:228-368] — the current pin trades stale-after-back-navigation for one extra round-trip per mount. Long-term fix: keep `cache-first` (or `cache-and-network`) and invalidate touched typenames in the urql exchange after each REST mutation. Requires a custom exchange or a small reactive layer over the existing exchanges.
- **`pickPreviews` cap regression test missing** [front/src/features/database/cardPreviews.ts, KanbanCard.tsx] — KanbanCard switched from a positional `(entry, schema, groupProperty, cap)` signature to an options-object shared helper (`{ excludeProperty }`). No test asserts "Kanban still caps at 3 visible properties". Add one in KanbanCard.test.tsx.
- **`setPointerCapture` silent failure breaks drag past chip bounding box** [front/src/features/database/CalendarGrid.tsx::EntryChip handlePointerDown] — the `try/catch {}` swallows the exception; if capture fails, pointer events stop firing the moment the pointer leaves the chip. Real browsers rarely fail capture, but a hardened fallback would attach `pointermove`/`pointerup` to `window` after a failed capture. Niche.
- **Mixed Date+Select schema integration test missing** [back/tests/collections_test.rs] — Gallery / Calendar / Timeline tests use either `setup_collection_with_select` OR `setup_collection_with_date`, never both. Add a fixture that has both columns to catch a regression where a view's `validate_group_by` arm picks the wrong column.
- **`colorBy` is hardcoded to "first declared Select column"** [front/src/features/database/CalendarGrid.tsx::colorByProperty useMemo] — same auto-pick heuristic used by Notion's default, but no explicit `viewConfig.colorBy: string | null` override. Adding a second Select column today silently changes the visual semantics of every existing calendar. Surface a "Color by" picker in the toolbar; will require a new ViewConfig field (Rust struct + TS parser + strip list + round-trip tests, mirroring Story 2.6's `groupBy` extension).
- **`visibleProperties` auto-pick is not configurable** [front/src/features/database/CalendarGrid.tsx::visibleSecondaryProperties useMemo] — currently picks the first 2 non-Date / non-color-by properties. Notion lets users toggle each property explicitly via "Properties shown". Add `viewConfig.visibleProperties: string[] | null` and a popover UI in DatabaseToolbar.
- **Hardcoded English announcements in CalendarView and TimelineView** [`Moved {title} to {date}`, `Move cancelled, {title} returned`] — codebase displays dates in `fr` locale via `formatUtcDate(..., 'd MMMM yyyy')` but SR announcements stay English. Either commit to English-only UI announcements or thread these through the project's i18n layer (none today).
- **Timeline `handleBarDrag` invoked without prior `handleBarDragStart` leaves no rollback snapshot** [front/src/features/database/TimelineView.tsx:362-451] — pre-existing from Story 2.8. The current order is "set snapshot inside handleBarDrag" rather than "in onDragStart". Same fix needed as the Calendar `preDragEntriesRef` patch in this review pass; defer to a follow-up TimelineView hardening sprint.
- **Timeline second drag of same entry overwrites in-flight pre-drag snapshot** [front/src/features/database/TimelineView.tsx:339] — pre-existing equivalent of the CalendarView Bug-1 fixed in this pass. Add the same `if (preDragSnapshots.current.has(entryId)) return` guard to TimelineView's drag handler.
- **Gallery cover URL not sanitised — XSS exposure via `javascript:` scheme** [front/src/features/database/GalleryCard.tsx:42-46] — `<img src>` accepts whatever string is on `properties.cover`. Same exposure called out in Story 2.7's deferred work; reaffirmed here. Centralised URL allowlist or scheme-filter at the boundary; address with the auth/sharing epic.
- **`localDirty.current` permanently blocks subscription overrides if PATCH fails** — already noted in Stories 2.6 / 2.7 / 2.8; reaffirmed here in CalendarView's new `handleChipDrop` rollback path. Cross-cutting; needs a retry/recovery UX.

## Deferred from: code review of story-2-8-timeline-view (2026-04-25)

- **`Math.max(1, ...placements.map(...))` spread fragility** [front/src/features/database/TimelineGrid.tsx::usedRows] — unreachable under the 200-tick visible viewport cap (placements ≤ visible bars ≪ JS argument-count limit); refactor to `placements.reduce((max, p) => Math.max(max, p.row + 1), 1)` if the cap is ever lifted.
- **"+N more" overflow indicator for entries beyond the row-cap** [front/src/features/database/TimelineGrid.tsx:242] — current implementation collapses entries beyond `MAX_VISIBLE_ROWS = 8` onto row 7 silently. Code comment already acknowledges this as deferred polish. Add a Popover-driven overflow pill listing the collapsed entries (mirror the CalendarGrid `+N more` pattern). Standalone effort; not blocking Story 2.8.

## Deferred from: code review of story-2-7-gallery-view (2026-04-25)

- **Subscription `page` event refetches on ANY page change in ANY collection** — pre-existing architectural limitation: `BlockChangeEvent` exposes no `parent_id`. Already tracked from Stories 2.4 / 2.6. [front/src/features/database/GalleryView.tsx::useBlockChangeSubscription]
- **`loadingEntries` not reset on collection.id change** — previous collection's cards remain visible during the new fetch because `loadingEntries` initialises to `true` only at mount and `entries` is not cleared on prop swap. Pre-existing in CalendarView and KanbanView. Cross-cutting fix in dispatcher data-flow restructure (Story 2.9).
- **Cover URL not validated / sanitised in `<img src>`** — `blockCover()` returns whatever string is on `properties.cover`; no URL allowlist, no `https?:` scheme filter. Same exposure exists in `PageCover` and any future cover-rendering widget. Address with a centralised allowlist or signed-URL gate at the boundary (auth epic).
- **`localDirty.current` permanently blocks subscription overrides if PATCH fails** — no `.catch` clears the flag. Pre-existing pattern across CalendarView, KanbanView, GalleryView. Would require a retry/recovery UX.
- **`refetchEntries` re-fires un-debounced on every `viewConfig` keystroke** — every filter character → fresh `refetchEntries` callback → useEffect fires another GET. Bug-D guard handles ordering; the request flood remains. Same in CalendarView / KanbanView; debounce GET fetches in a follow-up perf pass.
- **Multi-tab `viewType` race** — child force-coerces persisted viewType to `'gallery'` (per Story 2.5/2.6 precedent) and the debounced PATCH writes it back, silently overwriting another tab's flip to a different view. Pre-existing across all view children; closes with the auth/sharing epic's optimistic-concurrency token.
- **`[grid-template-columns:repeat(auto-fill,minmax(220px,1fr))]` Tailwind arbitrary value duplicated 4× in `GalleryView.tsx`** — drift risk. Extract to a Tailwind utility or CSS variable in a future refactor sweep.
- **viewConfig changes during in-flight initial view load → flash of unfiltered content** — `refetchEntries` fires with `emptyViewConfig()` before `getDefaultCollectionView` resolves. Pre-existing in CalendarView / KanbanView; the fix gates `refetchEntries` on `viewBlock !== null`.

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
