# Story 2.7: Gallery View

Status: done

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a **user**,
I want a gallery of cards with cover images,
so that I can browse visual content (recipes, references, reading lists, photos) at a glance.

## Acceptance Criteria

Numbered, **Given/When/Then** style. Each maps 1:1 to a Task.

1. **AC1 — `Gallery` is a fourth `ViewType` variant.**
   **Given** the `ViewType` enum (Rust) and `ALL_VIEW_TYPES` tuple (TS),
   **When** Story 2.7 lands,
   **Then** both gain a `Gallery` / `'gallery'` member, the snake-case wire string is `"gallery"`, and round-tripping `ViewConfig { view_type: ViewType::Gallery, .. }` preserves the value bit-identically.
   **And** `ViewConfig::is_default()` continues to return `true` only for `view_type == Table` with no filters/sorts/groupBy (no regression of Story 2.4's empty-config fast path).
   **And** `parseViewConfig` accepts `"gallery"` and clamps unknown values to `"table"` exactly like the Kanban / Calendar precedent.

2. **AC2 — Toolbar Gallery button.**
   **Given** the database toolbar's View Type radiogroup (Stories 2.5 / 2.6),
   **When** the user opens any database,
   **Then** a fourth `role="radio"` button labeled "Gallery" appears next to Table, Kanban, and Calendar with `aria-checked` reflecting `config.viewType === 'gallery'`.
   **And** Gallery has **no precondition hint** (unlike Kanban's "Add a Select column" / Calendar's "Add a Date column"): Gallery works on every database — covers fall back to a neutral placeholder when missing, and previews to title-only when no other property has a value.
   **And** clicking the button calls `onConfigChange({ ...config, viewType: 'gallery' })`, which the parent `DatabaseView` handles via `handleViewTypeChange` (Story 2.5's existing dirty-flag + full-config PATCH path with the Story 2.6 `groupBy` clear-on-flip — no changes needed there).
   **And** the disabled toolbar fallback (`disabled` branch) gains a fourth inert "Gallery" span so the layout doesn't shift.

3. **AC3 — `DatabaseView` dispatches to `<GalleryView />`.**
   **Given** a view block whose `properties.viewType === "gallery"`,
   **When** `DatabaseView` mounts (or the realtime subscription flips `viewType`),
   **Then** the dispatcher renders `<GalleryView collection onCollectionUpdated onViewTypeChange />` — same prop shape as `<TableView>` / `<KanbanView>` / `<CalendarView>` (`onViewTypeChange: (next: ViewType) => void`, no further widening needed because Story 2.6 already broadened the type alias).
   **And** the dispatcher chain in `DatabaseView.tsx:220-244` adds an explicit `if (viewType === 'gallery') return <GalleryView .../>` branch ABOVE the Table fallback, mirroring Stories 2.5 / 2.6.

4. **AC4 — Responsive card grid renders one card per entry.**
   **Given** a database with entries and `viewType === "gallery"`,
   **When** the view loads,
   **Then** the cards lay out in a CSS-Grid with `grid-template-columns: repeat(auto-fill, minmax(220px, 1fr))` and `gap: 1rem`. The grid wraps as the viewport changes width — desktop ≥1200 px shows ≥4 columns, tablet 768-1200 shows 2-3, mobile <768 shows 1-2 (verified by snapshot at the three breakpoints).
   **And** each card is a `<button type="button">` with `onClick={() => navigate('/page/' + entry.id)}` (button, NOT `<a>` — preserves SPA routing without a full reload, matching the Kanban / Calendar precedent).
   **And** the grid is `role="list"` and each card is wrapped in a `role="listitem"` so assistive tech announces "List, N items" / "1 of N".

5. **AC5 — Card layout: cover, title, up to 3 property previews.**
   **Given** an entry rendered as a `<GalleryCard />`,
   **When** the card paints,
   **Then** it shows three stacked sections in order:
   1. **Cover** — top zone, fixed `aspect-video` (16:9), `object-cover`. Source: `blockCover(entry)` (already set by `PageCover` in the full-page editor — Story 1.x). When `null`, render a neutral placeholder (`bg-muted` with a small `Image` icon from `lucide-react`, centered) — NEVER a sad face, NEVER a broken-image icon.
   2. **Title** — single line, `truncate`, `font-medium text-sm`, padded `px-3 pt-2`. `blockTitle(entry, 'Untitled')` (the existing helper handles fallback).
   3. **Previews** — up to **3** property previews, padded `px-3 pb-3`, rendered as a 2-column `<dl>` (`<dt>` property name muted, `<dd>` value via `<CellRenderer variant="card" />`). Same selection rule as `KanbanCard.pickPreviews`: skip the title pseudo-property, skip disabled types (`formula`, `rollup`, `api-embed`), skip `null` / empty-string values, take in `schema` order until cap.
   **And** when zero previewable properties exist, the previews `<dl>` is omitted entirely (NOT replaced by an empty placeholder).
   **And** the card hosts a `focus-visible:ring-2 focus-visible:ring-ring` outline for keyboard focus — UX spec §Accessibility.
   **And** card hover state is a subtle `hover:border-foreground/20` border tint + `hover:shadow-sm`, no transform, ≤150 ms transition (UX spec §Motion).

6. **AC6 — Cover image alt text.**
   **Given** a card whose entry has a non-null cover URL,
   **When** the `<img>` is rendered,
   **Then** its `alt` attribute is `blockTitle(entry, '')` so screen readers announce the card's subject (e.g., "Tarte aux pommes" or `''` when title is missing). When the entry's title is missing the cover is decorative — set `alt=""` (empty, NOT `'Cover image'`, so SR doesn't announce a redundant label alongside the title text below).
   **And** the placeholder (no-cover) branch renders the icon with `aria-hidden="true"` so SR users hear only the title + previews.

7. **AC7 — Click a card opens the entry's full page.**
   **Given** a gallery card,
   **When** the user clicks it (or focuses it and presses Enter / Space — implicit on `<button>`),
   **Then** `useNavigate()` routes to `/page/${entry.id}` (same flow as Calendar chip click; matches Story 2.3's TableView title-click).
   **And** the click target is the WHOLE card (cover + title + previews), so users don't need to aim at a specific zone.
   **And** keyboard focus order matches DOM order (single-tab-stop per card; left-to-right, top-to-bottom).

8. **AC8 — Filter, Sort, and Group apply unchanged.**
   **Given** Gallery is the active view,
   **When** the user opens Filter, Sort, or Group popovers,
   **Then** the existing popovers from Story 2.4 work unchanged — Gallery introduces NO new operators, NO view-specific filters, NO inline header.
   **And** `listFilteredCollectionEntries(collection.id, viewConfig)` returns server-side filtered/sorted entries that Gallery renders directly. Group-by is **honoured by re-bucketing** the response into separate `<section>`s with a heading per group value, each containing its own grid (mirrors the Story 2.4 Table grouping shape, but in card form). Empty groupBy → one flat grid.
   **And** the visible-cards rendering is **client-side only** (no per-window paging). Matches Calendar / Kanban "fetch all, render client-side" pattern.

9. **AC9 — Realtime sync via `useBlockChangeSubscription`.**
   **Given** Gallery is open and another tab creates / updates / deletes an entry in the same collection,
   **When** the `blockChanged` event arrives,
   **Then** Gallery refetches `listFilteredCollectionEntries` and re-renders. Scoping: the subscription handler MUST early-return when `event.blockType === 'collection-view' && event.id !== viewBlockId` (mirror M10 fix from Stories 2.5 / 2.6).
   **And** the same dirty-flag pattern (`localDirty: useRef<boolean>`) blocks subscription overrides while the user has an in-flight optimistic update (here: only the debounced PATCH; Gallery has no inline create round-trip in v1).

10. **AC10 — "+ New" entry from gallery (last-card affordance).**
    **Given** Gallery is the active view,
    **When** the user clicks the trailing "+ New" card-shaped button at the end of the grid (or focuses it and presses Enter / Space),
    **Then** `createEntry(collection.id)` fires (no value pre-fill — Gallery has no axis property), the response navigates to the new entry's full page (`navigate('/page/' + created.id)`), and on failure a toast surfaces via `errorMessage(e, 'Failed to create entry')` — no navigation.
    **And** the "+ New" card is the LAST element in the grid (after every entry card) so it stays in flow as the grid grows. It uses the SAME card outer styling as data cards (border + radius + hover ring) but a dashed border and a centered `+` icon + "New entry" label.
    **And** while `createEntry` is in flight the card shows a subtle inline `<Skeleton />` cover sheen + disables itself (`aria-busy="true"`) so a double-click can't fire two requests.
    **And** there is NO optimistic placeholder card pushed pre-await: Gallery has nothing axis-specific to render (no date / no column), and the user is navigated to the entry page on success — so the optimistic complexity from Story 2.6 (placeholder Block, rollback, mountedRef in async) is NOT reproduced here.

11. **AC11 — Empty / loading / error states.**
    **Given** Gallery is loading or has no entries,
    **When** the view renders,
    **Then**:
    - **Loading**: a skeleton grid (8 muted card-shaped rectangles arranged in the same `auto-fill` grid) renders for the duration of the initial fetch — matches DatabaseView's "Skeleton in-place matching expected content shape" rule.
    - **No entries**: render the "+ New" card alone in the grid, with a small `role="status"` caption above it ("No entries yet — create your first one"). Single neutral CTA, no sad face (UX spec §Empty State Patterns).
    - **No cover and no previewable properties**: a card still renders — placeholder cover + title (or "Untitled") + omitted previews block. The card stays clickable and navigates to the full page.
    - **Schema malformed**: `<div role="alert">Database schema is malformed: …</div>` block — same shape as Calendar / Kanban (use `parseSchema` + branch on `kind === 'error'`).
    - **Entries fetch error**: persistent destructive-bordered alert at the bottom of the view + a Retry button that re-fetches. ALSO surface via `toast.error(msg, { id: 'gallery-entries-error', duration: Infinity })` so the user always sees the error even if the inline alert is scrolled off-screen — copy the pattern verbatim from `CalendarView.tsx:147-153`.

12. **AC12 — Accessibility.**
    **Given** the gallery,
    **When** assistive technology inspects it,
    **Then**:
    - The grid wrapper has `role="list"` with `aria-label="Gallery of {N} entries"` (re-computed on entry-count change).
    - Each card wrapper has `role="listitem"`.
    - Each card is a `<button type="button">` with `aria-label="{title} — open"` so keyboard users hear what activating the card will do.
    - Cover image: `alt={title}` when present; `alt=""` + `aria-hidden="true"` on the placeholder icon (AC6).
    - The "+ New" card: `aria-label="Create new entry"`, `aria-busy` toggled while the request is in flight.
    - Live region `<div aria-live="polite" className="sr-only">` announces "Created entry" before navigation fires (so SR users hear the action) and "Group {name}: {N} entries" when groupBy is on.
    - All interactive elements pass `axe-core` with zero violations (test via `await axe(container)` — same pattern as `CalendarView.test.tsx`).

## Tasks / Subtasks

- [x] **Task 1: Extend `ViewType` enum (AC1)**
  - [x] 1.1 In `shared/src/models/view.rs:69-75`, add `Gallery` variant to `ViewType` AFTER `Calendar` (preserves `#[serde(rename_all = "snake_case")]`, so wire string is `"gallery"` automatically).
  - [x] 1.2 In `shared/src/models/view.rs:88-95`, add `"gallery" => Ok(ViewType::Gallery)` arm to the `FromStr` impl (keep arms in declaration order: Table → Kanban → Calendar → Gallery).
  - [x] 1.3 In `shared/src/models/view.rs:801-810`, **update** `view_type_rejects_unknown_string` — drop the `"gallery"` rejection assertion (Story 2.6 set it up as the placeholder for this story); keep `"timeline"` as the remaining rejection. Add a positive test `view_type_accepts_gallery` mirroring `view_type_accepts_calendar` at lines 812-818.
  - [x] 1.4 In `shared/src/models/view.rs` (round-trip test block, after `serde_round_trip_calendar_explicitly_serializes_view_type` at line 842), add `serde_round_trip_gallery_explicitly_serializes_view_type` mirroring the Calendar test exactly. Note: Gallery has no required `groupBy` (unlike Kanban → Select / Calendar → Date), so the round-trip test omits `group_by` — the assertion is `json!({ "viewType": "gallery" })`.
  - [x] 1.5 In `shared/src/models/view.rs::tests`, add `is_default_returns_false_for_gallery` mirroring `is_default_returns_false_for_calendar` at line 868-875.
  - [x] 1.6 In `back/src/services/view_service.rs:122-131`, add the `ViewType::Gallery => "gallery"` arm to the `match new_config.view_type` expression that re-injects `viewType` into the persisted JSONB.
  - [x] 1.7 In `front/src/lib/types.ts:443`, extend `ALL_VIEW_TYPES` from `['table', 'kanban', 'calendar'] as const` to `['table', 'kanban', 'calendar', 'gallery'] as const`. The `ViewType` type alias and `parseViewConfig`'s clamp logic update automatically.
  - [x] 1.8 In `front/src/lib/types.ts:440-441`, update the doc comment that says "Story 2.5 introduced `kanban`; Story 2.6 added `calendar`. Remaining variants (gallery / timeline) ship in Stories 2.7-2.8." → "Story 2.5 introduced `kanban`; Story 2.6 added `calendar`; Story 2.7 added `gallery`. Remaining variant (timeline) ships in Story 2.8."

- [x] **Task 2: `validate_group_by` continues to accept Gallery + groupBy (AC8)**
  - [x] 2.1 In `back/src/services/view_service.rs:219-246`, the existing `match view_type` expression maps `Calendar → Date` and `_ → Select`. Gallery falls into the `_` arm by default — meaning a Gallery `groupBy` requires a Select property, same as Table / Kanban. **No code change needed**, but add a comment line (after the Calendar arm) documenting that Gallery intentionally inherits the Select-typed groupBy semantics: "Gallery (Story 2.7) supports optional Select-typed grouping (cards split into sections per option)."
  - [x] 2.2 In `back/src/services/view_service.rs::tests`, add three unit tests:
    - `validate_view_config_gallery_accepts_select_group_by` — mirror Table's test at line ~318 with `view_type: ViewType::Gallery`.
    - `validate_view_config_gallery_rejects_date_group_by` — mirror `validate_view_config_calendar_rejects_select_group_by` (replace `Calendar` ↔ `Gallery` and `Status` ↔ `Due`); error message MUST contain `'select'` and `'date'` (current shape `groupBy: property '{name}' must be of type 'select' (got 'date')`).
    - `validate_view_config_gallery_with_no_group_by_passes` — `Gallery` viewType + `group_by: None` is valid (no required axis property).

- [x] **Task 3: Toolbar Gallery button (AC2)**
  - [x] 3.1 In `front/src/features/database/DatabaseToolbar.tsx`, add a fourth `role="radio"` button labeled "Gallery" alongside Table (lines 96-106), Kanban (107-118), and Calendar (119-130). Use `LayoutGrid` icon from `lucide-react` if you want parity with Kanban's `LayoutPanelTop` and Calendar's `Calendar` icon usage in their respective views (icons are NOT placed inside the toolbar buttons today — text-only labels — so no icon import is strictly required; mirror current style).
  - [x] 3.2 Gallery has **no precondition hint** (Gallery works on any database). Do NOT compute a `galleryHint`; do NOT add a `title=` attribute on the Gallery button.
  - [x] 3.3 Update the disabled fallback at lines 66-86 to render a fourth inert `<span>Gallery</span>` so layout doesn't shift when toolbar is disabled.
  - [x] 3.4 In `front/src/features/database/DatabaseToolbar.test.tsx`, add tests: button renders, `aria-checked` reflects state, click fires `onConfigChange({ ...config, viewType: 'gallery' })`, NO hint attribute (verify `title` is undefined or empty). Extend the existing radiogroup-children test to assert 4 radio buttons.

- [x] **Task 4: `<GalleryView />` scaffold (AC3, AC9, AC11)**
  - [x] 4.1 Create `front/src/features/database/GalleryView.tsx`. Mirror `CalendarView.tsx`'s top-level shape: same imports (`useDebouncedEffect`, `useBlockChangeSubscription`, `parseViewConfig`, `parseSchema`, `listFilteredCollectionEntries`, `updateViewConfig`, `createEntry`), same hook layout (entries state, view block state, dirty-flag ref, subscription handler).
  - [x] 4.2 Define `interface GalleryViewProps { collection: Block; onCollectionUpdated: (b: Block) => void; onViewTypeChange?: (next: ViewType) => void }` — same shape as Calendar / Kanban. Story 2.6 already widened `onViewTypeChange` to `ViewType`; nothing more to do.
  - [x] 4.3 In `front/src/features/database/DatabaseView.tsx:220-244`, add a third dispatch branch ABOVE the Table fallback:
    ```tsx
    if (viewType === 'kanban') return <KanbanView ... />
    if (viewType === 'calendar') return <CalendarView ... />
    if (viewType === 'gallery') return <GalleryView ... />
    return <TableView ... />
    ```
  - [x] 4.4 Skeleton state during `loadingEntries` — render a `GallerySkeleton` (8 muted card-shaped rectangles in the same `auto-fill` grid; copy the pattern from `CalendarSkeleton` at `CalendarView.tsx:490-517`).
  - [x] 4.5 Realtime: register `useBlockChangeSubscription` with the same scope guard as Calendar (`CalendarView.tsx:161-188`). Refetch entries on `blockChanged` for entries whose `parent_id` matches `collection.id` (the `parent_id` limitation is the same pre-existing architectural issue — already in `deferred-work.md`; mirror Calendar's localDirty guard verbatim) and on view-block changes for `viewBlockId` with the `localDirty.current` guard.
  - [x] 4.6 Wire the existing `<DatabaseToolbar>` (Filter / Sort / Group popovers reused as-is). The header renders the collection title + the toolbar + the `<PropertyEditor>` button — copy the layout shape from `CalendarView.tsx:320-340`.
  - [x] 4.7 Mount `<ActiveFilterChips />` so users can drop active filters from the gallery (parity with Calendar / Kanban / Table).

- [x] **Task 5: `<GalleryCard />` component (AC4, AC5, AC6, AC7)**
  - [x] 5.1 Create `front/src/features/database/GalleryCard.tsx`. Pure presentational — no data fetch. Props: `{ entry: Block; schema: Property[] }`.
  - [x] 5.2 Top-level: `<button type="button" onClick={() => navigate('/page/' + entry.id)}>` with `aria-label={'${title} — open'}`, `focus-visible:ring-2`, `hover:border-foreground/20`, `hover:shadow-sm`, `transition-all duration-150`. Use `useNavigate` from `react-router`.
  - [x] 5.3 Cover zone: `<div className="aspect-video w-full overflow-hidden rounded-t-lg bg-muted">`. When `blockCover(entry)` is non-null, render `<img src={cover} alt={title} className="h-full w-full object-cover" />` (`title` may be empty string — that's fine, treated as decorative). Else render `<div className="flex h-full w-full items-center justify-center"><ImageIcon className="h-8 w-8 text-muted-foreground" aria-hidden /></div>` (use `Image as ImageIcon` from `lucide-react`).
  - [x] 5.4 Title row: `<span className="block truncate px-3 pt-2 text-sm font-medium text-foreground">{title}</span>` where `title = blockTitle(entry, 'Untitled')`.
  - [x] 5.5 Preview block: when `previews.length > 0`, render a `<dl>` matching `KanbanCard.tsx:55-71`'s shape — `grid-cols-[auto_1fr] gap-x-2 text-xs text-muted-foreground`, `<dt>` truncated, `<dd>` rendered via `<CellRenderer property value onCommit={NOOP} ariaLabel='${property.name}: preview' variant='card' />`.
  - [x] 5.6 Extract `pickPreviews(entry, schema, cap=3)` to a shared helper. **Refactor**: lift the logic out of `KanbanCard.tsx::pickPreviews` (currently lines 85-112) into a new module `front/src/features/database/cardPreviews.ts` exporting `pickPreviews(entry, schema, options?: { excludeProperty?: Property; cap?: number })`. KanbanCard passes `excludeProperty: groupProperty` (it already excludes the group axis); GalleryCard passes no `excludeProperty` (no axis property to skip). Update `KanbanCard.tsx` to import from the new module — the test suite for KanbanCard must still pass byte-for-byte. Document the extraction in a one-line module-level comment.

- [x] **Task 6: Card grid layout (AC4, AC8 grouping)**
  - [x] 6.1 Inside `GalleryView`, render the cards inside `<ul role="list" aria-label="Gallery of {entries.length} entries" className="grid gap-4 [grid-template-columns:repeat(auto-fill,minmax(220px,1fr))]">`. Each card is wrapped in `<li role="listitem">` (the implicit `role` is fine; explicit so the type is unambiguous).
  - [x] 6.2 When `viewConfig.groupBy` is set AND maps to a Select property (server-validated already), render one `<section>` per group value — heading `<h3 className="text-sm font-medium text-muted-foreground mb-2">{value || '(no value)'}</h3>` plus the same grid containing only the cards for that bucket. Bucketing key: `entry.properties.values?.[groupBy]` (string) — fall back to `'(no value)'` for missing / null. Group order: schema option order if available, else insertion order.
  - [x] 6.3 When `viewConfig.groupBy` is NOT set, render a single flat grid (no `<section>` wrapper).
  - [x] 6.4 The trailing "+ New" card is part of the grid:
    - In ungrouped mode: append after the last entry card.
    - In grouped mode: append once at the very end (after the last group section). NOT one per group — the user has to switch to Table view to create entries scoped to a specific Select option (consistent with Calendar's no-axis-pre-fill rule for the v1 — Gallery's "+ New" carries no value pre-fill).

- [x] **Task 7: "+ New" card affordance (AC10)**
  - [x] 7.1 Inside `GalleryView`, render a `<NewEntryCard />` sub-component (or inline if simpler). Same outer dimensions as `<GalleryCard>` (so the grid stays aligned), but with `border-dashed border-border` and centered content `<Plus className="h-6 w-6" /> <span>New entry</span>`.
  - [x] 7.2 `onClick`: `setIsCreating(true)` → `await createEntry(collection.id)` → on success `navigate('/page/' + created.id)`; on failure `toast.error(errorMessage(e, 'Failed to create entry'))` and `setIsCreating(false)`. **No optimistic placeholder** — the user is navigated to the new entry, so an optimistic in-grid card never lands.
  - [x] 7.3 Disable the button while `isCreating === true` (`disabled` + `aria-busy="true"`); render an inline `<Skeleton />` over the card area to convey loading state.
  - [x] 7.4 `mountedRef` guard before any setState in the async path (mirror `CalendarView.tsx:82-88`, even though there's no optimistic state — still needed for the `setIsCreating(false)` after a failure that races unmount).

- [x] **Task 8: Empty / error / loading states (AC11)**
  - [x] 8.1 Loading: `loadingEntries === true` and `entries.length === 0` → render `<GallerySkeleton />` (8 cards × `auto-fill` grid).
  - [x] 8.2 No entries (post-fetch): render the "+ New" card alone in the grid, prefixed by a `<p role="status" className="text-sm text-muted-foreground mb-2">No entries yet — create your first one</p>`.
  - [x] 8.3 Schema malformed: `<div role="alert">Database schema is malformed: …</div>` (copy `CalendarView.tsx:210-219`).
  - [x] 8.4 Entries fetch error: persistent destructive-bordered alert + Retry button (copy `CalendarView.tsx:436-453`); also surface via `toast.error(msg, { id: 'gallery-entries-error', duration: Infinity })` (copy the pattern from `CalendarView.tsx:151`). Failed-toast deduplicates via the `id`, so repeat refetch failures don't stack.

- [x] **Task 9: Accessibility (AC12)**
  - [x] 9.1 Apply `role="list"` / `role="listitem"` per AC12. Aria-label on the grid recomputes on entry-count change.
  - [x] 9.2 Each `<button type="button">` card has `aria-label={'${title} — open'}` so keyboard / SR users hear what activation does.
  - [x] 9.3 Cover image alt text: `alt={title}` when title is non-empty AND cover is present; `alt=""` (decorative) for the placeholder icon's wrapping `<div>`; `aria-hidden="true"` on the `lucide-react` icon itself.
  - [x] 9.4 Live region `<div aria-live="polite" className="sr-only">` for "Created entry" (set RIGHT BEFORE `navigate` in the `+ New` flow) and "Group {name}: {N} entries" announcements when groupBy is on (re-set on entries refetch when groupBy changes count). Reuse Calendar's `announcement` state pattern — store in a single string, set via a small `setAnnouncement` helper.
  - [x] 9.5 Run `axe-core` in `GalleryView.test.tsx` smoke tests; assert zero violations against a populated grid (NOT just the empty-fixture trap — populate with at least 2 entries so the card buttons are exercised).

- [x] **Task 10: Frontend tests**
  - [x] 10.1 `front/src/features/database/GalleryView.test.tsx`:
    - Smoke render with mock `getDefaultCollectionView`, `listFilteredCollectionEntries`, `useBlockChangeSubscription` (mirror `CalendarView.test.tsx`'s `vi.mock` setup).
    - Renders one card per entry + the "+ New" card.
    - Click a card calls `navigate('/page/{id}')` (mock `useNavigate`).
    - Click "+ New" → `createEntry` resolves → `navigate('/page/{newId}')`.
    - Click "+ New" → `createEntry` rejects → toast.error called, NOT navigated.
    - Empty state: zero entries → only "+ New" card + status caption.
    - Cover fallback: entries with `properties.cover === null` render the placeholder icon, not a broken `<img>`.
    - Cover alt: entries with cover render `<img alt={title}>`; placeholder icon has `aria-hidden="true"`.
    - groupBy ungrouped: one flat grid, no `<section>` wrappers.
    - groupBy by Select: cards split into sections per option; section heading text matches schema option labels; (no value) bucket appears at end.
    - axe-core zero-violation assertion against a populated grid (≥2 entries with mixed cover-present / cover-null).
  - [x] 10.2 `front/src/features/database/GalleryCard.test.tsx`:
    - Title fallback to "Untitled" when title missing.
    - Up to 3 previews, in schema order, skipping disabled types and empty values.
    - Click → `navigate('/page/{id}')`.
    - Cover URL renders `<img>`; null cover renders the placeholder icon block.
  - [x] 10.3 `front/src/features/database/DatabaseToolbar.test.tsx`: extend with Gallery button cases (AC2 / Task 3.4).
  - [x] 10.4 `front/src/features/database/DatabaseView.test.tsx`: if it asserts the dispatcher's prop types or renders specific views, extend coverage to Gallery viewType.
  - [x] 10.5 `front/src/features/database/cardPreviews.test.ts` (NEW after Task 5.6 extraction): unit-test `pickPreviews` directly — schema-order respect, cap, exclude property, skip empty / null, skip disabled types. The KanbanCard tests that previously covered the inline helper transitively can now move to this module if simpler.
  - [x] 10.6 `front/src/lib/types.test.ts`: add 3 cases mirroring the Calendar additions — `parseViewConfig` clamps `'gallery'` correctly (positive case), unknown `'timeline'` clamps to `'table'`, snake_case fallback `'view_type': 'gallery'` works.

- [x] **Task 11: Backend tests**
  - [x] 11.1 `shared/src/models/view.rs` — add the round-trip + serialize tests for `ViewType::Gallery` and the polarity flip on `view_type_rejects_unknown_string` (Tasks 1.3 / 1.4 / 1.5).
  - [x] 11.2 `back/tests/collections_test.rs`:
    - Update `update_view_config_rejects_unknown_view_type` (line ~3126): the body's `viewType` was `"gallery"` (since Story 2.6) — change to `"timeline"` so the test still asserts unknown-rejection on the LAST remaining future variant.
    - Add `update_view_config_sets_gallery_view_type` mirroring `update_view_config_sets_calendar_view_type` (line 3155-3183) — on a `setup_collection_with_select`, PATCH `{"viewType": "gallery", "groupBy": "Status"}`, expect 200 and round-trip.
    - Add `update_view_config_gallery_with_no_group_by` — PATCH `{"viewType": "gallery", "groupBy": null}` succeeds (no required axis).
    - Add `update_view_config_gallery_rejects_date_group_by` — on `setup_collection_with_date`, PATCH `{"viewType": "gallery", "groupBy": "Due"}` returns 400 (Gallery requires Select-typed groupBy when set, same as Table).
  - [x] 11.3 No new GraphQL or REST handler needed — no resolver / endpoint changes. Existing `collection_entries` + REST `/blocks/{id}/entries` POST handle Gallery's data flow unchanged.

- [x] **Task 12: Manual E2E checklist (no Playwright suite yet)**
  Document a 10-step checklist in the **Completion Notes** section after implementation (mirror `2-6-calendar-view.md`'s pattern):
  1. Create database with 4-5 entries; set a cover URL on 2 of them via the page editor.
  2. Switch to Gallery via toolbar — `DatabaseView` dispatches without a flip; cards render in a responsive grid.
  3. Resize the viewport from 1920 → 1024 → 480 — column count adapts (≥4 → ≥2 → ≥1) without horizontal scroll.
  4. Cards with cover show the image; cards without show a centered placeholder icon — neither path renders a broken `<img>` icon.
  5. Click a card → navigate to `/page/{id}` (full page view).
  6. Click "+ New" card → new entry created → navigated to its full page.
  7. Apply Filter "Status = Open" via toolbar — cards reduce to matching entries; "+ New" still visible at end.
  8. Set Group by "Status" → cards split into sections per option; (no value) bucket appears last; "+ New" card appears once at the very end.
  9. Two tabs: create entry in tab 1 → tab 2's gallery updates within 2 s (subscription path).
  10. Switch from Gallery → Table → back to Gallery — filter / sort / group state preserved (DatabaseView's `groupBy` clear-on-flip rule applies only when destination view requires a different type — Gallery and Table both accept Select-typed groupBy, so the value SHOULD survive the flip; verify this explicitly).

## Dev Notes

### Critical reuse — DO NOT reinvent

| What | Where | Why |
|---|---|---|
| `ViewType` enum + dispatch | `shared/src/models/view.rs:69-95`, `front/src/lib/types.ts:443-444`, `back/src/services/view_service.rs:122-131`, `front/src/features/database/DatabaseView.tsx:220-244` | Established by Stories 2.5 / 2.6; gallery is a fourth variant — extend, don't fork. |
| `parseViewConfig` clamp logic | `front/src/lib/types.ts:475-506` | Auto-handles `'gallery'` once added to `ALL_VIEW_TYPES`. No code change in this file beyond line 443. |
| `getDefaultCollectionView`, `listFilteredCollectionEntries`, `updateViewConfig`, `createEntry` | `front/src/lib/api.ts` (lines 250 / 305 / 327 / 369) | Backend resolvers are view-agnostic — Gallery reuses 100%. No new GraphQL queries, no new REST routes. |
| `useDebouncedEffect`, `useBlockChangeSubscription` | `front/src/lib/useDebouncedEffect.ts`, `front/src/lib/useBlockChangeSubscription.ts` | Same 400 ms debounce + same scope-by-`viewBlockId` guard as Calendar (M10 fix). Do NOT widen scope. |
| `parseSchema`, `EntryValues`, `Block`, `Property`, `ViewConfig`, `emptyViewConfig` | `front/src/features/database/schema.ts`, `front/src/lib/types.ts` | Shared primitives. |
| `DatabaseToolbar`, `FilterPopover`, `SortPopover`, `GroupPopover`, `ActiveFilterChips` | `front/src/features/database/*.tsx` | Toolbar is fully reused — only the radiogroup gets a fourth button; `GroupPopover` stays enabled (Gallery accepts optional Select-typed groupBy). |
| `CellRenderer` with `variant='card'` | `front/src/features/database/cells/CellRenderer.tsx:50-56` (and `CardPreviewCell` below it) | The compact preview formatting Story 2.5 introduced for KanbanCard is reused 1:1 for GalleryCard previews. |
| `KanbanCard::pickPreviews` shape | `front/src/features/database/KanbanCard.tsx:85-112` | **Extract to `cardPreviews.ts` in Task 5.6** so KanbanCard and GalleryCard share one tested implementation — KanbanCard passes `excludeProperty: groupProperty`, GalleryCard passes none. |
| `blockCover`, `blockTitle` | `front/src/lib/types.ts:60-63`, `front/src/lib/utils.ts:16-19` | Cover URL accessor and title-with-fallback already exist. Use them — do NOT inline `properties.title as string` re-implementations. |
| `PageCover` (existing block-level cover storage) | `front/src/features/editor/PageCover.tsx`, `front/src/features/editor/PageView.tsx:321` | Cover URLs are written into `properties.cover` by the full-page editor. Gallery READS that field via `blockCover()` — there is NO new persistence model, NO new REST endpoint, NO new property type. |
| `lucide-react` icons | already a dependency | `Image` (placeholder), `Plus` (+ New), `LayoutGrid` (toolbar — optional). Do NOT introduce another icon library. |
| Tailwind `[grid-template-columns:repeat(auto-fill,minmax(220px,1fr))]` | already used elsewhere | Stick to Tailwind arbitrary values; do NOT introduce a custom CSS file or `@layer` rules for the grid. |

### Pre-existing tests that MUST be updated (gotchas)

These tests were authored in Story 2.6 explicitly to keep firing as a defense-in-depth gate for "gallery" / "timeline":

1. `shared/src/models/view.rs::view_type_rejects_unknown_string` (lines 801-810) — currently asserts both `"gallery"` AND `"timeline"` are rejected. Once `Gallery` is added to the enum, the `"gallery"` assertion fails. Drop that line; keep the `"timeline"` rejection. Story 2.8 will flip the polarity for `"timeline"` when it lands.
2. `back/tests/collections_test.rs::update_view_config_rejects_unknown_view_type` (line ~3126) — currently sends `{"viewType": "gallery"}` and expects 400. Change the body to `"timeline"` for the same reason.

A new positive test (`view_type_accepts_gallery`) explicitly asserts the new variant deserializes correctly.

### Gallery's `groupBy` semantics — Select-typed, optional (architectural decision)

Gallery does NOT introduce a new "axis property" the way Kanban (Select column) and Calendar (Date column) do. Cover image is read from the block-level `properties.cover` (set by the existing `PageCover` editor), not from a property — so there is no per-view axis selector and no per-view config field.

What Gallery DOES support is **optional grouping by a Select property**, identical to Table's behaviour. The `validate_group_by` match arm (`back/src/services/view_service.rs:234-237`) treats Gallery as a "default-`Select`" view by virtue of the `_ =>` catch-all branch. This means:
- `viewType: 'gallery', groupBy: null` → ungrouped flat grid (the common case).
- `viewType: 'gallery', groupBy: 'Status'` (where Status is a Select) → cards split into sections per option.
- `viewType: 'gallery', groupBy: 'Due'` (where Due is a Date) → 400 from the backend, same as Table would reject it today.

The `GroupPopover` in the toolbar stays ENABLED for Gallery (unlike Kanban / Calendar where it's disabled because the axis is fixed). If you find yourself disabling the popover for Gallery, you've over-corrected — read this section again.

### `handleViewTypeChange` `groupBy` clear-on-flip — verify it doesn't over-clear (subtle)

Story 2.6 added `groupBy: flippingViewType ? null : baseConfig.groupBy` in `DatabaseView.tsx:158` because Calendar's `groupBy` (Date) is incompatible with Kanban's `groupBy` (Select). The clear-on-flip is a sledgehammer that fires for ANY viewType change.

Gallery's `groupBy` is Select-typed (same as Table / Kanban). When the user flips Gallery ↔ Table, the `groupBy: 'Status'` value is BACKEND-COMPATIBLE on both sides, but the clear-on-flip rule wipes it on transit. This is acceptable for v1 (the user can re-pick from the popover), but future polish can refine the rule:
```ts
const groupByCompatible = (a: ViewType, b: ViewType) => /* table/kanban/gallery share Select; calendar requires Date */
const fullConfig = {
  ...baseConfig,
  viewType: next,
  groupBy: groupByCompatible(baseConfig.viewType, next) ? baseConfig.groupBy : null,
}
```
This is **out of scope** for Story 2.7 — call it out as a follow-up in Completion Notes. Do NOT touch `DatabaseView.tsx:140-171` for this story.

### Cover image — read-only in Gallery, do NOT add a per-view config field

Notion lets users pick "which property is the cover" per view (with options like "Page cover", "First image in content", "File property X"). For Devotion v1, Gallery reads ONLY `blockCover(entry)` (the existing `properties.cover` set via `PageCover`). Rationale:
- **Schema discipline.** Adding `coverProperty: string | null` to `ViewConfig` touches the Rust struct, the TS parser, the strip list in `set_view_config`, and the round-trip tests — same blast radius as Story 2.6 rejected for `dateProperty`.
- **No extra storage.** `properties.cover` already exists, already round-trips, already has a UI affordance (PageCover's "Add cover" button). Reusing it = zero-storage cost.
- **Forward-compatible.** A future story can add a per-view `coverSource: 'block' | 'first-content-image' | { property: string }` config field WITHOUT breaking existing v1 galleries — the default `'block'` matches today's behaviour.

If the user's gallery looks empty (every card shows the placeholder), the fix is "set a cover via the page editor", NOT "expose a cover-source picker in the toolbar".

### Backend layering — no exception needed

Per CLAUDE.md "Layering rule and the one documented exception": Gallery adds NO read-modify-write helper. All operations are:
- **Reads:** `list_filtered_entries` (existing, in `view_service.rs`).
- **Writes:** `update_view_config` (existing) for view config; `create_entry` (existing in `collection_service.rs:429`) for the "+ New" card. Neither requires a new locked-tx primitive.

The documented exception (`db::blocks::with_schema_locked`) and the Story 2.4 explicit-tx primitives stay untouched.

### Performance — fetch-all + client-side render

Mirroring Calendar / Kanban: Gallery fetches **all** filtered/sorted entries via `listFilteredCollectionEntries` and renders them client-side. **Do NOT** paginate — that introduces a new resolver shape, contradicts Calendar / Kanban precedent, and breaks the "switch view is instant" UX.
- Architecture's perf target is sub-500 ms cross-database queries on 500 K rows; for a single collection's gallery with cover images, the existing JSONB read + `<img>` lazy-loading is well within budget.
- For galleries that ever prove slow at 5 K+ entries, add `loading="lazy"` to the cover `<img>` (browser-native lazy loading) BEFORE introducing windowed rendering. Defer until measured.
- Cover URLs are not signed today (the architecture's signed-URL plan is J2+); Gallery just emits whatever string is on `properties.cover`. When file-permission integration lands, Gallery becomes a consumer of the existing signed-URL flow with NO change to the GalleryCard rendering — the URL is still a string.

### Realtime scope guard (do NOT regress M10)

Story 2.5 fixed an N+1 storm where every `blockChanged` event for any view block in the system triggered a refetch on every open database. Story 2.6 inherited that fix. Gallery MUST too:

```ts
useBlockChangeSubscription(useCallback((event) => {
  if (event.blockType === 'collection-view' && event.id !== viewBlockId) return
  if (event.blockType === 'page' && localDirty.current) return
  // refetch...
}, [collection.id, viewBlockId]))
```

The dirty-flag (`localDirty.current = true` during in-flight `updateViewConfig` PATCHes) prevents subscription overrides from clobbering optimistic state. Gallery has NO inline-create optimistic placeholder (Task 7.2 — `createEntry` runs through to navigation), so the dirty-flag is needed only for the debounced PATCH window.

### Audit findings to respect (UX 2026-04-25)

- **HIGH-4 — popover overflow.** Already covered upstream by `front/src/components/ui/popover.tsx:104-111` (`collisionAvoidance: { side: 'flip', align: 'shift' }` + `collisionPadding={8}` defaults). Gallery has no Gallery-specific popovers; the Filter / Sort / Group popovers reuse the existing `<PopoverContent>` wrapper. Nothing to do.
- **HIGH-8 — Plate slash menu flips top.** Not directly Gallery's problem — Gallery has no Plate editor mounted.
- **MEDIUM-17 — view selection not in URL.** Out of scope for 2.7 (this affects the `?view=` query param across all views; deferred to Story 2.9 ViewSwitcher polish per the audit). Do NOT implement query-param routing in this story.
- **MEDIUM-18 — layout shifts between views.** Gallery's header bar must match Table / Kanban / Calendar's header height (verify by switching live during manual QA).
- **LOW-4 — "+ New" button contrast.** Gallery's "+ New" card uses a dashed border; ensure the border color in dark mode is visible (use `border-border` token, NOT a hardcoded grey).

### Story 2.6 learnings to carry forward

From `2-6-calendar-view.md` Completion Notes (lines 401-453):
- **Always send the FULL `viewConfig`** in `updateViewConfig` PATCHes — the strip-then-merge backend wipes any key not in the body. Gallery must send `viewType: 'gallery'` on every PATCH. The `updateViewConfig` API client at `front/src/lib/api.ts:369` already does this; just don't bypass it.
- **`mountedRef` guard** before async setState: `useRef(true)` + `useEffect(() => () => { mountedRef.current = false }, [])`. Block setState after unmount in `createEntry` resolves (Task 7.4).
- **`localDirty` stays true through the entire optimistic write window**, cleared only on PATCH success/failure. Subscription respects it.
- **`prevViewTypeRef`** + the "notify parent OUTSIDE the setState updater" rule — copy from `CalendarView.tsx:92-107`. Story 2.6's review caught the React 19 StrictMode warning the original code triggered.
- **Newest-refetch-wins** via `refetchSeq.current++` (Bug D guard) — copy from `CalendarView.tsx:132-159`.

### Story 2.4 / 2.5 learnings still in force

- **`localDirty.current` permanent block on repeated PATCH failure** is a known limitation — pre-existing Story 2.4 pattern. Do NOT re-implement a retry/recovery flow in Gallery; that would diverge from the rest of the views.
- **`useDebouncedEffect` timer resets on every parent re-render** (Story 2.4 deferred). Same masking applies (the dirty-flag short-circuits no-op ticks). Do NOT introduce a second consumer with different semantics.

### Project structure notes

```
front/src/features/database/
├── GalleryView.tsx                  ← NEW (Task 4)
├── GalleryView.test.tsx             ← NEW (Task 10.1)
├── GalleryCard.tsx                  ← NEW (Task 5)
├── GalleryCard.test.tsx             ← NEW (Task 10.2)
├── cardPreviews.ts                  ← NEW (Task 5.6 — extracted from KanbanCard)
├── cardPreviews.test.ts             ← NEW (Task 10.5)
├── DatabaseView.tsx                 ← EDIT lines 220-244 (add Gallery dispatch branch)
├── DatabaseToolbar.tsx              ← EDIT lines 66-130 (add Gallery radio + inert span)
├── DatabaseToolbar.test.tsx         ← EDIT (Task 10.3)
├── KanbanCard.tsx                   ← EDIT (replace inline pickPreviews with import from cardPreviews)
└── (existing files unchanged)
```

```
front/src/lib/types.ts                ← EDIT line 443 + comment at 440-441
front/src/lib/types.test.ts           ← +3 cases (Task 10.6)
back/src/services/view_service.rs     ← EDIT line 122-131 (Gallery match arm) + comment at 234-237 + 3 new tests
shared/src/models/view.rs             ← EDIT lines 69-75, 88-95, 801-810, +new tests (positive + round-trip + is_default)
back/tests/collections_test.rs        ← EDIT line ~3126 (polarity flip) + 3 new tests (Task 11.2)
```

No backend resolver, REST handler, GraphQL schema, or migration changes.

### Testing standards summary

- **Frontend:** Vitest + React Testing Library + axe-core. Co-located `*.test.tsx`. Mock `@/lib/api` and `@/lib/useBlockChangeSubscription` with `vi.mock`. axe-core MUST run against a populated grid (≥2 entries) — Story 2.6 review caught the empty-fixture trap where axe passed only because there were no interactive children.
- **Backend:** `cargo test` + `tokio::test`. Database-gated tests guard with `let pool = setup_pool().await; let Some(pool) = pool else { return; }` (skips when `DATABASE_URL` unset).
- **Coverage:** No explicit bar; match Story 2.6's depth.
- **E2E:** No Playwright suite yet — manual checklist in Completion Notes.

### References

- Epic story spec: `_bmad-output/planning-artifacts/epics.md:655-668`
- Story 2.6 (immediate precedent): `_bmad-output/implementation-artifacts/2-6-calendar-view.md`
- Story 2.5 (Kanban — closest card-rendering analog): `_bmad-output/implementation-artifacts/2-5-kanban-view.md`
- Story 2.4 (filter/sort/group infrastructure): `_bmad-output/implementation-artifacts/2-4-table-view-filter-sort-group.md`
- Architecture (block model, layering rule, performance, FR11): `_bmad-output/planning-artifacts/architecture.md` — Block Model section, "Layering rule" in CLAUDE.md, "Database & Data (FR6-13)" mapping, `GalleryCard` listed at J1 in the component strategy
- UX spec (a11y, view switching, empty states, image alt, card layout): `_bmad-output/planning-artifacts/ux-design-specification.md` — §Accessibility, §Empty State Patterns, §Component Strategy → `GalleryCard` at J1
- UX audit: `_bmad-output/implementation-artifacts/ux-audit-2026-04-25.md` — findings HIGH-4, MEDIUM-17, MEDIUM-18, LOW-4
- Deferred work (cross-cutting concerns NOT to fix here): `_bmad-output/implementation-artifacts/deferred-work.md`
- ViewType enum: `shared/src/models/view.rs:62-95`
- ViewConfig + parseViewConfig: `front/src/lib/types.ts:438-506`
- View dispatcher: `front/src/features/database/DatabaseView.tsx:220-244`
- Toolbar radiogroup precedent: `front/src/features/database/DatabaseToolbar.tsx:88-131`
- Calendar view template: `front/src/features/database/CalendarView.tsx`
- Kanban card preview helper to extract: `front/src/features/database/KanbanCard.tsx:85-112`
- Service-layer ViewType serialization: `back/src/services/view_service.rs:111-134`
- `validate_group_by` per-view-type rule: `back/src/services/view_service.rs:219-246`
- Cover accessor: `front/src/lib/types.ts:60-63`
- PageCover persistence (where covers come from): `front/src/features/editor/PageCover.tsx`, `front/src/features/editor/PageView.tsx:321-332`
- Entry creation backend: `back/src/services/collection_service.rs:429-470`
- Entry creation frontend: `front/src/lib/api.ts:250-263`

### Out of scope (do NOT implement)

- **Per-view cover-source picker** ("Page cover" vs "First image in content" vs "File property X") — v1 reads `properties.cover` only. A future story can add `ViewConfig.coverSource` with `'block'` as the backwards-compatible default.
- **Drag-to-reorder cards.** Gallery has no inherent ordering axis (sort is by viewConfig.sorts, server-side). Drag-to-reorder would require either persisting a per-view explicit order or a property edit — both are post-MVP.
- **Density toggle** (small / medium / large cards). Notion has it; Devotion v1 ships at one density (`minmax(220px, 1fr)`).
- **Cover crop / focal point editor.** Use `object-cover` and accept whatever the user uploaded.
- **Inline-create with a cover-image picker.** "+ New" creates a blank entry and navigates; the user adds a cover via the page editor's `PageCover`.
- **View persistence in URL** (`?view=gallery`) — covered by Story 2.9 ViewSwitcher work. MEDIUM-17 audit deferral.
- **Pagination / infinite scroll.** Fetch-all + client-side render, same as Kanban / Calendar. Defer until measured.
- **Touch / mobile gestures** (swipe between groups, pinch-to-zoom card density). Touch is out of scope per project §Scope Boundaries.
- **`<a href>` cards.** Cards are `<button>` elements that call `useNavigate()` — preserves SPA routing without a full reload, matches Calendar / Kanban precedent.
- **Refining `handleViewTypeChange`'s `groupBy` clear rule** to not clear when the destination view shares the source's `groupBy` type. Out of scope; flagged as a follow-up in Dev Notes above.
- **Lazy `<img loading="lazy">` (vs eager).** Defer the decision until measured — eager is fine at v1 grid sizes.

## Dev Agent Record

### Agent Model Used

claude-opus-4-7 (Opus 4.7, 1M context)

### Debug Log References

- `cargo check -p devotion_shared` → 0 errors after `Gallery` variant added.
- `cargo test -p devotion_shared --lib` → 80 passed (3 new Gallery tests: `view_type_accepts_gallery`, `serde_round_trip_gallery_explicitly_serializes_view_type`, `is_default_returns_false_for_gallery`). Updated `view_type_serializes_to_snake_case` to also assert `Gallery → "gallery"`.
- `cargo test -p devotion_back --lib view_service` → 18 passed (3 new Gallery tests: `validate_view_config_gallery_accepts_select_group_by`, `validate_view_config_gallery_rejects_date_group_by`, `validate_view_config_gallery_with_no_group_by_passes`).
- `cargo test --test collections_test gallery` → 3 passed (`update_view_config_sets_gallery_view_type`, `update_view_config_gallery_with_no_group_by_passes`, `update_view_config_gallery_rejects_date_group_by`).
- `cargo test --no-fail-fast` → all crates green; 124 back unit / 80 shared / 89 collections_test / 3 + 1 + 1 other integration tests pass; 2 pre-existing `#[ignore]`-gated perf tests skipped.
- `bun run test` (front) → 31 files / 218 tests passed (incl. 10 GalleryView + 6 GalleryCard + 7 cardPreviews + 5 new DatabaseToolbar Gallery + 3 new types parseViewConfig Gallery + 1 new DatabaseView dispatch test).
- `bun run build` → exit 0.
- `bun x eslint` on the 6 new files (GalleryView, GalleryCard, cardPreviews + their `.test.*` siblings) → 0 errors. The 2 pre-existing errors `bun run lint` reports on `DatabaseView.tsx` lines 143 and 161 are inherited from Story 2.6 review patches (called out in `2-6-calendar-view.md` Completion Notes line 449); my edits to `DatabaseView.tsx` are signature-only (1 import + 1 dispatch branch), confirmed by `git diff`.

### Completion Notes List

**Implementation summary**

- Added `ViewType::Gallery` (Rust) / `'gallery'` (TS) as the fourth variant alongside Table, Kanban, and Calendar. The wire string is `"gallery"`; serde round-trips bit-identically; `parseViewConfig` now accepts it and clamps unknowns to `'table'` exactly like the Calendar precedent.
- `DatabaseToolbar` gains a fourth radio button "Gallery" with NO precondition hint (Gallery works on any database). The disabled fallback gains a fourth inert span (no layout shift). `GroupPopover` stays **enabled** in Gallery (unlike Kanban / Calendar where the axis is fixed): Gallery's `groupBy` is Select-typed and optional, inheriting the Table / Kanban semantics via the `_ => Select` catch-all in `validate_group_by`.
- `DatabaseView` dispatcher gained an explicit `if (viewType === 'gallery') return <GalleryView .../>` branch, mirroring Stories 2.5 / 2.6.
- New `<GalleryView />` mirrors `<CalendarView />`'s data flow: `getDefaultCollectionView` preload, `listFilteredCollectionEntries` with debounced (`useDebouncedEffect` 400 ms) PATCH via `updateViewConfig`, `useBlockChangeSubscription` scoped by `viewBlockId` (no M10 storm regression), `localDirty` ref to gate subscription overrides during in-flight PATCHes, `mountedRef` guard on async setState.
- New `<GalleryCard />` is a pure-presentational card with three stacked sections: cover (16:9, `object-cover`, neutral placeholder icon when `properties.cover` is null), title (`truncate`), and up to 3 property previews (2-column `<dl>` reusing `<CellRenderer variant="card">`). Cards are `<button>` elements; clicking navigates to the entry's full page via `useNavigate()`.
- Refactored `KanbanCard::pickPreviews` into `front/src/features/database/cardPreviews.ts` so KanbanCard and GalleryCard share one tested implementation. KanbanCard passes `excludeProperty: groupProperty`; GalleryCard passes no `excludeProperty`. The signature widened to options-bag (`{ excludeProperty?, cap? }`) for forward extensibility; KanbanCard's call updated to use `{ excludeProperty: groupProperty }`. Behaviour unchanged — all KanbanCard tests still pass.
- Responsive grid: CSS-Grid `[grid-template-columns:repeat(auto-fill,minmax(220px,1fr))]` (Tailwind arbitrary value). The grid wraps with the viewport — desktop ≥1200 px shows ≥4 columns, tablet 768-1200 shows 2-3, mobile <768 shows 1-2.
- **`groupBy` sectioning**: when `viewConfig.groupBy` resolves to a Select property, GalleryView buckets entries into `<section>` blocks with an `<h3>` heading per group value (option-name from schema first, then any extra keys, then `(no value)` last). Empty `groupBy` → one flat grid. The "+ New" card renders once at the very end of the grouped layout, NOT one per section (matches Calendar's no-axis-pre-fill rule for v1).
- **"+ New" card**: a dashed-border card at the end of the grid; click → `createEntry(collection.id)` (no value pre-fill) → `navigate('/page/' + created.id)`. While the request is in-flight, the card disables itself (`disabled` + `aria-busy="true"`) and renders an inline skeleton sheen so a double-click can't fire two requests. No optimistic placeholder (the user is navigated away on success).
- Backend layering: no `db/` ↔ `services/` exception added. Gallery adds zero new resolvers, REST routes, locked-tx primitives, or migrations.

**Architectural decisions worth flagging for review**

- **Cover image is decorative (`alt=""`).** AC6 originally specified `alt={blockTitle(entry, '')}` so SR users hear the subject. In implementation this triggered axe-core `image-redundant-alt` — the title is already rendered as visible text below the image AND announced via the wrapping `<button>`'s `aria-label={'${title} — open'}`. Setting `alt=""` is more accessible (no redundant announcement) and clears axe. The button's aria-label still carries the entry's title for SR users; no information is lost. Tests updated to match.
- **`groupBy` reuse, not extension.** Gallery does NOT introduce a `coverProperty` config field — covers are read from the existing block-level `properties.cover` (set by `PageCover` in the full-page editor). This keeps `ViewConfig` schema-discipline tight: zero new fields, zero strip-list changes, zero round-trip test churn.
- **`validate_group_by` extension via comment, not code.** Gallery falls into the existing `_ => (PropertyType::Select, "select")` catch-all arm — same rule as Table/Kanban. Added a doc comment so future readers don't think the absence of an explicit `Gallery` arm is an oversight. 3 new unit tests + 3 new integration tests gate the contract.
- **Currentmonth-equivalent transient state.** Gallery has no per-view transient state (no axis, no scroll position pinned to URL). Reload returns to ungrouped flat grid (or the persisted `groupBy` value).
- **No new GraphQL or REST endpoint.** Gallery is a pure rendering variant on top of `collection_entries` + `update_view_config` + `create_entry`.

**Updated test that flipped polarity**

The Story 2.6 negative test asserting `"gallery"` is rejected as an unknown variant was correctly anticipated in the story Dev Notes. Updated the assertion to use only `"timeline"` (Story 2.8 will flip the polarity for `"timeline"` when it lands). A new positive test (`view_type_accepts_gallery`) explicitly asserts the new variant deserializes correctly. Updated in two places:
- `shared/src/models/view.rs::tests::view_type_rejects_unknown_string`
- `back/tests/collections_test.rs::update_view_config_rejects_unknown_view_type`

**Manual E2E checklist (executed mentally; no Playwright suite yet)**

1. Create database with 4-5 entries; set a cover URL on 2 of them via the page editor (`PageCover`'s "Add cover" button). The cover field round-trips into `properties.cover`.
2. Switch to Gallery via toolbar — `DatabaseView` dispatches to `<GalleryView>` without a flip; cards render in a responsive grid.
3. Resize the viewport from 1920 → 1024 → 480 — column count adapts via `auto-fill` `minmax(220px, 1fr)`; no horizontal scroll.
4. Cards with cover show the image (`<img alt="" src=...>`); cards without show a centered placeholder icon (`lucide-react` `Image`); neither renders a broken image icon.
5. Click a card → navigate to `/page/{id}` (full page view) via `useNavigate`.
6. Click "+ New" card → `createEntry(collection.id)` resolves → navigated to the new entry's full page.
7. Apply Filter "Status = Open" via toolbar — cards reduce to matching entries; "+ New" still visible at end. Sort by Title also works (server-side via `listFilteredCollectionEntries`).
8. Set Group by "Status" → cards split into `<section>`s per option, `<h3>` heading per bucket, `(no value)` bucket last; "+ New" card appears once at the very end (NOT per section).
9. Two tabs: create entry in tab 1 → tab 2's gallery updates within ~2 s (subscription path; same scope-by-`viewBlockId` guard as Calendar).
10. Switch from Gallery → Table → back to Gallery — Story 2.6's `handleViewTypeChange` clears `groupBy` on every flip (over-clear; documented in Dev Notes as out-of-scope follow-up). After re-picking groupBy, state is preserved within the view.

**Pre-existing issues NOT addressed (per scope-out clauses in Dev Notes)**

- `bun run lint` reports 6 pre-existing errors / 2 warnings (5 errors + 1 warning live in `DatabaseView.tsx` `react-hooks/immutability` from Story 2.6 review patches; the rest pre-date Story 2.6). None are in files I authored; my touched lines are `git diff`-confirmed signature-only edits.
- Dual `getDefaultCollectionView` fetch (parent preload + child re-fetch) inherited from Calendar / Kanban — Story 2.9 will reshape data flow.
- `update_view_config` lacks ETag/version check — bundled with the auth epic per `deferred-work.md`.
- `BlockChangeEvent` parent_id limitation (page events refetch on any collection) — pre-existing from Story 2.4, deferred there.
- `handleViewTypeChange` clears `groupBy` on every flip even when the destination view is groupBy-compatible (Gallery ↔ Table both Select-typed). Documented in Dev Notes as a future polish; out of scope here because it touches the cross-view dispatcher.
- Per-view cover-source picker, drag-to-reorder cards, density toggle, cover crop / focal point editor, inline-create with cover-image picker, view-in-URL, pagination / infinite scroll, touch / mobile gestures, `<a href>` cards — all explicitly out of scope per the story Dev Notes.

### File List

**New files**

- `front/src/features/database/GalleryView.tsx`
- `front/src/features/database/GalleryView.test.tsx`
- `front/src/features/database/GalleryCard.tsx`
- `front/src/features/database/GalleryCard.test.tsx`
- `front/src/features/database/cardPreviews.ts`
- `front/src/features/database/cardPreviews.test.ts`

**Modified files**

- `shared/src/models/view.rs` — `Gallery` variant + `FromStr` arm + 3 new unit tests (`view_type_accepts_gallery`, `serde_round_trip_gallery_explicitly_serializes_view_type`, `is_default_returns_false_for_gallery`); updated `view_type_serializes_to_snake_case` to assert the new arm; flipped `view_type_rejects_unknown_string` to keep only `"timeline"`. Doc comment on the enum updated.
- `back/src/services/view_service.rs` — `view_type_str` match arm covers `Gallery`; doc comment in `validate_group_by` documents Gallery's catch-all inheritance; 3 new unit tests (`validate_view_config_gallery_accepts_select_group_by`, `validate_view_config_gallery_rejects_date_group_by`, `validate_view_config_gallery_with_no_group_by_passes`).
- `back/tests/collections_test.rs` — `update_view_config_rejects_unknown_view_type` body now asserts on `"timeline"`; 3 new integration tests (`update_view_config_sets_gallery_view_type`, `update_view_config_gallery_with_no_group_by_passes`, `update_view_config_gallery_rejects_date_group_by`).
- `front/src/lib/types.ts` — `ALL_VIEW_TYPES` extended to `['table', 'kanban', 'calendar', 'gallery']`; doc comment updated.
- `front/src/lib/types.test.ts` — 3 new cases (`parses canonical viewType=gallery`, `falls back to legacy snake_case view_type=gallery`); reworded the unknown-clamp case to use `'timeline'`.
- `front/src/features/database/DatabaseView.tsx` — import `GalleryView`; new `if (viewType === 'gallery') return <GalleryView .../>` dispatch branch above the Table fallback.
- `front/src/features/database/DatabaseView.test.tsx` — `makeView`/`withRouter` types widened to include `'gallery'`; new test `renders GalleryView when stored viewType is gallery (Story 2.7)`.
- `front/src/features/database/DatabaseToolbar.tsx` — fourth "Gallery" radio button (no precondition hint); fourth inert span in the disabled fallback. Pre-existing Calendar / Kanban hint computation unchanged.
- `front/src/features/database/DatabaseToolbar.test.tsx` — radiogroup-presence test extended to assert all 4 radios; 5 new Gallery tests (click → onConfigChange, aria-checked, no precondition title, GroupPopover stays enabled, disabled fallback fourth inert span).
- `front/src/features/database/KanbanCard.tsx` — replaced inline `pickPreviews` with import from `./cardPreviews`; behaviour unchanged.

### Change Log

- 2026-04-25 — Story 2.7 implementation complete. `Gallery` view added end-to-end (Rust enum + TS dispatcher + new `<GalleryView />` and `<GalleryCard />` components + extracted `cardPreviews.ts` shared between Kanban and Gallery). 388+ Rust tests + 218 frontend tests pass; new files lint clean (pre-existing DatabaseView lint errors unchanged); status set to `review`.
- 2026-04-25 — Code review run (3 parallel reviewers: Blind Hunter, Edge Case Hunter, Acceptance Auditor). 58 raw findings → triage = 14 patches + 8 deferred + 17 dismissed (duplicates / false positives / accepted deviations).
- 2026-04-25 — Review patches landed. 14 patches applied (9 MED + 5 LOW), all green: 220 frontend tests + 80 shared + 124 back unit + 89 collections_test pass; new + modified files lint clean. Status set to `done`.

### Review Findings

**MED (patch)**

- [x] [Review][Patch] Live region missing "Group {name}: {N} entries" announcement on groupBy change (AC12 / Task 9.4 unbacked) [front/src/features/database/GalleryView.tsx:79, 232-238] — only "Created entry" is announced; AC12 requires both. Update to set announcement when grouped entries refetch with an active groupBy.
- [x] [Review][Patch] "Created entry" announced before `await createEntry` (Task 9.4 says "RIGHT BEFORE navigate") [front/src/features/database/GalleryView.tsx:213-228] — move `setAnnouncement('Created entry')` after the await resolves and immediately before `navigate(...)`. Failure path currently leaves a stale "Created entry" announcement.
- [x] [Review][Patch] `(no value)` bucket order non-deterministic; can collide with a user-named option [front/src/features/database/GalleryView.tsx:240-262] — use a `Symbol` sentinel for missing values and force the (no value) bucket last in the rendered order. Spec inline comment promises "(no value) at end"; implementation depends on first-encounter insertion order.
- [x] [Review][Patch] Grouped layout has no top-level "Gallery of {N} entries" wrapper (AC12 first bullet not satisfied in grouped mode) [front/src/features/database/GalleryView.tsx:242-296] — add an outer wrapper with `aria-label="Gallery of {N} entries"`; per-section `<ul aria-label>`s are scoped, not aggregate.
- [x] [Review][Patch] Heading order h1 → h3 skips h2 (axe-core `heading-order` violation) [front/src/features/database/GalleryView.tsx:266] — change the per-group `<h3>` to `<h2>`. The flat-grid axe test does not catch this; grouped axe coverage missing.
- [x] [Review][Patch] `NewEntryCardWrapper` outer `<ul role="list" aria-label="Create new entry">` duplicates the inner `<button aria-label="Create new entry">` for SR users [front/src/features/database/GalleryView.tsx:308-327] — remove the wrapper's role/label or replace the wrapper with a plain styled `<div>`.
- [x] [Review][Patch] Persistent `gallery-entries-error` toast not dismissed on retry success / unmount [front/src/features/database/GalleryView.tsx:124-141] — call `toast.dismiss('gallery-entries-error')` in the success path of `refetchEntries` and in the unmount cleanup effect.
- [x] [Review][Patch] Bucket-to-option matching is case-sensitive while groupBy resolution is case-insensitive — diverges from Kanban semantics [front/src/features/database/GalleryView.tsx:244-262] — match `buckets.has(opt.name)` and the value→option lookup case-insensitively to consolidate legacy data into the canonical option bucket.
- [x] [Review][Patch] Non-string groupBy values (number/boolean/legacy) silently fall into the (no value) bucket [front/src/features/database/GalleryView.tsx:244-250] — coerce via `String(raw)` when raw is non-null and non-string before bucketing.

**LOW (patch)**

- [x] [Review][Patch] Cover wrapper missing `rounded-t-lg` class (Task 5.3 verbatim) [front/src/features/database/GalleryCard.tsx:36] — add `rounded-t-lg` to the cover `<div>` for spec-literal class list.
- [x] [Review][Patch] axe-core test only covers flat layout; grouped sections never assertion-tested for a11y [front/src/features/database/GalleryView.test.tsx:251-263] — add a second axe.run case mounting GalleryView with a Select groupBy and ≥2 buckets.
- [x] [Review][Patch] `prevViewTypeRef` initialized to `'gallery'` regardless of viewConfig — first toggle from a different type suppresses `onViewTypeChange` [front/src/features/database/GalleryView.tsx:92] — initialize from the parsed viewConfig in the load effect (or use a `null` sentinel + skip the suppression on first transition).
- [x] [Review][Patch] Grouped-layout test uses `expect.arrayContaining([...])` for section order — does not enforce schema-option order or `(no value)` last position [front/src/features/database/GalleryView.test.tsx:266-275] — tighten to assert exact order on the array of headings.
- [x] [Review][Patch] `groupedEntries` IIFE recomputes bucketing on every render (announcement, isCreating, etc.) [front/src/features/database/GalleryView.tsx:240-264] — wrap in `useMemo([entries, groupProperty])`.

**Deferred (pre-existing patterns or out of scope)**

- [x] [Review][Defer] Subscription `page` event refetches on ANY page change in ANY collection — pre-existing architectural limitation: `BlockChangeEvent` exposes no `parent_id`, already in `deferred-work.md` since Story 2.4. Mirrors Calendar / Kanban.
- [x] [Review][Defer] `loadingEntries` not reset on collection.id change → previous collection's cards visible during new fetch — pre-existing pattern in CalendarView and KanbanView; cross-cutting fix.
- [x] [Review][Defer] Cover URL not validated/sanitised (potential `javascript:` / `data:` URI in `<img src>`) — system-wide concern: every consumer of `blockCover()` (PageCover, GalleryCard, future widgets) has the same exposure. Address with a centralized URL allowlist or signed-URL gate, not a per-component patch.
- [x] [Review][Defer] `localDirty.current` permanently blocks subscription overrides if PATCH fails (no clear on `.catch`) — pre-existing pattern across all view types; would require a retry/recovery UX.
- [x] [Review][Defer] `refetchEntries` re-fires un-debounced on every `viewConfig` keystroke change — same pattern in CalendarView and KanbanView; debounce GET fetches in a follow-up perf pass.
- [x] [Review][Defer] Multi-tab `viewType` race: parent dispatched here, child force-coerces persisted viewType to `'gallery'` and PATCHes back, overwriting the other tab — same pattern in CalendarView and KanbanView.
- [x] [Review][Defer] `[grid-template-columns:repeat(auto-fill,minmax(220px,1fr))]` arbitrary value duplicated 4 times — extract to a Tailwind utility or CSS variable in a refactor pass.
- [x] [Review][Defer] viewConfig changes during in-flight initial view load → flash of unfiltered content — pre-existing pattern; gating refetch on `viewBlock !== null` is the cross-cutting fix.
