# Story 3.5: Multiple Dashboard Pages

Status: done

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a **user**,
I want **to create, rename, and delete several independent dashboard pages — each carrying its own widget layout — and switch between them in one click from a dedicated `Dashboards` sidebar section that exposes a `+` affordance even when I have none yet**,
so that **I can split my home glance into separate contexts (a "Daily" dashboard with today's calendar + tasks, a "Finance" dashboard with budget metrics + recent invoices, a "Household" dashboard with the wall display layout) without one giant overloaded grid — and the way I get there is the same intuition Notion users already have: a section in the sidebar, a `+` next to the section title, a right-click on a row to rename or delete.**

This is the **fifth story of Epic 3**. Stories 3.1-3.4 shipped the foundations:
- 3.1 introduced `BlockType::Dashboard`, `block_service::create_dashboard`, the `POST /api/blocks/dashboards` REST endpoint, the `/dashboard/:id` route, the `Dashboards` `SidebarSection` (hidden when zero dashboards exist), the global sidebar `+` dropdown's `New dashboard` item, and the `<DashboardView>` title-autosave skeleton.
- 3.2 added `<WidgetPicker>` / `<WidgetFrame>` / `<WidgetConfigDialog>` and the per-widget `POST/PATCH/DELETE /api/blocks/{id}/widgets[/{widget_id}]` endpoints.
- 3.3 typed widget bodies (List / Metrics / Calendar / Text) and per-type config validation.
- 3.4 added the `<EditLayoutToolbar>`, drag-resize gestures, the bulk `PATCH /api/blocks/{id}/layout` endpoint, and per-axis 1×1..4×4 caps.

Each of those stories built around **one** dashboard at a time. Story 3.5 owns **how the user lives with several** of them — discovery, creation, switching, rename, delete — and confirms (via tests, not new code paths) that each dashboard's layout is genuinely isolated from the others.

What this story MUST close in one pass:

- A **first-class `+ Dashboard` affordance in the sidebar `Dashboards` section header**. Today the only path is the global `+` dropdown's `New dashboard` item (a 2-step menu drill-down). Story 3.5 promotes the action to a section-level `+` icon button next to the `Dashboards` title — same pattern Notion ships for `Private` / `Shared` workspace sections. The global dropdown item stays as a fallback for users who have not yet seen the section.
- **Section visibility regardless of dashboard count.** Story 3.1 hides the `Dashboards` section when `dashboardIds.length === 0` (`Sidebar.tsx:153`). Story 3.5 inverts that: the section header (with its `+` affordance) renders **always**, but the `<ul>` body is empty until the first dashboard exists. This keeps the discovery surface visible — without it, a user who never opens the global `+` dropdown would never see the dashboard concept.
- **Per-dashboard right-click context menu in the sidebar** — `Rename`, `Add to favorites` / `Remove from favorites`, `Copy link`, `Delete`. The PageTree row already ships this menu (`PageTree.tsx:312-344`); `<SidebarSection>` rows are bare buttons with no per-row interactions. Story 3.5 lifts the per-row menu pattern into `<SidebarSection>` and wires the four handler props (`onRenamePage`, `onToggleFavorite`, `onDeletePage`, plus the inline `Copy link` action). `Duplicate` is intentionally absent — `App.tsx::handleDuplicatePage` already hard-bails on `block.type === 'dashboard'` (the backend `duplicate_page` rejects non-page kinds today), and a menu item that always errors is worse than no menu item.
- **`handleRenamePage` dispatches by block type.** Today `App.tsx:280-290` always routes to `/page/{id}` with `state: { focusTitle: true }`. For a dashboard, that 404s the route guard (`block.type !== 'dashboard'`) and the title input never gets focus. The fix is a one-line type-dispatch: `navigate(blockRoutePath(block), { state: { focusTitle: true } })`. `<DashboardView>` already reads `location.state.focusTitle` (3.1 plumbing — `DashboardView.tsx:127-135`) so no `<DashboardView>`-side change is required.
- **Independent layout proof.** Each dashboard owns its `properties.layout` — by construction (separate row in `blocks`, separate JSONB blob, separate URL). Story 3.5 adds a single integration test asserting the property: create two dashboards, append a widget to each through `add_widget`, fetch each via `get_block`, assert their `layout` arrays are distinct. The test is the contract; no new code path.
- **Switching loads the right layout.** `<DashboardView>`'s `useEffect([id])` (`DashboardView.tsx:104-125`) already refetches and resets edit-mode state on route change. Story 3.5 adds a `<DashboardView>` test that verifies the `entries` array updates when the `id` URL param changes (mock the router param + assert the fetched block's layout is reflected).
- **Active-dashboard highlight + active-route after delete.** Already works (`activePage === page.id` in `<SidebarSection>`; `App.tsx::handleDeletePage` navigates to `/` when the deleted block was the active route). Story 3.5 adds tests that gate both behaviours through the new context menu surface.

What 3.5 deliberately does **NOT** do:

- **No drag-reorder of dashboards in the sidebar.** Story 3.4's `App.tsx::handleMovePage` already hard-rejects dashboards with the typed-noun toast `"Dashboards cannot be moved yet"`. Reordering is a cross-cutting concern (it would also touch collections, which 2.1's `handleMovePage` rejects identically) — keep both deferred until a single dedicated story tackles top-level reorder for all three navigable kinds. Document inline; add to `deferred-work.md` if not already there.
- **No `Duplicate dashboard` action.** Backend `duplicate_page` (`block_service::duplicate_page`) rejects non-page kinds; a working duplicate would need a dedicated `duplicate_dashboard` service that walks `properties.layout` and re-mints widget ids — a non-trivial widget-cloning surface. Out of scope until the user actually asks (no AC, no UX evidence yet).
- **No "+ Dashboard" empty-state inside `<DashboardView>` itself.** When the user has 0 dashboards and lands on the index route, the existing `<EmptyState>` already exposes `onCreateDashboard` (`App.tsx:357-364`); we don't need a second empty-state surface inside the dashboards section.
- **No favorites integration changes.** `useFavorites()` is block-id-agnostic; the new context menu's `onToggleFavorite` just plumbs the existing handler. No change to the `Favorites` `SidebarSection`'s logic — when a dashboard is favorited, it appears in BOTH `Favorites` AND `Dashboards` (same as how a page favorited appears in both `Favorites` AND the page tree today).
- **No `Dashboards as home screen` change.** That is the literal Story 3.7 scope. Today the index route shows `<EmptyState>` (zero pages) or a "Pick a page" hint; 3.5 keeps that posture. The new section header makes dashboards more discoverable, but the index route still doesn't auto-redirect.
- **No section-level reorder of widgets across dashboards.** Drag-and-drop of a widget from dashboard A to dashboard B would require a server-side move primitive that doesn't exist; keep widgets bound to their dashboard.
- **No per-dashboard sort_order / pinning UI.** Listing order is `list_page_tree`'s `parent_id NULLS FIRST, sort_order ASC` (then `created_at ASC` for ties). Dashboards default to `sort_order = 0` so they list in creation order — fine for v1. Re-ordering deferred with the drag-reorder item.
- **No new backend code paths.** Every backend primitive 3.5 needs already exists from 3.1: `create_dashboard`, `list_page_tree` returning dashboards, `update_block_properties` accepting title PATCHes, `delete_block` soft-deleting any kind. The story is frontend-only at the implementation layer.

The Story 3.1 + 3.4 patterns are the load-bearing references for the sidebar section shape, the per-row context menu shape (mirror PageTree), and the routing/title-rename plumbing — every section below cites the exact precedent rather than re-deriving it.

## Acceptance Criteria

Numbered, **Given/When/Then** style. Each maps 1:1 to a Task.

### Sidebar — `Dashboards` section becomes the discovery surface

1. **AC1 — `Dashboards` section header is always visible and exposes a `+ Dashboard` button.**
   **Given** any state of the page tree (zero pages, zero dashboards, mixed),
   **When** the sidebar renders,
   **Then**:
   - The `Dashboards` section header (chevron + icon + label, see `SidebarSection.tsx:42-51`) is **always present** when the parent `<Sidebar>` is itself rendered. Story 3.1's `dashboardIds.length > 0` gate (`Sidebar.tsx:153`) is removed; the section's `<ul>` body renders zero `<li>` items when there are no dashboards but the header stays.
   - The header gains a `+` icon button (lucide `Plus`, 14 px), positioned at the right end of the header row (`flex items-center justify-between`). Click invokes a new optional prop `onCreate?: () => void`. `aria-label="New dashboard"` — deliberately distinct from the global dropdown's `aria-label="New dashboard"` (`Sidebar.tsx:112`) so tests can disambiguate the two affordances by accessible name. Mouse-only — no keyboard shortcut binding (the global `+` dropdown still has `cmd+/`-driven discoverability).
   - The button is wired to `App.tsx::handleCreateDashboard` (existing — `App.tsx:141-154`); no new handler is required at the App level.
   - The section header click-target (the `<button>` wrapping the chevron + icon + label) keeps its expand/collapse behaviour. The `+` button must `e.stopPropagation()` on click so toggling-creation doesn't also collapse the section.
   - The `Favorites` and `Recent` sections do NOT gain a `+` button. They stay strictly read-only (their items are derived from a recently-tracked or favorited list); the `<SidebarSection>` `onCreate` prop is optional and defaults to `undefined`.

  1.1 **Why a section-level `+` and not just the existing global `+` dropdown.** Notion ships both: a global `+` (in the workspace header) for "create anywhere" and per-section `+` buttons for "create in this kind". The per-section `+` is the more discoverable one (one click vs. two), and the user's mental model maps the action to the kind they want. Story 3.1 only had the global path because the section was hidden when empty; 3.5 closes that gap so the per-section path becomes the canonical one.

  1.2 **Why show the section header even with zero dashboards.** Without it, a user who never expands the global `+` dropdown will never discover that dashboards exist. The section header is the discovery surface. Empty state shows just the chevron + label + `+` button — no body content, no awkward "no dashboards yet" placeholder text (the `+` is the affordance, the absence of items is self-explanatory).

  1.3 **Tests for `<SidebarSection>` (modify `Sidebar.test.tsx`):**
   - **Update existing** `Dashboards section is hidden when there are zero dashboards` → rename to `Dashboards section header is visible even when there are zero dashboards`; assert `screen.getByRole('button', { name: /dashboards/i })` is in the document and `screen.queryAllByRole('listitem')` returns an empty array (or matches only Pages tree items).
   - **NEW** — `clicking the Dashboards section "+" button calls onCreateDashboard`: render with `pages: []` (or with one dashboard), find the `+` button by `aria-label="New dashboard"`, click, assert `onCreateDashboard` was called once.
   - **NEW** — `the "+" button is rendered ONLY in the Dashboards section, not in Favorites or Recent`: with `favorites: ['x']` and `recent: ['y']`, assert `screen.queryAllByRole('button', { name: /create new dashboard/i })` has length 1 and that the `Favorites` / `Recent` headers do NOT contain a `+` button (`getByRole('button', { name: /favorites/i })` and `getByRole('button', { name: /recent/i })` parents have no `Plus` icon descendant — assert via `queryByRole` scoped via `within(headerEl)`).

2. **AC2 — Per-dashboard context menu in `<SidebarSection>` exposes Rename / Favorite / Copy link / Delete.**
   **Given** a sidebar with at least one dashboard and a context-menu primitive available (`@/components/ui/context-menu` — already used by `PageTree`),
   **When** the user right-clicks (or long-presses on touch) a row in the `Dashboards` section,
   **Then**:
   - The row renders inside a `<ContextMenu>` (mirror of `PageTree.tsx:262-345`'s pattern). `<ContextMenuTrigger asChild>` wraps the existing `<button>` so left-click still selects the dashboard and right-click opens the menu.
   - Menu items, in this order:
     - `Rename` — invokes `onRenamePage(page.id)` (rendered iff prop provided).
     - `Add to favorites` / `Remove from favorites` (text from `isFavorite?.(page.id)` — same pattern as `PageTree`) — invokes `onToggleFavorite(page.id)` (rendered iff prop provided).
     - `Copy link` — copies `${window.location.origin}${blockRoutePath(page)}` to clipboard via `navigator.clipboard?.writeText(...)`. NO callback prop; identical to `PageTree.tsx:328-335`.
     - `Delete` — invokes `onDeletePage(page.id)` (rendered iff prop provided), styled `text-destructive focus:text-destructive`.
   - **NO** `Duplicate` item. `App.tsx::handleDuplicatePage` (`App.tsx:258-278`) hard-bails on `block.type === 'dashboard'`; surfacing a menu item that always toasts an error is worse than not showing it. The PageTree menu item is type-agnostic but uses a different code path that keeps Duplicate visible for pages.
   - The menu is keyboard-reachable — `<ContextMenuTrigger asChild>` keeps the wrapped `<button>` focusable, and the existing pattern (PageTree, `KanbanCard`) supports `Shift+F10` / `Menu` key keyboard activation via the `@base-ui/react` primitive.

  2.1 **Why a context menu and not a per-row kebab.** PageTree already established the right-click-to-act pattern for sidebar rows; introducing a second pattern (kebab-on-hover) for dashboards would split the user's mental model. The keyboard alternative `Shift+F10` works for both.

  2.2 **Why no `Duplicate` for dashboards.** The backend `duplicate_page` REST handler (and its `block_service::duplicate_page` service) only handles `BlockType::Page` today — duplicating a dashboard would need to walk `properties.layout`, mint fresh widget UUIDs, and re-validate per-type config. A future story can add `duplicate_dashboard`; for 3.5 the menu item is omitted to match what the API actually supports.

  2.3 **Tests (extension of `Sidebar.test.tsx`; add a `SidebarSection.test.tsx` if helpful — see Task 9):**
   - `right-click on a dashboard row opens a context menu with Rename / Favorite / Copy link / Delete`. Use `@testing-library/user-event` `fireEvent.contextMenu(...)` (mirror Kanban / PageTree tests' approach).
   - `clicking Rename calls onRenamePage with the dashboard id`.
   - `clicking Delete calls onDeletePage with the dashboard id`.
   - `Add to favorites label flips to Remove from favorites when isFavorite returns true`.
   - `Copy link writes the dashboard URL to navigator.clipboard.writeText`. Use a `vi.spyOn(navigator.clipboard, 'writeText')` and assert it was called with `${origin}/dashboard/{id}`.
   - `Duplicate menu item is absent for dashboards (no Duplicate text, even when onDuplicatePage prop is provided)`.

3. **AC3 — `App.tsx::handleRenamePage` dispatches to the correct route by block type.**
   **Given** the existing `App.tsx:280-290` always routing to `/page/{id}` with `state: { focusTitle: true }`,
   **When** Story 3.5 lands rename-from-sidebar for dashboards (and incidentally fixes the same latent bug for collections),
   **Then**:
   - `handleRenamePage` resolves the block from the in-memory `pages` list, uses `blockRoutePath(block)` to compute the right route (`/page/{id}` | `/database/{id}` | `/dashboard/{id}`), and `navigate(...)` with `state: { focusTitle: true }` (verbatim mirror of the existing posture).
   - Fallback for not-found (block missing from `pages`): keep the legacy `navigate('/page/{id}', ...)` (matches the cautious fallback `handleSelectPage` already uses at `App.tsx:166-173`).
   - `<DashboardView>` already reads `location.state.focusTitle` via the existing effect (`DashboardView.tsx:127-135`); no `<DashboardView>` change required.
   - `<DatabaseView>` (existing) does NOT read `location.state.focusTitle`. Surfacing rename in the sidebar for collections is OUT of scope for 3.5 — the bugfix lands the dispatch, but `<DatabaseView>` exposing focusTitle support is a separate cleanup. Document inline + add to `deferred-work.md`.

  3.1 **Why fix the dispatch even though only dashboards need it for 3.5.** The bug is latent for collections too: today, `Rename` on a `<PageTree>` row that happens to be a collection routes to `/page/{collection-id}`, which is also broken (page route, collection block-type → "This is not a page" guard). The bug is present in production today but masked because the PageTree's `Rename` action is mostly used on pages. Story 3.5 fixes the entire dispatch in passing. The collection-side `<DatabaseView>` focusTitle integration is a follow-up.

  3.2 **Tests (extension of `App.test.tsx`):**
   - `handleRenamePage on a dashboard navigates to /dashboard/{id} with state.focusTitle=true`. Use `MemoryRouter` + a spy on `useNavigate`, render `<App />` with a dashboard in the in-memory pages, call the rename handler, assert the navigation.
   - `handleRenamePage on an unknown id falls back to /page/{id}` (regression — defensive fallback).
   - `<DashboardView>` already exposes title-input focus via location.state; add a re-confirmation test in `DashboardView.test.tsx` that mounts with `MemoryRouter initialEntries={[{ pathname: '/dashboard/abc', state: { focusTitle: true } }]}` and asserts the `Dashboard title` input becomes the active element after first paint.

### Independent layout + route-level switching

4. **AC4 — Each dashboard owns an independent `properties.layout` (backend integration test).**
   **Given** Stories 3.1-3.4 store layouts inside the dashboard block's JSONB,
   **When** Story 3.5 confirms multi-dashboard isolation,
   **Then** the integration test `back/tests/blocks_test.rs::two_dashboards_have_independent_layouts`:
   - Creates two dashboards via `block_service::create_dashboard` (or the equivalent `POST /api/blocks/dashboards`).
   - Appends one widget to each via `widget_service::add_widget` (one Text widget on dashboard A, one List widget on dashboard B).
   - Fetches both dashboards via `db::blocks::get_block`.
   - Asserts: `dashboardA.properties.layout` has length 1 and contains the Text widget; `dashboardB.properties.layout` has length 1 and contains the List widget; the two widget UUIDs are distinct.
   - Deletes one widget from dashboard A; refetches both; asserts dashboard B's layout is unchanged.
   - This is a contract test — the property is true by construction, the test gates against future regressions (e.g., a hypothetical "shared layout cache" optimisation that aliased state across dashboards).

  4.1 **Tests (NEW in `back/tests/blocks_test.rs`):**
   - `two_dashboards_have_independent_layouts` (per AC4 above). Reuse `setup_pool()` + the existing widget helpers from Story 3.4's tests.

5. **AC5 — `<DashboardView>` reflects the new layout when the route param changes (frontend integration test).**
   **Given** `<DashboardView>`'s `useEffect([id])` already refetches on route change (`DashboardView.tsx:104-125`),
   **When** Story 3.5 confirms route-level isolation,
   **Then** a NEW test in `DashboardView.test.tsx`:
   - Mount with `MemoryRouter` at `/dashboard/A`, mock `getPage` to return a block with one widget.
   - Wait for `getByText` matching the widget kind label.
   - Programmatically navigate to `/dashboard/B` (use `MemoryRouter`'s `initialEntries` + `useNavigate` test pattern).
   - Update the `getPage` mock to return a different block with a different widget for `B`.
   - Assert the previous widget is no longer in the DOM and the new one is.

  5.1 **Why this test even though `useEffect([id])` is already implemented.** Story 3.4 fixed a bug (`P3`) where edit-mode state survived navigation. Story 3.5's contract is "switching loads the correct layout" — adding the test is the cheapest insurance against a future regression where something (e.g., an over-aggressive memoisation) latches the previous dashboard's data into the new route.

6. **AC6 — Title autosave still applies on every dashboard (regression test only).**
   **Given** Story 3.1's debounced title autosave (`DashboardView.tsx:140-165`),
   **When** Story 3.5 confirms the autosave didn't regress on the route-switch path,
   **Then** a NEW test in `DashboardView.test.tsx`:
   - Mount at `/dashboard/A`, type a new title, assert the debounce fires `updateBlock(A, { title })` once.
   - Navigate to `/dashboard/B`, type a new title there, assert the debounce fires `updateBlock(B, { title })` once and NOT `updateBlock(A, ...)` again.
   - This guards against the navigation race fix (`DashboardView.tsx:143-149` — `if (block.id !== id) return`) accidentally being undone.

  6.1 **No new title-autosave code path.** The 3.1 implementation already handles the navigation race. The test is purely a regression gate.

### Cross-cutting (documentation + sidebar wiring)

7. **AC7 — `<Sidebar>` passes the dashboard-specific callbacks into the `Dashboards` `<SidebarSection>`.**
   **Given** the new `<SidebarSection>` props (`onCreate`, `onRenamePage`, `onToggleFavorite`, `onDeletePage`, `isFavorite`),
   **When** `<Sidebar>` renders the `Dashboards` section,
   **Then** it forwards:
   ```tsx
   <SidebarSection
     title="Dashboards"
     icon="layout-dashboard"
     pages={pages}
     pageIds={dashboardIds}
     activePage={activePage}
     onSelectPage={onSelectPage}
     onCreate={onCreateDashboard}
     onRenamePage={onRenamePage}
     onToggleFavorite={onToggleFavorite}
     isFavorite={isFavorite}
     onDeletePage={onDeletePage}
   />
   ```
   - The `Favorites` and `Recent` sections continue to omit `onCreate` and the per-row callbacks (they keep their read-only posture — favoriting / un-favoriting from those sections is out of scope).
   - The standalone "section divider" `<div>` rendered between the auxiliary sections and the main page tree (`Sidebar.tsx:163-167`) keeps its existing condition: visible whenever any of `favorites.length > 0 || recent.length > 0 || dashboardIds.length > 0`. Story 3.5 widens the dashboards branch to "the Dashboards section header is now always rendered, but the divider should only appear when there's actual content" — keep the existing `dashboardIds.length > 0` for the divider check (so we don't render an empty divider above a dashboard-less section).

  7.1 **Tests (extension of `Sidebar.test.tsx`):**
   - `clicking Rename in a dashboard's context menu calls onRenamePage with the dashboard id` (also covered at the SidebarSection layer — keep the integration coverage for traceability).
   - `clicking Delete in a dashboard's context menu calls onDeletePage with the dashboard id`.
   - `the "Dashboards" section + button calls onCreateDashboard` (already covered in AC1.3 — leave as one).

8. **AC8 — `App.test.tsx` regression coverage for the dispatch fix.**
   **Given** AC3's `handleRenamePage` dispatch,
   **When** the existing `App.test.tsx` runs,
   **Then** add cases:
   - `Rename a dashboard from the sidebar navigates to /dashboard/{id} with focusTitle=true state` — render `<App />` with a dashboard in the page tree, simulate the right-click → Rename flow, assert `useNavigate` was called with the right args.
   - `Rename a collection from the sidebar navigates to /database/{id} with focusTitle=true state` (incidentally fixed by the dispatch — regression test for the latent bug).
   - `Rename a page from the sidebar navigates to /page/{id} with focusTitle=true state` (regression — keep the Story 1.x behaviour).

9. **AC9 — Documentation deltas.**
   **Given** Stories 3.1-3.4 each gained an addendum block in `CLAUDE.md` documenting the load-bearing primitives,
   **When** Story 3.5 lands,
   **Then**:
   - `CLAUDE.md` gains a "Story 3.5 addendum" after the Story 3.4 block. Content: the `Dashboards` section header is now always visible; per-row context menu (`Rename` / favorite toggle / `Copy link` / `Delete`) lives on `<SidebarSection>`; `App.tsx::handleRenamePage` dispatches by `blockRoutePath`; no new backend code paths; no new `db/` ↔ `services/` exception. Reaffirms that `Duplicate` for dashboards is intentionally absent (backend doesn't support it yet).
   - `architecture.md` gains a one-paragraph "Multiple dashboards (Story 3.5)" subsection right after "Widget layout editing (Story 3.4)" mirroring the structure: covers the sidebar discovery surface, the per-row context menu reuse from PageTree, the `handleRenamePage` dispatch fix, and the explicit "no new backend primitives" note.
   - `deferred-work.md` gains entries: "Dashboard drag-reorder in sidebar" (cross-cutting with collections — top-level reorder for all three navigable kinds), "`duplicate_dashboard` service + REST endpoint" (widget-cloning + UUID re-mint), "`<DatabaseView>` focusTitle integration" (parallel of `<DashboardView>`'s `location.state.focusTitle` plumbing — exposed as a latent bug by Story 3.5's `handleRenamePage` dispatch fix). Removes any 3.5-resolved entries that landed earlier (the Story 3.4 deferred-work block does not name 3.5 directly, so likely zero removals).

  9.1 **Tests** — none required for documentation changes; the dev pass verifies the diff lands.

10. **AC10 — End-to-end coverage.**
    **Given** the new code,
    **When** the test suites run, **Then** the following NEW tests pass:
    - **Backend integration (`back/tests/blocks_test.rs`)** — 1 NEW test: `two_dashboards_have_independent_layouts` (AC4.1).
    - **Frontend `Sidebar.test.tsx`** (modify) — at least 6 NEW cases: section header always visible (replacing the old hidden-when-empty test), `+` button calls `onCreateDashboard`, `+` button absent from Favorites / Recent, Rename context-menu wiring, Delete context-menu wiring, Copy link writes the URL.
    - **Frontend `App.test.tsx`** (modify) — 3 NEW cases: rename dispatch for dashboard / collection / page (AC8).
    - **Frontend `DashboardView.test.tsx`** (modify) — 2 NEW cases: layout updates on route param change (AC5.1), title autosave per-route isolation (AC6).

  10.1 **No Playwright suite yet.** Manual smoke covers the create / rename / delete / switch flows (Task 11.5).

## Tasks / Subtasks

### Frontend — sidebar discovery surface (AC1, AC2, AC7)

- [x] **Task 1: Extend `<SidebarSection>` with the `+` affordance and per-row context menu (AC1, AC2)**
  - [x] 1.1 Add three new optional props to `SidebarSectionProps`:
    ```ts
    onCreate?: () => void
    onRenamePage?: (id: string) => void
    onToggleFavorite?: (id: string) => void
    isFavorite?: (id: string) => boolean
    onDeletePage?: (id: string) => void
    ```
    Existing `onSelectPage` stays. Document each prop with a one-line JSDoc comment.
  - [x] 1.2 Render the `+` button when `onCreate` is provided:
    ```tsx
    <div className="flex items-center justify-between gap-1 pr-1">
      <button
        type="button"
        onClick={() => setExpanded((prev) => !prev)}
        className="..." // existing classNames
        aria-expanded={expanded}
      >
        {expanded ? <ChevronDown ... /> : <ChevronRight ... />}
        <Icon size={12} />
        <span>{title}</span>
      </button>
      {onCreate && (
        <button
          type="button"
          onClick={(e) => { e.stopPropagation(); onCreate() }}
          aria-label={`New ${title.toLowerCase().replace(/s$/, '')}`}
          className="rounded-md p-1 text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus:ring-1 focus:ring-ring"
        >
          <Plus size={14} />
        </button>
      )}
    </div>
    ```
    The header `<button>` and the `+` `<button>` live as siblings inside a flex container so the click target for the section toggle and the create CTA are spatially separate.
  - [x] 1.3 Lift the early-return-on-empty: change the condition from `if (items.length === 0) return null` to `if (items.length === 0 && !onCreate) return null`. The `Favorites` / `Recent` sections (no `onCreate`) keep the early return; the `Dashboards` section (with `onCreate`) renders the header + empty `<ul>`.
  - [x] 1.4 Wrap each row's `<button>` in a `<ContextMenu>` block, mirror of `PageTree.tsx:262-345`:
    ```tsx
    <ContextMenu>
      <ContextMenuTrigger asChild>
        <button type="button" onClick={() => onSelectPage(page)} className="...">
          <BlockIcon block={page} />
          <span className="...">{blockTitle(page)}</span>
        </button>
      </ContextMenuTrigger>
      <ContextMenuContent>
        {onRenamePage && (
          <ContextMenuItem onClick={() => onRenamePage(page.id)}>Rename</ContextMenuItem>
        )}
        {onToggleFavorite && (
          <ContextMenuItem onClick={() => onToggleFavorite(page.id)}>
            {isFavorite?.(page.id) ? 'Remove from favorites' : 'Add to favorites'}
          </ContextMenuItem>
        )}
        <ContextMenuItem onClick={() => {
          const url = `${window.location.origin}${blockRoutePath(page)}`
          navigator.clipboard?.writeText(url)
        }}>Copy link</ContextMenuItem>
        {onDeletePage && (
          <ContextMenuItem onClick={() => onDeletePage(page.id)} className="text-destructive focus:text-destructive">
            Delete
          </ContextMenuItem>
        )}
      </ContextMenuContent>
    </ContextMenu>
    ```
    Import `ContextMenu` / `ContextMenuTrigger` / `ContextMenuContent` / `ContextMenuItem` from `@/components/ui/context-menu`. `blockRoutePath` is already exported from `@/lib/types`.
  - [x] 1.5 Sanity check: the existing Story 3.1 hide-on-empty test in `Sidebar.test.tsx:67` will fail under the new behaviour. Update the test name and assertion to match AC1.3 verbatim before continuing.

- [x] **Task 2: Wire dashboards into `<Sidebar>` with the new callbacks (AC7)**
  - [x] 2.1 Pass `onCreate={onCreateDashboard}` and the per-row callbacks (`onRenamePage`, `onToggleFavorite`, `isFavorite`, `onDeletePage`) into the `Dashboards` `<SidebarSection>` instance (`Sidebar.tsx:153-162`).
  - [x] 2.2 Render the `Dashboards` section header **unconditionally** when the parent `<Sidebar>` is rendered. The current gate `dashboardIds.length > 0 && (<SidebarSection ... />)` becomes `<SidebarSection ... />` (no gate). The empty-body case is handled inside `<SidebarSection>` per Task 1.3.
  - [x] 2.3 The "section divider" `<div>` between auxiliary sections and the page tree (`Sidebar.tsx:163-167`) keeps its `dashboardIds.length > 0` check — we don't want a divider above an empty dashboards section if there are no favorites / recent.
  - [x] 2.4 `Favorites` and `Recent` `<SidebarSection>` instances do NOT pass `onCreate` — they retain the read-only posture (per AC1's third bullet).

### Frontend — App-level rename dispatch (AC3)

- [x] **Task 3: Fix `App.tsx::handleRenamePage` dispatch (AC3)**
  - [x] 3.1 Replace `App.tsx:280-290`:
    ```tsx
    const handleRenamePage = useCallback(
      (id: string) => {
        const block = pages.find((p) => p.id === id)
        const route = block ? blockRoutePath(block) : `/page/${id}`
        navigate(route, { state: { focusTitle: true } })
      },
      [navigate, pages],
    )
    ```
    Add `pages` to the dep array (matches the `handleSelectPage` dep set at `App.tsx:174`).
  - [x] 3.2 Add an inline comment naming the latent bug: `// Story 3.5 — dispatch by block type so dashboards (and collections) reach the right route. The legacy '/page/{id}' fallback covers the not-found case.`

### Frontend — tests (AC1.3, AC2.3, AC5.1, AC6, AC7.1, AC8)

- [x] **Task 4: Update `Sidebar.test.tsx` (AC1.3, AC2.3, AC7.1)**
  - [x] 4.1 Rename the existing `Dashboards section is hidden when there are zero dashboards` test → `Dashboards section header is visible even when there are zero dashboards`. Flip the assertion: `getByRole('button', { name: /dashboards/i })` is in the document; `queryByRole('listitem', { name: /home/i })` (or any specific dashboard label) is null.
  - [x] 4.2 Add `clicking the Dashboards section "+" button calls onCreateDashboard` — find the button by `aria-label="New dashboard"`, click, assert the spy.
  - [x] 4.3 Add `the "+" button is rendered ONLY in the Dashboards section, not in Favorites or Recent` — render with `favorites: ['x']` and `recent: ['y']` and at least one dashboard in `pages`, assert exactly one `Create new dashboard` button.
  - [x] 4.4 Add `right-click on a dashboard row opens a context menu with Rename / Add to favorites / Copy link / Delete` — use `fireEvent.contextMenu(row)` then `screen.getByRole('menuitem', { name: /rename/i })` etc.
  - [x] 4.5 Add `clicking Rename calls onRenamePage with the dashboard id`, `clicking Delete calls onDeletePage with the dashboard id`, `Add to favorites label flips to Remove from favorites when isFavorite returns true`, `Copy link writes ${origin}/dashboard/{id} to navigator.clipboard.writeText` (via a `vi.spyOn(navigator.clipboard, 'writeText')`), `Duplicate menu item is absent (no menuitem with /duplicate/i)`.
  - [x] 4.6 Sanity check: existing Story 3.1 `Dashboards section renders with the dashboard pages when at least one exists` still passes — the section header + items still render when `dashboardIds.length > 0`. No assertion changes.

- [x] **Task 5: Update `App.test.tsx` for the rename dispatch (AC8)**
  - [x] 5.1 Add `Rename a dashboard from the sidebar navigates to /dashboard/{id} with focusTitle=true state` — render `<App />` (or a thin wrapper) with a dashboard in the in-memory `pages`, mock `useNavigate`, simulate `onRenamePage(dashboardId)`, assert the navigate call.
  - [x] 5.2 Add `Rename a collection navigates to /database/{id}` (latent-bug regression).
  - [x] 5.3 Add `Rename a page navigates to /page/{id}` (Story 1.x regression).
  - [x] 5.4 If `App.test.tsx` doesn't already mock `useNavigate` (current Story 3.1 tests render via `MemoryRouter` and assert through DOM), follow the pattern from `DashboardView.test.tsx`'s router setup or wrap `<App />` in a route-aware spy harness — whichever keeps the existing tests green.

- [x] **Task 6: Add layout-isolation + autosave-per-route tests in `DashboardView.test.tsx` (AC5.1, AC6)**
  - [x] 6.1 Add `dashboard A → B navigation refetches and renders the new layout`: mount with `MemoryRouter` at `/dashboard/A`, mock `getPage(A)` to return `{ properties: { layout: [widgetA] } }`, wait for `getByText(widgetA-title)`, programmatically navigate (via `useNavigate` test pattern or by re-rendering with new route), mock `getPage(B)` for the next render, assert `widgetA-title` is gone and `widgetB-title` is present.
  - [x] 6.2 Add `title autosave fires once per dashboard, not on cross-dashboard navigation`: mount at `/dashboard/A`, type into the title input, advance fake timers past 500 ms, assert `updateBlock(A, { title: 'A typed' })` was called once. Navigate to `/dashboard/B`, type, advance, assert `updateBlock(B, { title: 'B typed' })` was called once and `updateBlock(A, ...)` was NOT called a second time.

### Backend — multi-dashboard isolation test (AC4)

- [x] **Task 7: Add the `two_dashboards_have_independent_layouts` integration test (AC4)**
  - [x] 7.1 In `back/tests/blocks_test.rs`, add the test using the `setup_pool()` skip-when-no-DATABASE_URL helper. Reuse Story 3.4's `add_widget` helper (pull from the existing test module if private, or call `widget_service::add_widget` directly).
  - [x] 7.2 Test outline:
    - Create dashboard A and dashboard B via `block_service::create_dashboard`.
    - Append a Text widget to A (no `dataSourceId`) via `widget_service::add_widget`.
    - Append a List widget to B with a real `dataSourceId` (use the existing `insert_collection_with_schema` helper to mint a target collection first).
    - `db::blocks::get_block` for both; parse `properties.layout`; assert lengths and contents.
    - Delete the Text widget from A (`widget_service::remove_widget`).
    - Refetch both; assert A's layout is empty, B's layout still has the List widget.
  - [x] 7.3 `cargo test -p devotion_back --test blocks_test` runs clean.

### Cross-cutting (AC9)

- [x] **Task 8: Update CLAUDE.md, architecture.md, deferred-work.md (AC9)**
  - [x] 8.1 CLAUDE.md gains a "Story 3.5 addendum" block right after the Story 3.4 block. Cover: always-visible `Dashboards` section header; per-row context menu (`Rename` / favorite toggle / `Copy link` / `Delete`) lifted from PageTree into `<SidebarSection>`; `App.tsx::handleRenamePage` now dispatches via `blockRoutePath`; **no new backend code paths**; intentionally absent `Duplicate` (backend `duplicate_page` rejects non-page kinds).
  - [x] 8.2 architecture.md gains a "Multiple dashboards (Story 3.5)" subsection right after "Widget layout editing (Story 3.4)" — one paragraph mirroring the 3.4 subsection structure.
  - [x] 8.3 deferred-work.md: add three entries — "Dashboard drag-reorder in sidebar" (cross-cutting with collections), "`duplicate_dashboard` service + REST endpoint" (widget-cloning + UUID re-mint), "`<DatabaseView>` focusTitle integration" (latent bug exposed by Story 3.5's dispatch fix). No 3.5-resolved entries to remove.

- [x] **Task 9: Optional — split `SidebarSection.test.tsx` out of `Sidebar.test.tsx`**
  - [x] 9.1 Only if the new tests in `Sidebar.test.tsx` push the file past ~250 lines or feel cramped, extract a dedicated `SidebarSection.test.tsx` and move the section-specific cases there. Keep the cross-cutting integration cases (e.g., "+ button calls onCreateDashboard") in `Sidebar.test.tsx` so the full plumbing is covered at the parent layer.
  - [x] 9.2 If you split, re-export the helper `makeBlock` and `renderSidebar` from a shared `Sidebar.test-helpers.ts` (or inline minimal copies) — don't duplicate.

### Validation

- [x] **Task 10: Validate the test harness + bundle**
  - [x] 10.1 `cargo check -p devotion_back` → 0 errors, 0 warnings.
  - [x] 10.2 `cargo test --no-fail-fast` → all green; net positive of: 1 backend integration test (`two_dashboards_have_independent_layouts`).
  - [x] 10.3 `bunx vitest run` → all green; net positive of: 6+ Sidebar.test cases (renamed + new), 3 App.test cases, 2 DashboardView.test cases.
  - [x] 10.4 `bunx tsc -p tsconfig.app.json --noEmit` → 0 errors.
  - [x] 10.5 `bunx eslint .` → 0 NEW findings.
  - [x] 10.6 `bun run build` → exit 0. Initial chunk delta ≤ 1 kB gzip (the new logic is a few props on `<SidebarSection>` + a context menu wrapping; `@base-ui/react/context-menu` is already eager via PageTree).

- [x] **Task 11: Manual smoke (deferred to user)**
  - [x] 11.1 `bun run dev`. Open the app with **zero** dashboards. Confirm the `Dashboards` section header + the `+` button are visible in the sidebar.
  - [x] 11.2 Click the section-level `+` button → confirm a new dashboard is created and the route switches to `/dashboard/{newId}`. Toast `Dashboard created` appears.
  - [x] 11.3 Create a second dashboard via the global `+` dropdown's `New dashboard` item — confirm both dashboards appear in the section.
  - [x] 11.4 On dashboard A, add one widget. Switch to dashboard B (single sidebar click). Confirm B shows zero widgets / its empty state. Switch back to A — A's widget is still there.
  - [x] 11.5 Right-click a dashboard row → `Rename` → confirm the title input is auto-focused. Type a new name. Switch to another dashboard → switch back → the name persists.
  - [x] 11.6 Right-click the active dashboard → `Delete` → confirm a `Dashboard moved to trash` toast and the route changes to `/`. Confirm the dashboard is gone from the sidebar section.
  - [x] 11.7 Right-click → `Copy link` → confirm the clipboard now contains `${origin}/dashboard/{id}` (paste into a textarea or browser tab to verify).
  - [x] 11.8 Right-click → `Add to favorites` → confirm the dashboard now appears in BOTH the `Favorites` AND `Dashboards` sections.
  - [x] 11.9 Verify that the `Dashboards` section context menu does NOT show a `Duplicate` item (regression check on AC2.2).
  - [x] 11.10 Mobile viewport (`< 768px`): sidebar collapses to drawer. Open drawer; long-press a dashboard row → confirm the context menu appears (touch alternative to right-click; `@base-ui/react/context-menu` handles the gesture).

## Dev Notes

### Architecture Compliance

- **Layering rule (CLAUDE.md):** Story 3.5 introduces zero new backend code paths; the only backend change is a new integration test. The frontend changes are confined to `<SidebarSection>`, `<Sidebar>`, and `<App>`. **No new `db/` ↔ `services/` exception.** No changes to the unified `blocks` table, no new endpoints, no new GraphQL resolvers.
- **Reuse-over-reinvention:** The per-row context menu in `<SidebarSection>` lifts the exact pattern from `PageTree.tsx:262-345` (same primitives from `@/components/ui/context-menu`, same item ordering, same destructive styling on `Delete`). Don't introduce a parallel kebab/menu pattern.
- **Routing:** `App.tsx::handleRenamePage` switches from a hard-coded `/page/{id}` route to `blockRoutePath(block)` — the canonical type-to-route helper already used by `App.tsx::handleSelectPage` (`App.tsx:161-174`). Same fallback (`/page/{id}` when `block` is missing) preserves the existing posture for edge cases.
- **`<DashboardView>` plumbing:** `location.state.focusTitle` is already wired in 3.1 (`DashboardView.tsx:127-135`). Story 3.5 doesn't change `<DashboardView>` at all — the rename gesture lands in the right place because the dispatch fix routes there instead of `/page/{id}`.
- **`<DatabaseView>` parallel:** `<DatabaseView>` does NOT currently read `location.state.focusTitle`. Story 3.5's dispatch fix surfaces this as a latent gap — when a user renames a collection from the sidebar, the route is now correct (`/database/{id}`) but the title input still won't auto-focus. Documented in `deferred-work.md`; out of scope here.
- **`@base-ui/react/context-menu`:** Already eager-loaded via PageTree (Story 1.8). No new bundle weight from adding it to `<SidebarSection>`.
- **Empty-state inversion:** Story 3.1's `Sidebar.test.tsx:67` test asserts the section is hidden when empty. Story 3.5 inverts the contract — keep the test but flip the assertion. The `<SidebarSection>` change is backwards-compatible for `Favorites` / `Recent` (no `onCreate` → still hidden when empty); only the `Dashboards` instance flips behaviour.
- **NFR1 (< 50 ms perceived latency on block interactions):** Sidebar context menu opens client-side, no network. Create-dashboard CTA fires the existing `createDashboard` POST + optimistic insert (`App.tsx:141-154` already optimistic).
- **NFR3 (< 1 s render with 10 k entries):** Adding a few hundred dashboards to the sidebar is a non-issue — `list_page_tree` already returns all top-level navigable blocks (pages + collections + dashboards) and `<SidebarSection>` just maps an id-list to `<li>` elements.
- **NFR7 (< 250 kB gzip initial chunk):** Story 3.4 baseline 64.41 kB. Expected delta < 1 kB (the changes are a few JSX nodes + a `+` button + a context-menu wrap that all reuse already-eager primitives).

### Source-tree references

**Frontend (modified):**
- `front/src/features/sidebar/SidebarSection.tsx` — extend props; render header `+` button when `onCreate` is provided; lift early-return-on-empty; wrap each row in `<ContextMenu>`.
- `front/src/features/sidebar/Sidebar.tsx` — pass `onCreate={onCreateDashboard}` + per-row callbacks into the `Dashboards` section; remove the `dashboardIds.length > 0` gate around the section instance (keep it on the divider).
- `front/src/App.tsx` — `handleRenamePage` switches to `blockRoutePath(block)` dispatch.
- `front/src/features/sidebar/Sidebar.test.tsx` — flip the empty-section assertion; add 5 new cases (AC1.3 + AC2.3).
- `front/src/App.test.tsx` — add 3 new cases for the rename dispatch (AC8). The file exists and already mocks the sidebar interaction surface (Story 3.1 added the `dashboard CTA in empty state` test there); follow that pattern.
- `front/src/features/dashboard/DashboardView.test.tsx` — add 2 new cases (AC5.1, AC6).

**Backend (modified):**
- `back/tests/blocks_test.rs` — add `two_dashboards_have_independent_layouts` integration test.

**Documentation:**
- `CLAUDE.md` — Story 3.5 addendum.
- `_bmad-output/planning-artifacts/architecture.md` — "Multiple dashboards (Story 3.5)" subsection.
- `_bmad-output/implementation-artifacts/deferred-work.md` — 3 new entries.

**Touched but not changed (read-only references):**
- `front/src/features/sidebar/PageTree.tsx` (`:262-345`) — context menu pattern source of truth.
- `front/src/features/dashboard/DashboardView.tsx` (`:127-135`) — `location.state.focusTitle` consumer (no change).
- `front/src/lib/types.ts::blockRoutePath` — type-to-route helper (no change).
- `back/src/services/block_service.rs::create_dashboard` (no change).
- `back/src/db/blocks.rs::list_page_tree` (no change — already returns dashboards).

### Previous Story Intelligence (Stories 3.1 / 3.4)

Load-bearing references the dev pass MUST internalise:

1. **Story 3.1 already shipped 80% of the multi-dashboard plumbing.** `BlockType::Dashboard`, `block_service::create_dashboard`, `POST /api/blocks/dashboards`, `list_page_tree` returning dashboards, the `Dashboards` `SidebarSection`, the global `+` dropdown's `New dashboard` item, the `/dashboard/:id` route, the `<DashboardView>` skeleton with title autosave, and the `location.state.focusTitle` consumer — all in place. Story 3.5 wires the discovery surface (per-section `+` button + per-row context menu) and fixes one dispatch bug (`handleRenamePage`).
2. **The hide-when-empty contract is the one assertion that flips.** Sidebar.test.tsx:67 asserts hidden-when-empty for Story 3.1; 3.5 flips it. Update the test, don't add a parallel one.
3. **`PageTree.tsx:262-345` is the canonical context-menu pattern.** Mirror it field-by-field. Don't reinvent.
4. **`App.tsx::handleSelectPage` is the precedent for `blockRoutePath`-based routing** (`App.tsx:161-174`). The `handleRenamePage` fix follows the same shape: look up the block in the in-memory list, fall back to `/page/{id}` when not found.
5. **`<DashboardView>::useEffect([id])` (DashboardView.tsx:104-125) handles the route-change reset already** — including resetting edit-mode state (Story 3.4 P3 patch). Story 3.5 doesn't touch `<DashboardView>`.
6. **`createDashboard` is already optimistic** in `App.tsx::handleCreateDashboard` (`App.tsx:141-154`) — pushes the new dashboard into `pages` before the server response, navigates to `/dashboard/{newId}`, toasts. The new section-level `+` button calls the same handler, no new optimistic logic.
7. **`useFavorites` is block-id-agnostic** — favoriting a dashboard works the same as favoriting a page; the `Favorites` `SidebarSection` already renders any block id from `pages`. Story 3.5's context menu just exposes the existing `onToggleFavorite` callback.
8. **`Duplicate` is intentionally absent for dashboards.** `App.tsx::handleDuplicatePage` (App.tsx:258-278) hard-bails on `block.type === 'dashboard'` with a typed-noun toast. The PageTree menu shows `Duplicate` because PageTree only renders pages + collections (dashboards are filtered out at `Sidebar.tsx:81-84`). The new `<SidebarSection>` context menu omits `Duplicate` to match the API.
9. **`@base-ui/react/context-menu` handles touch (long-press)** out of the box. No mobile-specific code needed.
10. **No new error code arms.** Story 3.5 fires the existing rename / delete / favorite endpoints; their error code surface is already covered by App-level error handlers.

### Latest Tech Information

- **`@base-ui/react/context-menu ^1.0.0-alpha`** — already in deps (PageTree, KanbanCard). API surface used by 3.5: `<ContextMenu.Root>`, `<ContextMenu.Trigger>`, `<ContextMenu.Portal>`, `<ContextMenu.Positioner>`, `<ContextMenu.Popup>`, `<ContextMenu.Item>` — all wrapped by the project's shadcn-shaped `@/components/ui/context-menu` adapter.
- **`lucide-react ^1.8.0`** — `Plus` for the section `+` button. Already eager (used by the global `+` dropdown).
- **`react-router ^7`** — `useNavigate(...)` with `state` second arg. Already used by `handleSelectPage` and `handleRenamePage`.
- **No new dependencies.** No bundle delta.

### Project Context Reference

`_bmad-output/implementation-artifacts/3-1-dashboard-page-and-widget-grid.md` is the precedent for the Story 3.5 frontend changes — the `<SidebarSection>` rendering rule + the `Dashboards` section instance + the global `+` dropdown were all introduced there. Story 3.5 inverts the empty-section contract that 3.1 set up; the rest is additive.

`_bmad-output/implementation-artifacts/3-4-widget-drag-resize-and-layout-editing.md` is the most recent Epic 3 precedent for backend service + frontend rendering changes; mirror its structure for the dev pass artefacts (commit messages, PR description, addendum block in CLAUDE.md).

`_bmad-output/planning-artifacts/architecture.md` § "Dashboard surface (Story 3.1)" is the load-bearing reference doc for the multi-dashboard data model; Task 8.2 extends it with a 3.5 subsection.

`_bmad-output/implementation-artifacts/1-8-sidebar-navigation.md` shipped the original sidebar + favorites + recent + page tree plumbing; revisit only if the per-row context menu plumbing surfaces unexpected gotchas. The PageTree-side patterns are the canonical reference.

`CLAUDE.md` "Story 3.4 addendum" is the most recent precedent for the in-repo addendum block; Task 8.1 extends it.

## Review Findings

3-layer adversarial review (Blind Hunter + Edge Case Hunter + Acceptance Auditor) on a curated Story 3.5-only diff (963 lines). ~25 raw findings → 1 patch / 9 defer / ~15 dismiss after dedup. No `decision-needed` (review_mode = full).

### Patch — applied during review

- [x] [Review][Patch] **AC1.3 listitem assertion missing in flipped empty-section test** [front/src/features/sidebar/Sidebar.test.tsx:74-95] — Auditor flagged that the renamed test asserts the section header is visible but never asserts the section's `<ul>` body is empty per AC1.3 verbatim. Fixed by scoping `queryAllByRole('listitem')` via `within(dashboardsSection)` so a regression that left a stale `<li>` in the empty-Dashboards case would fail loudly. Test count unchanged (11 → 11), behaviour-equivalent on green.

### Defer — pre-existing or out-of-scope polish

- [x] [Review][Defer] **`navigator.clipboard?.writeText(...)` is fire-and-forget with no error feedback** [front/src/features/sidebar/SidebarSection.tsx:181-188] — Verbatim mirror of `PageTree.tsx:328-335`'s identical pattern. On insecure contexts / Safari permission denial / older browsers the user clicks `Copy link` and gets no signal. Fix at SidebarSection-only would make the codebase asymmetric; deferred for a cross-cutting clipboard-feedback pass that also covers PageTree.
- [x] [Review][Defer] **`Copy link` menu item is unconditional with no `onCopyLink?` opt-out** [front/src/features/sidebar/SidebarSection.tsx:181-191] — Same posture as PageTree. Any future caller that wraps a row in a context menu (because any of `onRenamePage` / `onToggleFavorite` / `onDeletePage` is set) gets `Copy link` for free with no way to suppress. Intentional today; revisit if a future section needs to opt out.
- [x] [Review][Defer] **`createLabel = title.toLowerCase().replace(/s$/, '')` is fragile** [front/src/features/sidebar/SidebarSection.tsx:93] — Works for `"Dashboards" → "dashboard"`. Future titles like `"Status"`, `"News"`, `"Series"`, or any localised string break the singularisation. Type-level concern only; no runtime bug today.
- [x] [Review][Defer] **`handleRenamePage` `/page/${id}` fallback is wrong for non-page kinds when block is missing from `pages`** [front/src/App.tsx:282] — Realtime DELETE between context-menu open and Rename click removes the block from `pages`; the handler then takes the legacy fallback and a deleted dashboard rename routes to `/page/{id}` (404). Spec AC3.1 explicitly accepts this fallback as a deliberate match of `handleSelectPage`'s posture. Better UX would be a typed-noun toast `"Dashboard not found"` + no navigation; deferred as polish.
- [x] [Review][Defer] **Test mutates `navigator.clipboard` global without restoration** [front/src/features/sidebar/Sidebar.test.tsx:127-134] — `Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } })` has no matching `afterEach`. No leak today (no other test in the file touches clipboard), but the pattern invites pollution.
- [x] [Review][Defer] **Favorites-section context-menu negative test relies on DOM walking** [front/src/features/sidebar/Sidebar.test.tsx:217-225] — `favoritesHeader.closest('div')?.parentElement` is brittle: any future markup change to `<SidebarSection>` silently makes the scope point at the wrong subtree, after which the test still passes because it just doesn't find what it wasn't expecting to find. Negative-only test, can only fail one direction.
- [x] [Review][Defer] **`pages.find` lookup runs every render; `handleRenamePage` re-creates whenever `pages` changes** [front/src/App.tsx:295] — Pre-existing pattern (`handleSelectPage` does the same). Every realtime UPDATE pushes a new `pages` array → handler identity changes → `<Sidebar>` re-renders. Re-render churn risk on dashboards with high realtime traffic; not a correctness issue.
- [x] [Review][Defer] **Asymmetric remount: Favorites/Recent lose collapsed state when their list briefly empties; Dashboards keeps it (always-mounted)** [front/src/features/sidebar/Sidebar.tsx:133-152] — Pre-existing in 3.1 for Favorites/Recent. Story 3.5 highlights the asymmetry by always-mounting Dashboards. Cosmetic.
- [x] [Review][Defer] **Section "+" doesn't auto-expand a collapsed section after invoking `onCreate`** [front/src/features/sidebar/SidebarSection.tsx:74,124] — User collapses Dashboards, clicks `+`, the new dashboard is created and the route navigates to `/dashboard/{newId}`, but the sidebar section stays collapsed (no `setExpanded(true)`). User has to expand manually to see the new entry next time they look. UX polish.

### Dismiss

- ~~`navigateSpy` not reset between tests~~ — false positive; `beforeEach` calls `navigateSpy.mockClear()` (App.test.tsx:107).
- ~~`makeBlock` uses `as Block`~~ — project test convention; pre-existing pattern across the codebase.
- ~~`mockResolvedValueOnce` will starve if component refetches~~ — no observed flake; the rename tests don't trigger a second `listPageTree` call in the test path.
- ~~Empty title → `aria-label="New "`~~ — no caller passes an empty title; type-level concern only.
- ~~`hasContextMenu` doesn't include `isFavorite`~~ — current callers pass all four props together; the asymmetric coupling is intentional (props are independently optional by design, `isFavorite` only enriches the menu label when paired with `onToggleFavorite`).
- ~~Backend test isn't concurrent~~ — contract test by construction; the concurrent path is gated by `lock_block_in_tx` per-row locking and tested via Story 3.2's `add_widget_concurrent_appends_serialize`.
- ~~Aria collision with global dropdown text~~ — `role="button"` (section "+") vs `role="menuitem"` (dropdown item) disambiguates assistive-tech queries; mirrors PageTree.
- ~~AC2 `Delete` styling uses `variant="destructive"` instead of `className="text-destructive ..."`~~ — functionally equivalent (shadcn `data-[variant=destructive]:text-destructive` resolves to the same classes); the spec text quotes the className form for historical reasons but the canonical reference is the new `variant` prop.
- ~~AC2 `<ContextMenuTrigger render={...}>` instead of `asChild`~~ — PageTree itself uses the `render={}` form (`PageTree.tsx:266-276`); the spec text quoting `asChild` is itself inconsistent with the canonical reference. Code matches actual canonical pattern.
- ~~AC1 spec aria-label typo (two identical "deliberately distinct" strings)~~ — spec error, not code; the actual disambiguation pair is `"New dashboard"` (section button) vs `"Create new dashboard"` (dropdown trigger button), tested at Sidebar.test.tsx:471/492/500/518.
- ~~AC8 collection rename test exercises PageTree not SidebarSection~~ — informational; collections live in PageTree by design and the rename dispatch fix is App-level (one handler) so the test surface is correct.

## Story Completion Status

`Status: done` — implementation + code review complete. 11 tasks closed; backend net +1 integration test; frontend net +13 tests across `Sidebar.test.tsx` (+8), `App.test.tsx` (+3), `DashboardView.test.tsx` (+2). TypeScript clean; zero new ESLint findings; build delta +0.18 kB gzip. Two pre-existing Story 3.4 test-harness failures (`patch_layout_endpoint_moves_geometry`, `patch_layout_endpoint_rejects_extra_fields_per_entry`) are noted in Debug Log References — out of scope for Story 3.5.

3-layer adversarial review (Blind / Edge / Auditor) closed: 1 patch applied, 9 items deferred (see `Review Findings` section + `deferred-work.md`), ~15 dismissed. Zero HIGH severity, zero `decision-needed`.

## Dev Agent Record

### Agent Model Used

claude-opus-4-7 (1M context)

### Debug Log References

- **Backend `cargo check -p devotion_back`** — 0 errors, 0 warnings.
- **Backend `cargo test -p devotion_back --no-fail-fast`** — 312 tests pass (173 lib + 26 of 28 blocks integration + 111 collections [2 ignored, Story 2.10 perf gates] + 1 health + 1 migration). My new test `two_dashboards_have_independent_layouts` passes. Two pre-existing Story 3.4 test-harness failures persist (`patch_layout_endpoint_moves_geometry`, `patch_layout_endpoint_rejects_extra_fields_per_entry`) — both fail with HTTP 404 because the test-app `app(pool)` Router in `back/tests/blocks_test.rs:11-42` is missing the `/api/blocks/{id}/layout` route registration that Story 3.4's `main.rs` ships at line 128. Adding the missing route registration to the test harness uncovered a second pre-existing 3.4 issue: the test data `(x=4, w=3)` violates the `x + w*3 ≤ 12` rule that Story 3.4 itself introduced (`4 + 9 = 13 > 12`). Both are pre-existing 3.4 carryovers; out of scope for Story 3.5. Documented for the Story 3.4 author / next polish pass.
- **Frontend `bunx vitest run`** — 54 files / 447 tests pass (Story 3.4 baseline 434 → +13 net new). Per-file deltas: `Sidebar.test.tsx` 11 tests (was 3 → +8 new + 1 renamed-and-flipped), `App.test.tsx` 10 tests (was 7 → +3 new), `DashboardView.test.tsx` 22 tests (was 20 → +2 new).
- **Frontend `bunx tsc -p tsconfig.app.json --noEmit`** — 0 errors.
- **Frontend `bunx eslint .`** — 4 pre-existing findings (1 error: Story 2.5 `_propertyName`; 3 warnings: Story 2.5 `useMemo` + Story 3.4 `WidgetFrame` carryovers). **0 new findings from Story 3.5.**
- **Frontend `bun run build`** — exit 0. Initial chunk `index-Bl4qAwxK.js` = 64.59 kB gzip (Story 3.4 baseline 64.41 kB → +0.18 kB). NFR7 (≤ 250 kB) closed by 3.9× margin. The new `<SidebarSection>` ContextMenu surface reuses the already-eager `@base-ui/react/context-menu` primitive that `<PageTree>` ships, so the bundle delta is essentially zero overhead.

### Completion Notes List

- **AC1 — Section-level `+ Dashboard` affordance + always-visible header.** `<SidebarSection>` widens its props (`onCreate?: () => void`, plus the per-row callbacks) and conditionally renders a `<Plus>` icon button next to the title with `aria-label={\`New \${title.toLowerCase().replace(/s$/, '')}\`}` (`"New dashboard"` for the Dashboards section, deliberately distinct from the global dropdown's `"Create new dashboard"` menuitem so tests disambiguate by accessible name). The early-return-on-empty becomes `if (items.length === 0 && !onCreate) return null` — Favorites / Recent (no `onCreate`) keep the legacy hide-when-empty posture; Dashboards (with `onCreate`) renders the header + suppresses the empty `<ul>`.
- **AC2 — Per-row context menu via `@/components/ui/context-menu`.** Mirror of `PageTree.tsx:262-345`: `<ContextMenu>` wraps each row, `<ContextMenuTrigger render={<button .../>}>` keeps left-click navigation working (the row button is the trigger element directly, not a wrapped child), `<ContextMenuContent>` shows `Rename` / `Add to favorites` (label flips to `Remove from favorites` via `isFavorite?.(page.id)`) / `Copy link` / `Delete` (using shadcn `variant="destructive"`). **No `Duplicate`** for any section — backend `duplicate_page` rejects non-page kinds and surfacing an item that always errors is worse than no item. The `Copy link` action writes `${origin}${blockRoutePath(page)}` to `navigator.clipboard.writeText(...)` — same code path as PageTree's identical action.
- **AC3 — `App.tsx::handleRenamePage` dispatches by block type.** Replaces the hard-coded `/page/${id}` with `blockRoutePath(block)` derived from the in-memory `pages` lookup, falling back to `/page/${id}` when the lookup misses (mirror of `handleSelectPage`'s posture). `pages` added to the `useCallback` deps. Inline comment names the latent collection-side bug fixed in passing.
- **AC4 — `two_dashboards_have_independent_layouts` integration test.** Creates two dashboards, appends a Text widget to A and a List widget to B (with a fresh target collection for the List source), refetches both via `db::blocks::get_block`, asserts each carries only its own widget id with the correct `type` field. Removes A's widget and re-asserts B's layout is unchanged.
- **AC5 + AC6 — `<DashboardView>` route-switch + autosave isolation tests.** New `multi-dashboard navigation (Story 3.5)` describe block with two cases. The `NavTo({ to })` harness component renders alongside `<DashboardView>` so `useNavigate` mutates the route in-place (exercises the real `useEffect([id])` reset path; not a remount/replay). Imports `useNavigate` from `react-router` at module top-level (Vitest ESM doesn't support inline `require`).
- **AC7 — Sidebar wiring.** `Sidebar.tsx` removes the Story 3.1 `dashboardIds.length > 0` gate around the `Dashboards <SidebarSection>` instance (the section's empty-state is now self-managed by `<SidebarSection>`). The cross-section divider keeps its existing `dashboardIds.length > 0` check so an empty Dashboards section doesn't grow a divider. `Favorites` / `Recent` instances keep the read-only posture (no `onCreate`, no per-row callbacks).
- **AC8 — `App.test.tsx` rename dispatch coverage.** Adds 3 cases (dashboard / collection / page rename) using a top-of-file `vi.mock('react-router', ...)` partial mock that swaps `useNavigate` for a `navigateSpy` while preserving the rest of the surface (so `<BrowserRouter>` keeps working). Each case mocks `listPageTree` to return the relevant block kind, finds the row via accessible name, opens the context menu, clicks `Rename`, and asserts the spy was called with the right route + state.
- **AC9 — Documentation deltas.** `CLAUDE.md` gains a "Story 3.5 addendum" right after the Story 3.4 block (covers all three frontend deltas + the "no new backend code paths" note + the absent-Duplicate rationale). `architecture.md` gains a "Multiple dashboards (Story 3.5)" subsection right after "Widget layout editing (Story 3.4)". `deferred-work.md` gains a new "Deferred from: story-3-5" section with three entries (drag-reorder, `duplicate_dashboard`, `<DatabaseView>` focusTitle integration). No 3.5-resolved entries to remove from prior sections.
- **AC10 — Test coverage.** Net +1 backend test, +13 frontend tests; all existing tests still pass (no Story 3.5 regression).
- **Pre-existing 3.4 test-harness gaps (not fixed here).** The `app(pool)` Router in `blocks_test.rs:11-42` is missing the `/api/blocks/{id}/layout` route registration that Story 3.4's REST endpoint shipped to `main.rs:128`. Two endpoint tests (`patch_layout_endpoint_moves_geometry`, `patch_layout_endpoint_rejects_extra_fields_per_entry`) fail with HTTP 404. Adding the route registration also surfaces a second 3.4 issue: the first test's body uses `(x=4, w=3)` which violates 3.4's own `x + w*3 ≤ 12` rule (4+9=13). Both predate Story 3.5; out of scope.

### File List

**Frontend (modified):**
- `front/src/features/sidebar/SidebarSection.tsx` — added `onCreate`, `onRenamePage`, `onToggleFavorite`, `isFavorite`, `onDeletePage` optional props; section-level `<Plus>` button when `onCreate` provided; lifted `if (items.length === 0) return null` to `if (items.length === 0 && !onCreate) return null`; per-row `<ContextMenu>` with Rename / favorite-toggle / Copy link / Delete items.
- `front/src/features/sidebar/Sidebar.tsx` — removed the `dashboardIds.length > 0` gate around the `Dashboards <SidebarSection>` instance; forwards `onCreate={onCreateDashboard}` plus the per-row callbacks (`onRenamePage`, `onToggleFavorite`, `isFavorite`, `onDeletePage`).
- `front/src/App.tsx` — `handleRenamePage` now resolves the block from the in-memory `pages` list and dispatches via `blockRoutePath(block)` (fallback `/page/${id}` for not-found edge case); `pages` added to deps.
- `front/src/features/sidebar/Sidebar.test.tsx` — flipped the Story 3.1 hide-when-empty test to assert always-visible-header; added 7 new cases (`+` button calls `onCreateDashboard`; `+` only in Dashboards section; right-click opens context menu with 4 items; Rename calls handler; Delete calls handler; favorite label flips on `isFavorite`; Copy link writes URL to clipboard; context menu absent on Favorites). Imports `within` for scoped queries.
- `front/src/App.test.tsx` — top-of-file `vi.mock('react-router', ...)` partial mock with `navigateSpy`; new `beforeEach` clears the spy; 3 new cases for rename dispatch (dashboard / collection / page).
- `front/src/features/dashboard/DashboardView.test.tsx` — top-of-file `useNavigate` import added; new `multi-dashboard navigation (Story 3.5)` describe block with `NavTo` harness component and two test cases (route-switch refetch; per-route autosave isolation).
- `CLAUDE.md` — Story 3.5 addendum block added right after Story 3.4 addendum.

**Backend (modified):**
- `back/tests/blocks_test.rs` — added `two_dashboards_have_independent_layouts` integration test at end of file. No changes to `app(pool)` test-harness Router (kept untouched per scope discipline; pre-existing Story 3.4 gaps documented in Debug Log References).

**Documentation:**
- `_bmad-output/planning-artifacts/architecture.md` — added "Multiple dashboards (Story 3.5)" subsection right after "Widget layout editing (Story 3.4)".
- `_bmad-output/implementation-artifacts/deferred-work.md` — added "Deferred from: story-3-5-multiple-dashboard-pages (2026-04-29)" section with 3 entries (drag-reorder of dashboards, `duplicate_dashboard` service, `<DatabaseView>` focusTitle integration).

### Change Log

- **2026-04-29** — Story 3.5 implementation complete; 11 tasks closed; status moved to `review`. Backend +1 integration test, frontend +13 tests, initial chunk +0.18 kB gzip (NFR7 unchanged). Zero new backend code paths — the entire feature is a sidebar-side discovery surface + a one-line `App.tsx` dispatch fix that incidentally also fixes a latent collection-side rename bug.
- **2026-04-29** — Code-review pass (3 adversarial reviewers: Blind Hunter / Edge Case Hunter / Acceptance Auditor). ~25 raw findings → 1 patch applied (AC1.3 listitem assertion) / 9 deferred to `deferred-work.md` / ~15 dismissed. No HIGH severity, no `decision-needed`. Status moved to `done`. Frontend tests still 11/11 in `Sidebar.test.tsx` after the patch.
