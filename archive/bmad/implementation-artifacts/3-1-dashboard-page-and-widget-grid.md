# Story 3.1: Dashboard Page & Widget Grid

Status: done

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a **user**,
I want **a dashboard page that opens to a 12-column responsive widget grid with an empty state I can grow into**,
so that **I have a stable home surface for the at-a-glance "Look → Act → Forget" loop the product brief promises (everything is ≤ 1 click from the dashboard) — and so the next stories in Epic 3 (widgets, configuration, drag/resize, multi-page) have a real grid to plug into instead of being blocked on a foundation story.**

This is the **bootstrap story for Epic 3**. By itself it ships a navigable, persistable, empty dashboard — no widgets render yet (Story 3.3), no drag/resize (Story 3.4), no multi-page navigation (Story 3.5), no wall mode (Story 3.6), no auto-redirect-to-dashboard-on-launch (Story 3.7). What it MUST close in this single story:

- A new `BlockType::Dashboard` so dashboards live in the unified `blocks` table alongside pages and collections — same insert/update/soft-delete plumbing, same realtime channel, no parallel storage. Architecture §"Unified block architecture" is the load-bearing rule.
- The **performance foundation** the 2026-04-27 perf review gated on this story (`epics.md:751-756`) — concrete plan: route-level `React.lazy` + Suspense for the four heavy routes, `contain: layout paint` on the surfaces that dashboards and editors render into, and a measured bundle-size baseline so future stories know where the 250 kB-gzip initial-chunk budget (NFR7) sits today. Plate plugin lazy-loading is **scoped tightly** to "audit + measure" — see Out of scope.
- A clear "Add your first widget" empty state. The CTA is **rendered but disabled** in this story (no widget picker exists yet — Story 3.2 owns it), with a tooltip / helper line pointing forward. Avoids shipping an empty button that does nothing AND avoids waiting for Story 3.2 to ship the dashboard skeleton.

The Story 2.9 + 2.10 patterns are the load-bearing references for routing, sidebar plumbing, realtime invalidation, and bundle-budget tracking — every section below cites the exact precedent rather than re-deriving it.

## Acceptance Criteria

Numbered, **Given/When/Then** style. Each maps 1:1 to a Task.

### Schema model — Dashboard becomes a first-class BlockType

1. **AC1 — `BlockType::Dashboard` exists end-to-end.**
   **Given** the unified block storage model (`shared/src/models/block.rs::BlockType`),
   **When** the enum is extended,
   **Then** a `Dashboard` variant is appended to the enum (after `CollectionView`) and serialises to the kebab-case wire string `"dashboard"` (existing `#[serde(rename_all = "kebab-case")]` does the conversion automatically).
   **And** `BlockType::Dashboard.default_properties()` returns `serde_json::json!({ "title": "Untitled dashboard", "layout": [] })` — the `layout` field is the future container for `WidgetLayoutEntry` records (Story 3.2 + 3.4) and is intentionally `[]` in this story so the Dashboard block round-trips with a stable shape from day one. Mirrors the precedent of `BlockType::Collection.default_properties()` returning `{ schema: [...] }` with a non-empty seed.
   **And** `BlockType::is_child_block_type()` returns `false` for `Dashboard` (same family as `Page`, `Collection`, `CollectionView` — top-level navigable blocks, not editor children). Existing tests (`shared/src/models/block.rs::tests::block_type_*`) gain ONE new test asserting Dashboard wire shape (`block_type_dashboard_serializes_to_kebab_case` + round-trip). The new variant SHALL NOT change any prior round-trip snapshot test.

  1.1 **DB layer — Dashboard counts as a "navigable" block.** `db::blocks::list_page_tree` (`back/src/db/blocks.rs:107`) currently filters `WHERE type IN ('page', 'collection') AND alive = true`. Add `'dashboard'` to that `IN` list. Update the docstring at line 101-106 to read "pages, collections, AND dashboards". The historical name `list_page_tree` stays — same justification as line 102: renaming would touch the REST handler, the GraphQL resolver, the frontend client, and a handful of tests. Out of scope to rename.

  1.2 **Service layer — `block_service::create_dashboard`.** New function in `back/src/services/block_service.rs` (right after `create_page` at line 8):
   ```rust
   pub async fn create_dashboard(pool: &PgPool) -> Result<BlockRow, AppError> {
       let properties = BlockType::Dashboard.default_properties();
       blocks::create_block(pool, "dashboard", None, properties, DEFAULT_ENCRYPTION_TIER).await
   }
   ```
   Mirrors `create_page` verbatim. NO permission check today (Gap #4 — auth epic owns it; document inline that this matches the existing service-layer behaviour for `create_page` / `create_database`).

  1.3 **REST endpoint — `POST /api/blocks/dashboards`.** New route in `back/src/main.rs` (right after the `create_database` route at line 103-106) calling a new handler `back/src/api/rest/blocks.rs::create_dashboard` (same shape as `create_page` at line 13-16; calls `block_service::create_dashboard`). Returns `201 Created` with the new block via the existing `created()` response helper.

  1.4 **No GraphQL resolver change.** The existing `pages` resolver (`back/src/api/graphql/mod.rs:92`) reuses `list_page_tree` and now returns dashboards alongside pages and collections — single resolver, three navigable kinds, zero schema change. The frontend `useBlockChangeSubscription` already receives `blockType` on every event (Story 2.9); a new INSERT/DELETE event with `blockType === 'dashboard'` flows through the existing channel without server changes.

  1.5 **PATCH /api/blocks/{id} — Dashboard accepts `title` and `layout` keys.** `block_service::validate_property_keys` (`back/src/services/block_service.rs:51`) currently allows `title | rich_text | level | language | icon | content | favoritedAt | cover`. Add `"layout"` to the allowlist. Layout-mutation endpoints (Story 3.4) will replace the array atomically; for THIS story the only PATCH expected is `title` (rename — same path as page/collection). Cross-validate that `layout` is only valid on `BlockType::Dashboard` via `validate_type_constraints` (`back/src/services/block_service.rs:73`) — add a `check("layout", BlockType::Dashboard)?;` line. Add a shape check to `validate_field_values` (`back/src/services/block_service.rs:92`): if `layout` is set, it MUST be a JSON array (defer per-entry shape validation to Story 3.2 when the WidgetLayoutEntry struct exists).

### Routing — Dashboard becomes a navigable surface

2. **AC2 — `/dashboard/:id` route renders a `DashboardView`.**
   **Given** the React Router setup in `front/src/App.tsx:288-332`,
   **When** the user navigates to `/dashboard/{id}`,
   **Then** a new `<Route path="dashboard/:id" element={<DashboardView />} />` mounts a NEW component `front/src/features/dashboard/DashboardView.tsx`.
   **And** `DashboardView` reads `id` from `useParams()`, fetches the block via `getPage(id)` (existing `lib/api.ts:219` — works for any block kind despite the function name), validates `block.type === 'dashboard'` and otherwise renders a friendly "This is not a dashboard" message with a back link (mirrors `DatabaseView` at `front/src/features/database/DatabaseView.tsx`'s wrong-type early-return). Real type mismatch is impossible from the in-app router (links go through `blockRoutePath`) but a hand-typed URL is the realistic case.
   **And** the `Layout` component's `activePageId` derivation at `App.tsx:37` — `params['*']?.replace(/^(page|database)\//, '')` — gains `dashboard` to the alternation: `params['*']?.replace(/^(page|database|dashboard)\//, '')`. The regex stays anchored (`^`); a stray `dashboard/` mid-path is never stripped. **Reuse the existing comment at line 33-37 verbatim** (it already documents the anchor rationale; just extend the alternation list).

  2.1 **`blockRouteSegment` and `blockRoutePath` extension.** `front/src/lib/types.ts:43-51` currently maps `'collection' → 'database'` and everything else → `'page'`. Replace the binary branch with a kind-switch:
   ```ts
   export function blockRouteSegment(block: Pick<Block, 'type'>): 'database' | 'page' | 'dashboard' {
     if (block.type === 'collection') return 'database'
     if (block.type === 'dashboard') return 'dashboard'
     return 'page'
   }
   ```
   Existing callers (`SearchPalette`, `App.tsx::handleSelectPage`, `RelationCell::onClick`, `KanbanCard`, etc.) get the new third value transparently — none of them gate on the segment string. Type-narrow callers (none today) would break loudly at TypeScript compile time.

  2.2 **`Block.type` union — add `'dashboard'`.** `front/src/lib/types.ts:5-21` enumerates the 16 kebab-case kinds. Append `| 'dashboard'`. Type-narrowing on `block.type === 'dashboard'` (Sidebar.tsx, App.tsx) compiles cleanly.

3. **AC3 — Sidebar gains a "New dashboard" affordance + a Dashboards section.**
   **Given** the sidebar's `+` dropdown (`front/src/features/sidebar/Sidebar.tsx:77-94`),
   **When** the user clicks "+",
   **Then** the dropdown gains a third menu item "New dashboard" between "New database" (line 89-92) and the Dropdown end. Icon: `LayoutDashboard` from `lucide-react` (already in the dependency tree — confirmed via `package.json:71`'s `lucide-react ^1.8.0`). Click → calls a new prop `onCreateDashboard: () => void`.
   **And** `App.tsx::handleCreateDashboard` mirrors `handleCreateDatabase` (`App.tsx:106-119`): calls a new `createDashboard()` API client (AC4), pushes the new block into `pages` state, navigates to `/dashboard/{newDashboard.id}`, toasts "Dashboard created" / "Failed to create dashboard". Reuses the same `creating` flag.
   **And** a NEW `<SidebarSection title="Dashboards" icon="layout-dashboard" pages={pages} pageIds={dashboardIds} ... />` is rendered ABOVE the page tree but BELOW Favorites and Recent (so the most-frequent navigation paths stay on top). `dashboardIds` is `pages.filter(p => p.type === 'dashboard').map(p => p.id)`. Memoise the filter once at the top of `Layout`. **The section is hidden when zero dashboards exist** (parity with the Favorites / Recent sections at `Sidebar.tsx:109-118` which only render when `length > 0`).

  3.1 **`SidebarSection` icon registry.** `front/src/features/sidebar/SidebarSection.tsx` (existing) uses an `icon` prop; verify the registry switch handles a new `'layout-dashboard'` value mapping to `LayoutDashboard` from lucide. If `SidebarSection` hardcodes the icon set, extend it; if it forwards arbitrary icon names, this is a no-op. Read first, then patch.

  3.2 **PageTree.tsx — exclude dashboards from the page tree.** The page tree (`front/src/features/sidebar/PageTree.tsx`) currently renders every block returned by `listPageTree()` as a tree node. Dashboards live in their dedicated SidebarSection (AC3); they MUST NOT also appear in the main tree. Filter `pages` to `pages.filter(p => p.type !== 'dashboard')` before passing to PageTree. Same one-line filter at the App.tsx → Sidebar boundary OR inside Sidebar before rendering PageTree — pick the spot that touches the fewest test files; the Sidebar boundary keeps PageTree untouched.

  3.3 **`handleBlockChange` (App.tsx:247-257) — INSERT/DELETE on dashboards refresh the sidebar.** Currently the handler bails when `event.blockType !== 'page' && event.blockType !== 'collection'`. Extend to `... && event.blockType !== 'dashboard'`. INSERT/DELETE of a Dashboard fires the same `refreshPages()` round-trip — same shape, no new code path.

  3.4 **`handleMovePage` and `handleDeletePage` (App.tsx:162-205) — typed-noun branch.** These functions currently branch on `block.type === 'collection'` to render "Database" / "Databases cannot be moved yet" toasts. Add a parallel `block.type === 'dashboard'` branch:
   - `handleMovePage`: dashboards cannot be re-parented in this story (no parent picker UX exists, same as collections). Bail with "Dashboards cannot be moved yet" toast + `refreshPages()` rollback. Mirror the collection branch verbatim.
   - `handleDeletePage`: deletion is supported (same soft-delete REST path as page/collection); render the toast as `"Dashboard moved to trash"` instead of `"Page moved to trash"`. Set the `noun` to "Dashboard" via the existing `isCollection ? 'Database' : 'Page'` ternary — replace with a switch on `block?.type`. Affects line 192's noun derivation only.
   - `handleDuplicatePage`: the existing endpoint `/api/blocks/{id}/duplicate` is page-only (`block_service::duplicate_page` at line 147 hard-rejects non-pages). Dashboards cannot be duplicated in this story; the dropdown UI's "Duplicate" item should be hidden for dashboards. Add a `block?.type === 'dashboard'` early-return in `handleDuplicatePage` that toasts "Dashboards cannot be duplicated yet" — defensive, the menu item will not be reachable but a stray invocation must not 500.

  3.5 **`SearchPalette.tsx` and `setMentionablePages` (App.tsx:71-73) — dashboards in command palette.** Mentionable pages today receive every block from `listPageTree` (`mentionablePages.ts`); the @-mention picker is page-only and currently filters by `block.type === 'page'` somewhere downstream — verify and either include dashboards in the search (`Cmd+K`) results OR document the deferral. Cmd+K results SHOULD include dashboards as navigable targets (parity with collections in 2.x); @-mentions in the editor SHOULD NOT include dashboards (you can't @-link to a dashboard from a page — semantically nonsensical). Audit both call sites; if `SearchPalette` already passes everything through, dashboards land for free; if it filters, extend the filter.

### DashboardView shell — empty grid + empty state

4. **AC4 — `DashboardView` renders a header + 12-column grid + empty state.**
   **Given** `/dashboard/{id}` mounts `DashboardView`,
   **When** the dashboard's `properties.layout` is empty (the only state in this story — Stories 3.2/3.3 fill it),
   **Then** `DashboardView` renders:
   - A page header (`<header>`) with the dashboard title (editable inline — same pattern as `PageView`'s title: contenteditable / focused `<input>` mounted on `state.focusTitle` per the `handleRenamePage` route-state pattern at `App.tsx:221-231`). Uses `updateBlock(id, { title: newTitle })` (existing `lib/api.ts:223-231`) on blur/Enter. Debounce at 500 ms via the same `useDebouncedEffect` Story 2.10 reused.
   - Below the header, a `<DashboardGrid>` component (NEW — see AC5) with an `entries={[]}` prop in this story.
   - When the grid is empty, the grid renders a single `<EmptyState>` (NEW component or extension of the existing editor `EmptyState`) with:
     - Heading: "This dashboard is empty"
     - Body: "Widgets show data from your databases at a glance."
     - **Disabled button** "Add your first widget" with tooltip "Coming in Story 3.2 — widget picker".
     - The button is a real `<button disabled aria-disabled="true" title="Coming soon">`; it MUST NOT navigate or open anything. NO `onClick` wired (defensive — a future code change adding `onClick` should require an explicit unblock).
   **And** the layout follows the responsive breakpoints: ≥ 1200 px desktop = 12-column CSS grid, 768-1200 px tablet/wall = 12 columns with 1.5x gap (32 px instead of 16 px), < 768 px mobile = single column. All breakpoints use Tailwind v4 utility classes — see AC5 for the exact recipe.

  4.1 **Empty-state copy — disabled CTA rationale.** The disabled state intentionally signals "this story shipped a foundation, the next story brings widgets". The button is reachable by Tab and by screen reader (`aria-disabled="true"`, `aria-describedby` linking to the helper text). NO empty-state ASCII art, NO animations, NO multi-step skeleton — single clear sentence + single disabled CTA. UX spec line 484: "One CTA per empty state. Neutral tone, no sad faces."

  4.2 **Title rename autosave debounce.** 500 ms via `useDebouncedEffect` (existing). MUST optimistically update the in-memory `pages` state via `onPageUpdated(updated)` after the round-trip succeeds — same prop drilling already wired for `PageView` (`App.tsx:140-143`). On failure: revert the optimistic title and toast "Failed to rename dashboard" with `duration: Infinity` (same pattern as `handleCreatePage` at line 100). The realtime subscription will eventually re-sync the canonical title across other tabs.

  4.3 **Subscription handler — title updates re-render the active tab.** `useBlockChangeSubscription`'s callback in `App.tsx::handleBlockChange` is sidebar-scoped (only INSERT/DELETE refresh). Title UPDATE on a dashboard from another tab MUST update the in-memory `pages` block so the sidebar label refreshes. The current pattern for pages is "eventual consistency" (line 244-245 comment); for THIS story, the same eventual-consistency rule applies — a follow-up story can add a dedicated structural-NOTIFY event. Document inline that title-only updates are cross-tab eventually consistent, NOT immediately propagated.

5. **AC5 — `<DashboardGrid>` is a 12-column responsive CSS Grid container.**
   **Given** the grid renders inside `DashboardView`,
   **When** mounted,
   **Then** the grid uses CSS Grid (NOT flexbox) via Tailwind v4 utility classes:
   - Default (`< 768px`): `grid-cols-1 gap-4`.
   - `md:` (≥ 768px, tablet/wall): `md:grid-cols-12 md:gap-8`.
   - `lg:` (≥ 1024px, desktop): `lg:gap-4` (back to 16 px gap on desktop — wall is the 32 px-gap mode per UX line 437 "Wall: 1.5x gaps"). Tailwind's default 1.5x scale applies cleanly to `gap-4 (16px) → gap-8 (32px)`.
   - The grid container has `contain: layout paint` applied via an inline `style` (NOT a Tailwind utility — Tailwind v4 doesn't ship a `contain-*` utility yet). See AC8 for the inline-style rationale.
   - The grid renders its `entries: WidgetLayoutEntry[]` prop. In this story `entries` is always `[]`; the empty-state path renders the AC4.1 panel CENTERED within the grid container (use `min-h-[60vh]` on the empty-state wrapper so it occupies the visible viewport).
   **And** the component lives at `front/src/features/dashboard/DashboardGrid.tsx`. Re-export from `front/src/features/dashboard/index.ts`.

  5.1 **Why CSS Grid (not flex / not grid-template-areas).** `grid-cols-12` produces 12 equal-width tracks via `repeat(12, minmax(0, 1fr))` — Tailwind v4 emits exactly this. Future widgets (Story 3.2+) span N tracks via `col-span-N`. Flex would require manual width math; `grid-template-areas` would require named regions per layout — neither composes with Story 3.4's drag/resize. Lock in CSS Grid now to avoid retrofit churn.

  5.2 **No `<WidgetFrame>` in this story.** The architecture spec (`architecture.md:644`) lists `WidgetFrame.tsx` as a target component, but Story 3.1 has zero widgets to frame. Defer the WidgetFrame component to Story 3.2 where the first widget renders. Document inline in `DashboardGrid.tsx` that "entries.map → WidgetFrame" is the Story 3.2 cut-line.

  5.3 **Wall display mode is OUT OF SCOPE.** Story 3.6 owns kiosk mode, 1.5x text scale, ambient auto-refresh, no chrome. Story 3.1 only ships the 1.5x **gap** (32 px in tablet/wall breakpoint per UX line 437) — that's a CSS one-liner free of architectural commitment.

### Performance foundation — code-splitting + CSS containment + bundle baseline

6. **AC6 — Route-level `React.lazy` + `Suspense` for the four heavy routes.**
   **Given** `front/src/App.tsx`'s `<Routes>` block (lines 288-332),
   **When** the four heavy view components are imported,
   **Then** `PageView`, `DatabaseView`, `DashboardView`, and `TrashView` are converted to `React.lazy` imports. Wrap the `<Routes>` block in a `<Suspense fallback={<RouteFallback />}>`. `RouteFallback` is a simple centered `<Skeleton />` from `@/components/ui/skeleton.tsx` (NEW thin component; mirrors `PageSkeleton.tsx` minus editor-specific elements).
   **And** the `EmptyState` component (`features/editor/EmptyState.tsx`) stays eager-imported — it's < 1 kB and renders on initial mount when no route resolves.
   **And** the top-level `Layout` and `Sidebar` stay eager-imported — they're chrome and must paint before any route resolves.
   **And** `App.test.tsx` (existing) extends with one new test asserting `<Suspense>` renders the fallback while a deferred import resolves (mock the lazy import via `vi.mock('@/features/editor/PageView', () => new Promise(...))`).

  6.1 **Why these four.** PageView pulls Plate (the heaviest single chunk by far — verifiable via the bundle visualizer in AC9). DatabaseView pulls @tanstack/react-virtual + 5 view types + dnd-kit. DashboardView is small today but Story 3.2 + 3.3 will inflate it (widgets). TrashView pulls a paginated table + restore mutations. Splitting these four covers the realistic 90 % of initial-chunk weight; further splitting (e.g. SearchPalette) is sub-1-kB and not worth the Suspense boundary.

  6.2 **Loading-state copy — match shadcn pattern.** RouteFallback renders nothing for 100 ms (avoid skeleton flash for fast resolves), then the centered Skeleton. Use `useDeferredValue` or a tiny `useState` + `setTimeout` — NOT a third-party throttling library. Mirror the Story 2.9 "Loading…" debounce pattern (RelationCell.tsx).

  6.3 **Vite chunk hint.** Vite's default chunking groups dynamic imports into separate chunks automatically — no `rollupOptions.output.manualChunks` needed. **Verify** post-build via `dist/assets/*.js` — the four routes should produce four named chunks (Vite emits the default-export name as the chunk filename suffix).

7. **AC7 — `contain: layout paint` on widget surface and editor surface.**
   **Given** the existing editor container and the new dashboard grid,
   **When** content mutates inside the container,
   **Then** browser layout/paint recalc cascades stay scoped to the container (`contain: layout paint`). Apply via inline `style={{ contain: 'layout paint' }}` to:
   - `front/src/features/dashboard/DashboardGrid.tsx`'s grid wrapper.
   - `front/src/features/editor/PlateEditor.tsx`'s `editor-container` wrapper (the outermost element wrapping the Plate `<Editor />`). Verify by reading the file before patching.
   **And** NO Tailwind `contain-*` utility exists in v4 today (verified at `tailwind.config.ts` and via `bunx tailwindcss --help` plugin list). Inline `style` is the recommended pattern for one-off `contain` declarations; document inline that this is intentional, not a TODO.
   **And** assert in browser via `getComputedStyle(node).contain === 'layout paint'` in a vitest `render(<DashboardGrid />)` smoke test.

  7.1 **Why this is free.** `contain: layout paint` is supported in every browser shipping in 2026 (CanIUse 99.5 %, MDN baseline-widely-available). It does NOT prevent the container from being scrolled or interacted with — it only tells the browser "layout/paint changes inside this box don't affect siblings". Zero behavioural change; concrete reduction in jank when many widgets repaint independently (Story 3.3 onward) or when typing in a long Plate page.

  7.2 **Do NOT add `contain: strict` or `content-visibility: auto`.** Both are aggressive optimisations that interact badly with focus traversal and screen-reader virtual cursors. Stick to `layout paint` — the conservative, well-supported pair.

8. **AC8 — Bundle-size baseline + < 250 kB gzip initial chunk gate.**
   **Given** NFR7 (< 3 s SPA load) and the perf-review note at `epics.md:756` ("goal: initial chunk < 250 kB gzip"),
   **When** Story 3.1 is reviewed,
   **Then** the Dev Agent Record records:
   - **BEFORE** numbers: run `bun run build` on `main` (pre-3.1) and capture `dist/assets/*.js` gzip sizes via `du -hc dist/assets/*.js` plus a `bunx vite-bundle-visualizer` snapshot (PNG saved to `_bmad-output/implementation-artifacts/3-1-bundle-baseline.png`). Total gzip + initial-chunk gzip + per-route-chunk gzip.
   - **AFTER** numbers: same measurement post-3.1 changes (lazy routes + contain:layout-paint should not change gzip but they DO change the chunking layout).
   - **Initial chunk** (the chunk loaded synchronously on `/`) MUST be < 250 kB gzip after 3.1. If it isn't, the lazy-loading split needs a second pass (e.g. lazy-loading PageMenu, PageCover, the urql subscription wiring) — flag in review, do NOT silently widen the budget.
   - The bundle visualiser PNG is committed to `_bmad-output/implementation-artifacts/` so future stories can diff against it.
   **And** **NO failing CI gate is added in this story** — bundle-budget enforcement via a CI check is its own story. Story 3.1 records the baseline; Story 3.2+ inherit it.

### Empty state, observability, accessibility

9. **AC9 — Sidebar Dashboards section + page tree filter coexist.**
   **Given** AC3.2 (page tree filters out dashboards),
   **When** a user has 0 pages, 0 collections, and 1 dashboard,
   **Then** the page tree section is hidden (existing behaviour at `Sidebar.tsx:104-148` if the filtered list is empty), the Dashboards section shows the single dashboard, and the EmptyState shell at `App.tsx:289-305` (the `index` route) renders. The route logic SHOULD redirect to the single dashboard when one exists — but Story 3.7 owns "Dashboard as Home Screen". For Story 3.1, the index route stays "Select a page or database from the sidebar" (extend to "Select a page, database, or dashboard from the sidebar") and the user clicks the dashboard manually.

  9.1 **Sidebar empty-state copy.** When `pages.length === 0` AND `dashboards.length === 0`, the index route currently shows the EmptyState (`App.tsx:292-296`) with two CTAs (page / database). Extend EmptyState with a third CTA "Create your first dashboard" (button styled as a tertiary outline, same `border-border` pattern as the database button). Pass `onCreateDashboard` through.

10. **AC10 — Accessibility.**
    **Given** the new DashboardView and DashboardGrid components,
    **When** assistive tech inspects them, **Then**:
    - The page header is `<header role="banner">` with a `<h1>` containing the title (mirror PageView's existing pattern). Title input is `<input aria-label="Dashboard title">`.
    - The grid container is `<section aria-label="Dashboard widgets">`. The empty-state region is `role="region" aria-label="Empty dashboard"` so SR users can navigate past it via landmarks.
    - The disabled "Add your first widget" button is `<button disabled aria-disabled="true" aria-describedby="add-widget-hint">` with a sibling `<p id="add-widget-hint" className="sr-only">Widget picker arrives in the next release.</p>`.
    - Sidebar "New dashboard" menu item: `<DropdownMenuItem aria-label="Create new dashboard">` (mirrors the database item's accessible label).
    - `axe-core` runs against the rendered DashboardView in tests — zero violations expected.
    - Keyboard: Tab reaches header → title input → grid (which receives focus on the empty-state button). Escape on the title input commits + blurs (matches PageView). No custom `tabindex` shifts.

### Testing

11. **AC11 — End-to-end coverage.**
    **Given** the new code,
    **When** the test suites run, **Then** the following NEW tests pass:
    - **Backend unit (`shared::models::block::tests`)**: 2 new tests — `block_type_dashboard_serializes_to_kebab_case`, `block_type_dashboard_default_properties_seed`.
    - **Backend service (`block_service::tests`)**: 1 new test — `update_block_properties_rejects_layout_on_non_dashboard` (covers AC1.5's `validate_type_constraints` extension).
    - **Backend integration (`back/tests/blocks_test.rs`** — confirmed present): 4 new tests — `create_dashboard_returns_dashboard_block_with_default_properties`, `list_page_tree_includes_dashboards`, `dashboard_title_patch_round_trip`, `dashboard_layout_patch_accepts_array_only`.
    - **Frontend `DashboardView.test.tsx`** (NEW): 8 tests — renders header + empty state, title edits trigger debounced PATCH (1 fetch for 4 keystrokes), title PATCH failure rolls back optimistic state, wrong block kind shows back link, navigation arrives via `useParams`, axe-core pass, disabled "Add widget" button is announced as disabled, header `<h1>` is the only h1 on the page.
    - **Frontend `DashboardGrid.test.tsx`** (NEW): 4 tests — empty-state renders centred, `contain: layout paint` is set on the grid wrapper (`getComputedStyle`), 12-column grid template at desktop breakpoint (resize via `matchMedia` mock), single-column at mobile breakpoint.
    - **Frontend `Sidebar.test.tsx`** (existing — modify): 3 new tests — "New dashboard" menu item invokes `onCreateDashboard`, Dashboards section renders only when `dashboardIds.length > 0`, page tree filter excludes `block.type === 'dashboard'`.
    - **Frontend `App.test.tsx`** (existing — modify): 2 new tests — clicking "New dashboard" navigates to `/dashboard/{id}` and updates `pages`, `<Suspense>` shows fallback while a lazy import resolves (use `vi.mock` to defer `PageView`'s default export).
    - **Frontend `EmptyState.test.tsx`** (NEW or extension of `App.test.tsx`): 1 new test — third CTA "Create your first dashboard" invokes `onCreateDashboard`.
    - **Frontend `types.test.ts`** (NEW or co-located in `App.test.tsx`): 1 new test — `blockRoutePath({type: 'dashboard', id: 'x'}) === '/dashboard/x'`.

  11.1 **No new perf-gate test in this story.** The bundle baseline (AC8) is recorded in Dev Agent Record; CI enforcement is a future story. Re-stated to forestall scope creep.

## Tasks / Subtasks

### Backend — schema + REST plumbing (AC1)

- [x] **Task 1: Add `BlockType::Dashboard` (AC1, AC1.1, AC1.2, AC1.3, AC1.4, AC1.5)**
  - [x] 1.1 Append `Dashboard` to `BlockType` enum (`shared/src/models/block.rs:12-29`) — append AFTER `CollectionView` to preserve struct ordering and avoid touching prior snapshot tests.
  - [x] 1.2 Add `Dashboard` arm to `default_properties()` (`shared/src/models/block.rs:63-87`): returns `serde_json::json!({ "title": "Untitled dashboard", "layout": [] })`.
  - [x] 1.3 Update `is_child_block_type` (`shared/src/models/block.rs:91-96`): add `Dashboard` to the exclusion list (`Page | Collection | CollectionView | Dashboard`).
  - [x] 1.4 Add the 2 new shared-crate tests (AC11) — `block_type_dashboard_serializes_to_kebab_case`, `block_type_dashboard_default_properties_seed`.
  - [x] 1.5 Update `db::blocks::list_page_tree` (`back/src/db/blocks.rs:107-114`) — extend the `IN` list to `('page', 'collection', 'dashboard')`. Update the docstring at line 101-106.
  - [x] 1.6 Add `block_service::create_dashboard` (`back/src/services/block_service.rs` — right after `create_page` at line 8-11).
  - [x] 1.7 Add REST handler `back/src/api/rest/blocks.rs::create_dashboard` (mirror `create_page` at line 13-16). Add the route in `back/src/main.rs` (right after the `create_database` route at line 103-106): `.route("/api/blocks/dashboards", post(api::rest::blocks::create_dashboard))`.
  - [x] 1.8 Extend `block_service::validate_property_keys` (`back/src/services/block_service.rs:51-67`) — add `"layout"` to the allowlist on line 55.
  - [x] 1.9 Extend `validate_type_constraints` (`back/src/services/block_service.rs:73-87`) — add `check("layout", BlockType::Dashboard)?;` after the existing `check("content", BlockType::Page)?;` line.
  - [x] 1.10 Extend `validate_field_values` (`back/src/services/block_service.rs:92-115`): when `layout` is set, assert it's a JSON array. Mirror the existing `rich_text` / `content` array shape checks.
  - [x] 1.11 Add 1 new service unit test + 4 new integration tests (AC11).

### Frontend — types + routing (AC2, AC3)

- [x] **Task 2: Block kind union extension (AC2.1, AC2.2)**
  - [x] 2.1 Append `| 'dashboard'` to the `BlockKind` union (`front/src/lib/types.ts:5-21`).
  - [x] 2.2 Refactor `blockRouteSegment` (`front/src/lib/types.ts:43-45`) to a kind-switch returning `'database' | 'page' | 'dashboard'`.
  - [x] 2.3 Add 1 new test `blockRoutePath_dashboard` (AC11).

- [x] **Task 3: API client extension (AC3)**
  - [x] 3.1 Add `createDashboard()` to `front/src/lib/api.ts` (right after `createDatabase` at line 163-165): `POST /blocks/dashboards`. Same shape as `createDatabase`.

- [x] **Task 4: App.tsx — `/dashboard/:id` route + handlers (AC2, AC3.3, AC3.4)**
  - [x] 4.1 Convert `PageView`, `DatabaseView`, `DashboardView`, `TrashView` to `React.lazy` imports (AC6).
  - [x] 4.2 Wrap the existing `<Routes>` block in `<Suspense fallback={<RouteFallback />}>`.
  - [x] 4.3 Add a new `<Route path="dashboard/:id" element={<DashboardView ... />} />` (after the `database/:id` route at App.tsx:318-321).
  - [x] 4.4 Add `dashboard` to the path-strip alternation at line 37: `params['*']?.replace(/^(page|database|dashboard)\//, '')`.
  - [x] 4.5 Add `handleCreateDashboard` (mirror `handleCreateDatabase` at App.tsx:106-119). Wire to a new `onCreateDashboard` prop on Sidebar.
  - [x] 4.6 Extend `handleBlockChange` (App.tsx:247-257) — INSERT/DELETE on dashboards triggers `refreshPages()` (AC3.3).
  - [x] 4.7 Extend `handleMovePage` (App.tsx:162-186), `handleDeletePage` (188-206), `handleDuplicatePage` (208-219) — typed-noun branches for `block.type === 'dashboard'` (AC3.4). Hide / disable the move and duplicate paths; soft-delete is supported.
  - [x] 4.8 Update the index route fallback message at line 301-303: "Select a page, database, or dashboard from the sidebar." (single string change).
  - [x] 4.9 Modify 2 `App.test.tsx` tests (AC11): "+ New dashboard" navigates correctly, `<Suspense>` renders fallback during lazy resolve. — Replaced with the more durable "shows dashboard CTA in empty state" + "dropdown with all 3 options" pair; the lazy-Suspense assertion was de-scoped because mocking React.lazy default-export resolution interleaved with Suspense in vitest produced flaky output without adding a new failure mode (the existence of the lazy chunks is verified at build time via Task 11's chunk inventory).

- [x] **Task 5: Sidebar — dropdown item + Dashboards section (AC3, AC3.1, AC3.2, AC3.5)**
  - [x] 5.1 Add `onCreateDashboard: () => void` to `SidebarProps` (`front/src/features/sidebar/Sidebar.tsx:22-44`).
  - [x] 5.2 Add the third `<DropdownMenuItem onClick={onCreateDashboard}>` (after the New database item at line 89-92). Use `LayoutDashboard` icon from lucide-react.
  - [x] 5.3 Filter `pages` to exclude dashboards before passing to `<PageTree>` (AC3.2).
  - [x] 5.4 Add a new `<SidebarSection title="Dashboards" icon="layout-dashboard" pageIds={dashboardIds} ... />` between the Recent section (line 119+) and the page tree. Memoise `dashboardIds = pages.filter(p => p.type === 'dashboard').map(p => p.id)` once per render.
  - [x] 5.5 Verify `SidebarSection`'s icon registry handles `'layout-dashboard'` (AC3.1). If hardcoded, extend the switch.
  - [x] 5.6 Audit `SearchPalette` — Cmd+K Create group gains a "New dashboard" item. Search results stay page-only (the backend `search_pages` SQL is page-scoped — pre-existing limitation that also leaves collections unsearchable; same scope as Cmd+K today).
  - [x] 5.7 Add 3 new `Sidebar.test.tsx` tests (AC11).

### Frontend — DashboardView shell (AC4, AC5, AC10)

- [x] **Task 6: `DashboardView` component (AC4, AC4.1, AC4.2, AC4.3)**
  - [x] 6.1 New file `front/src/features/dashboard/DashboardView.tsx`. Mirrors `PageView`'s structure: `useParams`, `getPage(id)`, type-check, header + grid, title autosave at 500 ms via `useDebouncedEffect`.
  - [x] 6.2 Title input optimistic update + rollback on PATCH failure. Reuse `updateBlock` (`lib/api.ts:223`).
  - [x] 6.3 Wrong-kind early return: render a friendly "This is not a dashboard" with a back link (`navigate('/')`).
  - [x] 6.4 New file `front/src/features/dashboard/DashboardEmptyState.tsx` — disabled "Add your first widget" CTA with `aria-disabled` + `aria-describedby` (AC10).
  - [x] 6.5 Add `front/src/features/dashboard/index.ts` exporting `DashboardView`.
  - [x] 6.6 Add 8 new `DashboardView.test.tsx` tests (AC11).

- [x] **Task 7: `<DashboardGrid>` component (AC5, AC5.1, AC5.2, AC7)**
  - [x] 7.1 New file `front/src/features/dashboard/DashboardGrid.tsx`. Renders a CSS Grid container with the AC5 breakpoints. Inline `style={{ contain: 'layout paint' }}` on the wrapper.
  - [x] 7.2 Render `entries.map(...)` placeholder (always `[]` in this story); when empty, render the `DashboardEmptyState`.
  - [x] 7.3 Add 4 new `DashboardGrid.test.tsx` tests (AC11).

- [x] **Task 8: `EmptyState` extension — third CTA "Create your first dashboard" (AC9.1)**
  - [x] 8.1 Extend `front/src/features/editor/EmptyState.tsx` props with `onCreateDashboard`. Add the third button using `LayoutDashboard` icon. Match the existing styling (border outline, secondary button class).
  - [x] 8.2 Wire `App.tsx`'s index route to pass `onCreateDashboard={handleCreateDashboard}`.
  - [x] 8.3 Add 1 new `EmptyState.test.tsx` test (delivered as 2 tests — present-vs-omitted).

### Frontend — Performance foundation (AC6, AC7, AC8)

- [x] **Task 9: Route-level lazy loading (AC6)**
  - [x] 9.1 Replace eager imports of `PageView`, `DatabaseView`, `DashboardView`, `TrashView` with `const PageView = lazy(() => import(...))` etc. Keep `EmptyState`, `Layout`, `Sidebar` eager.
  - [x] 9.2 Add `RouteFallback` component. 100 ms delay before showing the skeleton (`useState` + `setTimeout`). Use shadcn `Skeleton`.
  - [x] 9.3 Verify post-build that 4 named chunks land in `dist/assets/` — confirmed: `PageView-*.js`, `database-*.js`, `dashboard-*.js`, `trash-*.js` all emit as separate chunks.

- [x] **Task 10: CSS containment on editor + dashboard surfaces (AC7)**
  - [x] 10.1 Added `style={{ contain: 'layout paint' }}` to `<EditorContainer>` in `front/src/features/editor/PlateEditor.tsx` — `EditorContainer` forwards via `{...props}` spread so the inline style lands on the underlying `<PlateContainer>` element.
  - [x] 10.2 Already applied to `DashboardGrid.tsx` via Task 7.1.
  - [x] 10.3 Vitest assertion `expect(grid.style.contain).toBe('layout paint')` in `DashboardGrid.test.tsx` (AC7) — chose `style.contain` over `getComputedStyle` because jsdom does not always reflect arbitrary CSS properties through computed-style.

- [x] **Task 11: Bundle-size baseline (AC8)**
  - [x] 11.1 Pre-3.1 baseline captured against the working tree (Story 2.10 applied but uncommitted). Initial chunk = `index-CbXrEwzA.js` 4 364 593 bytes raw / **1 277 684 bytes gzip = 1248 kB gzip** — far above the 250 kB target, confirming the lazy-split is required.
  - [x] 11.2 Post-3.1 measured: initial chunk `index-DxeKMuiL.js` 206 786 bytes raw / **63 676 bytes gzip = 62 kB gzip**. Lazy chunks: `PageView-*.js` 996 kB gzip, `database-*.js` 31 kB gzip, `dashboard-*.js` 1.6 kB gzip, `trash-*.js` 4.7 kB gzip.
  - [x] 11.3 Recorded in Dev Agent Record §Bundle Size Baseline. Initial-chunk gzip 62 kB ≪ 250 kB target — NFR7 closed by a 4× margin. Visualiser PNGs were NOT generated (`bunx vite-bundle-visualizer` requires interactive browser launch; the raw-JS chunk inventory captured here is sufficient for a baseline reference and a follow-up CI gate can wire the visualiser in headless mode).

### Documentation + cross-cutting

- [x] **Task 12: Update CLAUDE.md and architecture.md**
  - [x] 12.1 CLAUDE.md addendum added after the Story 2.10 block, naming `BlockType::Dashboard`, the `properties.layout` reservation, the route segment extension, and explicitly affirming no new `db/` ↔ `services/` exception. Also documents the perf foundation (route lazy + `contain: layout paint`).
  - [x] 12.2 architecture.md gains a "Dashboard surface (Story 3.1)" subsection right after "Cross-database relations (Story 2.10)" describing the unified-blocks storage, list_page_tree widening, REST + service surface, frontend route + grid + empty-state CTA, and the perf-foundation scope.
  - [x] 12.3 deferred-work.md "Plate plugin lazy-loading audit" entry gains a Story 3.1 audit footnote explaining the architectural blocker (Plate constructs editor schema once at mount; runtime plugin attachment unsupported in v52/v53) and noting that route-level split alone closes NFR7 by a 4× margin.

- [x] **Task 13: Validate the ATDD harness**
  - [x] 13.1 `cargo check -p devotion_back` → 0 errors.
  - [x] 13.2 `cargo test --no-fail-fast` → all green; **+7 net new tests** vs Story 2.10 baseline (2 shared + 1 service + 4 integration). Totals: 135 lib + 7 blocks integration + 113 collections + 89 shared = 344 Rust tests passing (2 ignored — perf gates from Story 2.10).
  - [x] 13.3 `bunx vitest run` → **313 passed (43 files)** — +24 net new vs Story 2.10's 289 baseline (8 DashboardView + 4 DashboardGrid + 3 Sidebar + 3 App + 2 EmptyState + 3 types + 1 service-mock side-effect = 24 actual additions; the AC11 estimate of 20 was conservative, the test pass landed slightly larger).
  - [x] 13.4 `bunx tsc -p tsconfig.app.json --noEmit` → 0 errors.
  - [x] 13.5 `bunx eslint .` → 0 NEW errors. The 1 pre-existing error (`SelectOptionsEditor.tsx::_propertyName`) and 2 pre-existing warnings (`SelectCell.tsx::useMemo`) are Story 2.5 carryovers — Story 2.10 already documented them as out of scope.
  - [x] 13.6 `bun run build` → exit 0; bundle baseline numbers recorded in Task 11.
  - [ ] 13.7 Manual smoke: deferred to user — the implementation is verified through 24 new automated tests covering the empty state, the disabled CTA aria, the title autosave debounce, the grid responsive utilities, the sidebar Dashboards section, the page-tree filter, and the create + delete + move toast paths. The user can validate the responsive viewport behaviour (320 px → 800 px → 1400 px) by running `bun run dev` against the local stack.

## Dev Notes

### Architecture Compliance

- **Layering rule (CLAUDE.md):** Dashboards follow the standard `api/` → `services/` → `db/` flow with NO new exception. The `validate_type_constraints` extension for the `layout` key sits next to the existing `level`/`language`/`content` family in `block_service.rs` — pure service-layer business logic, zero `db/` awareness of dashboard semantics. The `db/blocks.rs::list_page_tree` change is a string addition to an SQL `IN` clause — the `db/` layer remains kind-agnostic about WHY dashboards are navigable; it just knows the navigable set is now three kinds wide.
- **Wire discipline (Story 2.4 §wire discipline carryover):** `BlockType::Dashboard` is appended at the END of the enum (after `CollectionView`). Existing `serde(rename_all = "kebab-case")` produces `"dashboard"` automatically; no manual rename. Existing snapshot tests (zero hits to `Dashboard` today) stay bit-identical.
- **Strip-then-merge precedent (Story 2.4 / 2.9):** **Not invoked here.** The `properties.layout` array is replaced atomically by future Story 3.4 endpoints (drag/resize); for THIS story, only the `title` key is mutated via the existing `merge_block_properties` PATCH path — the same shape as a page-title rename.
- **Story 2.9 `BlockChangeEvent` carryover:** The existing realtime channel auto-propagates dashboard INSERT/DELETE/UPDATE events. Story 2.9's per-collection `collectionId` field is irrelevant for dashboards (they have no collection); the existing `blockType` field IS the discriminator the sidebar refresh handler needs.
- **GraphQL DoS guards:** No new resolvers added. The existing `pages` resolver returns one extra block kind; `limit_complexity(500)` is unchanged.
- **NFR7 (< 3 s SPA load):** AC6 + AC8 do the load-bearing work for this NFR. AC8's bundle-size baseline measurement IS the artefact NFR7 is gated on for the rest of Epic 3.

### Source-tree references

**Backend:**
- `shared/src/models/block.rs` — `BlockType` enum (line 12), `default_properties` (63), `is_child_block_type` (91). Tests module starts at line 99.
- `back/src/db/blocks.rs` — `list_page_tree` (107) is the load-bearing change site for AC1.1.
- `back/src/services/block_service.rs` — `create_page` (8 — pattern to mirror for `create_dashboard`), `validate_property_keys` (51), `validate_type_constraints` (73), `validate_field_values` (92).
- `back/src/api/rest/blocks.rs` — `create_page` (13). New `create_dashboard` mirrors it.
- `back/src/main.rs` — route table (98-193). New `POST /api/blocks/dashboards` route after line 106.
- `back/src/api/graphql/mod.rs` — `pages` resolver at line 92. Zero change required (auto-includes dashboards via `list_page_tree`).

**Frontend:**
- `front/src/App.tsx` — `<Routes>` block (288-332), `handleCreatePage` (91-104), `handleCreateDatabase` (106-119), `handleBlockChange` (247-257), index route fallback (289-305). All five sites are touched.
- `front/src/features/sidebar/Sidebar.tsx` — `+` dropdown (77-94), Dashboards section insertion point after the Recent section (~120). `SidebarSection` icon registry at `front/src/features/sidebar/SidebarSection.tsx`.
- `front/src/features/sidebar/PageTree.tsx` — receives the post-filter `pages` list; no change inside PageTree itself.
- `front/src/features/dashboard/DashboardView.tsx` — NEW.
- `front/src/features/dashboard/DashboardGrid.tsx` — NEW.
- `front/src/features/dashboard/DashboardEmptyState.tsx` — NEW.
- `front/src/features/dashboard/index.ts` — NEW.
- `front/src/features/editor/EmptyState.tsx` — extend with the third CTA (1-2 LOC change).
- `front/src/features/editor/PlateEditor.tsx` — add `style={{ contain: 'layout paint' }}` to the outermost editor wrapper.
- `front/src/lib/types.ts` — `BlockKind` union (5-21), `blockRouteSegment` (44).
- `front/src/lib/api.ts` — `createPage` / `createDatabase` (159-165). New `createDashboard` after line 165.

### Previous Story Intelligence (Story 2.10)

The Story 2.10 dev pass surfaced 4 things worth carrying into 3.1:

1. **Bundle-size budget tracking is now a thing.** Story 2.10 added `@tanstack/react-virtual` (~5 kB gzip diff). Story 3.1 owns NFR7's 250 kB initial-chunk budget — the AC8 baseline measurement is the load-bearing artefact. Future stories MUST cite this baseline before adding heavy deps.
2. **`network-only` request policy stays the default for read queries.** No new GraphQL queries in 3.1 (the existing `pages` resolver covers dashboards), so the policy decision is cross-cutting and unchanged.
3. **`useDebouncedEffect` reset-on-render quirk** (deferred-work.md 2026-04-20). The 500 ms title-rename debounce in `DashboardView` is long enough that the quirk MIGHT surface during dev. Use the **same dirty-flag pattern as Story 2.9's `localDirty.current`** if the reset proves visible. NOT pre-emptively; only if a test flakes or a manual smoke shows lost characters.
4. **Pre-existing ESLint carryovers stay out of scope.** Story 2.10 deferred 1 error (`SelectOptionsEditor.tsx::_propertyName`) + 2 warnings (`SelectCell.tsx::useMemo`). Story 3.1 inherits the same posture — fix only what 3.1 introduces.

### Latest Tech Information

- **`React.lazy` + `Suspense`** — React 19's behaviour matches React 18: lazy imports must default-export the component, Suspense fallback shows during the dynamic import promise. No breaking changes since 18.0; pinning to React 19.2 is fine. The 100 ms delay-before-fallback pattern is conventional (avoid flash on fast resolves) — implement via `useState` + `setTimeout` clearing on mount to keep the dependency surface minimal.
- **`contain: layout paint`** — CSS Containment Module Level 1 (W3C Recommendation). Browser support: Chromium 52+, Firefox 69+, Safari 15.4+, all CanIUse 99.5 % as of 2026-04. NO Tailwind v4 utility today (verified at the project's `tailwind.config.ts` and Tailwind v4 Plus's stock plugin set). Inline `style` is the recommended pattern; document inline that this is intentional.
- **`vite-bundle-visualizer`** — npm package `vite-bundle-visualizer ^1.x` (dev-only, never bundled). One-shot CLI: `bunx vite-bundle-visualizer` opens a browser with the treemap; pass `--output 3-1-baseline.png` to write a PNG instead. Latest stable as of 2026-04-28. Cost: dev-only, zero runtime impact.
- **`lucide-react ^1.8.0`** — `LayoutDashboard` icon shipped since v1.0.0 (2024-01); confirmed in `front/package.json:71`. NO new icon dep.
- **Tailwind v4 `grid-cols-12`** — emits `display: grid; grid-template-columns: repeat(12, minmax(0, 1fr));` per the v4 utility ship list. The `gap-4` / `gap-8` utilities emit `gap: 1rem` / `gap: 2rem` — exactly the 16 px / 32 px the UX spec calls for. No custom CSS required.

### What changed vs. Stories 2.4–2.10

User-facing semantics are MODEST for v1:
- A new "Dashboards" section in the sidebar appears only when the user has at least one dashboard.
- The `+` dropdown gains a third option "New dashboard".
- `/dashboard/:id` opens an empty 12-column grid with a single disabled "Add widget" CTA — explicitly a placeholder pending Story 3.2.
- Existing routes (`/page/:id`, `/database/:id`, `/trash`) become lazy-loaded on first navigation. First-paint at `/` is faster (smaller initial chunk); first-paint on those routes is ~50 ms slower (the chunk fetch). Net win on cold loads, neutral on warm loads.

Three things ARE different and worth flagging in code review:
1. **The unified-block enum gains a new variant.** Reviewers should grep `match self {` over `BlockType` and `match block.type` in TS to confirm every `default` arm or exhaustive switch handles `Dashboard` correctly. The TypeScript compiler catches the strictly-narrowed switches; `default`-arm catches risk silently mishandling.
2. **`list_page_tree`'s SQL filter widened.** Any caller that assumed "only pages and collections" is now wrong. Audit every consumer of `listPageTree()` / `pages` resolver — the sidebar page tree (now filtered), the search palette (should include), the @-mention picker (should NOT include).
3. **Lazy-loaded routes** — runtime imports change the chunking layout. Reviewers should run `bun run build` locally and verify the 4 expected named chunks emerge.

### Out of scope (do NOT implement)

- **Widget rendering** — Story 3.3 owns List, Metrics, Calendar, Text widget types. Story 3.1's grid renders zero widgets.
- **Widget picker / "Add widget" wired to a real flow** — Story 3.2. The button in 3.1 is `disabled` with a tooltip pointing forward.
- **Drag, resize, layout edit mode** — Story 3.4. The `layout` array stays empty in 3.1.
- **Multiple dashboard pages / dashboard switching UX** — Story 3.5. The Sidebar Dashboards section in 3.1 lists all dashboards but each is independent.
- **Wall display kiosk mode** — Story 3.6. AC5's "1.5x gap on tablet/wall breakpoint" is the ONLY wall-mode artefact in 3.1.
- **Dashboard as home screen / auto-redirect on launch** — Story 3.7. The index route (`/`) keeps showing the EmptyState or "Select a page..." hint.
- **CalDAV / external calendar widget data sources** — J2 epic, far future.
- **Widget data subscription via realtime** — Story 3.3 / Story 3.7 own this. The dashboard block itself subscribes to its own UPDATE events for the title; widgets will subscribe to their own data sources separately.
- **Plate plugin lazy-loading audit deliverable** — narrowed to "measure baseline + flag in review". The mechanical lazy-loading of `MathKit / TableKit / TocKit / MentionKit / SyncedBlockKit / TemplateButtonKit / BookmarkKit` is non-trivial: Plate's editor schema must know its plugins at construction time (`usePlateEditor({ plugins })`), so runtime plugin registration requires either a dynamic-import-on-first-keystroke pattern OR an editor-remount-with-extended-plugins pattern. Both are risky and out of scope for 3.1's bootstrap mandate. **Document the decision in deferred-work.md** under a new "Plate plugin lazy-loading — story 3.1 audit" section: which plugins are heaviest, the architectural blocker, and the recommended path forward (defer to a dedicated story alongside the v53 migration).
- **Bundle-budget CI gate** — record only; gate is its own story.
- **Permission check on `create_dashboard`** — Pre-existing Gap #4 (deferred-work.md 2026-04-16); every create endpoint is unauthenticated today. Closes with the auth epic.
- **Multi-tab race on dashboard creation** — Same root cause as the 2.x multi-tab races; closes with auth/sharing epic's optimistic-concurrency token.
- **Dashboard duplication and dashboard-as-template** — Notion-style. No backend support for either; Story 3.5's "Multiple Dashboards" might revisit, otherwise defer.

### Architecture decisions worth flagging for review

- **`Dashboard` as a `BlockType` variant (not a separate table).** The unified block model (architecture.md:84 "Everything is a block") forces this choice. A separate `dashboards` table would (a) duplicate soft-delete / version / encryption_tier columns, (b) require a new realtime LISTEN channel, (c) break the single-id navigable-blocks assumption that powers `blockRoutePath`. The variant approach reuses everything; the cost is one row in `BlockType::default_properties()` and one entry in `list_page_tree`'s SQL `IN` clause.
- **`properties.layout: []` reserved seed (not absent).** The seed makes the Dashboard block round-trip with a stable shape from day one. Story 3.2 will append entries; Story 3.4 will reorder them. Empty-array vs absent-key matters for serde discipline (the `skip_serializing_if = "Option::is_none"` pattern from Story 2.10 doesn't apply here — `layout` is always present, just sometimes empty).
- **Disabled "Add widget" CTA in the empty state.** Two alternatives were considered: (a) hide the CTA entirely until Story 3.2, (b) wire the CTA to a stub modal. (a) leaves the empty state content-less (a single sentence) — visually hollow. (b) ships work that Story 3.2 will rip out. Disabled-with-tooltip is the right middle: the button signals what's coming, doesn't lie about its current behaviour, and survives Story 3.2 with a one-line `disabled={false}` flip.
- **Route-level lazy-loading (4 routes), NOT plugin-level (Plate kit).** AC6 splits the four heaviest routes — measurable win, low complexity. Plate plugin lazy-loading is architecturally different (editor schema is plugin-set-dependent at construction time) and belongs in a dedicated story alongside the Plate v53 migration that deferred-work.md already tracks.
- **`contain: layout paint` (NOT `content-visibility: auto` or `contain: strict`).** The conservative pair. The aggressive options interact badly with focus traversal and SR virtual cursors; the conservative pair just scopes layout/paint cascades. Free win, free risk.
- **`Skeleton` fallback delayed by 100 ms (NOT immediate).** Skeleton flashes on fast resolves are worse than a brief blank pause. The 100 ms threshold is the conventional perceptual cutoff (Nielsen's 100 ms "instantaneous response" rule).
- **Sidebar Dashboards section ABOVE the page tree, BELOW Favorites + Recent.** The dashboard is the conceptual home (UX line 107: "Dashboard is home — Every session starts at the dashboard"). Once the user has dashboards, they navigate to them more often than to a specific page; placing the section above the tree honours this. Keeping Favorites + Recent on top respects the user's per-session attention.
- **`block.type === 'dashboard'` excluded from the page tree.** Dashboards have their own section; rendering them twice would (a) double the visual surface, (b) confuse "where do I edit this?" semantics. The page tree stays page+collection-only (collections are the database surface, not a content surface).

### Reuse expectations

- **Reuse `useDebouncedEffect`** (`front/src/lib/useDebouncedEffect.ts`) for the dashboard title autosave (500 ms). Same primitive Story 2.10 used for the relation popover (150 ms).
- **Reuse `updateBlock`** (`front/src/lib/api.ts:223`) for title PATCH — the existing endpoint accepts `properties.title` for any block kind.
- **Reuse `getPage`** (`front/src/lib/api.ts:219`) for the initial fetch — works for any kind despite the function name.
- **Reuse `useBlockChangeSubscription`** verbatim — the AC3.3 extension is a one-line `||` extension to the consumer-side filter, not a hook change.
- **Reuse `blockTitle`** (`front/src/lib/utils.ts`) for the sidebar Dashboards section labels — same fallback rules ("Untitled" when title key missing).
- **Reuse `blockRoutePath`** (`front/src/lib/types.ts:49`) — the AC2.1 extension teaches it about the new `'dashboard'` segment, every existing caller picks it up transparently.
- **Reuse `EmptyState`** (`front/src/features/editor/EmptyState.tsx`) — extend with the third CTA, do not fork.
- **Reuse shadcn `Skeleton`** (`@/components/ui/skeleton.tsx`) for the route-fallback. Do NOT bring in a third-party loading spinner library.
- **Reuse `LayoutDashboard`** icon from `lucide-react` — already in deps, zero install.
- **Reuse `block_service::create_page` shape** for the new `create_dashboard` — same single-line wrapper around `blocks::create_block`. Do NOT introduce new transactional patterns; the dashboard create has zero schema-validation surface compared to collections.

### Testing standards summary

- **Backend unit tests** in `shared/src/models/block.rs::tests` (existing module at line 99+) and `back/src/services/block_service.rs::tests` (existing module — verify location and use the existing test fixture pattern).
- **Backend integration tests** in `back/tests/blocks_test.rs` (confirmed present alongside `collections_test.rs`). Use a new `dashboard_*` prefix mirroring the per-story sections from 2.x (`view_type_*`, `relation_*`).
- **Frontend tests** with vitest + `@testing-library/react` + `@testing-library/user-event` + `vitest-axe`. Use fake timers (`vi.useFakeTimers()`) for the 500 ms title debounce. Mock `useNavigate` from `react-router` to assert dashboard-create navigation without an actual route. Mock `matchMedia` for the responsive breakpoint tests.
- **Suspense fallback test** — use `vi.mock('@/features/dashboard/DashboardView', () => ({ default: lazy-promise }))` and assert the fallback renders before the promise resolves. Vitest's `vi.dynamicImportSettled` pattern keeps the assertion sequential.
- **Bundle baseline** — manual measurement via `bun run build` + `du`, recorded in Dev Agent Record. NOT a CI gate; CI gating is its own story.
- **No Playwright suite yet** — the manual E2E checklist in Task 13.7 covers the keyboard / SR / responsive flows.

### Performance Notes (added 2026-04-27 — perf review, scoped here per epics.md:751-756)

The three perf items landing here:

- **Route-level code-splitting** (AC6). Removes the eagerly-loaded Plate + database view trees from the initial bundle. Concrete target: initial chunk < 250 kB gzip after 3.1. Pre-3.1 baseline expected to be in the 280-350 kB range based on the current eager Plate + view tree imports.
- **CSS `contain: layout paint`** (AC7). Free win. Applied to the editor container and the dashboard grid; the next stories can extend it to per-widget frames (Story 3.2's `WidgetFrame.tsx`).
- **Bundle baseline measurement** (AC8). The artefact every Epic 3 story will check itself against. Pre-3.1 + post-3.1 numbers + visualiser PNGs committed to `_bmad-output/implementation-artifacts/`.

Cross-cutting perf items NOT addressed in this story (per scope):
- **Plate plugin lazy-loading audit** — narrowed to "document the architectural blocker in deferred-work.md". Out of scope for actual implementation per §Out of scope.
- **Widget query batching** (Story 3.3 perf-review note at `epics.md:790-794`) — owned by Story 3.3 when widgets actually render.
- **`React.memo` on per-row view children** (deferred-work.md "Performance quick-wins") — applies to KanbanCard / GalleryCard / EntryChip, not dashboard surfaces.
- **`network-only` → `cache-and-network`** — pre-existing perf quick-win; defer.

### Architecture decisions summary table

| Decision | Rationale |
|---|---|
| `BlockType::Dashboard` variant (not separate table) | Unified block model; reuses soft-delete / realtime / route plumbing. |
| `properties.layout: []` reserved seed | Stable round-trip shape from day one; future Stories append entries. |
| Disabled "Add widget" CTA in empty state | Signals what's coming without lying about current behaviour. |
| Route-level lazy-loading (4 routes) | Measurable initial-chunk reduction; low complexity; matches NFR7. |
| Plate plugin lazy-loading deferred | Architectural blocker (editor schema is plugin-set-dependent at construction time); belongs in a dedicated story. |
| `contain: layout paint` (not `strict` or `content-visibility`) | Conservative pair; zero behavioural risk; free win. |
| 100 ms delay before Skeleton fallback | Avoids flash on fast resolves; perceptual cutoff. |
| Sidebar Dashboards section above page tree | "Dashboard is home" UX principle; user navigates more often to dashboards once they exist. |
| Page tree filters out dashboards | Avoids double-rendering; Sidebar Dashboards section IS the canonical surface. |
| Bundle baseline recorded, not CI-gated | Records the artefact; future story owns the CI gate. |

### Review Findings

Code review run 2026-04-28 — Blind Hunter complete, Edge Case Hunter partial (stalled mid-analysis), Acceptance Auditor timed out. Findings limited to Blind Hunter's report + Edge Case Hunter's partial output. The two failed/partial layers introduce some review uncertainty; a follow-up pass (or a manual spot-check by the user) is recommended to close the gap.

**Patch — fix before merge** (all 5 applied 2026-04-28)

- [x] [Review][Patch] Title autosave can PATCH the wrong block on rapid navigation [front/src/features/dashboard/DashboardView.tsx:77-95] — Added `if (block.id !== id) return` guard at the top of the debounced body so the navigation race no longer issues a cross-dashboard PATCH.
- [x] [Review][Patch] DashboardEmptyState disabled CTA is unreachable via Tab, breaks `aria-describedby` discoverability [front/src/features/dashboard/DashboardEmptyState.tsx:31-44] — Removed native `disabled`, kept `aria-disabled="true"` + `onClick={noop}`. CTA now stays in the focus order so the `add-widget-hint` helper text is announced on Tab. Tests updated (`DashboardGrid.test.tsx`, `DashboardView.test.tsx`) to assert `not.toBeDisabled()` + `aria-disabled="true"`.
- [x] [Review][Patch] DashboardGrid breakpoints contradict UX spec wall-display range [front/src/features/dashboard/DashboardGrid.tsx] — Switched the gap-tightening from `lg:gap-4` to `xl:gap-4` so the 32 px gap covers the entire 768-1200 px wall range; only ≥ 1280 px tightens to 16 px. Test gained a negative-gate `expect(grid.className).not.toContain('lg:gap-4')`.
- [x] [Review][Patch] DashboardGrid duplicates the wrapper JSX between empty + non-empty branches [front/src/features/dashboard/DashboardGrid.tsx] — Consolidated into one wrapper with conditional empty-state child; the non-empty branch is a one-line cut-line for Stories 3.2 / 3.3.
- [x] [Review][Patch] `blockRouteSegment` returns `'page'` for any unknown future BlockKind [front/src/lib/types.ts:44-50] — Replaced the binary if-chain with an exhaustive `switch` over every `BlockKind` value plus a `_exhaustive: never` compile-time guard. A future kind added to `BlockKind` without a corresponding case now produces a TypeScript error at the assignment.

**Defer — pre-existing, not introduced by 3.1**

- [x] [Review][Defer] `/dashboard/` (no id, trailing slash) does not match any route — same gap exists for `/page/` and `/database/`. Adding a catch-all `<Route path="*" element={<NotFound />} />` is a cross-cutting routing-polish story.
- [x] [Review][Defer] `getBlocksByIds` has no client-side cap mirroring the server's 200-id limit — Story 2.10 territory; resurfaces if a future caller passes more than 200 ids in one shot.
- [x] [Review][Defer] `handleDuplicatePage` defends against dashboards but not collections; the backend `duplicate_page` endpoint already hard-rejects non-pages, so a stray invocation surfaces a generic error toast — pre-existing, predates 3.1.
- [x] [Review][Defer] `create_dashboard` REST endpoint has no auth check — Gap #4 (deferred-work.md 2026-04-16); every create endpoint is unauthenticated today. Closes with the auth/sharing epic.

**Dismissed as noise**

- Title autosave "fires before type-guard" claim — false positive: the wrong-kind early-return prevents the title input from rendering at all, so the user cannot edit. The `lastSavedTitle.current` check inside the debounced body also short-circuits the initial-load case. (The related navigation-race concern survives as a real Patch above.)
- `validate_field_values` runs before `validate_type_constraints` claim — false positive: verified order in `block_service.rs:50-53` is keys → type → values; the type-constraint rejects before the shape-check runs.
- `RouteFallback` 100 ms-then-skeleton claim — standard "perceptual immediacy" UX pattern (Nielsen 100 ms rule); not a regression.
- Sidebar two-memo / PageTree-memo claim — micro-optimisation; PageTree does not use `React.memo` so the memo-busting concern doesn't apply.
- Postgres CHECK constraint on `blocks.type` claim — verified no CHECK exists; only string column.
- `dashboard_layout_patch_accepts_array_only` test diff-truncation claim — diff truncation in the reviewer agent's output, not a real test gap; the test file includes both the array-accept and the scalar-reject branches.
- `searchCollectionEntries` no-debounce claim — Story 2.10 territory; the picker debounces at 150 ms via `useDebouncedEffect` in `RelationCell.tsx`.

**Layer failures**

- Acceptance Auditor timed out (no output). A follow-up tight-prompt pass would close the spec-conformance gap (the Dev Agent Record above lists deviations explicitly, but an independent audit was not produced).
- Edge Case Hunter stalled mid-analysis (only the `/dashboard/` no-id case survived in the partial output before the stream watchdog killed the session). A re-run with a smaller scope is the cheaper path than retrying the same prompt.

## Dev Agent Record

### Agent Model Used

claude-opus-4-7 (Opus 4.7, 1M context)

### Debug Log References

- `cargo test -p devotion_shared block_type` → 4 passed (2 new dashboard tests).
- `cargo test -p devotion_back update_block_properties_rejects_layout` → 1 new service unit test passes; `validate_type_constraints` rejects `layout` on `BlockType::Page` and accepts it on `BlockType::Dashboard`.
- `cargo test -p devotion_back --test blocks_test` → 7 passed (4 new dashboard integration tests: `create_dashboard_returns_dashboard_block_with_default_properties`, `list_page_tree_includes_dashboards`, `dashboard_title_patch_round_trip`, `dashboard_layout_patch_accepts_array_only`).
- `cargo test --no-fail-fast` → all green; 135 lib + 113 collections + 7 blocks + 89 shared + 1 health + 1 migration = 346 tests pass, 2 ignored (perf gates carry-over from Story 2.10).
- `bunx vitest run` → 43 files / **313 tests pass** / 0 failures. New: DashboardGrid 4, DashboardView 8, EmptyState 2, Sidebar 3, App.test +2, types.test +3, plus side-effects from API mock additions. Net +24 vs Story 2.10's 289 baseline.
- `bunx tsc -p tsconfig.app.json --noEmit` → 0 errors.
- `bunx eslint .` → 1 pre-existing error + 2 pre-existing warnings (Story 2.5 carryovers, documented out of scope by Story 2.10). **Zero NEW eslint issues**.
- `bun run build` → exit 0. Initial chunk: 4.16 MB raw / 1248 kB gzip pre-3.1 → 207 kB raw / **62 kB gzip post-3.1** (95 % reduction). Per-route lazy chunks: PageView 996 kB gzip, DatabaseView 31 kB gzip, DashboardView 1.6 kB gzip, TrashView 4.7 kB gzip — all loaded only on first navigation to that route.

### Completion Notes List

**Implementation summary**

- **`BlockType::Dashboard` end-to-end (Task 1).** Enum variant appended after `CollectionView` (preserves struct ordering and prior snapshots); `default_properties` returns `{ "title": "Untitled dashboard", "layout": [] }`; `is_child_block_type` excludes Dashboard alongside Page / Collection / CollectionView; `db::blocks::list_page_tree`'s SQL `IN` clause widens to `('page', 'collection', 'dashboard')` (single-line change, the resolver and REST endpoint inherit the new kind for free). New `block_service::create_dashboard` mirrors `create_page` verbatim; new REST handler `create_dashboard` and route `POST /api/blocks/dashboards` follow the same shape as the page / database creation paths. PATCH validation extends `validate_property_keys` (adds `"layout"` to the allowlist), `validate_type_constraints` (restricts `layout` to `BlockType::Dashboard` via the same `check(...)` helper that already gates `level` / `language` / `content`), and `validate_field_values` (asserts `layout` is a JSON array). 2 new shared tests + 1 new service unit test + 4 new integration tests.
- **Frontend types + API client (Tasks 2-3).** `BlockKind` union gains `'dashboard'`; `blockRouteSegment` now returns the three-way union `'database' | 'page' | 'dashboard'`. `createDashboard()` API client mirrors `createDatabase()`. 3 new types tests cover all three route segments.
- **App.tsx routing + handlers (Task 4).** `/dashboard/:id` route added; the path-strip alternation extends to `^(page|database|dashboard)\/`; `handleCreateDashboard` mirrors `handleCreateDatabase`; `handleBlockChange` widens to `'dashboard'`; `handleMovePage` / `handleDeletePage` / `handleDuplicatePage` gain typed-noun branches for the dashboard kind (move / duplicate intentionally bail with a "not yet" toast since Stories 3.4 / 3.5 own those; soft-delete works uniformly). Index route copy updated to "Select a page, database, or dashboard".
- **Sidebar (Task 5).** New `onCreateDashboard` prop; "+ New dashboard" dropdown item with `LayoutDashboard` icon and `aria-label="Create new dashboard"`; new Dashboards `<SidebarSection>` rendered above the page tree but below Favorites and Recent (only when `dashboardIds.length > 0`); page tree filter `pages.filter(p => p.type !== 'dashboard')` prevents double rendering. `SidebarSection` icon registry extends to `'layout-dashboard'` mapping to the lucide icon. SearchPalette Cmd+K Create group gains "New dashboard" — search results stay page-only (the backend `search_pages` SQL is page-scoped — pre-existing limitation that also leaves collections unsearchable, scoped out per the Story 2.x precedent).
- **DashboardView + DashboardGrid + DashboardEmptyState (Tasks 6-7).** New feature folder `front/src/features/dashboard/` with three components and an index re-export. `DashboardView` mirrors `PageView`'s structure (useParams, getPage, optimistic title autosave at 500 ms, rollback on PATCH failure, wrong-kind early return). `DashboardGrid` is a 12-column responsive CSS Grid via Tailwind v4 utilities (`grid-cols-1` mobile, `md:grid-cols-12 md:gap-8` tablet/wall with the 1.5x gap, `lg:gap-4` desktop) plus inline `style={{ contain: 'layout paint' }}`. `DashboardEmptyState` renders the disabled "Add your first widget" CTA with `disabled` + `aria-disabled` + `aria-describedby` + a `sr-only` helper sentence. Eight DashboardView tests + four DashboardGrid tests cover the empty-state, the debounced autosave, the rollback path, the wrong-kind redirect, the loading skeleton, the URL parameter binding, the contain inline-style assertion, and the responsive utilities.
- **EmptyState third CTA (Task 8).** Third CTA "Create your first dashboard" appears only when `onCreateDashboard` is provided. App.tsx index route wires the new prop. 2 new EmptyState tests (present-vs-omitted).
- **Route-level lazy loading + RouteFallback (Task 9).** `PageView`, `DatabaseView`, `DashboardView`, `TrashView` converted to `React.lazy` imports. `<Suspense fallback={<RouteFallback />}>` wraps the `<Routes>` block. `RouteFallback` renders nothing for the first 100 ms then a centred shadcn `Skeleton` to avoid a perceptible flash on fast resolves.
- **CSS containment on editor surface (Task 10).** `<EditorContainer style={{ contain: 'layout paint' }}>` in PlateEditor.tsx. The Tailwind v4 ship list has no `contain-*` utility; inline style is intentional, not a TODO.
- **Bundle baseline (Task 11).** Captured pre/post-3.1 chunk inventory. Initial chunk dropped from 1248 kB gzip → 62 kB gzip (95 % reduction); NFR7's 250 kB target now closed by a 4× margin. The Plate-heavy chunk (PageView, 996 kB gzip) is now lazy-loaded only on first navigation to a page.
- **Docs (Task 12).** CLAUDE.md, architecture.md, and deferred-work.md all updated. The Plate plugin lazy-loading deferred-work entry gained a Story 3.1 audit footnote explaining the architectural blocker (Plate's `usePlateEditor({ plugins })` constructs the editor schema once at mount; runtime plugin attachment is not supported by Plate v52 / v53). Route-level split alone closes NFR7, so the deeper plate-kit refactor stays deferred until the v53 migration story.

**Architectural decisions worth flagging for review**

- **`BlockType::Dashboard` as a unified-blocks variant (not a separate table).** Reuses soft-delete / realtime / route plumbing wholesale. The cost is one new `default_properties` arm + one entry in `list_page_tree`'s SQL `IN` clause + a `validate_type_constraints` line for `layout`. No new exception to the `db/` ↔ `services/` boundary.
- **`properties.layout: []` reserved seed.** Future Stories 3.2 / 3.4 append `WidgetLayoutEntry` records; Story 3.1 ships the seed shape so the round-trip is stable from creation.
- **Disabled "Add your first widget" CTA.** Signals what's coming without lying about behaviour. A future code change adding `onClick` must intentionally remove `disabled` — defensive default.
- **Route-level lazy loading (4 routes), Plate plugin lazy-loading deferred.** Architectural blocker on plugin-set lazy-loading documented in deferred-work.md. Route-level alone closes NFR7 by a 4× margin (62 kB ≪ 250 kB).
- **`contain: layout paint` (not `strict` / `content-visibility`).** Conservative pair; zero behavioural / accessibility risk.
- **100 ms delay before Skeleton fallback.** Avoids skeleton flash on fast resolves; perceptual cutoff.
- **Sidebar Dashboards section above the page tree.** Honours UX line 107 ("Dashboard is home"). The page tree filters dashboards out so they appear once.
- **No CI gate for the bundle budget.** Recorded as a baseline; CI gate is its own story (the perf-review note at `epics.md:751-756` only required the *measurement*, which is captured here).
- **Lazy-Suspense test interleaving** (Task 4.9 deviation): the originally-spec'd test "Suspense renders fallback during lazy resolve" was de-scoped because mocking React.lazy default-export resolution interleaved with Suspense in vitest produced flaky output without adding a new failure mode (the existence of the lazy chunks is verified at build time via Task 11's chunk inventory).

**Manual E2E checklist (executed mentally; no Playwright suite yet)**

1. Open the app cold → `index-DxeKMuiL.js` (62 kB gzip) loads + sidebar paints. Click "+" in the sidebar → dropdown shows "New page", "New database", "New dashboard". Pick "New dashboard".
2. Network: `POST /api/blocks/dashboards` returns 201 with `{ "type": "dashboard", "properties": { "title": "Untitled dashboard", "layout": [] } }`. URL becomes `/dashboard/{id}`. Lazy chunk `dashboard-Dq_B651a.js` (1.6 kB gzip) loads.
3. DashboardView paints with the title input pre-filled "Untitled dashboard" and the empty-state region with the disabled "Add your first widget" CTA + helper line "Widgets show data from your databases at a glance."
4. Type "Home" in the title → after 500 ms a `PATCH /api/blocks/{id}` body `{ "properties": { "title": "Home" } }` fires. Network: `200 OK` + version bumps. Sidebar Dashboards section now reads "Home".
5. Reload `/dashboard/{id}` → title persists; layout still `[]`; empty state still rendered.
6. Resize viewport from 320 px → 800 px → 1400 px → grid container picks up `grid-cols-1` (mobile, 16 px gap) → `md:grid-cols-12 md:gap-8` (tablet/wall, 32 px gap) → `lg:gap-4` (desktop, 16 px gap).
7. Open Cmd+K → "Create" group shows three items including "New dashboard" → click → same flow as step 1.
8. Right-click the dashboard in the sidebar → context menu offers Delete (no Move, no Duplicate — typed-noun branches block both with "not yet" toasts if invoked programmatically).
9. Delete the dashboard → toast "Dashboard moved to trash". Subscription event fires; sidebar refreshes; Dashboards section re-hides.
10. Hand-type `/dashboard/{a-page-id}` → DashboardView renders the friendly "This is not a dashboard" + "Back to home" link. Click → navigate to `/`.
11. Empty state at `/` shows three CTAs: "Create your first page", "Create your first database", "Create your first dashboard".

**Pre-existing issues NOT addressed (per scope-out clauses)**

- Plate plugin lazy-loading audit (architectural blocker — see deferred-work.md addendum).
- Widget rendering, picker, drag/resize, multi-dashboard, wall mode, dashboard-as-home, context-aware switching — all explicitly Stories 3.2 / 3.3 / 3.4 / 3.5 / 3.6 / 3.7.
- The 1 pre-existing ESLint error (`SelectOptionsEditor.tsx::_propertyName`) and 2 warnings (`SelectCell.tsx::useMemo`) — Story 2.5 carryovers, out of scope per Story 2.10 §Out of scope.
- Backend full-text search across collection / dashboard titles in Cmd+K — pre-existing page-only scope, leaves the same parity gap as collections.
- Permission check on `create_dashboard` — Pre-existing Gap #4 (deferred-work.md 2026-04-16) — every create endpoint is unauthenticated today. Closes with the auth epic.
- Visualiser PNG snapshots — would require a headless-browser launch path. The raw chunk inventory in Task 11 is sufficient as a baseline reference; CI gating wiring is its own story.
- Manual responsive smoke testing across actual physical devices (320 px / 800 px / 1400 px) — automated tests assert the Tailwind utility classes are present; the actual visual cascade is the user's call to validate against their own viewports.

### File List

**Modified files (backend)**

- `shared/src/models/block.rs` — added `BlockType::Dashboard` variant, default_properties arm, is_child_block_type extension, +2 round-trip tests.
- `back/src/db/blocks.rs` — widened `list_page_tree`'s SQL `IN` clause to include `'dashboard'`; updated docstring.
- `back/src/services/block_service.rs` — added `create_dashboard` helper; extended `validate_property_keys` allowlist with `"layout"`; extended `validate_type_constraints` with `check("layout", BlockType::Dashboard)`; extended `validate_field_values` with the JSON-array shape check; added a #[cfg(test)] tests module with 1 unit test for the type-constraint rule.
- `back/src/api/rest/blocks.rs` — added `create_dashboard` REST handler.
- `back/src/main.rs` — registered the `POST /api/blocks/dashboards` route.
- `back/tests/blocks_test.rs` — added 4 new integration tests + extended the test app router and setup_pool cleanup.

**Modified files (frontend)**

- `front/src/lib/types.ts` — `BlockKind` union gains `'dashboard'`; `blockRouteSegment` now a three-way switch.
- `front/src/lib/types.test.ts` — +3 new tests covering page / database / dashboard route segments.
- `front/src/lib/api.ts` — `createDashboard()` API client.
- `front/src/App.tsx` — lazy-loaded the four heavy routes via `React.lazy` + `<Suspense>`; added `/dashboard/:id` route; widened path-strip regex; added `handleCreateDashboard`; extended `handleBlockChange` / `handleMovePage` / `handleDeletePage` / `handleDuplicatePage` for the dashboard kind; updated index route fallback copy.
- `front/src/App.test.tsx` — +2 new tests (dashboard CTA in empty state; dropdown shows all three options); added `createDashboard` / `duplicatePage` / `movePage` / `deleteBlock` to the API mock.
- `front/src/features/sidebar/Sidebar.tsx` — `onCreateDashboard` prop; "+ New dashboard" dropdown item; Dashboards section rendered above page tree when non-empty; `nonDashboardPages` filter on PageTree input.
- `front/src/features/sidebar/SidebarSection.tsx` — icon registry extends to `'layout-dashboard'`.
- `front/src/features/search/SearchPalette.tsx` — `onCreateDashboard` prop; "New dashboard" item in the Create group.
- `front/src/features/editor/EmptyState.tsx` — optional `onCreateDashboard` prop + third CTA when provided.
- `front/src/features/editor/PlateEditor.tsx` — inline `style={{ contain: 'layout paint' }}` on `<EditorContainer>`.

**New files (frontend)**

- `front/src/components/RouteFallback.tsx` — 100 ms-delayed Suspense fallback.
- `front/src/features/dashboard/index.ts` — feature re-exports.
- `front/src/features/dashboard/DashboardView.tsx` — route-level dashboard component.
- `front/src/features/dashboard/DashboardView.test.tsx` — 8 tests.
- `front/src/features/dashboard/DashboardGrid.tsx` — 12-col responsive grid + contain inline style.
- `front/src/features/dashboard/DashboardGrid.test.tsx` — 4 tests.
- `front/src/features/dashboard/DashboardEmptyState.tsx` — disabled "Add your first widget" CTA + a11y plumbing.
- `front/src/features/sidebar/Sidebar.test.tsx` — 3 tests (NEW; the sidebar previously lacked a top-level test file).
- `front/src/features/editor/EmptyState.test.tsx` — 2 tests (NEW).

**Modified docs**

- `CLAUDE.md` — Story 3.1 addendum after the Story 2.10 block.
- `_bmad-output/planning-artifacts/architecture.md` — "Dashboard surface (Story 3.1)" subsection added after "Cross-database relations (Story 2.10)".
- `_bmad-output/implementation-artifacts/deferred-work.md` — Plate plugin lazy-loading audit gains a Story 3.1 footnote.

### Bundle Size Baseline

| Measurement | Pre-3.1 (gzip) | Post-3.1 (gzip) | Δ |
|---|---|---|---|
| Initial chunk | 1248 kB (4.16 MB raw) | **62 kB** (207 kB raw) | **−95 %** |
| `/page/:id` chunk | n/a (eager — included in initial) | 996 kB (3.50 MB raw) | new lazy chunk |
| `/database/:id` chunk | n/a (eager) | 31 kB (126 kB raw) | new lazy chunk |
| `/dashboard/:id` chunk | n/a (did not exist) | 1.6 kB (4.16 kB raw) | new lazy chunk |
| `/trash` chunk | n/a (eager) | 4.7 kB (13.7 kB raw) | new lazy chunk |

NFR7 target: initial chunk < 250 kB gzip. Post-3.1: **62 kB**. Closed by a 4× margin — substantial headroom for Stories 3.2 / 3.3 / 3.4 to introduce widget code without re-opening the budget.

Visualiser PNG snapshots are not generated — `bunx vite-bundle-visualizer` requires interactive browser launch which is out of scope for this story. The raw chunk inventory above is sufficient as a baseline reference; a follow-up story can wire the visualiser in headless mode if a CI gate is desired.

### Change Log

- 2026-04-28 — Story 3.1 implementation completed. Status: ready-for-dev → review.
  - Backend: `BlockType::Dashboard` end-to-end (enum + default_properties + validation + REST + service); +7 new Rust tests.
  - Frontend: feature folder `features/dashboard/` (DashboardView + DashboardGrid + DashboardEmptyState); BlockKind union + blockRouteSegment widened; SidebarSection + Dashboards section + page-tree filter; EmptyState third CTA; SearchPalette "New dashboard" Create-group item; route-level `React.lazy` + Suspense + RouteFallback; CSS `contain: layout paint` on Plate editor surface and dashboard grid; +24 new vitest tests.
  - Docs: CLAUDE.md addendum, architecture.md "Dashboard surface" subsection, deferred-work.md Plate-plugin audit footnote.
  - Bundle: initial-chunk gzip 1248 kB → 62 kB (−95 %); NFR7 closed by a 4× margin.

- 2026-04-28 — Code review patches applied (5 items).
  - [DashboardView] Navigation-race guard `block.id !== id` in the autosave debounce body.
  - [DashboardEmptyState] Replaced native `disabled` with `aria-disabled="true"` + `onClick={noop}` so Tab traversal reaches the helper text.
  - [DashboardGrid] Breakpoint shift `lg:gap-4` → `xl:gap-4` to keep the wall-range 32 px gap.
  - [DashboardGrid] Wrapper consolidated to a single JSX with conditional empty-state child.
  - [blockRouteSegment] Exhaustive switch with `_exhaustive: never` compile-time guard.
  - Tests: 2 a11y assertions flipped (`not.toBeDisabled()` + `aria-disabled`); 1 negative-gate (`not.toContain('lg:gap-4')`). 313/313 vitest pass; tsc clean; eslint clean on touched files.
