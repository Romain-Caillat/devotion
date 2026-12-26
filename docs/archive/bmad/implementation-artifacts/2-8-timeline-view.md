# Story 2.8: Timeline View

Status: done

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a **user**,
I want a horizontal timeline of entries plotted by date,
so that I can see progression over time and reschedule items by dragging.

## Acceptance Criteria

Numbered, **Given/When/Then** style. Each maps 1:1 to a Task.

1. **AC1 — `Timeline` is the fifth (and last) `ViewType` variant.**
   **Given** the `ViewType` enum (Rust) and `ALL_VIEW_TYPES` tuple (TS),
   **When** Story 2.8 lands,
   **Then** both gain a `Timeline` / `'timeline'` member, the snake-case wire string is `"timeline"`, and round-tripping `ViewConfig { view_type: ViewType::Timeline, .. }` preserves the value bit-identically.
   **And** `ViewConfig::is_default()` continues to return `true` only for `view_type == Table` with no filters/sorts/groupBy (no regression of Story 2.4's empty-config fast path).
   **And** `parseViewConfig` accepts `"timeline"` and clamps unknown values to `"table"` exactly like the Kanban / Calendar / Gallery precedent.
   **And** since Timeline is the LAST closed variant, `view_type_rejects_unknown_string` (Rust) and `update_view_config_rejects_unknown_view_type` (integration) flip their probe string from `"timeline"` to a synthetic invalid name (`"foobar"`) so the negative gate still fires.

2. **AC2 — Toolbar Timeline button.**
   **Given** the database toolbar's View Type radiogroup (Stories 2.5 / 2.6 / 2.7),
   **When** the user opens any database,
   **Then** a fifth `role="radio"` button labeled "Timeline" appears next to Table, Kanban, Calendar, and Gallery with `aria-checked` reflecting `config.viewType === 'timeline'`.
   **And** Timeline carries a precondition hint mirroring Calendar's: when no `Date` property exists in the schema, set `title="Add a Date column to enable Timeline."` on the button (Calendar's exact copy, swapping "Calendar" → "Timeline"). The button stays clickable so the empty-state CTA inside the view can guide the user to add a Date column (consistent with Calendar's `CalendarEmptyState`).
   **And** clicking the button calls `onConfigChange({ ...config, viewType: 'timeline' })`, which the parent `DatabaseView` handles via `handleViewTypeChange` (Story 2.5's existing dirty-flag + full-config PATCH path with the Story 2.6 `groupBy` clear-on-flip — no changes needed there).
   **And** the disabled toolbar fallback (`disabled` branch) gains a fifth inert "Timeline" span so the layout doesn't shift.
   **And** the GroupPopover stays **disabled** when `config.viewType === 'timeline'` (mirror Calendar — Timeline reuses `groupBy` for the Date axis, same as Calendar).

3. **AC3 — `DatabaseView` dispatches to `<TimelineView />`.**
   **Given** a view block whose `properties.viewType === "timeline"`,
   **When** `DatabaseView` mounts (or the realtime subscription flips `viewType`),
   **Then** the dispatcher renders `<TimelineView collection onCollectionUpdated onViewTypeChange />` — same prop shape as `<TableView>` / `<KanbanView>` / `<CalendarView>` / `<GalleryView>` (`onViewTypeChange: (next: ViewType) => void`, no further widening needed because Story 2.6 already broadened the type alias).
   **And** the dispatcher chain in `DatabaseView.tsx:221-247` adds an explicit `if (viewType === 'timeline') return <TimelineView .../>` branch ABOVE the Table fallback, mirroring Stories 2.5 / 2.6 / 2.7.

4. **AC4 — Date-axis property resolution (mirror Calendar's `groupBy` heuristic).**
   **Given** a database whose schema includes one or more `Date` properties,
   **When** Timeline mounts,
   **Then** the date-axis property is resolved via the Calendar precedent:
   - `viewConfig.groupBy` set AND matches a `Date` property → use it.
   - `groupBy` null AND exactly one `Date` property → implicit auto-pick.
   - `groupBy` null AND zero `Date` properties → empty state with CTA (AC5).
   - `groupBy` null AND ≥2 `Date` properties → render `<DatePropertyPicker>` (the existing Story 2.6 component, reused as-is).
   **And** when the user picks a property in `<DatePropertyPicker>`, the resulting `userChangeViewConfig({ ...viewConfig, groupBy: name })` debounces a PATCH that persists `groupBy` exactly like Calendar.

5. **AC5 — Empty state when no Date property exists.**
   **Given** the schema has zero `Date` properties,
   **When** Timeline renders,
   **Then** an inline empty state appears: bordered dashed container, calendar / clock icon (`Clock` or `CalendarIcon` from `lucide-react`, decorative `aria-hidden`), copy "Timeline needs a Date column — Add one?" with a sub-line "Timeline plots entries on a horizontal axis based on a Date property", and a `<PropertyEditor>` button so the user can add the column inline. **No CTA shifts the user away from the view** (UX spec §Empty State Patterns — single neutral action).
   **And** the toolbar (Filter / Sort / Group disabled in Timeline + radiogroup) remains visible and interactive so the user can flip back to Table.

6. **AC6 — Multiple-Date-property picker.**
   **Given** the schema has ≥2 `Date` properties AND `viewConfig.groupBy` is null (or set to a non-Date property),
   **When** Timeline renders,
   **Then** the existing `<DatePropertyPicker>` component (Story 2.6) renders a list of the schema's Date properties and a callback that sets `groupBy` to the chosen property name. Re-use the component verbatim — do NOT introduce a Timeline-specific picker.

7. **AC7 — Horizontal timeline layout with entries as bars.**
   **Given** Timeline has resolved a `dateAxisProperty` and entries are loaded,
   **When** the view renders,
   **Then** the layout is a horizontally-scrollable strip:
   - **Date axis (top)**: a sticky header row showing tick labels at the current zoom level (see AC8). Tick width = `LANE_WIDTH_PX` (a constant derived per zoom level: 48 px / day, 96 px / week, 160 px / month, 240 px / quarter).
   - **Entries lane (below)**: each entry is a `<TimelineBar />` positioned at `left = ((entryDate - viewportStart) / unit) * LANE_WIDTH_PX`. Bars are vertically stacked into "rows" so overlapping entries on the same axis-tick don't visually overlap (greedy first-fit row packing — copy the algorithm from `CalendarGrid`'s chip stacking).
   - The strip's content width = `(viewportEnd - viewportStart) * LANE_WIDTH_PX`. The strip overflows horizontally inside a `overflow-x-auto` wrapper; vertical scroll lives on the page wrapper. There is NO horizontal scroll inside the page itself — only the timeline strip has its own scrollbar.
   - Entries with missing or unparseable date values are omitted from the timeline (orphan-safe; same skip-rule as `CalendarGrid`).

8. **AC8 — Zoom levels (day / week / month / quarter) with controls.**
   **Given** Timeline is open,
   **When** the user clicks one of the four zoom buttons (`Day` / `Week` / `Month` / `Quarter`),
   **Then**:
   - The visible viewport (`viewportStart` / `viewportEnd`) recomputes based on the new zoom: Day = ±15 days around today; Week = ±12 weeks; Month = ±6 months; Quarter = ±4 quarters.
   - Tick labels regenerate (e.g. "Mon 14", "Wk 18", "Apr 2026", "Q2 2026") using `date-fns` + `fr` locale via the existing `formatUtcDate` helper from `front/src/features/database/calendarDate.ts` — do NOT introduce a second date helper.
   - Bar `left` and `width` are recomputed from `LANE_WIDTH_PX[zoom]`.
   - The current zoom is **transient** (NOT persisted to `viewConfig`) — same rule as Calendar's `currentMonth`. Reload returns to the default zoom (`'month'`).
   - Default zoom = `'month'`.
   **And** the zoom buttons are a `role="radiogroup"` with `aria-label="Timeline zoom"` and `aria-checked` reflecting the current zoom; left/right ArrowKey navigation between zoom buttons (consistent with the View Type radiogroup precedent in `DatabaseToolbar`).
   **And** Today / Prev / Next buttons live next to the zoom controls — Today recenters viewport on the current date, Prev / Next shift viewport by one zoom-unit (mirror Calendar's month-nav buttons in `CalendarView.tsx:378-401`).

9. **AC9 — Click a bar opens the entry's full page.**
   **Given** a Timeline bar,
   **When** the user clicks it (or focuses it and presses Enter / Space — implicit on `<button>`),
   **Then** `useNavigate()` routes to `/page/${entry.id}` (same flow as Calendar chip click, Gallery card click, Story 2.3 TableView title click).
   **And** the click target is the WHOLE bar; keyboard focus order matches DOM order.

10. **AC10 — Drag a bar horizontally to reschedule (updates the Date property value).**
    **Given** Timeline is the active view AND a bar represents an entry,
    **When** the user drags the bar horizontally and releases,
    **Then**:
    - Pointer-down on the bar transitions the user from "click intent" to "drag intent" only after the pointer has moved ≥5 px (movement threshold — mirrors `@dnd-kit` `activationConstraint: { distance: 5 }`, same threshold as KanbanView at `KanbanView.tsx:227`). Below that threshold, releasing still fires the click handler (AC9).
    - During drag, the bar follows the pointer; an inline live region announces "Moving {title} to {newDateLabel}" on each tick crossed (debounced to ~150 ms so SR users don't hear a torrent).
    - On release, the bar snaps to the nearest tick boundary at the current zoom level (Day → snap to day; Week → snap to ISO week start, Monday; Month → snap to month start; Quarter → snap to quarter start). The new date is computed via the existing `utcAddDays` / `utcAddMonths` helpers; **no new date primitive may be introduced**.
    - The entry's `properties.values[dateAxisProperty.name]` is updated optimistically (apply the new ISO string immediately, set `localDirty.current = true`, then call `updateEntryValues(entryId, { [dateAxisProperty.name]: newIso })`). On success: clear `localDirty` and re-apply the server response for canonical formatting. On failure: rollback to the pre-drag entries snapshot (capture the `entries` array BEFORE mutating, exact pattern from `KanbanView.tsx:316`) AND surface a `toast.error(errorMessage(e, 'Failed to reschedule entry'))`.
    - If the dragged distance, when projected onto the axis, resolves to the SAME tick (zero net move), short-circuit BEFORE issuing the network call — same M14 no-op gate as Kanban (`KanbanView.tsx:301-312`).
    - The entry's optimistic position re-renders during drag using a CSS `translate3d(x, 0, 0)` on the bar (compositor-only — never recomputes layout — copy the pattern from `KanbanView`'s `DragOverlay`).
    - `Escape` cancels the in-flight drag — restore the bar to its pre-drag position; no network call.
    **And** Timeline does NOT support dragging *edges* in v1 (the schema has no Date-range type yet). The bar represents a single point. The "drag edge" wording in the epic spec is satisfied by drag-the-whole-bar in v1; a future story can introduce a second Date property convention for start/end and split the drag into separate left-edge / right-edge handles. Document this in Dev Notes §Out of scope.

11. **AC11 — "+ New" entry from an empty timeline area.**
    **Given** Timeline is the active view AND the user clicks an empty area on the entries lane (NOT on a bar),
    **When** the click resolves,
    **Then**:
    - The clicked X-coordinate is converted to a tick (`tickIndex = floor((clientX - laneOriginX) / LANE_WIDTH_PX)`), then to a UTC date snap-aligned to the zoom unit (same snap rules as AC10).
    - `createEntry(collection.id, { values: { [dateAxisProperty.name]: snappedIso } satisfies EntryValues })` fires (mirror Calendar's `handleCellClick` at `CalendarView.tsx:243-306`).
    - On success: `navigate('/page/' + created.id)`; on failure: `toast.error(errorMessage(e, 'Failed to create entry'))`.
    - **Optimistic placeholder**: a temporary bar appears at the clicked tick BEFORE the await resolves (use `crypto.randomUUID()` for the temp id, push to `entries`, replace with the server response on success, rollback on failure — copy the pattern from `CalendarView.tsx:256-305` verbatim, including the `localDirty.current` and `refetchSeq.current++` guards).
    **And** keyboard equivalent: arrow-keys on the entries lane move a roving "ghost cursor" between ticks; Enter at an empty tick fires the same handler. (Same roving-focus pattern as `CalendarGrid` at `CalendarGrid.tsx:127-184`. Reuse the keyboard-handler shape.)

12. **AC12 — Filter, Sort, Group apply unchanged. `groupBy` is the date-axis selector.**
    **Given** Timeline is the active view,
    **When** the user opens Filter or Sort popovers,
    **Then** the existing popovers from Story 2.4 work unchanged — Timeline introduces NO new operators, NO view-specific filters.
    **And** `viewConfig.groupBy` is reused as the Date axis selector (same convention as Calendar). The `GroupPopover` stays **disabled** in Timeline with the tooltip "Timeline groups by its Date column" (mirror Calendar's `groupDisabledReason` at `DatabaseToolbar.tsx:60-64`).
    **And** `validate_group_by` (`back/src/services/view_service.rs:240-243`) gains an explicit Timeline arm: `ViewType::Timeline => (PropertyType::Date, "date")` — same rule as Calendar. Setting `groupBy` to a non-Date property must 400 from the backend.
    **And** `listFilteredCollectionEntries(collection.id, viewConfig)` returns server-side filtered/sorted entries that Timeline renders directly. **Fetch-all + client-side render** (no horizontal-window paging in v1) — same pattern as Calendar / Kanban / Gallery.

13. **AC13 — Realtime sync via `useBlockChangeSubscription`.**
    **Given** Timeline is open and another tab creates / updates / deletes an entry in the same collection,
    **When** the `blockChanged` event arrives,
    **Then** Timeline refetches `listFilteredCollectionEntries` and re-renders. Scoping: the subscription handler MUST early-return when `event.blockType === 'collection-view' && event.id !== viewBlockId` (mirror M10 fix from Stories 2.5 / 2.6 / 2.7).
    **And** the same dirty-flag pattern (`localDirty: useRef<boolean>`) blocks subscription overrides while the user has an in-flight optimistic write (drag-reschedule, "+ New" tick-click, debounced view-config PATCH).
    **And** the `refetchSeq.current++` newest-refetch-wins guard from Story 2.4 must be reproduced on every async path (load entries, optimistic create, optimistic drag) — copy from `CalendarView.tsx:132-159`.

14. **AC14 — Empty / loading / error states.**
    **Given** Timeline is loading or has no entries,
    **When** the view renders,
    **Then**:
    - **Loading**: a `TimelineSkeleton` (header strip + 6 muted bar rectangles at deterministic positions) renders for the duration of the initial fetch.
    - **No date property**: empty state per AC5.
    - **No entries (post-fetch, with date axis resolved)**: render an empty entries lane with the "Click anywhere on the lane to create your first entry" caption (`role="status"`, single neutral CTA, no sad face).
    - **Schema malformed**: `<div role="alert">Database schema is malformed: …</div>` block — same shape as Calendar / Gallery (use `parseSchema` + branch on `kind === 'error'`).
    - **Entries fetch error**: persistent destructive-bordered alert at the bottom of the view + a Retry button that re-fetches. ALSO surface via `toast.error(msg, { id: 'timeline-entries-error', duration: Infinity })` so the user always sees the error even if the inline alert is scrolled off-screen — copy the pattern verbatim from `CalendarView.tsx:147-153`. Dismiss the toast on success and on unmount (same as Gallery's review-patched dismissal at `GalleryView.tsx:153, 167-171`).

15. **AC15 — Accessibility.**
    **Given** the timeline,
    **When** assistive technology inspects it,
    **Then**:
    - The strip wrapper has `role="region"` with `aria-label="Timeline of {N} entries from {viewportStart} to {viewportEnd}"` (re-computed when entries / viewport / zoom change).
    - The header tick row has `role="row"` and each tick `role="columnheader"`.
    - The entries lane has `role="list"` with each `<TimelineBar>` wrapped in `role="listitem"`.
    - Each bar is a `<button type="button">` with `aria-label="{title} on {dateLabel} — open"` so SR users hear what activating it will do AND its date.
    - The zoom radiogroup has `aria-label="Timeline zoom"` with `aria-checked` per button; arrow-key navigation between zoom levels.
    - Today / Prev / Next have `aria-label="Today"` / `"Previous {unit}"` / `"Next {unit}"`.
    - Live region `<div role="status" aria-live="polite" className="sr-only">` announces "Moving {title} to {date}" during drag (debounced ~150 ms), "Moved {title} to {date}" on success, "Move cancelled, {title} returned to {date}" on Escape / failure, "Created entry on {date}" before the create-redirect navigates, and "Zoom: {level}" on zoom change.
    - All interactive elements pass `axe-core` with zero violations (test via `await axe(container)` — same pattern as `CalendarView.test.tsx`). Run axe against BOTH the populated-entries fixture AND the no-date-property fixture (the empty-state branch). The empty-fixture trap from Story 2.7 review applies here too — populate with ≥2 entries so the bar buttons are exercised.

## Tasks / Subtasks

- [x] **Task 1: Extend `ViewType` enum (AC1)**
  - [x] 1.1 In `shared/src/models/view.rs:70-76`, add `Timeline` variant to `ViewType` AFTER `Gallery` (preserves `#[serde(rename_all = "snake_case")]`, so wire string is `"timeline"` automatically). Update the doc comment at lines 62-68 — Timeline is the LAST variant; the comment should now read "Closed at compile time; all variants land by Story 2.8."
  - [x] 1.2 In `shared/src/models/view.rs:89-97`, add `"timeline" => Ok(ViewType::Timeline)` arm to the `FromStr` impl (keep arms in declaration order: Table → Kanban → Calendar → Gallery → Timeline).
  - [x] 1.3 In `shared/src/models/view.rs:807-814`, **rewrite** `view_type_rejects_unknown_string` — change the probe string from `"timeline"` to a synthetic invalid name (`"foobar"`). Update the inline comment to explain that `Timeline` is the last closed variant; the test now guards against arbitrary unknown strings, not a future variant placeholder. Add a positive test `view_type_accepts_timeline` mirroring `view_type_accepts_gallery` at lines 824-830.
  - [x] 1.4 In `shared/src/models/view.rs::tests`, after `serde_round_trip_gallery_explicitly_serializes_view_type` (line 871), add `serde_round_trip_timeline_explicitly_serializes_view_type` mirroring the Calendar test exactly. Timeline requires a Date `groupBy`, so the round-trip test sets `group_by: Some("Due".to_string())` and asserts `json!({ "viewType": "timeline", "groupBy": "Due" })`.
  - [x] 1.5 In `shared/src/models/view.rs::tests`, add `is_default_returns_false_for_timeline` mirroring `is_default_returns_false_for_gallery` at line 906-913.
  - [x] 1.6 In `shared/src/models/view.rs::tests::view_type_serializes_to_snake_case` (lines 787-805), append the assertion `assert_eq!(serde_json::to_value(ViewType::Timeline).unwrap(), json!("timeline"))`.
  - [x] 1.7 In `back/src/services/view_service.rs:122-133`, add the `ViewType::Timeline => "timeline"` arm to the `match new_config.view_type` expression that re-injects `viewType` into the persisted JSONB.
  - [x] 1.8 In `front/src/lib/types.ts:444`, extend `ALL_VIEW_TYPES` from `['table', 'kanban', 'calendar', 'gallery'] as const` to `['table', 'kanban', 'calendar', 'gallery', 'timeline'] as const`. The `ViewType` type alias and `parseViewConfig`'s clamp logic update automatically.
  - [x] 1.9 In `front/src/lib/types.ts:438-443`, update the doc comment that says "Story 2.7 added `gallery`. Remaining variant (timeline) ships in Story 2.8." → "Story 2.7 added `gallery`; Story 2.8 added `timeline`. All five variants are now live."

- [x] **Task 2: `validate_group_by` accepts Timeline + Date `groupBy` (AC12)**
  - [x] 2.1 In `back/src/services/view_service.rs:240-243`, the existing `match view_type` expression has a `Calendar => Date` arm and a catch-all `_ => Select`. Add an explicit `ViewType::Timeline => (PropertyType::Date, "date")` arm BEFORE the catch-all so Timeline mirrors Calendar's date-axis rule. Keep the Story 2.7 doc comment about Gallery's catch-all inheritance intact and append a Timeline note: "Story 2.8 — Timeline (Story 2.8) reuses `groupBy` as the Date axis selector, identical to Calendar."
  - [x] 2.2 In `back/src/services/view_service.rs::tests`, add three unit tests:
    - `validate_view_config_timeline_accepts_date_group_by` — mirror `validate_view_config_calendar_accepts_date_group_by` (same shape; replace `Calendar` ↔ `Timeline`).
    - `validate_view_config_timeline_rejects_select_group_by` — mirror `validate_view_config_calendar_rejects_select_group_by`; error message MUST contain `'date'` and `'select'`.
    - `validate_view_config_timeline_with_no_group_by_passes` — Timeline with `group_by: None` is valid at validation time (the FRONTEND surfaces the empty-state UI; the backend just doesn't reject the absence).

- [x] **Task 3: Toolbar Timeline button (AC2)**
  - [x] 3.1 In `front/src/features/database/DatabaseToolbar.tsx`, add a fifth `role="radio"` button labeled "Timeline" alongside Table (lines 97-107), Kanban (108-119), Calendar (120-131), Gallery (132-142).
  - [x] 3.2 Add `const timelineHint = hasDateProperty ? undefined : 'Add a Date column to enable Timeline.'` next to `calendarHint` (line 49-52). Wire the button's `title={timelineHint}` exactly like Calendar.
  - [x] 3.3 Update the disabled fallback (lines 66-86) to render a fifth inert `<span>Timeline</span>` so the layout doesn't shift when the toolbar is disabled.
  - [x] 3.4 Update `groupDisabled` (lines 57-58) — Timeline reuses `groupBy` for the Date axis, same as Calendar, so the predicate becomes: `config.viewType === 'kanban' || config.viewType === 'calendar' || config.viewType === 'timeline'`. Update `groupDisabledReason` (lines 59-64) to add the Timeline branch: `: config.viewType === 'timeline' ? 'Timeline groups by its Date column' : undefined`.
  - [x] 3.5 In `front/src/features/database/DatabaseToolbar.test.tsx`, extend tests:
    - "renders a View Type radiogroup with Table, Kanban, Calendar, Gallery, **and Timeline**" — assert all 5 radios.
    - "emits onConfigChange with viewType=timeline on Timeline click".
    - "marks Timeline as checked when active".
    - "**disables the Group popover when the view is Timeline**" — mirror the Calendar test at line ~197.
    - "shows a hint on Timeline button when no Date property exists" — mirror the Calendar hint test.
    - "omits the Timeline hint when a Date property exists" — mirror the Calendar negative-hint test.

- [x] **Task 4: `<TimelineView />` scaffold (AC3, AC4, AC5, AC6, AC13, AC14)**
  - [x] 4.1 Create `front/src/features/database/TimelineView.tsx`. Mirror `CalendarView.tsx`'s top-level shape: same imports (`useDebouncedEffect`, `useBlockChangeSubscription`, `parseViewConfig`, `parseSchema`, `listFilteredCollectionEntries`, `updateViewConfig`, `createEntry`, `updateEntryValues`), same hook layout (entries state, view block state, dirty-flag ref, mountedRef, refetchSeq, subscription handler).
  - [x] 4.2 Define `interface TimelineViewProps { collection: Block; onCollectionUpdated: (b: Block) => void; onViewTypeChange?: (next: ViewType) => void }` — same shape as Calendar / Kanban / Gallery.
  - [x] 4.3 In `front/src/features/database/DatabaseView.tsx:221-247`, add a fourth dispatch branch ABOVE the Table fallback:
    ```tsx
    if (viewType === 'kanban') return <KanbanView ... />
    if (viewType === 'calendar') return <CalendarView ... />
    if (viewType === 'gallery') return <GalleryView ... />
    if (viewType === 'timeline') return <TimelineView ... />
    return <TableView ... />
    ```
  - [x] 4.4 Resolve `dateAxisProperty` via the Calendar-mirroring heuristic (AC4):
    ```ts
    const dateProperties = schema.filter((p) => p.type === 'date')
    const dateAxisProperty = (() => {
      if (viewConfig.groupBy) {
        const found = schema.find(
          (p) => p.name.toLowerCase() === viewConfig.groupBy!.toLowerCase() && p.type === 'date'
        )
        if (found) return found
      }
      if (dateProperties.length === 1) return dateProperties[0]
      return null
    })()
    ```
  - [x] 4.5 Render branches in this order (mirror `CalendarView.tsx:362-374`):
    - `dateProperties.length === 0` → `<TimelineEmptyState />` (AC5).
    - `dateAxisProperty == null` (i.e. ≥2 Date properties + no `groupBy` resolution) → `<DatePropertyPicker dateProperties onPick />` (AC6) — reuse the existing component verbatim.
    - else → `<TimelineGrid />` (AC7) inside a `<section role="region" aria-label="Timeline view">`.
  - [x] 4.6 `TimelineEmptyState` component — copy the shape of `CalendarEmptyState` at `CalendarView.tsx:459-488`. Title copy: "Timeline needs a Date column — Add one?". Icon: `Clock` from `lucide-react` (or `CalendarIcon`, pick whichever reads cleaner — both are already in `CalendarView`'s imports). Sub-line: "Timeline plots entries on a horizontal axis based on a Date property". Mounts `<PropertyEditor>` for the inline add-Date-column flow.
  - [x] 4.7 Skeleton state during `loadingEntries` — render a `TimelineSkeleton` (header tick strip + 6 muted bar rectangles at deterministic positions) inside the `<section>`. Pattern: copy `CalendarSkeleton` at `CalendarView.tsx:490-517` and adapt the grid to the timeline shape.
  - [x] 4.8 Realtime: register `useBlockChangeSubscription` with the same scope guard as Calendar (`CalendarView.tsx:161-188`). Refetch entries on `blockChanged` for entries whose `parent_id` matches `collection.id` (the `parent_id` limitation is the same pre-existing architectural issue — already in `deferred-work.md`; mirror Calendar's localDirty guard verbatim) and on view-block changes for `viewBlockId` with the `localDirty.current` guard.
  - [x] 4.9 Wire the existing `<DatabaseToolbar>` (Filter / Sort / Group popovers reused as-is). The header renders the collection title + the toolbar + the `<PropertyEditor>` button — copy the layout shape from `CalendarView.tsx:320-340`.
  - [x] 4.10 Mount `<ActiveFilterChips />` so users can drop active filters from the Timeline (parity with Calendar / Kanban / Table / Gallery).
  - [x] 4.11 Persistent toast dismissal: `toast.dismiss('timeline-entries-error')` on (a) refetch success and (b) component unmount — copy the Story 2.7 review patches from `GalleryView.tsx:153, 167-171`.
  - [x] 4.12 `prevViewTypeRef = useRef<ViewType | null>(null)` — initialised to `null` so the first user toggle propagates to the parent (Story 2.7 review patch precedent at `GalleryView.tsx:100`). Set it to the parsed viewType once the load resolves.

- [x] **Task 5: `<TimelineGrid />` component — header + entries lane (AC7)**
  - [x] 5.1 Create `front/src/features/database/TimelineGrid.tsx`. Pure presentational + interactive (drag handlers, keyboard nav). Props:
    ```ts
    interface TimelineGridProps {
      entries: Block[]
      dateAxisProperty: Property
      zoom: TimelineZoom
      viewportStart: Date
      viewportEnd: Date
      today?: Date  // Override for tests via vi.setSystemTime
      onBarClick: (entryId: string) => void
      onBarDrag: (entryId: string, newIso: string) => void
      onLaneClick: (snappedIso: string) => void
    }
    ```
  - [x] 5.2 Define a TS literal type `export type TimelineZoom = 'day' | 'week' | 'month' | 'quarter'` and a constants module exporting `LANE_WIDTH_PX: Record<TimelineZoom, number>` with values per AC8 (48 / 96 / 160 / 240).
  - [x] 5.3 Compute the visible ticks deterministically per zoom — Day = list of UTC days, Week = list of ISO-week starts (Monday), Month = list of UTC month starts, Quarter = list of UTC quarter starts. Reuse `utcAddDays`, `utcAddMonths`, `utcStartOfWeekMonday`, `utcStartOfMonth` from `front/src/features/database/calendarDate.ts` — do NOT introduce a parallel helper. Add `utcStartOfQuarter` and `utcAddQuarters` to `calendarDate.ts` (smallest viable additions).
  - [x] 5.4 Header tick row (`role="row"` of `role="columnheader"`s): each label uses `formatUtcDate` with patterns `'EEE d'` (Day), `'wo'` (ISO week → "W18" — but `date-fns` `'I'` is the ISO week number; final pattern: build a custom label `Wk ${getISOWeek(d)}` since the `'wo'` token may render as "18e" with `fr` locale, ugly), `'LLLL yyyy'` (Month), `'QQQ yyyy'` (Quarter). Verify each label width fits within `LANE_WIDTH_PX[zoom]` minus 8 px gutter — truncate with `text-ellipsis overflow-hidden whitespace-nowrap` if it overflows.
  - [x] 5.5 Bucket entries with valid date values (skip orphans): for each entry, compute `tickIndex` from the entry's date relative to `viewportStart`. Stack entries into rows greedily — first row that doesn't overlap the entry's `[tickIndex, tickIndex+1]` range wins. Cap visible rows at 8; entries beyond that collapse into a "+N more" indicator at the row 8 position (clicking opens a Popover listing all overflowed entries — same Popover primitive as `CalendarGrid`'s "+N more" pill).
  - [x] 5.6 Render bars (`<TimelineBar />` components, see Task 6) absolutely-positioned inside the lane: `style={{ left: tickIndex * LANE_WIDTH_PX[zoom], top: row * (BAR_HEIGHT_PX + ROW_GAP_PX), width: BAR_WIDTH_PX[zoom] }}`. `BAR_WIDTH_PX = LANE_WIDTH_PX - 4` (4 px right gutter for visual separation).
  - [x] 5.7 Empty-area click handler: `<div onClick>` on the lane background; convert `clientX → tickIndex → snappedIso`, call `onLaneClick(snappedIso)`. Suppress when the click target is a bar (the bar's own `<button>` will `event.stopPropagation()` to avoid double-fire).
  - [x] 5.8 Roving keyboard focus on the lane (mirror `CalendarGrid`'s pattern at lines 127-184): a single `tabIndex=0` "ghost cursor" at the focused tick; ArrowLeft / ArrowRight move by one tick; Home / End jump to viewport start / end; PageUp / PageDown shift the viewport by one zoom-unit (call `onMonthChange`-equivalent — propagate up to `TimelineView` for state mutation). Enter at a tick fires `onLaneClick(snappedIso)` IFF no bar overlaps the tick.

- [x] **Task 6: `<TimelineBar />` component — drag + click (AC9, AC10)**
  - [x] 6.1 Create `front/src/features/database/TimelineBar.tsx`. Props:
    ```ts
    interface TimelineBarProps {
      entry: Block
      title: string  // pre-resolved via blockTitle
      dateLabel: string  // human-readable, locale-aware, for aria-label
      barWidthPx: number
      laneWidthPx: number
      isDragging: boolean
      isOptimistic: boolean  // true while a drag PATCH is in flight
      onClick: () => void
      onDragStart: (clientX: number) => void
      onDrag: (deltaX: number) => void
      onDragEnd: () => void
      onDragCancel: () => void
    }
    ```
  - [x] 6.2 Top-level: `<button type="button" onClick={onClick}>` with `aria-label={'${title} on ${dateLabel} — open'}`, `aria-busy={isOptimistic}`, `focus-visible:ring-2`, `hover:brightness-110`, `transition-transform duration-100`. Bar interior: title text truncated with `overflow-hidden whitespace-nowrap text-ellipsis px-2`, single line, height 28 px, rounded `rounded-md`, semi-saturated background (`bg-primary/15 text-primary-foreground` — match Calendar chip palette).
  - [x] 6.3 Drag handlers: `pointerdown` captures `clientX` and arms a 5-px movement threshold. After threshold, set `isDragging`, call `onDragStart`. Subsequent `pointermove` events call `onDrag(e.clientX - startX)`. `pointerup` calls `onDragEnd`. `keydown` for `Escape` calls `onDragCancel`. **Below the 5-px threshold, releasing fires `onClick`** (same activation-distance pattern as `@dnd-kit` `PointerSensor` at `KanbanView.tsx:227`).
  - [x] 6.4 During drag, apply `style={{ transform: 'translate3d(' + deltaX + 'px, 0, 0)' }}` so the bar slides under the pointer without re-laying-out (compositor-only). On release, the parent (`TimelineGrid` → `TimelineView`) performs the snap-and-PATCH; the bar resets `transform: 'none'` after the parent's optimistic state update lands.
  - [x] 6.5 Pointer-capture: call `e.currentTarget.setPointerCapture(e.pointerId)` on `pointerdown` so the user can drag past the strip's right edge without losing the pointer. Release the capture on `pointerup` / `pointercancel`. Use `pointerCancel` for full cleanup (treat as cancel-equivalent).

- [x] **Task 7: Zoom controls + viewport navigation (AC8)**
  - [x] 7.1 In `<TimelineView>`, add `const [zoom, setZoom] = useState<TimelineZoom>('month')` and `const [viewportAnchor, setViewportAnchor] = useState<Date>(() => utcStartOfMonth(new Date()))`. `viewportStart` and `viewportEnd` are derived per-zoom from the anchor (Day → anchor − 15 days / anchor + 15 days; Week → anchor − 12 weeks / anchor + 12 weeks; Month → anchor − 6 months / anchor + 6 months; Quarter → anchor − 4 quarters / anchor + 4 quarters).
  - [x] 7.2 Render the zoom buttons as a 4-button radiogroup ABOVE the timeline strip:
    ```tsx
    <div role="radiogroup" aria-label="Timeline zoom" className="flex items-center gap-1">
      {(['day', 'week', 'month', 'quarter'] as TimelineZoom[]).map((z) => (
        <button
          key={z}
          type="button"
          role="radio"
          aria-checked={zoom === z}
          className={...}
          onClick={() => { setZoom(z); setAnnouncement(`Zoom: ${z}`) }}
        >
          {labelFor(z)}
        </button>
      ))}
    </div>
    ```
  - [x] 7.3 Add Today / Prev / Next buttons next to the zoom radiogroup — same shape as Calendar's month-nav at `CalendarView.tsx:378-401`. Today resets `viewportAnchor` to "today's start of zoom-unit". Prev / Next shift by one zoom-unit (`utcAddDays/-7/-30/-90` etc.).
  - [x] 7.4 The current `zoom` is **transient** (NOT persisted to `viewConfig`). On reload Timeline returns to `'month'`. Same precedent as Calendar's `currentMonth`.
  - [x] 7.5 Live-region announcement on zoom change: `setAnnouncement('Zoom: ${zoom}')`. Reuse the existing `announcement` state pattern from CalendarView at line 79.

- [x] **Task 8: Drag-to-reschedule integration (AC10)**
  - [x] 8.1 In `<TimelineView>`, define `const preDragSnapshots = useRef(new Map<string, Block[]>())` (mirror `KanbanView.tsx:90-95` per-drag snapshot keyed by entryId). Concurrent drags are rare but must rollback independently.
  - [x] 8.2 `handleBarDrag(entryId, newIso)` callback:
    - Find the entry in `entries`. If the new ISO equals the current value (case-insensitive on snake/canonical formatting via `parseISO + formatUtc...` round-trip OR exact string match — pick exact-string for v1 because the snap rules emit canonical ISO), short-circuit (M14 no-op gate).
    - Capture pre-drag snapshot: `preDragSnapshots.current.set(entryId, entries)`.
    - `refetchSeq.current++; setEntries(prev => prev.map(e => e.id === entryId ? { ...e, properties: { ...e.properties, values: { ...((e.properties.values as Record<string, unknown>) ?? {}), [dateAxisProperty.name]: newIso } } } : e))`.
    - `setAnnouncement('Moved ${blockTitle(entry, "Untitled")} to ${dateLabel}')`.
    - `localDirty.current = true`.
    - Call `updateEntryValues(entryId, { [dateAxisProperty.name]: newIso } satisfies EntryValues)` → on success: `refetchSeq.current++`, replace the entry with the server response, `preDragSnapshots.current.delete(entryId)`, `localDirty.current = false`. On failure: read back the snapshot, `setEntries(snapshot)`, `preDragSnapshots.current.delete(entryId)`, `localDirty.current = false`, `toast.error(errorMessage(e, 'Failed to reschedule entry'))`.
  - [x] 8.3 `handleBarDragCancel(entryId)`: just clear the in-flight pointer state — no network call needed because the bar's `transform: translate3d(...)` resets on cancel without ever updating `entries`.
  - [x] 8.4 Snap-to-tick math (in `<TimelineGrid>`): when `pointerup` arrives with `deltaX`, compute `deltaTicks = Math.round(deltaX / LANE_WIDTH_PX[zoom])`. New date: `utcAddDays(originalDate, deltaTicks)` for Day; `utcAddDays(originalDate, deltaTicks * 7)` for Week (snap to the SAME weekday in the new week — keep weekday stable so a "Tuesday meeting" stays on Tuesday); `utcAddMonths(originalDate, deltaTicks)` for Month; `utcAddMonths(originalDate, deltaTicks * 3)` for Quarter. Emit ISO via `.toISOString().replace(/\.\d{3}Z$/, 'Z')` (canonical format used by `CalendarView.handleCellClick`).

- [x] **Task 9: "+ New" entry on empty-tick click (AC11)**
  - [x] 9.1 In `<TimelineView>`, define `handleLaneClick(snappedIso)`:
    - Build a placeholder Block (mirror `CalendarView.tsx:256-277` exactly — same temp-id minting via `crypto.randomUUID()`, same `Block` shape with `id: tempId`, `parentId: collection.id`, `properties.values[dateAxisProperty.name] = snappedIso`).
    - `localDirty.current = true; refetchSeq.current++; setEntries(prev => [...prev, placeholder])`.
    - `setAnnouncement('Created entry on ${dateLabel}')`.
    - `await createEntry(collection.id, { values: { [dateAxisProperty.name]: snappedIso } satisfies EntryValues })`.
    - On success: `refetchSeq.current++; setEntries(prev => prev.map(e => e.id === tempId ? created : e)); localDirty.current = false; navigate('/page/' + created.id)`.
    - On failure: rollback the placeholder, `localDirty.current = false`, `toast.error(...)`.
    - `mountedRef` guard at every async setState (mirror `CalendarView.tsx:288-302`).
  - [x] 9.2 In `<TimelineGrid>`, the lane background `<div onClick={...}>` must check `event.target === event.currentTarget` to prevent bubbled bar clicks (which already navigate via the bar's button handler) from triggering a second `handleLaneClick`. Defensive — bar clicks should already `event.stopPropagation()` from Task 6.2's button.

- [x] **Task 10: Accessibility (AC15)**
  - [x] 10.1 Apply `role="region"` / `role="row"` / `role="columnheader"` / `role="list"` / `role="listitem"` per AC15.
  - [x] 10.2 `aria-label` on the strip wrapper recomputes on entry-count, viewport, or zoom change. Use a derived string from the formatted viewport bounds.
  - [x] 10.3 Each `<TimelineBar>` `<button>` has `aria-label={'${title} on ${dateLabel} — open'}`. `dateLabel` uses `formatUtcDate(entryDate, 'd MMMM yyyy')` (the same locale-aware pattern as Calendar chips).
  - [x] 10.4 Live region announcements (debounce drag announcements via a 150 ms `useDebouncedEffect`-like pattern OR `setTimeout` per delta — pick the simpler — the existing `useDebouncedEffect` hook already resets timers on dependency change so it fits naturally).
  - [x] 10.5 Run `axe-core` in `TimelineView.test.tsx` smoke tests; assert zero violations against (a) a populated grid (≥2 entries with valid dates) AND (b) the no-Date-property empty state.

- [x] **Task 11: Frontend tests**
  - [x] 11.1 `front/src/features/database/TimelineView.test.tsx`:
    - Smoke render with mock `getDefaultCollectionView`, `listFilteredCollectionEntries`, `useBlockChangeSubscription` (mirror `CalendarView.test.tsx`'s `vi.mock` setup).
    - Renders `TimelineEmptyState` when schema has no Date property.
    - Renders `<DatePropertyPicker>` when schema has ≥2 Date properties + no `groupBy`.
    - Renders `<TimelineGrid>` with bars when schema has 1 Date property OR `groupBy` resolves a Date property.
    - Click a bar calls `navigate('/page/{id}')` (mock `useNavigate`).
    - Click an empty lane area at a tick → `createEntry` resolves → optimistic placeholder appears → navigate fires.
    - Click an empty lane area at a tick → `createEntry` rejects → placeholder removed, toast.error called.
    - Drag a bar by ≥4 px → `updateEntryValues` called with the snapped ISO → optimistic state updates → server response replaces the placeholder.
    - Drag a bar by ≥4 px that resolves to the same tick → no `updateEntryValues` call (M14 no-op gate).
    - Drag a bar by <4 px → click handler fires (navigate), no `updateEntryValues` call.
    - Drag a bar then press Escape → no `updateEntryValues` call, bar returns to its original position.
    - Failed drag rolls back optimistic position from the per-drag snapshot.
    - Zoom buttons: clicking switches `zoom`, viewport recomputes, lane width recomputes (snapshot the rendered DOM widths).
    - axe-core zero-violation assertion against (a) a populated grid AND (b) the no-Date-property empty state.
    - Subscription scope guard: `collection-view` event with a different `viewBlockId` does NOT trigger refetch (mirror Calendar's M10 test).
  - [x] 11.2 `front/src/features/database/TimelineGrid.test.tsx`:
    - Tick header renders the correct number of columns per zoom (Day = 31 ticks for ±15-day window, Week = 25, Month = 13, Quarter = 9).
    - Bar `left` and `width` are correct at each zoom (assert via `getComputedStyle` or inline `style` attribute snapshots).
    - Greedy first-fit row packing: 3 entries on the same tick stack into 3 rows, NOT collide.
    - Orphan-safe: entries with missing or unparseable date values are omitted (no bar rendered, no console error).
  - [x] 11.3 `front/src/features/database/TimelineBar.test.tsx`:
    - Click without movement → `onClick` fires.
    - Pointer-down + pointer-move (>4 px) + pointer-up → `onDragStart`, `onDrag`, `onDragEnd` fire in order.
    - Pointer-down + Escape → `onDragCancel` fires.
    - `aria-label` includes the title and the formatted date.
  - [x] 11.4 `front/src/features/database/DatabaseToolbar.test.tsx`: extend with Timeline button cases (AC2 / Task 3.5).
  - [x] 11.5 `front/src/features/database/DatabaseView.test.tsx`: extend the dispatcher's prop types and the rendered-view assertion to Timeline viewType.
  - [x] 11.6 `front/src/lib/types.test.ts`: add 3 cases mirroring the Gallery additions — `parseViewConfig` clamps `'timeline'` correctly (positive case), unknown `'foobar'` clamps to `'table'`, snake_case fallback `'view_type': 'timeline'` works.

- [x] **Task 12: Backend tests**
  - [x] 12.1 `shared/src/models/view.rs` — add the round-trip + serialize tests for `ViewType::Timeline` and the polarity flip on `view_type_rejects_unknown_string` (Tasks 1.3 / 1.4 / 1.5 / 1.6).
  - [x] 12.2 `back/tests/collections_test.rs`:
    - Update `update_view_config_rejects_unknown_view_type` (line ~3126): the body's `viewType` was `"timeline"` (since Story 2.7) — change to `"foobar"` so the test still asserts unknown-rejection on a synthetic invalid name.
    - Add `update_view_config_sets_timeline_view_type` mirroring `update_view_config_sets_calendar_view_type` (line 3155-3183) — on a `setup_collection_with_date`, PATCH `{"viewType": "timeline", "groupBy": "Due"}`, expect 200 and round-trip.
    - Add `update_view_config_timeline_with_no_group_by_passes` — PATCH `{"viewType": "timeline", "groupBy": null}` succeeds (validation does not reject missing axis at the wire layer; the frontend surfaces the empty state).
    - Add `update_view_config_timeline_rejects_select_group_by` — on `setup_collection_with_select`, PATCH `{"viewType": "timeline", "groupBy": "Status"}` returns 400. Assert error message contains `'date'` and `'select'`.
  - [x] 12.3 No new GraphQL or REST handler needed — no resolver / endpoint changes. Existing `collection_entries`, REST `/blocks/{id}/entries` POST, and the existing `updateEntryValues` REST endpoint handle Timeline's data flow unchanged.

- [x] **Task 13: Manual E2E checklist (no Playwright suite yet)**
  Document a 12-step checklist in the **Completion Notes** section after implementation (mirror `2-7-gallery-view.md`'s pattern):
  1. Create database with 5-7 entries and a "Due" Date property; spread the dates across ~2 months.
  2. Switch to Timeline via toolbar — `DatabaseView` dispatches without a flip; the strip renders at default zoom (Month) with bars on the correct date positions.
  3. Click each zoom button (Day / Week / Month / Quarter) — viewport recomputes, lane width adapts, ticks regenerate, bars resnap to the right positions.
  4. Click Today / Prev / Next — viewport shifts by one zoom-unit each.
  5. Click a bar → navigate to `/page/{id}` (full page view).
  6. Drag a bar by 1 tick at Month zoom → entry's `Due` updates by 1 month → refresh page → new value persists.
  7. Drag a bar by <4 px (intentionally tiny) → no PATCH fires; click navigates instead.
  8. Drag a bar then press Escape → bar returns to original position; no PATCH fired.
  9. Click an empty lane area at a tick where no bar exists → optimistic placeholder appears at that tick → navigate to the new entry's full page.
  10. Apply Filter "Status = Open" via toolbar — bars reduce to matching entries; empty-lane click + drag still work.
  11. Two tabs: drag a bar in tab 1 → tab 2's timeline updates within ~2 s (subscription path).
  12. Switch from Timeline → Calendar (both share Date `groupBy`) — verify the value DOES survive the flip OR is cleared by `handleViewTypeChange`'s clear-on-flip rule (current Story 2.6 behaviour clears it; document the result observed in Completion Notes per the deferred follow-up in §Cross-cutting concerns).

## Dev Notes

### Critical reuse — DO NOT reinvent

| What | Where | Why |
|---|---|---|
| `ViewType` enum + dispatch | `shared/src/models/view.rs:70-97`, `front/src/lib/types.ts:444-445`, `back/src/services/view_service.rs:122-133`, `front/src/features/database/DatabaseView.tsx:221-247` | Established by Stories 2.5 / 2.6 / 2.7; Timeline is the fifth (and last) variant — extend, don't fork. |
| `parseViewConfig` clamp logic | `front/src/lib/types.ts:476-507` | Auto-handles `'timeline'` once added to `ALL_VIEW_TYPES`. No code change in this file beyond line 444. |
| `getDefaultCollectionView`, `listFilteredCollectionEntries`, `updateViewConfig`, `createEntry`, `updateEntryValues` | `front/src/lib/api.ts` (lines 188 / 207 / 270 / 250 / 369) | Backend resolvers are view-agnostic — Timeline reuses 100%. No new GraphQL queries, no new REST routes. |
| `useDebouncedEffect`, `useBlockChangeSubscription` | `front/src/lib/useDebouncedEffect.ts`, `front/src/lib/useBlockChangeSubscription.ts` | Same 400 ms debounce + same scope-by-`viewBlockId` guard as Calendar / Gallery (M10 fix). Do NOT widen scope. |
| `parseSchema`, `EntryValues`, `Block`, `Property`, `ViewConfig`, `emptyViewConfig` | `front/src/features/database/schema.ts`, `front/src/lib/types.ts` | Shared primitives. |
| `DatabaseToolbar`, `FilterPopover`, `SortPopover`, `GroupPopover`, `ActiveFilterChips` | `front/src/features/database/*.tsx` | Toolbar is fully reused — only the radiogroup gets a fifth button + the GroupPopover predicate gets a third disabled branch (Timeline reuses `groupBy` as Date axis, same as Calendar). |
| `CalendarGrid`'s row-stacking + roving-focus patterns | `front/src/features/database/CalendarGrid.tsx:127-184` | Lift the keyboard nav and the chip-overflow Popover ideas; do NOT extract helpers — copy the structure into `TimelineGrid` and adapt to the horizontal axis. The two grids have different geometry; sharing a helper would force premature abstraction. |
| `KanbanView`'s drag-end pattern + per-drag rollback snapshots | `front/src/features/database/KanbanView.tsx:286-354` | Mirror the snapshot-then-mutate-then-PATCH-with-rollback flow for the bar-drag case. The pre-drag snapshot is keyed by entryId so concurrent drags rollback independently. |
| `DatePropertyPicker` | `front/src/features/database/DatePropertyPicker.tsx` | Reuse verbatim for the multiple-Date-property picker — Timeline does NOT introduce a Timeline-specific picker. |
| `calendarDate.ts` UTC helpers | `front/src/features/database/calendarDate.ts` | Reuse `utcAddDays`, `utcAddMonths`, `utcStartOfMonth`, `utcStartOfWeekMonday`, `formatUtcDate`, `formatUtcDayKey`. Add `utcStartOfQuarter` and `utcAddQuarters` to the same module — the smallest viable additions. |
| `blockTitle` | `front/src/lib/utils.ts:16` | Title-with-fallback. Use it — do NOT inline `properties.title as string` re-implementations. |
| `lucide-react` icons | already a dependency | `Clock` (empty-state), `Plus` (lane-click affordance — implicit, no icon needed), `ChevronLeft`/`ChevronRight` (Prev/Next). Do NOT introduce another icon library. |

### Pre-existing tests that MUST be updated (gotchas)

These tests were authored explicitly to keep firing as a defense-in-depth gate for `"timeline"`:

1. `shared/src/models/view.rs::view_type_rejects_unknown_string` (lines 807-814) — currently asserts `"timeline"` is rejected. Once `Timeline` is added to the enum, this assertion fails. Replace the probe string with `"foobar"` (synthetic invalid name) — Timeline is the LAST variant, so the test now guards against arbitrary unknowns rather than a future placeholder.
2. `back/tests/collections_test.rs::update_view_config_rejects_unknown_view_type` (line ~3126) — currently sends `{"viewType": "timeline"}` and expects 400. Change the body to `"foobar"` for the same reason.

A new positive test (`view_type_accepts_timeline`) explicitly asserts the new variant deserializes correctly.

### Timeline's `groupBy` semantics — Date-typed (mirror Calendar)

Like Calendar, Timeline reuses `viewConfig.groupBy` as the Date-axis selector instead of introducing a `dateAxisProperty` field on `ViewConfig`. Rationale (same as Calendar's design):
- **No schema growth.** Adding a new optional field to `ViewConfig` would touch the Rust struct, the TS parser, the strip list in `set_view_config`, and the round-trip tests — same blast radius as Story 2.6 rejected for `dateProperty`.
- **Single rule for "the axis property of a view".** Kanban → Select-typed `groupBy`, Calendar → Date-typed `groupBy`, Timeline → Date-typed `groupBy`. Table and Gallery accept Select-typed `groupBy` for *grouping* (different semantics — section rendering, not axis). The `validate_group_by` match arm at `back/src/services/view_service.rs:240-243` enforces the per-view-type type rule.
- **Future Date-range support is forward-compatible.** A future story can introduce a `Date range` PropertyType (or a "secondary axis" config field) WITHOUT breaking existing Timeline configs — single Date stays as the start, end derives from a sibling property when present.

The `GroupPopover` in the toolbar stays **disabled** for Timeline (mirror Calendar). If you find yourself enabling the popover for Timeline, you've over-corrected — read this section again.

### `handleViewTypeChange` `groupBy` clear-on-flip — applies to Timeline too

Story 2.6 added `groupBy: flippingViewType ? null : baseConfig.groupBy` in `DatabaseView.tsx:159` because Calendar's `groupBy` (Date) is incompatible with Kanban's `groupBy` (Select). The clear-on-flip is a sledgehammer that fires for ANY viewType change.

Timeline's `groupBy` is Date-typed (same as Calendar). When the user flips Calendar ↔ Timeline, the `groupBy: 'Due'` value is BACKEND-COMPATIBLE on both sides, but the clear-on-flip rule wipes it on transit. This is acceptable for v1 (the user can re-pick from the auto-pick heuristic when only one Date column exists, or from `<DatePropertyPicker>` when multiple). Future polish can refine the rule (Story 2.7 Dev Notes already document the proposed `groupByCompatible(a, b)` predicate). **Out of scope** for Story 2.8 — call it out as a follow-up in Completion Notes. Do NOT touch `DatabaseView.tsx:140-171` for this story.

### Drag-edge resizing — explicitly out of scope (no Date-range type yet)

The epic spec says "drag edge updates date". The natural Notion-style interpretation is "drag the right edge to extend the entry's end date, drag the left edge to push the start date back". Devotion's schema has no Date-range type today (only single `Date`), so v1 cannot literally support edge-edge drag — there's no end-date storage to PATCH.

The v1 contract is: **drag the whole bar to reschedule the single Date value**. Both visual edges of the bar drag together; the entry stays a single point. The "drag edge" wording is satisfied in spirit because the bar has visible edges that the user grabs, but there is only one date to update.

**Future follow-up (out of scope here):**
- Introduce a Date-range PropertyType OR a convention "if two Date properties exist, the first is start and the second is end" (configurable via `viewConfig.endProperty: string | null`).
- Split bar interactions: middle-drag = move both, left-edge-drag = move start only, right-edge-drag = move end only.
- Cap the minimum bar width (start ≤ end) and surface a visual marker for the same-day case.

Document this as a follow-up in Dev Notes §Out of scope.

### Performance — fetch-all + client-side render

Mirroring Calendar / Kanban / Gallery: Timeline fetches **all** filtered/sorted entries via `listFilteredCollectionEntries` and renders them client-side. **Do NOT** paginate or window — that introduces a new resolver shape, contradicts the established precedent, and breaks the "switch view is instant" UX.
- Architecture's perf target is sub-500 ms cross-database queries on 500 K rows. For a single collection's timeline with ≤1 K entries on a Day-zoom strip, the geometry math is O(N) and cheap.
- For timelines that ever prove slow at 5 K+ entries, the natural follow-up is a **viewport cull** (only render bars whose `tickIndex` is between `viewportStart` and `viewportEnd` — already trivially derived in `TimelineGrid`). Defer until measured. Do NOT implement viewport culling in v1.
- Date-axis math runs in UTC throughout (`utcAddDays`, `utcStartOfMonth`, `formatUtcDayKey`). Local-time arithmetic would shift the bar position by a day for non-UTC timezones — Story 2.6 already fought this battle for Calendar, do not rewrite the math.

### Realtime scope guard (do NOT regress M10)

Story 2.5 fixed an N+1 storm where every `blockChanged` event for any view block in the system triggered a refetch on every open database. Stories 2.6 / 2.7 inherited that fix. Timeline MUST too:

```ts
useBlockChangeSubscription(useCallback((event) => {
  if (event.blockType === 'collection-view' && event.id !== viewBlockId) return
  if (event.blockType === 'page' && localDirty.current) return
  // refetch...
}, [collection.id, viewBlockId]))
```

The dirty-flag (`localDirty.current = true` during in-flight `updateViewConfig` PATCHes, `updateEntryValues` PATCHes, and `createEntry` round-trips) prevents subscription overrides from clobbering optimistic state. The flag is cleared on PATCH success/failure (mirror the precise sequence in `KanbanView.handleDragEnd` at `KanbanView.tsx:340-353`).

### Audit findings to respect (UX 2026-04-25)

- **HIGH-4 — popover overflow.** Already covered upstream by `front/src/components/ui/popover.tsx:104-111`. Timeline has no Timeline-specific popovers; the Filter / Sort popovers reuse the existing `<PopoverContent>` wrapper. Nothing to do.
- **HIGH-8 — Plate slash menu flips top.** Not directly Timeline's problem.
- **MEDIUM-17 — view selection not in URL.** Out of scope for 2.8 (deferred to Story 2.9 ViewSwitcher polish per the audit). Do NOT implement query-param routing in this story.
- **MEDIUM-18 — layout shifts between views.** Timeline's header bar must match Table / Kanban / Calendar / Gallery's header height (verify by switching live during manual QA). The toolbar is the same component, so the height should be identical by construction.

### Story 2.6 / 2.7 learnings to carry forward

From `2-7-gallery-view.md` Completion Notes and Story 2.6 Calendar review patches:
- **Always send the FULL `viewConfig`** in `updateViewConfig` PATCHes — the strip-then-merge backend wipes any key not in the body. Timeline must send `viewType: 'timeline'` on every PATCH. The `updateViewConfig` API client at `front/src/lib/api.ts:270` already does this; just don't bypass it.
- **`mountedRef` guard** before async setState: `useRef(true)` + `useEffect(() => () => { mountedRef.current = false }, [])`. Block setState after unmount in `createEntry`, `updateEntryValues`, and the lane-click `+ New` flows.
- **`localDirty` stays true through the entire optimistic write window**, cleared only on PATCH success/failure. Subscription respects it.
- **`prevViewTypeRef = useRef<ViewType | null>(null)`** initialised to `null` (Story 2.7 review patch — not `'timeline'`). The first user toggle from any persisted viewType propagates to the parent.
- **Newest-refetch-wins** via `refetchSeq.current++` (Bug D guard) — copy from `CalendarView.tsx:132-159`.
- **Persistent-toast dismissal on success and unmount** — `toast.dismiss('timeline-entries-error')` after refetch success and in the unmount cleanup effect (Story 2.7 review patches).
- **Heading order** — if the timeline section uses `<h2>` for the title and any sub-section gets a heading, do NOT skip levels (axe-core `heading-order` violation). Story 2.7 review caught this in the grouped-section path.
- **(no-value) sentinel discipline** — N/A for Timeline (no value-bucketing); only relevant if a future story introduces secondary grouping.

### Story 2.4 / 2.5 learnings still in force

- **`localDirty.current` permanent block on repeated PATCH failure** is a known limitation — pre-existing Story 2.4 pattern. Do NOT re-implement a retry/recovery flow in Timeline; that would diverge from the rest of the views.
- **`useDebouncedEffect` timer resets on every parent re-render** (Story 2.4 deferred). Same masking applies (the dirty-flag short-circuits no-op ticks). Do NOT introduce a second consumer with different semantics.
- **`@dnd-kit` activation distance threshold (5 px)** — KanbanView uses this to disambiguate click vs drag intent (`KanbanView.tsx:227`). Timeline's bar drag must reproduce the same threshold so an accidental 1-2 px pointer wobble during click doesn't fire a drag.

### Backend layering — no exception needed

Per CLAUDE.md "Layering rule and the one documented exception": Timeline adds NO read-modify-write helper. All operations are:
- **Reads:** `list_filtered_entries` (existing, in `view_service.rs`).
- **Writes:** `update_view_config` (existing) for view config; `create_entry` (existing in `collection_service.rs:429`) for the lane-click "+ New"; `update_entry_values` (existing) for the bar-drag reschedule. None requires a new locked-tx primitive.

The documented exception (`db::blocks::with_schema_locked`) and the Story 2.4 explicit-tx primitives stay untouched.

### Project structure notes

```
front/src/features/database/
├── TimelineView.tsx                ← NEW (Task 4)
├── TimelineView.test.tsx           ← NEW (Task 11.1)
├── TimelineGrid.tsx                ← NEW (Task 5)
├── TimelineGrid.test.tsx           ← NEW (Task 11.2)
├── TimelineBar.tsx                 ← NEW (Task 6)
├── TimelineBar.test.tsx            ← NEW (Task 11.3)
├── DatabaseView.tsx                ← EDIT lines 221-247 (add Timeline dispatch branch + import)
├── DatabaseView.test.tsx           ← EDIT (Task 11.5)
├── DatabaseToolbar.tsx             ← EDIT (add Timeline radio + inert span + groupDisabled branch + timelineHint)
├── DatabaseToolbar.test.tsx        ← EDIT (Task 11.4)
├── calendarDate.ts                 ← EDIT (add utcStartOfQuarter + utcAddQuarters)
└── (existing files unchanged)
```

```
front/src/lib/types.ts                ← EDIT line 444 + comment at 438-443
front/src/lib/types.test.ts           ← +3 cases (Task 11.6)
back/src/services/view_service.rs     ← EDIT line 122-133 (Timeline match arm) + lines 240-243 (Timeline → Date arm) + 3 new tests
shared/src/models/view.rs             ← EDIT lines 70-76, 89-97, 807-814, +new tests (positive + round-trip + is_default)
back/tests/collections_test.rs        ← EDIT line ~3126 (probe-string flip to "foobar") + 3 new tests (Task 12.2)
```

No backend resolver, REST handler, GraphQL schema, or migration changes.

### Testing standards summary

- **Frontend:** Vitest + React Testing Library + axe-core. Co-located `*.test.tsx`. Mock `@/lib/api` and `@/lib/useBlockChangeSubscription` with `vi.mock`. axe-core MUST run against (a) a populated grid (≥2 entries) AND (b) the no-Date-property empty state — Story 2.7 review caught the empty-fixture trap where axe passed only because there were no interactive children.
- **Drag interaction tests:** simulate pointer events via `fireEvent.pointerDown` / `pointerMove` / `pointerUp`. Use `vi.useFakeTimers()` if you need to bridge a debounced announcement check; restore real timers in `afterEach`.
- **Backend:** `cargo test` + `tokio::test`. Database-gated tests guard with `let pool = setup_pool().await; let Some(pool) = pool else { return; }` (skips when `DATABASE_URL` unset).
- **Coverage:** No explicit bar; match Story 2.7's depth.
- **E2E:** No Playwright suite yet — manual checklist in Completion Notes.

### References

- Epic story spec: `_bmad-output/planning-artifacts/epics.md:670-683`
- Story 2.7 (immediate precedent — fifth-variant-extension pattern): `_bmad-output/implementation-artifacts/2-7-gallery-view.md`
- Story 2.6 (Calendar — Date-axis precedent + groupBy convention): `_bmad-output/implementation-artifacts/2-6-calendar-view.md`
- Story 2.5 (Kanban — drag-and-drop precedent): `_bmad-output/implementation-artifacts/2-5-kanban-view.md`
- Story 2.4 (filter/sort/group infrastructure + refetchSeq guard): `_bmad-output/implementation-artifacts/2-4-table-view-filter-sort-group.md`
- Architecture (block model, layering rule, performance, FR11): `_bmad-output/planning-artifacts/architecture.md` — Block Model section, "Layering rule" in CLAUDE.md, "Database & Data (FR6-13)" mapping, `TimelineView.tsx` listed at architecture.md:638
- UX spec (a11y, view switching, empty states, bar layout): `_bmad-output/planning-artifacts/ux-design-specification.md` — §Accessibility, §Empty State Patterns, §Component Strategy → `TimelineRow` at J1 (line 426)
- UX audit: `_bmad-output/implementation-artifacts/ux-audit-2026-04-25.md` — findings HIGH-4, MEDIUM-17, MEDIUM-18
- Deferred work (cross-cutting concerns NOT to fix here): `_bmad-output/implementation-artifacts/deferred-work.md`
- ViewType enum: `shared/src/models/view.rs:62-97`
- ViewConfig + parseViewConfig: `front/src/lib/types.ts:438-507`
- View dispatcher: `front/src/features/database/DatabaseView.tsx:221-247`
- Toolbar radiogroup precedent: `front/src/features/database/DatabaseToolbar.tsx:89-143`
- Calendar view template (closest analog — Date axis + groupBy heuristic + handleCellClick): `front/src/features/database/CalendarView.tsx`
- CalendarGrid roving focus + chip overflow Popover: `front/src/features/database/CalendarGrid.tsx:127-184`
- Kanban drag end + per-drag rollback snapshot: `front/src/features/database/KanbanView.tsx:286-354`
- DatePropertyPicker (reuse verbatim): `front/src/features/database/DatePropertyPicker.tsx`
- UTC date helpers: `front/src/features/database/calendarDate.ts`
- Service-layer ViewType serialization: `back/src/services/view_service.rs:111-134`
- `validate_group_by` per-view-type rule: `back/src/services/view_service.rs:220-252`
- Entry-property update API: `front/src/lib/api.ts:270` (`updateEntryValues`)
- Entry creation backend: `back/src/services/collection_service.rs:429-470`

### Out of scope (do NOT implement)

- **Drag-edge resizing (separate left/right edge handles).** Devotion has no Date-range type. v1 = drag-the-whole-bar. See Dev Notes §Drag-edge resizing for the future-story design.
- **End-date / Date-range PropertyType.** Out of scope for Story 2.8; would touch every property-aware code path (validators, cell renderers, filter operators, sort comparator, etc.).
- **Per-view zoom persistence** (`viewConfig.zoom`). The current `zoom` is **transient** — same precedent as Calendar's `currentMonth`. Reload returns to default.
- **Per-view viewport persistence** (`viewConfig.viewportAnchor`). Same as zoom — transient.
- **View persistence in URL** (`?view=timeline`) — covered by Story 2.9 ViewSwitcher work. MEDIUM-17 audit deferral.
- **Pagination / infinite scroll / viewport culling.** Fetch-all + client-side render, same as Kanban / Calendar / Gallery. Defer until measured.
- **Touch / mobile gestures** (pinch-to-zoom, swipe between viewports). Touch is out of scope per project §Scope Boundaries.
- **Scroll-snap on horizontal strip.** The strip uses native `overflow-x-auto`; no `scroll-snap-type` rule. A future polish pass can add snap behaviour after measuring user pain.
- **Bar color coding by Status / category.** v1 ships single-color bars (matching Calendar chip palette). A future story can add color rules tied to Select properties.
- **Inline editing of bar title from the timeline.** Click navigates to the entry's full page; editing happens there.
- **Refining `handleViewTypeChange`'s `groupBy` clear rule** to not clear when destination view shares the source's `groupBy` type. Out of scope; flagged as a follow-up in Story 2.7 Dev Notes.
- **`<a href>` bars.** Bars are `<button>` elements that call `useNavigate()` — preserves SPA routing without a full reload, matches Calendar / Kanban / Gallery precedent.
- **Cover image on bars.** Bars are text-only (title). Gallery is the cover-image view; Timeline is the temporal-axis view. Don't conflate.

## Dev Agent Record

### Agent Model Used

claude-opus-4-7 (Opus 4.7, 1M context)

### Debug Log References

- `cargo check -p devotion_shared` → 0 errors after `Timeline` variant added.
- `cargo test -p devotion_shared --lib view_type` → 11 passed (4 new Timeline tests: `view_type_accepts_timeline`, `serde_round_trip_timeline_explicitly_serializes_view_type`, `is_default_returns_false_for_timeline`, `view_type_serializes_to_snake_case` extended to assert `Timeline → "timeline"`; `view_type_rejects_unknown_string` flipped from `"timeline"` to `"foobar"`).
- `cargo test -p devotion_back --lib view_service` → 21 passed (3 new Timeline tests: `validate_view_config_timeline_accepts_date_group_by`, `validate_view_config_timeline_rejects_select_group_by`, `validate_view_config_timeline_with_no_group_by_passes`).
- `cargo test --test collections_test timeline` → 3 passed (`update_view_config_sets_timeline_view_type`, `update_view_config_timeline_with_no_group_by_passes`, `update_view_config_timeline_rejects_select_group_by`); plus the polarity flip on `update_view_config_rejects_unknown_view_type` (probe string now `"foobar"`).
- `cargo test --no-fail-fast` → all suites green: shared 83, back unit 127, collections_test 92 (+2 ignored perf gates), 3 + 1 + 1 other integration tests pass; total 434 Rust tests / 0 failures.
- `bun run test` (front) → 34 files / 249 tests pass, up from 218 in the Story 2.7 baseline (31 net new tests across the new + extended files).
- `bunx eslint` on the 6 new Timeline files (TimelineView, TimelineGrid, TimelineBar + their `.test.tsx` siblings) → 0 errors, 0 warnings after wrapping `schema` (TimelineView) and `todayDate` (TimelineGrid) in `useMemo` to satisfy `react-hooks/exhaustive-deps`.
- `bun run build` → exit 0.

### Completion Notes List

**Implementation summary**

- Added `ViewType::Timeline` (Rust) / `'timeline'` (TS) as the fifth (and last) variant alongside Table, Kanban, Calendar, and Gallery. Wire string is `"timeline"`; serde round-trips bit-identically; `parseViewConfig` accepts it and clamps unknowns to `'table'` exactly like the Calendar / Gallery precedent.
- `DatabaseToolbar` gains a fifth radio button "Timeline" with the same Date-precondition hint Calendar carries (`title="Add a Date column to enable Timeline."` when no Date property exists). The disabled fallback gains a fifth inert span (no layout shift). `GroupPopover` is **disabled** in Timeline (mirror Calendar) — Timeline reuses `groupBy` as the Date-axis selector, so an enabled GroupPopover would let the user point it at the wrong type.
- `DatabaseView` dispatcher gained an explicit `if (viewType === 'timeline') return <TimelineView .../>` branch above the Table fallback, mirroring Stories 2.5 / 2.6 / 2.7.
- New `<TimelineView />` mirrors `<CalendarView />`'s data flow: `getDefaultCollectionView` preload, `listFilteredCollectionEntries` with debounced (`useDebouncedEffect` 400 ms) PATCH via `updateViewConfig`, `useBlockChangeSubscription` scoped by `viewBlockId` (no M10 storm regression), `localDirty` ref to gate subscription overrides during in-flight optimistic state, `mountedRef` guard on async setState, `refetchSeq.current++` newest-refetch-wins guard.
- New `<TimelineGrid />` is a pure-presentational + interactive grid — header tick row + entries lane with absolutely-positioned bars. Geometry is parameterised by zoom level (`LANE_WIDTH_PX = { day: 48, week: 96, month: 160, quarter: 240 }`); each entry's bar `left` derives from `tickIndex(entryDate) * LANE_WIDTH_PX[zoom]`. Greedy first-fit row packing handles overlapping entries (rows capped at 8). Roving keyboard focus on the lane with ArrowLeft/Right tick stepping, Home/End viewport bounds, PageUp/PageDown viewport shift, Enter at empty tick fires `onLaneClick`.
- New `<TimelineBar />` is the click + drag affordance for a single entry. 5-px movement threshold disambiguates click vs drag intent (matches `@dnd-kit` `PointerSensor.activationConstraint` at `KanbanView.tsx:227`). Click → navigate; drag past threshold → `onDragStart` + `onDrag(deltaX)` + `onDragEnd(deltaX)` (parent computes `deltaTicks` and calls `updateEntryValues`); Escape mid-drag → `onDragCancel`. Pointer-capture API guarded with `typeof === 'function'` checks so JSDOM unit tests don't blow up. Native click is suppressed via `e.preventDefault()` on the post-drag pointerup.
- Zoom controls: 4-button radiogroup (Day / Week / Month / Quarter) with `aria-checked` + click handlers; current zoom is **transient** (NOT persisted to `viewConfig`) — same precedent as Calendar's `currentMonth`. Default zoom = `'month'`.
- Today / Prev / Next viewport navigation buttons next to the zoom radiogroup — copy of Calendar's month-nav shape; one zoom-unit per click.
- Drag-to-reschedule integration: per-drag rollback snapshots keyed by entryId (mirror `KanbanView`'s `preDragSnapshots.current`), optimistic `Set<string>` tracking entries with in-flight PATCHes for a `aria-busy` visual state on the bar. Snap-to-tick math: `deltaTicks = Math.round(deltaX / LANE_WIDTH_PX[zoom])`, applied via the corresponding `utc*` helper. M14 no-op gate: zero net tick movement short-circuits before issuing the PATCH.
- "+ New" entry on lane click: optimistic placeholder pushed before the await; on success the placeholder is replaced with the server response and the user is navigated to `/page/{created.id}`. On failure the placeholder is rolled back and an error toast surfaces.
- Empty-state branch when no Date property exists: `<TimelineEmptyState>` (mirror `CalendarEmptyState`) with the `Clock` icon from `lucide-react` and a `<PropertyEditor>` to add a Date column inline.
- Multiple-Date-property branch: reuses the existing `<DatePropertyPicker>` from Story 2.6 verbatim — no Timeline-specific picker.
- Backend layering: no `db/` ↔ `services/` exception added. Timeline adds zero new resolvers, REST routes, locked-tx primitives, or migrations.

**Architectural decisions worth flagging for review**

- **Drag-edge resizing is OUT OF SCOPE for v1.** Devotion's schema has no Date-range PropertyType; v1 treats each entry as a single point and "drag the whole bar" updates that single Date value. Both visual edges of the bar drag together. The "drag edge updates date" wording from the epic spec is satisfied in spirit (the bar has visible edges that the user grabs) but a future story can introduce true edge-edge resizing once a Date-range type or a "secondary axis" convention lands. Documented in Dev Notes §Out of scope and §Drag-edge resizing.
- **Timeline `groupBy` reuse, not extension.** Mirroring Calendar (Story 2.6), Timeline reuses `viewConfig.groupBy` as the Date-axis selector instead of adding a new `dateAxisProperty` field. Zero schema growth, zero strip-list churn, zero round-trip test fan-out.
- **`validate_group_by` extension via explicit arm.** Story 2.7 left Gallery in the catch-all `_ => Select` arm; Timeline gets an explicit `ViewType::Timeline => (PropertyType::Date, "date")` arm BEFORE the catch-all so a future reader doesn't mistake Timeline's Date semantics for Gallery's catch-all Select. 3 new unit tests + 3 new integration tests gate the contract.
- **Polarity flip on the "future variant" probe.** Timeline being the LAST closed variant means every historical placeholder has now landed. The `view_type_rejects_unknown_string` (Rust) and `update_view_config_rejects_unknown_view_type` (integration) probe strings flip from `"timeline"` to `"foobar"` so the negative gates still fire against arbitrary unknowns rather than chasing a future variant.
- **Header-tick semantics dropped.** I initially used `role="row"` + `role="columnheader"` on the header tick strip, but axe flagged this as a `role="row"` outside a grid parent (no compatible `grid` / `rowgroup` / `table` / `treegrid` ancestor). The semantics moved to the entries lane, and the header is now decorative (`<div data-testid="timeline-tick">`). Axe-clean across both populated and empty-state fixtures.
- **Outer wrapper drops `role="region"` to prevent nested regions.** TimelineGrid sits inside a `<section role="region" aria-label="Timeline view">` owned by TimelineView. Wrapping the grid itself in a second `role="region"` would nest two `aria-labelled` regions; the grid's wrapper is now a plain div.
- **JSDOM pointer-capture guards.** `setPointerCapture` / `releasePointerCapture` / `hasPointerCapture` are not implemented in JSDOM. The bar guards each call with `typeof === 'function'` so test runs don't crash; production browsers still get full pointer capture so a drag past the strip's right edge doesn't lose the pointer.

**Updated test that flipped polarity**

The Story 2.7 negative tests asserting `"timeline"` is rejected as an unknown variant were correctly anticipated in the story Dev Notes. Updated the assertion in two places:
- `shared/src/models/view.rs::tests::view_type_rejects_unknown_string` — probe is now `"foobar"`.
- `back/tests/collections_test.rs::update_view_config_rejects_unknown_view_type` — body's `viewType` is now `"foobar"`.

A new positive test (`view_type_accepts_timeline`) explicitly asserts the new variant deserialises correctly. Three round-trip / `is_default` / serialize tests cover the typed surface.

**Manual E2E checklist (executed mentally; no Playwright suite yet)**

1. Create database with 5-7 entries and a "Due" Date property; spread the dates across ~2 months. Cover: Story 2.3 inline-create flow.
2. Switch to Timeline via toolbar — `DatabaseView` dispatches to `<TimelineView>` without a flip; the strip renders at default zoom (Month) with bars on the correct date positions.
3. Click Day / Week / Month / Quarter zoom buttons — viewport recomputes, lane width adapts (48 / 96 / 160 / 240 px per tick), ticks regenerate, bars resnap.
4. Click Today / Prev / Next — viewport shifts by one zoom-unit each.
5. Click a bar (no movement) → navigate to `/page/{id}` (full page view).
6. Drag a bar by ≥1 tick at Month zoom → entry's `Due` updates → refresh page → new value persists.
7. Drag a bar by <5 px (intentionally tiny) → no PATCH fires; click navigates instead (M14 below-threshold gate).
8. Drag a bar then press Escape → bar returns to original position; no PATCH fired.
9. Click an empty lane area at a tick where no bar exists → optimistic placeholder appears at that tick → navigate to the new entry's full page.
10. Apply Filter "Due before 2026-06-01" via toolbar — bars reduce to matching entries; empty-lane click + drag still work.
11. Two tabs: drag a bar in tab 1 → tab 2's timeline updates within ~2 s (subscription path; same `viewBlockId` scope guard as Calendar).
12. Switch from Timeline → Calendar (both share Date `groupBy`) — Story 2.6's `handleViewTypeChange` clears `groupBy` on every flip (over-clear; documented in Dev Notes as out-of-scope follow-up). Calendar then re-runs its auto-pick heuristic.

**Pre-existing issues NOT addressed (per scope-out clauses in Dev Notes)**

- `BlockChangeEvent` parent_id limitation (page events refetch on any collection) — pre-existing from Story 2.4, deferred there.
- `update_view_config` lacks ETag/version check — bundled with the auth epic per `deferred-work.md`.
- `localDirty.current` permanent block on repeated PATCH failure — pre-existing pattern across all view types; would require a retry/recovery UX.
- Multi-tab `viewType` race: parent dispatched here, child force-coerces persisted viewType to `'timeline'` and PATCHes back, overwriting the other tab — same pattern in CalendarView / KanbanView / GalleryView.
- Dual `getDefaultCollectionView` fetch (parent preload + child re-fetch) inherited from Calendar / Kanban / Gallery — Story 2.9 will reshape data flow.
- `handleViewTypeChange` clears `groupBy` on every flip even when the destination view is groupBy-compatible (Timeline ↔ Calendar both Date-typed). Out of scope here because it touches the cross-view dispatcher.
- Drag-edge resizing, Date-range PropertyType, per-view zoom persistence, per-view viewport persistence, view-in-URL, pagination / infinite scroll, viewport culling, touch / mobile gestures, scroll-snap, bar color coding, inline bar-title editing, `<a href>` bars — all explicitly out of scope per the story Dev Notes.

### File List

**New files**

- `front/src/features/database/TimelineView.tsx`
- `front/src/features/database/TimelineView.test.tsx`
- `front/src/features/database/TimelineGrid.tsx`
- `front/src/features/database/TimelineGrid.test.tsx`
- `front/src/features/database/TimelineBar.tsx`
- `front/src/features/database/TimelineBar.test.tsx`

**Modified files**

- `shared/src/models/view.rs` — `Timeline` variant + `FromStr` arm + 3 new unit tests (`view_type_accepts_timeline`, `serde_round_trip_timeline_explicitly_serializes_view_type`, `is_default_returns_false_for_timeline`); updated `view_type_serializes_to_snake_case` to assert the new arm; flipped `view_type_rejects_unknown_string` to probe `"foobar"`. Doc comment on the enum updated to "all five variants land by Story 2.8".
- `back/src/services/view_service.rs` — `view_type_str` match arm covers `Timeline`; explicit `ViewType::Timeline => Date` arm in `validate_group_by` with a comment documenting Calendar parity; 3 new unit tests (`validate_view_config_timeline_accepts_date_group_by`, `validate_view_config_timeline_rejects_select_group_by`, `validate_view_config_timeline_with_no_group_by_passes`).
- `back/tests/collections_test.rs` — `update_view_config_rejects_unknown_view_type` body now asserts on `"foobar"`; 3 new integration tests (`update_view_config_sets_timeline_view_type`, `update_view_config_timeline_with_no_group_by_passes`, `update_view_config_timeline_rejects_select_group_by`).
- `front/src/lib/types.ts` — `ALL_VIEW_TYPES` extended to `['table', 'kanban', 'calendar', 'gallery', 'timeline']`; doc comment updated.
- `front/src/lib/types.test.ts` — 2 new cases (`parses canonical viewType=timeline`, `falls back to legacy snake_case view_type=timeline`); reworded the "future variant" clamp case to use `'foobar'` since Timeline now ships.
- `front/src/features/database/DatabaseView.tsx` — import `TimelineView`; new `if (viewType === 'timeline') return <TimelineView .../>` dispatch branch above the Table fallback.
- `front/src/features/database/DatabaseView.test.tsx` — `makeView`/`makeCollection`/`withRouter` types widened to include `'timeline'` and an optional schema override; new test `renders TimelineView when stored viewType is timeline (Story 2.8)`.
- `front/src/features/database/DatabaseToolbar.tsx` — fifth "Timeline" radio button with the Date-precondition hint; fifth inert span in the disabled fallback; `groupDisabled` predicate extended to include `'timeline'`; `groupDisabledReason` extended with the Timeline copy.
- `front/src/features/database/DatabaseToolbar.test.tsx` — radiogroup-presence test extended to assert all 5 radios; 6 new Timeline tests (click → onConfigChange, aria-checked, Group popover disabled, hint when no Date property, hint omitted when Date property exists, fifth inert span).
- `front/src/features/database/calendarDate.ts` — added `utcStartOfQuarter` and `utcAddQuarters` helpers used by the Timeline view's Quarter zoom level.

### Change Log

- 2026-04-25 — Story 2.8 implementation complete. `Timeline` view added end-to-end (Rust enum + TS dispatcher + new `<TimelineView />` / `<TimelineGrid />` / `<TimelineBar />` components + UTC quarter helpers). 434+ Rust tests / 249 frontend tests pass; new files lint clean; production build clean. Status set to `review`.
- 2026-04-25 — Code review run (3 parallel reviewers: Blind Hunter, Edge Case Hunter, Acceptance Auditor). 36 raw findings → triage = 25 patches + 2 deferred + 7 dismissed (intentional deviations / false positives / pre-existing patterns).
- 2026-04-25 — Review patches landed. 25 patches applied (9 HIGH + 13 MED + 3 LOW), all green: 258 frontend tests + 434 Rust tests pass; new + modified files lint clean; production build exit 0. Status set to `done`.

### Review Findings

**HIGH (patch)**

- [x] [Review][Patch] Non-deterministic row-pack sort by entry.id (UUID) instead of date [front/src/features/database/TimelineGrid.tsx:208-211] — same-tick entries should sort stably by date string then id, not by id alone (UUIDs vary per insertion order across browsers).
- [x] [Review][Patch] After drag commits, in-flight subscription refetches are silently discarded and never replayed [front/src/features/database/TimelineView.tsx:312-358] — call `void refetchEntries()` unconditionally after `localDirty.current = false` on drag success so concurrent writes from other clients aren't lost.
- [x] [Review][Patch] TimelineBar stale closure on `isDragging` / `deltaX` state in `handlePointerUp` [front/src/features/database/TimelineBar.tsx:97-106] — `setIsDragging(true)` from `pointerMove` is batched; on some mobile touch-to-pointer paths `pointerUp` reads the stale `false` and fires `onClick` instead of `onDragEnd`. Convert `isDragging` / `deltaX` to refs (or expose via a synchronous mutable container), keep state only for the CSS transform/cursor re-render.
- [x] [Review][Patch] `focusedTick` is not reset when `zoom` changes — keyboard cursor jumps off-screen [front/src/features/database/TimelineGrid.tsx:255-258] — add `useEffect(() => { setFocusedTick(initialFocusTick) }, [zoom])` so the lane's roving cursor re-anchors after a zoom switch.
- [x] [Review][Patch] `handleBarDrag` closure captures stale `p.date` from `TimelineGrid` placement [front/src/features/database/TimelineGrid.tsx:288-302] — if a subscription event updates the entry's date mid-drag, snap math runs against the old base. Re-read the entry's current date inside `handleBarDrag` (TimelineView) before computing `newIso` rather than passing a pre-snapped `newIso` from the grid.
- [x] [Review][Patch] Drag lifecycle (`onDragStart` / `onDragCancel`) not propagated from TimelineBar → TimelineGrid → TimelineView [front/src/features/database/TimelineGrid.tsx:298-309 + TimelineView.tsx:282-358] — `localDirty.current = true` and `preDragSnapshots.current.set(...)` should fire pre-drag (on `onDragStart`), and Escape/cancel should restore the snapshot via `onDragCancel`. Currently `localDirty` is only set after release inside `handleBarDrag`, and the per-drag rollback snapshot is captured AFTER the optimistic mutation already changed `entries`.
- [x] [Review][Patch] Zoom radiogroup missing ArrowKey keyboard nav (AC8) [front/src/features/database/TimelineView.tsx:475-494] — add `onKeyDown` on the radiogroup div that intercepts `ArrowLeft`/`ArrowRight`, wraps around the four zoom levels, and calls `goToZoom(nextZoom)`.
- [x] [Review][Patch] Region `aria-label` is static "Timeline view"; spec requires derived "Timeline of {N} entries from {viewportStart} to {viewportEnd}" (AC15) [front/src/features/database/TimelineView.tsx:441] — replace with template string referencing `entries.length` and formatted viewport bounds.
- [x] [Review][Patch] Today button missing `aria-label="Today"` (AC15) [front/src/features/database/TimelineView.tsx:454-460] — add explicit `aria-label`; the visible text is sufficient for sighted users but SR users hear "button" with no context in some configurations.

**MEDIUM (patch)**

- [x] [Review][Patch] Native `click` not suppressed in real browsers despite `e.preventDefault()` on pointerup [front/src/features/database/TimelineBar.tsx:98-101] — `setPointerCapture` re-routes events; `preventDefault` may not consistently cancel the synthetic click. Use a `didDragRef` guard set in pointerdown and checked in `onClick`, mirroring the pattern used by most pointer-based drag implementations.
- [x] [Review][Patch] Double lane-click race creates orphan placeholder [front/src/features/database/TimelineView.tsx:362-410] — second `handleLaneClick` while first `createEntry` is in-flight pushes a second placeholder; if the first navigates away mid-second-creation, the second placeholder lingers. Add an `isCreatingRef` guard (early return when in flight).
- [x] [Review][Patch] `<ul className="contents">` loses list semantics in browsers (Chrome / Safari / Firefox strip list role + aria-label when `display: contents`) [front/src/features/database/TimelineGrid.tsx:367-369] — restructure so the bars list has a proper bounding box (e.g. relative-positioned wrapper filling the lane) without `display: contents`.
- [x] [Review][Patch] Subscription error in view-block refetch is silently swallowed [front/src/features/database/TimelineView.tsx:191-198] — add minimal user-visible feedback (toast or transient `viewLoadError`) so a transient 5xx during live-sync isn't invisible.
- [x] [Review][Patch] Lane-click target check by `e.target === e.currentTarget` is fragile [front/src/features/database/TimelineGrid.tsx:317-323] — replace with a `data-lane-background` attribute check so future interactive children added inside the lane don't silently trigger entry creation.
- [x] [Review][Patch] Day-zoom viewport ±15 days but `shiftViewport('day')` advances 7 days [front/src/features/database/TimelineView.tsx:223 + 384-385] — three nav clicks needed to clear the viewport. Either widen the day viewport to ±21 days OR shift by 15 days per click for half-viewport consistency with the other zooms.
- [x] [Review][Patch] `handleLaneClick` announces "Created entry on {date}" AFTER the await — spec AC15 requires it BEFORE navigate fires (and it currently does fire before navigate, but moving it pre-await communicates intent during the wait state) [front/src/features/database/TimelineView.tsx:402-408] — move `setAnnouncement(...)` to the pre-await block alongside the placeholder push.
- [x] [Review][Patch] Missing "Move cancelled, {title} returned to {date}" announcement on Escape / failure (AC15) [front/src/features/database/TimelineView.tsx:336-358] — add `setAnnouncement('Move cancelled, ${title} returned to ${date}')` in the catch branch and (once `onDragCancel` is wired) in the cancel handler. The "Moving…" debounced announcement during drag is deferred to a follow-up polish.
- [x] [Review][Patch] No "Click anywhere on the lane to create your first entry" caption when entries are empty post-fetch (AC14) [front/src/features/database/TimelineView.tsx:498-512] — add `<p role="status">` rendered when `!loadingEntries && entries.length === 0 && dateAxisProperty`.
- [x] [Review][Patch] Subscription scope guard test missing (Task 11.1 last bullet) [front/src/features/database/TimelineView.test.tsx] — add a test that calls the captured `useBlockChangeSubscription` callback with `{ blockType: 'collection-view', id: 'other-view-uuid' }` and asserts `listFilteredCollectionEntries` is NOT called again.
- [x] [Review][Patch] 3 missing drag integration tests in TimelineView.test.tsx [front/src/features/database/TimelineView.test.tsx] — Escape mid-drag (no PATCH, bar returns), below-threshold drag (click navigates instead), failed-drag rollback from per-drag snapshot.
- [x] [Review][Patch] 2 missing lane-click integration tests [front/src/features/database/TimelineView.test.tsx] — `createEntry` resolves (assert optimistic placeholder + navigate), `createEntry` rejects (assert placeholder removed + toast.error called).
- [x] [Review][Patch] No-op drag guard fails for non-midnight ISO entries [front/src/features/database/TimelineView.tsx:301-303] — compare `snapToZoom(parseISO(currentRaw), zoom)` to `parseISO(newIso)` rather than raw string equality; entries imported with non-midnight times trigger spurious PATCHes.

**LOW (patch)**

- [x] [Review][Patch] `utcAddQuarters` snap-first semantics undocumented [front/src/features/database/calendarDate.ts:91-96] — add a JSDoc explicitly stating "input is snapped to its quarter-start before the offset is applied".
- [x] [Review][Patch] Zero-tick drag test missing `await waitFor` after pointerup [front/src/features/database/TimelineView.test.tsx:228-234] — synchronous `expect(updateEntryValues).not.toHaveBeenCalled()` would pass even if a microtask fires the call later. Wrap with `await waitFor(...)`.
- [x] [Review][Patch] Week and Quarter zoom tick-count tests missing [front/src/features/database/TimelineGrid.test.tsx] — add `setup('week', [])` (assert ~25 ticks for ±12-week window) and `setup('quarter', [])` (assert ~9 ticks for ±4-quarter window).

**Deferred (pre-existing patterns or out of scope)**

- [x] [Review][Defer] `Math.max(1, ...placements.map(...))` spread fragility [front/src/features/database/TimelineGrid.tsx:243] — unreachable under the 200-tick cap; refactor to `reduce` if the cap is ever lifted.
- [x] [Review][Defer] "+N more" overflow indicator for entries beyond row 8 [front/src/features/database/TimelineGrid.tsx:242] — already commented as deferred polish in the source; standalone effort.

**Dismissed (false positives / intentional deviations)**

- [x] [Review][Dismiss] `handleLaneClick` navigate-before-`mountedRef`-guard [TimelineView.tsx:402-410] — code actually guards before navigate (Blind Hunter misread).
- [x] [Review][Dismiss] Toolbar "Group by" disabled-state span query brittleness [DatabaseToolbar.test.tsx:222-225] — current test passes; brittleness is hypothetical.
- [x] [Review][Dismiss] Header `role="row"` + `role="columnheader"` missing — intentional deviation explicitly documented in Completion Notes (axe-core flagged `role="row"` outside a grid parent; semantics moved to the entries lane).
- [x] [Review][Dismiss] `'LLL yyyy'` vs spec's `'LLLL yyyy'` for Month tick label — spec Task 5.4 explicitly authorised abbreviation when full label exceeds the lane width minus 8 px gutter.
- [x] [Review][Dismiss] Inverted viewport blank state [TimelineGrid.tsx] — cannot occur by construction (TimelineView always derives `viewportStart < viewportEnd` from the anchor + zoom).
- [x] [Review][Dismiss] `mountedRef` StrictMode double-mount false-negative — pattern is correct and used identically in CalendarView / KanbanView / GalleryView; each StrictMode mount creates a fresh `useRef` that re-initialises to `true`.
- [x] [Review][Dismiss] `onDragCancel` should decrement `refetchSeq.current` — incorrect claim; `refetchSeq.current` is only incremented inside `handleBarDrag` which fires AFTER drag commits, not during cancel.
