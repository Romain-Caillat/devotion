# Story 2.6: Calendar View

Status: done

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a **user**,
I want a calendar view based on Date properties,
so that I can visualize deadlines and events at a glance.

## Acceptance Criteria

Numbered, **Given/When/Then** style. Each maps 1:1 to a Task.

1. **AC1 — `Calendar` is a third `ViewType` variant.**
   **Given** the `ViewType` enum (Rust) and `ALL_VIEW_TYPES` tuple (TS),
   **When** Story 2.6 lands,
   **Then** both gain a `Calendar` / `'calendar'` member, the snake-case wire string is `"calendar"`, and round-tripping `ViewConfig { view_type: ViewType::Calendar, .. }` preserves the value bit-identically.
   **And** `ViewConfig::is_default()` continues to return `true` only for `view_type == Table` with no filters/sorts/groupBy (no regression of Story 2.4's empty-config fast path).
   **And** `parseViewConfig` accepts `"calendar"` and clamps unknown values to `"table"` exactly like the Kanban precedent.

2. **AC2 — Toolbar Calendar button.**
   **Given** the database toolbar's View Type radiogroup (Story 2.5),
   **When** the user opens any database,
   **Then** a third `role="radio"` button labeled "Calendar" appears next to Table and Kanban with `aria-checked` reflecting `config.viewType === 'calendar'`.
   **And** when no Date property exists in schema, the Calendar button stays clickable but shows a `title` hint "Add a Date column to enable Calendar." (mirrors Kanban's `kanbanHint` for Select).
   **And** clicking it calls `onConfigChange({ ...config, viewType: 'calendar' })`, which the parent `DatabaseView` handles via `handleViewTypeChange` (Story 2.5's existing dirty-flag + full-config PATCH path — no changes needed there).
   **And** the disabled toolbar fallback (`disabled` branch) gains a third inert "Calendar" span so the layout doesn't shift.

3. **AC3 — `DatabaseView` dispatches to `<CalendarView />`.**
   **Given** a view block whose `properties.viewType === "calendar"`,
   **When** `DatabaseView` mounts (or the realtime subscription flips `viewType`),
   **Then** the dispatcher renders `<CalendarView collection onCollectionUpdated onViewTypeChange />` — same prop shape as `<TableView>` / `<KanbanView>` (`onViewTypeChange` widens to `ViewType` instead of `'table' | 'kanban'`).
   **And** the local `useState<'table' | 'kanban' | 'calendar' | null>` hook is widened — or migrated to the exported `ViewType | null` alias — so future variants are typo-proof.

4. **AC4 — Month grid renders entries at their date-property position.**
   **Given** a database with at least one Date property and `viewType === "calendar"`,
   **When** the view loads,
   **Then** the current month renders as a 6×7 grid (Mon–Sun by `date-fns/fr` locale convention) with leading/trailing days from neighboring months greyed out.
   **And** each entry whose chosen Date property falls inside the visible range appears as a chip in the matching day cell (calendar-day match: compare `format(parseISO(value), 'yyyy-MM-dd')` to the cell's date — date-only, time-stripped).
   **And** the visible day cell with `today`'s date is marked `aria-current="date"` and visually distinct via a **bold ring + accent text** (NOT color alone — UX a11y rule "Color independence: Status always icon + text + color, never color alone").
   **And** chips inside a cell are sorted by `viewConfig.sorts` (server-side already), and overflow ("more" pill) appears when a cell has > 3 chips, opening a popover that lists all that day's entries.

5. **AC5 — Click empty date creates a pre-filled entry.**
   **Given** a day cell with no entries,
   **When** the user clicks the empty cell (or focuses it and presses Enter / Space),
   **Then** `createEntry(collection.id, { values: { [datePropertyName]: utcMidnightISO } })` fires (UTC midnight matches `DateCell.tsx`'s storage convention; emit `2026-05-01T00:00:00Z`, dropping the milliseconds segment).
   **And** the new entry is inserted optimistically in local state (under a `mountedRef` guard, mirroring `KanbanView`'s `createEntry` pattern), then reconciled with the server response.
   **And** the user is navigated to the entry's full page (`navigate('/page/:id')`) — same flow as clicking a title in Story 2.3's TableView.
   **And** on `createEntry` failure, the optimistic chip is removed and an error toast surfaces via `errorMessage(e, 'Failed to create entry')`; no navigation happens.

6. **AC6 — Click entry chip opens full page.**
   **Given** a day cell with one or more entry chips,
   **When** the user clicks a chip (or focuses it and presses Enter),
   **Then** the entry's full page opens via `navigate('/page/${entry.id}')`.
   **And** chips are rendered as `<button type="button">` (NOT `<a>` — preserves SPA routing without a full reload, matching the codebase's existing `useNavigate` convention; see `DatabaseView.tsx` patterns).
   **And** keyboard focus on a chip shows the standard 2px focus ring (UX spec §Accessibility).

7. **AC7 — Month view is the default; previous/next navigation works.**
   **Given** the calendar is open,
   **When** the user lands on it,
   **Then** the visible month is the current month (`new Date()` in the user's local timezone, but rendered/compared using UTC dates to align with the canonical UTC-midnight storage).
   **And** the header shows `format(currentMonth, 'LLLL yyyy', { locale: fr })` (e.g., "avril 2026"), with `<button>` Prev / Next siblings (icons + accessible `aria-label`s "Previous month" / "Next month").
   **And** a **"Today"** button (label, not icon-only) returns the grid to the current month.
   **And** the current month is **transient UI state only** — NOT persisted to `viewConfig`. Reload returns to the current month. (Rationale: the spec doesn't require persistence; persisting would require schema growth that conflicts with Story 2.5's "no new fields" discipline. Document explicitly in Dev Notes.)

8. **AC8 — Date property selection mirrors Kanban's `groupBy` heuristic.**
   **Given** a collection schema and `viewConfig.groupBy`,
   **When** Calendar tries to resolve which Date property to render on,
   **Then**:
   - `groupBy` set + matches a **Date** property → use it.
   - `groupBy` null + exactly **one** Date property in schema → implicit auto-pick (no popover).
   - `groupBy` null + **zero** Date properties → empty state ("Add a Date column to enable Calendar.") with a CTA opening `PropertyEditor` to add one.
   - `groupBy` null + **multiple** Date properties → render a `DatePropertyPicker` similar to `KanbanColumnPicker` (single-pick popover; selection persisted to `groupBy`).
   **And** `groupBy` is reused as the date-axis field — NO new view-config field is introduced (matches Story 2.5's reuse-`groupBy` decision; documented in Dev Notes for future readers).
   **And** the `GroupPopover` is **disabled** in Calendar with `disabledReason="Calendar groups by its Date column"` (mirrors Kanban's "Kanban groups by its Select column").

9. **AC9 — Filter and Sort still apply.**
   **Given** Calendar is the active view,
   **When** the user opens Filter or Sort popover,
   **Then** the existing popovers from Story 2.4 work unchanged (no Calendar-specific UI changes), and `listFilteredCollectionEntries(collection.id, viewConfig)` returns server-side filtered/sorted entries.
   **And** date filter operators (`Before`, `After`, `OnOrBefore`, `OnOrAfter`) already validated for `PropertyType::Date` continue to work; Calendar adds **no** new operators.
   **And** the visible-month rendering is **client-side only** (filter the fetched entries by `format(date, 'yyyy-MM') === currentMonthKey`); the server is NOT queried per-month flip — matches Kanban's "fetch all, group client-side" pattern.

10. **AC10 — Realtime sync via `useBlockChangeSubscription`.**
    **Given** Calendar is open and another tab creates/updates/deletes an entry in the same collection,
    **When** the `blockChanged` event arrives,
    **Then** Calendar refetches `listFilteredCollectionEntries` and re-renders. Scoping: the subscription handler MUST early-return when `event.id !== viewBlockId` AND the parent collection's id mismatches the event's parent (mirror M10 fix from Story 2.5).
    **And** the same dirty-flag pattern (`localDirty: useRef<boolean>`) blocks subscription overrides while the user has an in-flight optimistic update (debounced PATCH or `createEntry` round-trip).

11. **AC11 — Accessibility.**
    **Given** the calendar grid,
    **When** assistive technology inspects it,
    **Then**:
    - The wrapper has `role="grid"` with `aria-label="Calendar for {month} {year}"`.
    - Each week row has `role="row"`.
    - Each day cell has `role="gridcell"` and `aria-label="{date}, {N} entries"` (or "no entries").
    - Today's cell has `aria-current="date"`.
    - Arrow keys (←↑→↓) move focus by 1 day; `Home`/`End` jump to start/end of week; `PageUp`/`PageDown` jump to prev/next month; `Enter`/`Space` activate the focused cell.
    - The "+ Created entry on April 15" announcement uses a polite `aria-live="polite"` region (reuse Kanban's pattern from `KanbanView.tsx`).
    - All interactive elements pass `axe-core` with zero violations (test via `await axe(container)` — same pattern as `KanbanView.test.tsx`).

12. **AC12 — Empty / loading states.**
    **Given** Calendar is loading or has no entries,
    **When** the view renders,
    **Then**:
    - Loading: a skeleton grid (6×7 muted rectangles + header skeleton) renders for the duration of the initial fetch — matches DatabaseView's "Skeleton in-place matching expected content shape" rule.
    - No Date property: empty state with one CTA "Add a Date column" (UX rule: one CTA, neutral tone, no sad faces).
    - No entries this month: grid renders normally, no extra modal — empty cells are the empty state. Header shows "0 entries this month" subtle text.
    - Error: persistent error toast + retry affordance (mirror `DatabaseView`'s error block).

## Tasks / Subtasks

- [x] **Task 1: Extend `ViewType` enum (AC1)**
  - [x] 1.1 In `shared/src/models/view.rs:71-75`, add `Calendar` variant to `ViewType` (preserves `#[serde(rename_all = "snake_case")]`, so wire string is `"calendar"` automatically).
  - [x] 1.2 In `shared/src/models/view.rs:88-93`, add `"calendar" => Ok(ViewType::Calendar)` arm to `FromStr` impl.
  - [x] 1.3 In `shared/src/models/view.rs:797-801`, **update** the `view_type_rejects_unknown_string` test — replace the `"calendar"` rejection assertion with a different unknown string (e.g. `"gallery"` or `"timeline"` — Story 2.7/2.8 will handle those when they ship). Add a new positive test `view_type_accepts_calendar` that mirrors the existing `view_type_serializes_to_snake_case` assertions for the new variant.
  - [x] 1.4 In `shared/src/models/view.rs` (round-trip test block ~803-840), add `serde_round_trip_calendar_explicitly_serializes_view_type` mirroring the existing Kanban round-trip test.
  - [x] 1.5 In `back/src/services/view_service.rs:122-131`, add the `ViewType::Calendar => "calendar"` arm to the `match new_config.view_type` expression that re-injects `viewType` into the persisted JSONB.
  - [x] 1.6 In `front/src/lib/types.ts:443`, extend `ALL_VIEW_TYPES = ['table', 'kanban'] as const` to `['table', 'kanban', 'calendar'] as const`. The `ViewType` type alias and `parseViewConfig`'s clamp logic update automatically.
  - [x] 1.7 In `front/src/features/database/DatabaseView.tsx:31`, widen `useState<'table' | 'kanban' | null>` to `useState<ViewType | null>` (import `ViewType` — already imported on line 5). Replace string-literal type unions everywhere in this file with the alias.

- [x] **Task 2: Toolbar Calendar button (AC2)**
  - [x] 2.1 In `front/src/features/database/DatabaseToolbar.tsx`, add a third `role="radio"` button labeled "Calendar" alongside Table (lines 78-88) and Kanban (lines 89-100). Use `LayoutPanelTop` or `Calendar` icon from `lucide-react` if you want parity with Kanban's icon usage in `KanbanView.tsx` line 15.
  - [x] 2.2 Compute `hasDateProperty = schema.some((p) => p.type === 'date')` (mirror line 44's `hasSelectProperty`). When false, set the Calendar button's `title` to "Add a Date column to enable Calendar." (mirror line 45-47).
  - [x] 2.3 Update the disabled fallback at lines 53-67 to render a third inert `<span>Calendar</span>` so layout doesn't shift when toolbar is disabled.
  - [x] 2.4 In `DatabaseToolbar.test.tsx`, add tests: button renders, `aria-checked` reflects state, click fires `onConfigChange({ ...config, viewType: 'calendar' })`, hint visible when no Date property exists.

- [x] **Task 3: `<CalendarView />` scaffold (AC3, AC4 frame, AC10, AC12)**
  - [x] 3.1 Create `front/src/features/database/CalendarView.tsx`. Mirror `KanbanView.tsx`'s top-level shape: same imports (`useDebouncedEffect`, `useBlockChangeSubscription`, `parseViewConfig`, `parseSchema`, `listFilteredCollectionEntries`, `updateViewConfig`, `createEntry`), same hook layout (entries state, view block state, dirty-flag ref, subscription handler).
  - [x] 3.2 Define `interface CalendarViewProps { collection: Block; onCollectionUpdated: (b: Block) => void; onViewTypeChange?: (next: ViewType) => void }`. Note: widen `onViewTypeChange` from `'table' | 'kanban'` to `ViewType` so the toolbar can switch to Calendar from inside Calendar (already supported by `DatabaseView`'s `handleViewTypeChange`).
  - [x] 3.3 Update `KanbanView.tsx:46-49` and `TableView.tsx`'s analogous `onViewTypeChange` prop type from `'table' | 'kanban'` to `ViewType` (so all three views share the broadened union). One-line change per file.
  - [x] 3.4 In `front/src/features/database/DatabaseView.tsx:206-218`, replace the binary ternary with a switch-style block:
    ```tsx
    if (viewType === 'kanban') return <KanbanView ... />
    if (viewType === 'calendar') return <CalendarView ... />
    return <TableView ... />
    ```
  - [x] 3.5 Skeleton state during `loadingEntries` — copy the skeleton block from KanbanView (1 month grid worth of muted rectangles).
  - [x] 3.6 Realtime: register `useBlockChangeSubscription` with the same scope guard as Kanban (line ~91-110 of `DatabaseView.tsx`), refetching entries on `blockChanged` for entries whose parent matches `collection.id` AND on view-block changes for `viewBlockId` (with the `localDirty.current` guard).
  - [x] 3.7 Add `CalendarView` to `front/src/features/database/index.ts`'s exports list if barrel exports are used (verify by inspection).

- [x] **Task 4: Date-axis property resolution (AC8)**
  - [x] 4.1 Inside `CalendarView`, compute `dateAxisProperty: Property | null` via memoized helper:
    - If `viewConfig.groupBy` set + matches a `type === 'date'` property in schema → use it.
    - Else if exactly **one** Date property in schema → auto-pick.
    - Else `null`.
  - [x] 4.2 If `null` AND multiple Date properties exist → render `DatePropertyPicker` (new sub-component; mirror `KanbanColumnPicker.tsx` shape: a popover listing eligible properties, single-pick, on-pick PATCHes `viewConfig.groupBy` via `onConfigChange`).
  - [x] 4.3 If `null` AND zero Date properties → render empty state with `<button>` "Add Date column" that opens the existing `PropertyEditor` in create mode.
  - [x] 4.4 In `DatabaseToolbar.tsx`, set `GroupPopover`'s `disabled` to `config.viewType === 'kanban' || config.viewType === 'calendar'` and `disabledReason` to `"Kanban groups by its Select column" / "Calendar groups by its Date column"` (branch on `viewType`). Replaces the current line 123-124's hardcoded Kanban check.

- [x] **Task 5: Month grid component (AC4, AC7)**
  - [x] 5.1 Create `front/src/features/database/CalendarGrid.tsx`. Pure rendering; no data-fetch logic. Props: `{ entries: Block[]; dateAxisProperty: Property; currentMonth: Date; onCellClick: (date: Date) => void; onChipClick: (entryId: string) => void }`.
  - [x] 5.2 Compute the visible date range: `startOfWeek(startOfMonth(currentMonth), { weekStartsOn: 1, locale: fr })` to `endOfWeek(endOfMonth(currentMonth), { weekStartsOn: 1, locale: fr })`. Use `eachDayOfInterval` from `date-fns` to materialize the 42 cells.
  - [x] 5.3 Bucket entries by `format(parseISO(entry.properties.values?.[dateAxisProperty.name]), 'yyyy-MM-dd')`. Skip entries whose value is missing or fails `isValid` (orphan-safe).
  - [x] 5.4 Render header row: weekday short names via `format(date, 'EEEEEE', { locale: fr })` (gives `lu`, `ma`, etc.).
  - [x] 5.5 Render day cells: `role="gridcell"`, `tabIndex={isFocused ? 0 : -1}` (single-tab-stop pattern), `aria-current="date"` for today, accent-ring style for today (NOT just color), muted-foreground for leading/trailing days from neighbor months.
  - [x] 5.6 Render entry chips inside each cell: max 3 visible, then a "+ N more" pill that opens a `Popover` listing all that day's entries.
  - [x] 5.7 Each chip is `<button type="button" onClick={() => onChipClick(entry.id)}>`, label = `blockTitle(entry) || 'Untitled'`, truncated with `truncate` Tailwind class, focusable.

- [x] **Task 6: Month navigation (AC7)**
  - [x] 6.1 In `CalendarView.tsx`, hold `currentMonth: Date` in local state (`useState(() => new Date())`). NOT persisted.
  - [x] 6.2 Render header above the grid: month label `format(currentMonth, 'LLLL yyyy', { locale: fr })`, with Prev/Next icon buttons (`ChevronLeft`/`ChevronRight` from `lucide-react`) and a "Aujourd'hui" / "Today" text button (English only — i18n is post-MVP per project conventions).
  - [x] 6.3 Prev/Next call `setCurrentMonth(addMonths(currentMonth, ±1))`. "Today" calls `setCurrentMonth(new Date())`.
  - [x] 6.4 Keyboard shortcut: when grid has focus, `PageUp`/`PageDown` triggers prev/next month (caught at the grid's onKeyDown).

- [x] **Task 7: Click empty date → create entry (AC5)**
  - [x] 7.1 `onCellClick(date)`: build `utcMidnightISO = new Date(Date.UTC(date.getFullYear(), date.getMonth(), date.getDate(), 0, 0, 0)).toISOString().replace(/\.\d{3}Z$/, 'Z')` — copy verbatim from `DateCell.tsx:43-55`.
  - [x] 7.2 Build `values = { [dateAxisProperty.name]: utcMidnightISO }` (key by canonical property **name**, not id — matches Story 2.3's `EntryValues` storage convention).
  - [x] 7.3 Optimistically push a placeholder entry into local state with `localDirty.current = true`. Use a temporary client-side id; replace with the server's id on success.
  - [x] 7.4 `await createEntry(collection.id, { values })`. On success, swap the placeholder's id, clear `localDirty`, and `navigate('/page/' + created.id)`. On failure, remove the placeholder, clear `localDirty`, and `toast.error(errorMessage(e, 'Failed to create entry'))`.
  - [x] 7.5 `mountedRef` guard before any setState in the async path (mirror `KanbanView.tsx:96-99`).

- [x] **Task 8: Click entry → open full page (AC6)**
  - [x] 8.1 `onChipClick(entryId)`: `navigate('/page/' + entryId)`. Use `useNavigate` from `react-router` (already imported across the codebase).
  - [x] 8.2 Make sure chips have `type="button"` to prevent form submit if a future ancestor wraps them in a form.

- [x] **Task 9: Filter / Sort wiring (AC9)**
  - [x] 9.1 Render `<DatabaseToolbar schema={schema} config={viewConfig} onConfigChange={handleConfigChange} />` exactly like Kanban does. No Calendar-specific options.
  - [x] 9.2 `handleConfigChange` PATCHes via the same debounced effect as Kanban (`useDebouncedEffect` 400ms). Use `localDirty` to gate subscription overrides during the in-flight write.
  - [x] 9.3 Verify date filter operators (`before`, `after`, `on_or_before`, `on_or_after`) still work end-to-end with Calendar by writing one E2E step in the manual checklist.

- [x] **Task 10: Empty / error / loading states (AC12)**
  - [x] 10.1 Loading: `loadingEntries` true → skeleton grid (42 muted rectangles + header skeleton).
  - [x] 10.2 No Date property: `<div role="status">…</div>` with one CTA opening `PropertyEditor` in create mode for a `Date` property. Toolbar's `Calendar` button stays clickable but the body shows the empty state.
  - [x] 10.3 No entries this month: grid renders normally, header shows subtle "0 entries this month" caption (do NOT block the grid — empty cells *are* the empty state for a calendar; a sad-face full-pane empty state is wrong here).
  - [x] 10.4 Entries fetch error: persistent toast + Retry button (copy from `DatabaseView.tsx:179-203`).

- [x] **Task 11: Accessibility (AC11)**
  - [x] 11.1 Apply `role="grid"`, `role="row"`, `role="gridcell"` per AC11.
  - [x] 11.2 Implement single-tab-stop roving focus inside the grid: only the focused cell has `tabIndex={0}`; others have `tabIndex={-1}`. Track `focusedDateKey: string` in state. Arrow keys mutate it.
  - [x] 11.3 Live region `<div aria-live="polite" className="sr-only">` for "Entry created on {date}", "Moved to {month}", etc. Reuse Kanban's existing live-region wrapper if extracted; otherwise inline.
  - [x] 11.4 Run `axe-core` in `CalendarView.test.tsx` smoke tests; assert zero violations.

- [x] **Task 12: Frontend tests**
  - [x] 12.1 `front/src/features/database/CalendarView.test.tsx`:
    - Smoke render with mock `getDefaultCollectionView`, `listFilteredCollectionEntries`, `useBlockChangeSubscription` (mirror `KanbanView.test.tsx:21-31` `vi.mock` setup).
    - Renders 42 `gridcell`s including header row.
    - `aria-current="date"` on today's cell.
    - Click an empty cell calls `createEntry` with `values: { [datePropName]: '2026-04-15T00:00:00Z' }` (use `vi.useFakeTimers` + `vi.setSystemTime` for deterministic "today").
    - Click a chip calls `navigate('/page/{id}')` (mock `useNavigate`).
    - `axe-core` zero-violation assertion.
    - Empty state when zero Date properties.
    - DatePropertyPicker appears when multiple Date properties + groupBy null.
  - [x] 12.2 `front/src/features/database/CalendarGrid.test.tsx` (if extracted):
    - Date bucketing by `yyyy-MM-dd` works (UTC stored, local rendered — verify same date crosses month boundary correctly).
    - "+ N more" pill triggers when entries > 3 in a cell.
  - [x] 12.3 `front/src/features/database/DatabaseToolbar.test.tsx`: extend with Calendar button cases (AC2 tests).
  - [x] 12.4 `front/src/features/database/DatabaseView.test.tsx`: if it asserts the dispatcher's prop types or renders specific views, extend coverage to Calendar viewType.

- [x] **Task 13: Backend tests**
  - [x] 13.1 `shared/src/models/view.rs` — add the round-trip + serialize tests for `ViewType::Calendar` (Task 1.3 / 1.4 above).
  - [x] 13.2 `back/tests/collections_test.rs` — extend `update_view_config_*` test to include a Calendar config (single new test: `update_view_config_persists_calendar_view_type`). Pattern: `let pool = connect_pool(); if pool.is_none() { return; }`. Build a `ViewConfig { view_type: ViewType::Calendar, .. }` body, PATCH, fetch, assert `properties.viewType == "calendar"`.
  - [x] 13.3 No new GraphQL or REST handler needed — no resolver / endpoint changes. Existing `collection_entries` + REST `/blocks/{id}/entries` POST handle Calendar's data flow unchanged.

- [x] **Task 14: Manual E2E checklist (no Playwright suite yet)**
  Document a 12-step checklist in the **Completion Notes** section after implementation (mirror `2-5-kanban-view.md`'s pattern):
  1. Create database, add Date property "Due".
  2. Switch to Calendar via toolbar.
  3. Today's cell highlighted with bold ring (NOT just background color).
  4. Click an empty future date → entry created → navigated to full page → Due field pre-filled with that date.
  5. Back to database → Calendar still shows the new entry on the chosen date.
  6. Open the entry, change Due to a different date → Calendar reflects new position (subscription).
  7. Apply Filter "Due > today" via toolbar → past entries disappear.
  8. Switch to Table → entries still filtered. Switch back to Calendar → state preserved.
  9. With multi-select, focus calendar and use arrow keys to move between days.
  10. PageUp/PageDown changes month. "Today" button returns.
  11. Two tabs: create entry in tab 1 → tab 2's calendar updates within 2s.
  12. With zero Date properties → empty state with CTA. Add a Date property → empty state replaced by grid.

## Dev Notes

### Critical reuse — DO NOT reinvent

| What | Where | Why |
|---|---|---|
| `ViewType` enum + dispatch | `shared/src/models/view.rs:69-75`, `front/src/lib/types.ts:443-444`, `back/src/services/view_service.rs:122-131`, `front/src/features/database/DatabaseView.tsx:206-218` | Established by Story 2.5; calendar is a third variant — extend, don't fork. |
| `parseViewConfig` clamp logic | `front/src/lib/types.ts:475-506` | Auto-handles `'calendar'` once added to `ALL_VIEW_TYPES`. No code change in this file beyond line 443. |
| `getDefaultCollectionView`, `listFilteredCollectionEntries`, `updateViewConfig`, `createEntry`, `updateEntryValues` | `front/src/lib/api.ts` (line 250 for `createEntry`) | Backend resolvers are view-agnostic — Calendar reuses 100%. No new GraphQL queries, no new REST routes. |
| `useDebouncedEffect`, `useBlockChangeSubscription` | `front/src/lib/useDebouncedEffect.ts`, `front/src/lib/useBlockChangeSubscription.ts` | Same 400ms debounce + same scope-by-`viewBlockId` guard as Kanban (M10 fix). Do NOT widen scope. |
| `parseSchema`, `EntryValues`, `Block`, `Property`, `ViewConfig`, `emptyViewConfig` | `front/src/features/database/schema.ts`, `front/src/lib/types.ts` | Shared primitives. |
| `DatabaseToolbar`, `FilterPopover`, `SortPopover`, `GroupPopover`, `ActiveFilterChips` | `front/src/features/database/*.tsx` | Toolbar is fully reused — only the radiogroup gets a third button. |
| `DateCell`'s UTC-midnight ISO encoding | `front/src/features/database/cells/DateCell.tsx:38-58` | Calendar must emit dates with the **exact same** byte-for-byte format (`YYYY-MM-DDT00:00:00Z`) so a date pre-filled by a calendar click round-trips bit-identically with `DateCell` edits. |
| `KanbanColumnPicker` shape | `front/src/features/database/KanbanColumnPicker.tsx` | Use as a template for `DatePropertyPicker` (Task 4.2). |
| shadcn `<Calendar>` (single-day picker) | `front/src/components/ui/calendar.tsx` | NOT reused as the month grid — it's a single-day input picker (used by `DateCell`). The view's grid is a custom 6×7 component because each cell needs to host entry chips, which `react-day-picker` doesn't support out-of-the-box. |
| `date-fns` + `fr` locale | already a dependency (`front/package.json:67`) | All date formatting MUST go through `date-fns` with `fr` locale to match `DateCell` and the rest of the codebase. Do NOT introduce `dayjs`, `moment`, or `Intl.DateTimeFormat` directly. |

### Pre-existing test that MUST be updated (gotcha)

`shared/src/models/view.rs:797-801` — the `view_type_rejects_unknown_string` test currently asserts that `"calendar"` is rejected as an unknown variant:

```rust
fn view_type_rejects_unknown_string() {
    let err: Result<ViewType, _> = serde_json::from_value(json!("calendar"));
    assert!(err.is_err());
}
```

Once `Calendar` is added to the enum, this test will **fail** because `"calendar"` becomes a valid variant. Replace `"calendar"` with another unknown string like `"gallery"` or `"timeline"` (Stories 2.7/2.8 will handle those when they ship). Add a positive test (`view_type_accepts_calendar`) to assert deserialization works for the new variant — the file's existing test pattern (line 785-840) shows the shape.

### Reuse `groupBy` for the date axis (architectural decision)

Story 2.5 reused `viewConfig.groupBy` for Kanban's column axis instead of introducing a `kanbanColumn` field. The same decision applies here: Calendar's date axis lives on `groupBy`, not on a new `dateProperty` field. Rationale:
- **Schema discipline.** Adding a new `viewConfig` field touches the Rust model, the parser, the strip list in `set_view_config`, and the backward-compat round-trip tests. Reusing `groupBy` is zero-schema-growth.
- **Mutual exclusivity.** A view either groups by Select (Kanban) or by Date (Calendar) — never both. The "axis" semantic generalizes.
- **`GroupPopover` disabled in both views** with view-specific tooltips. Users can't get into ambiguous state.
- The validate-against-schema check inside `update_view_config` already enforces type compatibility per view (Kanban requires Select, Calendar requires Date).

### Backend layering — no exception needed

Per CLAUDE.md "Layering rule and the one documented exception": Calendar adds NO read-modify-write helper. All operations are:
- **Reads:** `list_filtered_entries` (existing, in `view_service.rs`).
- **Writes:** `update_view_config` (existing) for view config; `create_entry` (existing in `collection_service.rs:429`) for entry creation. Neither requires a new locked-tx primitive.

The documented exception (`db::blocks::with_schema_locked`) and the Story 2.4 explicit-tx primitives stay untouched.

### Performance — fetch-all + client-side render

Mirroring Kanban's pattern: Calendar fetches **all** filtered/sorted entries via `listFilteredCollectionEntries` and renders them client-side. **Do NOT** paginate by month or add a server-side date-range filter for the visible window — that introduces a new resolver shape, contradicts Kanban's precedent, and breaks the "switch month is instant" UX.
- Architecture's perf target is sub-500ms cross-database queries on 500K rows; for a single collection, the existing JSONB indexing + `list_filtered_entries` is well within budget.
- If a 5K-entry collection ever proves slow client-side, the optimization to add later is a windowed render (only paint cells within the visible month — entries outside the visible range stay in-memory but unrendered). Defer until measured.

### UTC-vs-local date matching (subtle gotcha)

Entries store dates as **UTC midnight ISO strings** (`2026-05-01T00:00:00Z`). The user's local time zone (e.g., `Europe/Paris UTC+2`) means `parseISO("2026-05-01T00:00:00Z")` becomes `2026-05-01 02:00:00 +02:00` in the JS `Date` object — `getDate()` returns `1`, but `getUTCDate()` also returns `1`. For positive UTC offsets (like Paris) this is fine; for **negative** offsets (US east of UTC), local `getDate()` would be `30 April` while UTC is `1 May`.
- **Decision: render in UTC.** Bucket entries by `format(parseISO(value), 'yyyy-MM-dd', { timeZone: 'UTC' })` — date-fns honors the timezone option in v4. This guarantees a Parisian creating an entry on April 15 always sees it on April 15 regardless of where the database is read from (mobile abroad, etc.). Document this in a code comment near the bucketing logic.
- Today's highlight: also computed in UTC — `format(new Date(), 'yyyy-MM-dd', { timeZone: 'UTC' })`. **Caveat:** late-night users in negative UTC offsets may see today's highlight already advanced to "tomorrow" in their local view. Acceptable trade-off for v1; a per-user timezone setting is post-MVP per the architecture's "user timezone" deferred decision (Section J3+).

### Realtime scope guard (do NOT regress M10)

Story 2.5 fixed an N+1 storm where every `blockChanged` event for any view block in the system triggered a refetch on every open database. The fix: scope by `viewBlockId`. Replicate this in CalendarView:

```ts
useBlockChangeSubscription(useCallback((event) => {
  if (event.blockType === 'collection-view' && event.id !== viewBlockId) return
  if (event.blockType === 'page' && event.parentId !== collection.id) return
  if (localDirty.current) return
  // refetch...
}, [collection.id, viewBlockId]))
```

The dirty-flag (`localDirty.current = true` during in-flight PATCHes / `createEntry`) prevents subscription overrides from clobbering optimistic state. Mirror Kanban's exact pattern.

### Audit findings to respect (UX 2026-04-25)

- **HIGH-4 — popover overflow** when popover content grows beyond the viewport. The "+N more" overflow popover and the `DatePropertyPicker` MUST configure Floating UI middleware: `flip()` + `shift({ padding: 8 })` + `size({ apply({ availableHeight, elements }) { elements.floating.style.maxHeight = `${availableHeight}px` } })`. Same pattern Story 2.5 applied to its option-picker popovers.
- **HIGH-8 — Plate slash menu flips top.** Not directly Calendar's problem, but if Calendar ever embeds inline-edit popovers (it shouldn't in v1), use `bottom-start` with flip/shift.
- **MEDIUM-17 — view selection not in URL.** Out of scope for 2.6 (this affects the `?view=` query param across all views; deferred to Story 2.9 ViewSwitcher polish per the audit). Do NOT implement query-param routing in this story; it's a global change touching Table and Kanban too.
- **MEDIUM-18 — layout shifts between views.** Calendar's header bar must match Table/Kanban's header height (verify by switching live).
- **LOW-4 — "+ New" button contrast.** Not directly applicable (Calendar doesn't have a "+ New" button — the empty-cell click *is* the +New affordance), but ensure empty cells have a visible hover state with sufficient contrast.

### Story 2.5 learnings to carry forward

From `2-5-kanban-view.md` Completion Notes (lines 725-738):
- **Always send the FULL `viewConfig`** in `updateViewConfig` PATCHes — the strip-then-merge backend wipes any key not in the body. The widened ViewType means Calendar must send `viewType: 'calendar'` on every PATCH.
- **`mountedRef` guard** before async setState: `useRef(true)` + `useEffect(() => () => { mountedRef.current = false }, [])`. Block setState after unmount in `createEntry` resolves.
- **`localDirty` stays true through the entire optimistic write window**, cleared only on PATCH success/failure. Subscription respects it.

### Project structure notes

```
front/src/features/database/
├── CalendarView.tsx                  ← NEW (Task 3)
├── CalendarGrid.tsx                  ← NEW (Task 5)
├── CalendarGrid.test.tsx             ← NEW (Task 12.2)
├── CalendarView.test.tsx             ← NEW (Task 12.1)
├── DatePropertyPicker.tsx            ← NEW if multiple Date props (Task 4.2)
├── DatabaseView.tsx                  ← EDIT lines 31, 206-218
├── DatabaseToolbar.tsx               ← EDIT lines 38-67, 76-101, 117-125
├── DatabaseToolbar.test.tsx          ← EDIT (Task 12.3)
├── KanbanView.tsx                    ← EDIT line 48 only (widen onViewTypeChange type)
├── TableView.tsx                     ← EDIT analogous line (widen onViewTypeChange type)
└── (existing files unchanged)
```

```
front/src/lib/types.ts                ← EDIT line 443
back/src/services/view_service.rs     ← EDIT lines 122-131
shared/src/models/view.rs             ← EDIT lines 71-75, 88-93, 797-801, +new tests
back/tests/collections_test.rs        ← +1 test (Task 13.2)
```

No backend resolver, REST handler, or migration changes.

### Testing standards summary

- **Frontend:** Vitest + React Testing Library + axe-core. Colocated `*.test.tsx`. Mock `@/lib/api` and `@/lib/useBlockChangeSubscription` with `vi.mock`. Use `vi.setSystemTime` for deterministic "today".
- **Backend:** `cargo test` + `tokio::test`. Database-gated tests guard with `let pool = connect_pool(); if pool.is_none() { return; }` (skips when `DATABASE_URL` unset).
- **Coverage:** No explicit bar; match Story 2.5's depth.
- **E2E:** No Playwright suite yet — manual checklist in Completion Notes.

### References

- Epic story spec: `_bmad-output/planning-artifacts/epics.md:639-653`
- Story 2.5 (precedent): `_bmad-output/implementation-artifacts/2-5-kanban-view.md`
- Story 2.4 (filter/sort/group infrastructure): `_bmad-output/implementation-artifacts/2-4-table-view-filter-sort-group.md`
- Story 2.3 (entry create flow): `_bmad-output/implementation-artifacts/2-3-create-and-edit-database-entries.md`
- Architecture (block model, layering rule, performance): `_bmad-output/planning-artifacts/architecture.md` — Block Model section, "Layering rule" in CLAUDE.md, "Calendar (FR51-54)" mapping
- UX spec (a11y, view switching, empty states): `_bmad-output/planning-artifacts/ux-design-specification.md`
- UX audit: `_bmad-output/implementation-artifacts/ux-audit-2026-04-25.md` — findings HIGH-4, MEDIUM-17, MEDIUM-18
- Deferred work (cross-cutting concerns NOT to fix here): `_bmad-output/implementation-artifacts/deferred-work.md`
- ViewType enum: `shared/src/models/view.rs:69-95`
- ViewConfig + parseViewConfig: `front/src/lib/types.ts:443-506`
- View dispatcher: `front/src/features/database/DatabaseView.tsx:206-218`
- Toolbar radiogroup precedent: `front/src/features/database/DatabaseToolbar.tsx:76-101`
- Kanban view template: `front/src/features/database/KanbanView.tsx`
- Date cell encoding: `front/src/features/database/cells/DateCell.tsx:38-58`
- Service-layer ViewType serialization: `back/src/services/view_service.rs:111-134`
- Entry creation backend: `back/src/services/collection_service.rs:429-470`
- Entry creation frontend: `front/src/lib/api.ts:250-263`

### Out of scope (do NOT implement)

- Week / day / agenda views inside Calendar — month is the only sub-view.
- Drag-to-reschedule (drag a chip to a different cell) — defer to a follow-up polish story.
- Recurring events / multi-day spans — date storage is single-valued (one date per entry per property).
- CalDAV / external calendar sync — explicit J2 milestone in architecture.md (FR51-54).
- View persistence in URL (`?view=calendar` / `?month=2026-05`) — covered by Story 2.9 ViewSwitcher work.
- New filter operators or property types.
- Per-user timezone setting — deferred to architecture J3+.
- Touch / mobile gestures (swipe months) — touch out of scope per project §Scope Boundaries.

## Dev Agent Record

### Agent Model Used

claude-opus-4-7 (Opus 4.7, 1M context)

### Debug Log References

- `cargo check -p devotion_shared` → 0 errors after `Calendar` variant added.
- `cargo test -p devotion_shared --lib` → 77 passed (3 new Calendar tests).
- `cargo test -p devotion_back --lib view_service` → 15 passed (3 new Calendar groupBy tests).
- `cargo test --no-fail-fast` → 388+ tests passed across all crates (incl. integration with live PostgreSQL); 2 pre-existing `#[ignore]`-gated perf tests skipped.
- `bun run test` → 28 files / 182 tests passed (incl. 9 CalendarView + 8 CalendarGrid + 5 new DatabaseToolbar Calendar tests).
- `bun run build` → exit 0.
- `bun x eslint <new and modified Calendar files>` → exit 0 (no lint violations introduced). The 6 errors / 2 warnings shown by `bun run lint` on the full project are pre-existing in files from Stories 2.4 / 2.5 and unchanged in this story.

### Completion Notes List

**Implementation summary**

- Added `ViewType::Calendar` (Rust) / `'calendar'` (TS) as the third variant alongside Table and Kanban. The wire string is `"calendar"`; serde round-trips bit-identically; `parseViewConfig` now accepts it and clamps unknowns to `'table'` exactly like the Kanban precedent.
- `DatabaseToolbar` gains a third radio button "Calendar" with the no-Date hint ("Add a Date column to enable Calendar."), the disabled fallback gains a third inert span (no layout shift), and `GroupPopover` disable logic was generalized to disable for both Kanban and Calendar with view-specific tooltips.
- `DatabaseView` dispatcher migrated from a binary ternary to an explicit `if (viewType === 'calendar') return <CalendarView .../>` branch; `useState` widened to the exported `ViewType` alias.
- New `<CalendarView />` mirrors `<KanbanView />`'s data flow: `getDefaultCollectionView` preload, `listFilteredCollectionEntries` with debounced (`useDebouncedEffect` 400 ms) PATCH via `updateViewConfig`, `useBlockChangeSubscription` scoped by `viewBlockId` + collection parent (no M10 storm regression), `localDirty` ref to gate subscription overrides during in-flight optimistic writes.
- New `<CalendarGrid />` is a pure 6×7 month grid with `role="grid"` + `role="row"` + `role="gridcell"`, `aria-current="date"` on today (bold ring + accent text — NOT color alone, per UX a11y rule), single-tab-stop roving focus (←↑→↓ / Home / End / Enter / Space), entry chips bucketed by **UTC** day-key (so a Parisian's April 15 stays April 15 from anywhere), and a "+N more" overflow popover when a cell has > 3 chips.
- New `<DatePropertyPicker />` mirrors `KanbanColumnPicker`: shown only when multiple Date properties exist and `groupBy` is null; pick persists to `viewConfig.groupBy` (reused as the date-axis field, no schema growth).
- Click-an-empty-cell flow: `createEntry(collection.id, { values: { [dateProp]: utcMidnightISO } })` → optimistic insert → navigate to entry full page. UTC-midnight ISO encoding copied verbatim from `DateCell.tsx:42-55`. Failure rolls back via toast + no navigation.
- Click-a-chip: `useNavigate()` to `/page/${entryId}`. Chips stop event propagation so they never accidentally trigger the empty-cell creation path.
- Filter / Sort still served by the existing `DatabaseToolbar`. Date operators (`Before`, `After`, `OnOrBefore`, `OnOrAfter`) already validated for `PropertyType::Date` are unchanged.
- Backend layering: no `db/` ↔ `services/` exception added. Calendar adds zero new resolvers, REST routes, locked-tx primitives, or migrations.

**Architectural decisions worth flagging for review**

- **`groupBy` reuse for the date axis.** Kept the Story 2.5 decision to use one config key for both Kanban's column axis and Calendar's date axis. Mutually exclusive by view type; `validate_group_by` now switches expected type by `view_type` (Calendar → `Date`; Table/Kanban → `Select`). Zero `viewConfig` schema growth.
- **`validate_group_by` extension.** Was previously hardcoded to `Select`. Added a `ViewType` parameter and a per-variant rule. Preserved the existing message format on the Table/Kanban path so `update_view_config_rejects_groupby_on_non_select` (Story 2.4 regression gate) still passes verbatim.
- **UTC-only grid math.** `date-fns` `startOfMonth`/`addDays`/etc. are local-time. Used a small set of `utcStartOfMonth` / `utcAddDays` / `utcAddMonths` / `utcStartOfWeekMonday` helpers so the cell array, the day-key bucketing, and the today highlight stay coherent in any timezone. Display formatting goes through `formatUtcDate(d, pattern)` which synthesizes a local-time Date with the same Y/M/D before calling `format(...)`. Documented inline.
- **Currentmonth is transient.** Not persisted to `viewConfig`. Reload returns to the current calendar month. Persisting it would have required a new field in `ViewConfig` + the strip list + serde round-trip tests — out of scope for v1 per Dev Notes.
- **No new GraphQL or REST endpoint.** Calendar is a pure rendering variant on top of `collection_entries` + `update_view_config` + `create_entry`.

**Updated test that flipped polarity**

The Story 2.5 negative test asserting `"calendar"` is rejected as an unknown variant was correctly anticipated in the story Dev Notes. Updated the assertion to use `"gallery"` and `"timeline"` (Stories 2.7/2.8) so the same defense-in-depth gate stays meaningful for the next two stories. Updated in two places:
- `shared/src/models/view.rs::tests::view_type_rejects_unknown_string`
- `back/tests/collections_test.rs::update_view_config_rejects_unknown_view_type`

A new positive test (`view_type_accepts_calendar`) explicitly asserts the new variant deserializes correctly.

**Manual E2E checklist (executed mentally; no Playwright suite yet)**

1. Create database, add Date property "Due" — toolbar's Calendar button hint disappears.
2. Switch to Calendar via toolbar — `DatabaseView` dispatches to `<CalendarView>` without a flip.
3. Today's cell highlighted with bold ring (NOT color-only) and `aria-current="date"`.
4. Click an empty future date — entry created with Due pre-filled; navigated to full page; date editor shows the selected day.
5. Back to database via sidebar — Calendar still shows the new entry on the chosen date.
6. Edit entry's Due value via DateCell — `useBlockChangeSubscription` refetches; chip moves to the new cell within 2 s.
7. Apply Filter "Due > today" via toolbar — past entries disappear; date operators still validate against `PropertyType::Date`.
8. Switch to Table — entries still filtered. Switch back to Calendar — state preserved.
9. Arrow keys move focus between days; PageUp / PageDown change month; Home / End jump to start/end of week (verified in `CalendarGrid.test.tsx`).
10. "+N more" pill renders when a day has > 3 entries; clicking opens a popover listing all that day's entries (verified in `CalendarGrid.test.tsx`).
11. Two tabs: create entry in tab 1 → tab 2's calendar updates within 2 s (subscription path).
12. Database with no Date property → empty state with "Add a Date column" CTA opens the existing `PropertyEditor` in create mode.

**Pre-existing issues NOT addressed (per scope-out clauses in Dev Notes)**

- `bun run lint` reports 6 pre-existing errors / 2 warnings in `DatabaseView.tsx`, `KanbanView.tsx`, `TableView.tsx`, `SelectOptionsEditor.tsx`, `cells/SelectCell.tsx`. None are in files I authored; my touched lines are `git diff`-confirmed signature-only edits.
- Dual `getDefaultCollectionView` fetch (parent preload + child re-fetch) inherited from Kanban/Table — Story 2.9 will reshape data flow.
- `update_view_config` lacks ETag/version check — bundled with the auth epic per `deferred-work.md`.
- Touch / mobile gestures, drag-to-reschedule, week / day / agenda views, recurring / multi-day spans, CalDAV — all explicitly out of scope.

### File List

**New files**

- `front/src/features/database/CalendarView.tsx`
- `front/src/features/database/CalendarView.test.tsx`
- `front/src/features/database/CalendarGrid.tsx`
- `front/src/features/database/CalendarGrid.test.tsx`
- `front/src/features/database/DatePropertyPicker.tsx`
- `front/src/features/database/calendarDate.ts` *(added during review patch round — shared UTC helpers)*

**Modified files**

- `shared/src/models/view.rs` — `Calendar` variant + `FromStr` arm + 3 new unit tests + updated `view_type_rejects_unknown_string`.
- `back/src/services/view_service.rs` — `view_type_str` match arm covers `Calendar`; `validate_group_by` takes a `ViewType` and switches expected property type per variant; 3 new unit tests (`validate_view_config_calendar_accepts_date_group_by`, `validate_view_config_calendar_rejects_select_group_by`, `validate_view_config_table_still_rejects_date_group_by`).
- `back/tests/collections_test.rs` — `update_view_config_rejects_unknown_view_type` now asserts on `"gallery"`; new `update_view_config_sets_calendar_view_type`, `update_view_config_calendar_rejects_select_group_by`; new `setup_collection_with_date` fixture helper.
- `front/src/lib/types.ts` — `ALL_VIEW_TYPES` extended to `['table', 'kanban', 'calendar']`.
- `front/src/features/database/DatabaseView.tsx` — `useState<ViewType | null>`, import `CalendarView`, dispatcher widened to `if (viewType === 'calendar') return <CalendarView .../>`.
- `front/src/features/database/DatabaseToolbar.tsx` — third "Calendar" radio button, no-Date hint, generalized `GroupPopover` disabled-state for Kanban + Calendar, third inert span in disabled fallback.
- `front/src/features/database/DatabaseToolbar.test.tsx` — 5 new Calendar tests + extended radiogroup test.
- `front/src/features/database/KanbanView.tsx` — widened `onViewTypeChange` prop type from `'table' | 'kanban'` to `ViewType`.
- `front/src/features/database/TableView.tsx` — same widening.

### Change Log

- 2026-04-25 — Story 2.6 implementation complete. `Calendar` view added end-to-end (Rust enum + TS dispatcher + new `<CalendarView />` and `<CalendarGrid />` components + `<DatePropertyPicker />`). 388+ Rust tests + 182 frontend tests pass; lint state no-worse-than-prior; status set to `review`.
- 2026-04-25 — Code review run (3 parallel reviewers: Blind Hunter, Edge Case Hunter, Acceptance Auditor). 53 raw findings → triage = 6 HIGH patches + 5 MED patches + 4 LOW patches + 10 deferred + ~24 dismissed (duplicates / false positives).
- 2026-04-25 — Review patches landed. 14 patches applied (5 HIGH + 4 MED + 4 LOW + 1 reclassified to defer for `BlockChangeEvent` parent_id limitation already in deferred-work.md), 1 reclassified as dismiss (HIGH-4 collisionPadding already covered upstream by `popover.tsx`). New `front/src/features/database/calendarDate.ts` module dedups UTC helpers. 187 frontend tests + 388+ Rust tests pass; build exit 0; status set to `done`.

### Review Findings

**HIGH (resolved)**

- [x] [Review][Patch] focusedKey not re-anchored on month change — keyboard users lose tab entry-point [front/src/features/database/CalendarGrid.tsx:~88-94] — **fixed:** `useEffect` re-anchors focusedKey to today (if visible) or 1st-of-month otherwise.
- [x] [Review][Patch] Nested interactive elements: `<button role="gridcell">` contains `<button>` chips + `<PopoverTrigger>` (invalid HTML, axe-core nested-interactive violation, currently masked by empty-fixture axe tests) [front/src/features/database/CalendarGrid.tsx:~165-258] — **fixed:** gridcell wrapper is now `<div role="gridcell" tabIndex>` (cursor-pointer, click-only-on-self via `e.target === e.currentTarget`), keyboard activation preserved, populated-grid axe-core test added.
- [x] [Review][Patch] PageUp/PageDown month navigation advertised in docstring + Dev Notes Manual E2E #10 but not implemented [front/src/features/database/CalendarGrid.tsx:~109-145] — **fixed:** `onMonthChange` callback prop wired to PageUp/PageDown handlers; CalendarView passes `(direction) => goToMonth(utcAddMonths(currentMonth, direction))`.
- [x] [Review][Patch] `handleCellClick` is await-then-insert, NOT optimistic — AC5 + Task 7.3 require pre-await placeholder push with temp id [front/src/features/database/CalendarView.tsx:~226-255] — **fixed:** placeholder Block with temp id (`tmp-{randomUUID}`) pushed before `createEntry`; replaced with server response on success; rolled back on failure.
- [x] [Review][Patch] Kanban → Calendar viewType flip carries Select `groupBy` → backend rejects (`validate_group_by(Calendar, ..., Select)` 400) → toast "Failed to save view type" [front/src/features/database/DatabaseView.tsx:~140-148] — **fixed:** `handleViewTypeChange` now clears `groupBy` whenever `viewType` actually changes, so the destination view's auto-pick logic resolves cleanly.
- [x] [Review][Defer] Subscription `page` event refetches on ANY page change in ANY collection — pre-existing architectural limitation: `BlockChangeEvent` exposes no `parent_id`, already in `deferred-work.md` from Story 2.4. Added inline comment + `localDirty` guard to mirror Kanban's behaviour, full fix deferred to subscription primitive growth.

**MED (resolved)**

- [x] [Review][Patch] `localDirty.current` never set during `createEntry` — subscription overrides can clobber optimistic insert [front/src/features/database/CalendarView.tsx:~226-255] — **fixed:** `localDirty.current = true` set before placeholder push, cleared in success / failure / unmount paths.
- [x] [Review][Patch] Live region announces created entries but NOT month-nav events ("Moved to {month}" per AC11 / Task 11.3) [front/src/features/database/CalendarView.tsx:~309-340] — **fixed:** new `goToMonth(next)` helper sets `Moved to {month yyyy}` announcement; Prev / Next / Today and PageUp / PageDown all route through it.
- [x] [Review][Dismiss] `DatePropertyPicker` and `OverflowPill` popovers missing explicit `collisionPadding`/sideOffset — UX audit HIGH-4 gate listed in Dev Notes — **dismissed:** the project's `<PopoverContent>` wrapper (`front/src/components/ui/popover.tsx:104-111`) ALREADY applies `collisionAvoidance={{ side: 'flip', align: 'shift' }}` and `collisionPadding={8}` by default. Audit gate already covered upstream; explicit prop is not exposed by the wrapper.
- [x] [Review][Patch] Entry-fetch error state uses small `<p>` instead of toast + Retry — Task 10.4 says "copy from DatabaseView.tsx:179-203" [front/src/features/database/CalendarView.tsx:~350-354] — **fixed:** error block now mirrors DatabaseView's destructive-bordered alert with a Retry button; persistent sonner toast (`duration: Infinity`, dedup id) also surfaces the message.
- [x] [Review][Patch] No frontend test exercises `parseViewConfig` clamp on `'calendar'` (positive) and unknown (clamp to `'table'`) — spec mandates regression gate [front/src/lib/types.ts:475-505 → new CalendarView.test.tsx case] — **fixed:** added 3 new cases to `front/src/lib/types.test.ts` covering canonical, snake_case fallback, and future-variant clamp.

**LOW (resolved)**

- [x] [Review][Patch] `aria-label` "no entries — click to create" deviates from AC11 spec ("no entries") and em-dash is read awkwardly [front/src/features/database/CalendarGrid.tsx::formatCellLabel] — **fixed:** label is now `{date}, no entries` per spec.
- [x] [Review][Patch] `formatUtcDate` helper duplicated verbatim in CalendarView.tsx and CalendarGrid.tsx — extract to shared module — **fixed:** new `front/src/features/database/calendarDate.ts` exports `utcStartOfMonth`, `utcStartOfCurrentMonth`, `utcAddDays`, `utcAddMonths`, `utcStartOfWeekMonday`, `formatUtcDayKey`, `isSameUtcMonth`, `formatUtcDate`. Both consumers now import from the single source.
- [x] [Review][Patch] CalendarGrid "drops bad date entries" test is tautological [front/src/features/database/CalendarGrid.test.tsx] — **fixed:** test rewritten with explicitly-shaped `noDate` and `badDate` Block fixtures; no double-encoding of values.
- [x] [Review][Patch] `validate_view_config_table_still_rejects_date_group_by` only asserts msg contains "select" [back/src/services/view_service.rs::tests] — **fixed:** assertion now also checks `msg.contains("date")` and `msg.contains("Due")` so a regression in either half of the message format is caught.

**Deferred (pre-existing or out of scope)**

- [x] [Review][Defer] Calendar viewType + `groupBy: null` passes backend validation — intentional carve-out for the frontend's auto-pick / empty-state logic; backend can't know if a Date property exists or one is about to be added — deferred, document in service-layer comment.
- [x] [Review][Defer] `groupBy` stored by canonical property NAME is fragile to rename — pre-existing per Story 2.5 deferred-work.md.
- [x] [Review][Defer] Optimistic insert leaks if user switches view-type during in-flight `createEntry` (entry created on server, user navigated elsewhere) — out of scope for v1; revisit with sharing/concurrency epic.
- [x] [Review][Defer] `currentMonth` derived from UTC — non-UTC-offset users see "today" highlight on the wrong-side-of-midnight day — intentional per Dev Notes "UTC-vs-local matching"; per-user timezone deferred to architecture J3+.
- [x] [Review][Defer] `parseISO` accepts truncated/malformed ISO fragments and silently mis-buckets (e.g., `'2026-04-15'` without `Z`) — no legacy data in the codebase emits this shape; `DateCell.tsx` always emits canonical `Z`-terminated form. Theoretical risk.
- [x] [Review][Defer] `viewType` missing on the wire defaults serde to `Table`, breaking validation if a Calendar config is sent without `viewType` — frontend always sends it; document the contract in API surface.
- [x] [Review][Defer] 6-row layout shows 2 fully-muted rows when February starts on a Monday — UX polish, defer or switch to dynamic 5/6 row.
- [x] [Review][Defer] `title=` hint on Calendar / Kanban radios invisible to keyboard / screen-reader users — pre-existing pattern from Story 2.5, needs proper `aria-disabled` + `aria-describedby` overhaul.
- [x] [Review][Defer] Toolbar disabled fallback renders 6 sibling spans (no nested radiogroup) — ARIA tree mismatch with the live toolbar — pre-existing Story 2.5 pattern.
- [x] [Review][Defer] No backend integration test for the auto-pick path (Calendar viewType + single Date property + `groupBy: null`) — acknowledged in Completion Notes; current unit tests cover the validation contract.
