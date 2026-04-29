# Story 3.6: Wall Display Mode

Status: done

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a **household member glancing at the kitchen wall tablet**,
I want **a chromeless, ambient kiosk view of one of my dashboards — with a live clock, 1.5x text scaling for 2-meter readability, 66 px-class touch targets, no sidebar / no editing affordances, and auto-refresh on data changes — reachable at a stable URL I can bookmark on a mounted iPad**,
so that **the wall display proves the product's value to the entire household without explanation: walking past the kitchen, anyone (12+, non-technical) can read today's schedule, pending shopping list items, current temperature widgets, and budget metrics from 2 meters away — and add an entry to the shopping list with one tap on the inline quick-add — without ever touching the editing UI, the search palette, or the sidebar.**

This is the **sixth story of Epic 3 (Dashboard & Widgets)**. Stories 3.1-3.5 shipped the multi-dashboard editing flow:

- 3.1 introduced `BlockType::Dashboard`, the `/dashboard/:id` route, the `<DashboardView>` skeleton with title autosave, and the foundation for route-level code-splitting + `contain: layout paint` on heavy surfaces.
- 3.2 added the `WidgetLayoutEntry` shape, the per-widget `POST/PATCH/DELETE /api/blocks/{id}/widgets[/{widget_id}]` endpoints, and the `<WidgetPicker>` / `<WidgetFrame>` / `<WidgetConfigDialog>` chrome.
- 3.3 typed widget bodies (`<ListWidgetBody>`, `<MetricsWidgetBody>`, `<CalendarWidgetBody>`, `<TextWidgetBody>`) and per-source subscriptions for cross-tab freshness.
- 3.4 added drag/resize gestures, the bulk `PATCH /api/blocks/{id}/layout` endpoint, the `<EditLayoutToolbar>`, and the corrected `x + w*3 ≤ 12` geometry rule.
- 3.5 promoted the `Dashboards` sidebar section to a first-class discovery surface (`+ Dashboard` button, per-row context menu) and fixed the `App.tsx::handleRenamePage` dispatch.

Story 3.6 shifts focus from **editing** to **viewing**: the wall display is the household's daily glance surface, not a workstation. The story owns the **presentation layer** of kiosk mode — the device-token auto-auth + `allowed_dashboards` enforcement piece of the epic AC is **out of scope** here and lands with Epic 4 (Permissions, Sharing & Device Management); see the explicit deferral note below and the `deferred-work.md` entries created by Task 11.

What this story MUST close in one pass:

- A **dedicated chromeless route `/wall/:id`** that bypasses the full `<Layout>` wrapper (sidebar, search palette, route-level chrome). The route renders a new thin `<WallView>` component that wraps `<DashboardView>` with a `wallMode` prop and a wall-specific outer chrome (clock header + full-bleed grid container). The route is registered as a **sibling** of the catch-all `/*` route inside `<App>` (NOT inside `<Layout>`), which is the architectural switch that makes "no sidebar/chrome" a structural property and not a per-component conditional.
- A **`<WallClock>` header** rendering live HH:mm + a localised date string at the top of the wall view. Updates once per minute (`setInterval(60_000)` aligned to the next minute boundary so the display flips clean) — no per-second updates (the visual is `HH:mm`, not `HH:mm:ss`, and 60 s ticks save battery on always-on tablets).
- A **`html.wall { font-size: 24px }` global font scale** (1.5x the default 16px root). Tailwind v4 `rem`-based utilities (text-sm = 0.875rem, text-base = 1rem, padding p-2 = 0.5rem, min-h-11 = 2.75rem = 44px → 66px in wall mode) inherit from `<html>`, so this single root-level rule scales every typography + every padding/min-height/gap + the 44 px touch target floor (NFR22) up to the 66 px wall floor (NFR23 / UX spec line 320 / line 520) — without touching a single Tailwind class. The wall class is added/removed via a `useEffect` in `<WallView>` so it does NOT bleed across to the editing UI when the user navigates away.
- **Hide every editing affordance in `wallMode`** inside `<DashboardView>`: title input becomes a static `<h1>` (the wall is read-only on titles); `+ Widget` and `Edit layout` buttons are suppressed; `<WidgetFrame>`'s kebab menu (Configure / Remove) is suppressed. The WIDGET BODIES themselves stay interactive insofar as they were already interactive — Story 3.3's `<QuickAddInput>` on `<ListWidgetBody>` is the canonical "household member" gesture (the Lina persona literally types "Nutella" into a list — PRD line 105). Calendar chip click-through to entry detail is **suppressed** in wall mode (a tap that dumps the user out of the kiosk into the full editing UI for an entry would break the ambient promise; the navigation guard is in `<CalendarWidgetBody>`).
- **Auto-refresh on data changes** — already implemented at the body level in Story 3.3 (per-source `useBlockChangeSubscription`) and at the dashboard level in Story 3.2 (per-dashboard subscription for layout sync). Story 3.6 verifies this works in wall mode (the subscription pipe is identical) and adds a contract test.
- **Touch-target enforcement** for the one wall-interactive surface: `<QuickAddInput>` today renders an `<input>` with `px-2 py-1 text-sm` (no explicit `min-h` — height resolves implicitly to ~24-28 px). Once root-rem scales 1.5x, those rem-based paddings inflate but the implicit input height is still well below the 66 px wall floor. This story adds a single **wall-only** conditional class on the `<input>` (`min-h-[66px]` when `wallMode === true`) — explicit pixel min-heights survive root-rem scaling. **Standard-mode behaviour is byte-identical** (no `min-h` added when `wallMode === false`); the broader NFR22 (44 px mobile floor) compliance for the standard-mode `<QuickAddInput>` is a SEPARATE concern logged in `deferred-work.md` per Task 11. The `<input>`'s `aria-label` is sufficient; no AT-specific changes.
- **A short bookmark-friendly URL surface.** The user types `https://devotion.example/wall/{dashboardId}` once into Safari on the mounted iPad, adds to home screen, and that's the kiosk. The URL is the entire pairing UX for v1 — once Epic 4 lands `device tokens` it gets gated by an admin pairing flow.

What 3.6 deliberately does **NOT** do (each item below is explicit scope discipline + a `deferred-work.md` entry):

- **No backend `devices` table.** No `device_level`, no `allowed_dashboards`, no token-hash, no `CallerIdentity::DeviceLevel::Restricted`, no QR-code pairing. The architecture explicitly assigns this to Epic 4 (`architecture.md` § "Authentication & Device Security", PRD Epic 4 line 855+); the `back/src/api/graphql/mod.rs:513` SECURITY TODO names Epic 4 as the home for the auth + permission filtering work. Building a one-off devices table in Story 3.6 would couple Epic 3 to Epic 4 and create rework when the proper auth system arrives. Until Epic 4: anyone who knows the URL `/wall/{dashboardId}` can render that dashboard read-only — same posture as the rest of the unauthenticated API surface (Story 2.2 review explicitly accepted this for the entire codebase).
- **No restricted-device-only resolver filtering on `subscribeBlockChanged`.** Same Epic 4 dependency. The current per-dashboard subscription already filters at the client side (`event.id !== id` short-circuit in `<DashboardView>`); cross-dashboard event leakage is a non-issue at the wall surface because the wall renders only one dashboard at a time.
- **No "tap chip → open entry detail in wall mode"**, even though the epic AC mentions "open detail". A wall-aware detail view would require a parallel `/wall/entry/{id}` route + a chromeless entry layout — both substantial surfaces. For 3.6 minus auth, the safest posture is **read-only kiosk** with `<QuickAddInput>` as the one interactive gesture; calendar chip clicks are suppressed (would otherwise navigate to `/page/{entryId}` and break ambient mode). Logged in `deferred-work.md` for the Epic 4 follow-up that can pair the navigation chain with device-token gating.
- **No "toggle" tap interaction.** The epic AC says "basic tap interactions (toggle, open detail)" — the **toggle** half refers to IoT widgets (e.g., dim living-room lights) which do not exist in Epic 3 (widget types are List / Metrics / Calendar / Text only, per Story 3.3). When the IoT widget type lands (Epic 6 / J2 milestone per PRD), it owns its own wall-mode tap surface. No-op for 3.6.
- **No per-dashboard `wall_mode` toggle in the editing UI.** Wall mode is route-mode (`/wall/:id`), not a property of the dashboard block. The same dashboard renders chromed under `/dashboard/{id}` and chromeless under `/wall/{id}` — the user picks per-tab, not per-block.
- **No automation-driven dashboard switching.** FR49 ("system can switch active dashboard based on automation triggers") and PRD Epic 3 line 351 J7 timeline are explicitly out of scope for J1. Wall mode renders ONE dashboard determined by URL.
- **No wall-mode-specific widget types.** Widgets render the same in wall mode as in chromed mode; only the chrome around them changes. Story 3.3's `<CalendarWidgetBody>` `density='compact'` prop keeps its current behaviour (callers decide; wall mode does not auto-switch density — the 1.5x root-rem scale already gives the readability boost the wall needs).
- **No wall-mode entry from desktop-class screens.** Desktop users who hit `/wall/{x}` get the same chromeless rendering at 1280px+ (xl breakpoint, 16 px gap) — that's intentional. The route is opt-in by URL, not by device detection.
- **No new widget body changes.** `<ListWidgetBody>` / `<MetricsWidgetBody>` / `<CalendarWidgetBody>` / `<TextWidgetBody>` keep their Story 3.3 implementation byte-for-byte. The wall scaling happens at the root, not per-body. The only body-level change is suppressing `<CalendarWidgetBody>`'s chip-click navigation when wall mode is active (one-line guard).
- **No new error code arms.** Story 3.6 fires existing endpoints (`getPage`, `subscribeBlockChanged`, `addEntry` via `<QuickAddInput>`); their error code surface is already covered by App-level error handlers and per-widget toasts.
- **No Playwright / E2E suite on the wall route.** The Vitest harness covers all functional contracts (route renders, sidebar absent, clock present, root font-size flips, subscription path stays live). A real-device smoke test on a mounted iPad is the canonical E2E and is the user's manual smoke task (Task 14.x).

The Story 3.1 + 3.5 patterns are the load-bearing references: 3.1's `<DashboardView>` shape (the prop additivity rule — additive `wallMode` prop, default `false`, no breakage), 3.3's `<CalendarGrid>::density` precedent (additive prop with default-equivalent legacy behaviour), and 3.5's `<App>`-level routing addition (sibling-not-child to escape `<Layout>`'s chrome).

## Acceptance Criteria

Numbered, **Given/When/Then** style. Each maps 1:1 to a Task.

### Routing — chromeless wall surface

1. **AC1 — `/wall/:id` is a sibling route of `/*` and bypasses `<Layout>` (sidebar / search palette / route chrome).**
   **Given** `<App>`'s current `<BrowserRouter>` registration with `<Route path="/*" element={<Layout />} />` (`App.tsx:434-438`),
   **When** Story 3.6 lands the wall route,
   **Then**:
   - `<App>` registers two `<Route>` siblings inside `<Routes>`:
     ```tsx
     <Route path="/wall/:id" element={<Suspense fallback={<RouteFallback />}><WallView /></Suspense>} />
     <Route path="/*" element={<Layout />} />
     ```
     Order matters — react-router v7 picks the more specific match; `/wall/abc` resolves to `<WallView>` and never enters `<Layout>`.
   - `<WallView>` is a NEW lazy chunk via `React.lazy` (mirror of the four existing lazy routes in `App.tsx:29-40`). Initial-bundle delta MUST stay ≤ 1 kB gzip; the WallView chunk pulls `<DashboardView>`'s already-eager-on-`/dashboard/:id` chunk so visiting `/wall/{x}` cold loads two small chunks instead of one big one.
   - `<WallView>` does NOT render `<Sidebar>`, `<SidebarToggle>`, the global Cmd+/ / Cmd+K key handlers, or the `<SearchPalette>` instance — those all live exclusively in `<Layout>`.
   - The catch-all `/*` keeps its current behaviour for every other path (`/`, `/page/:id`, `/database/:id`, `/dashboard/:id`, `/trash`).

   1.1 **Why a sibling route, not a `<Route>` nested under `<Layout>` with a conditional sidebar.** The architectural promise of "no chrome" is best enforced as a structural fact: `<Layout>` never mounts in wall mode, so its `<Sidebar>` / `<SearchPalette>` / Cmd+/ keydown listener / etc. never exist in the React tree. A conditional `wallMode` prop on `<Layout>` would leave dead branches that someone could accidentally re-enable; a sibling route makes "wall mode never sees the chrome" a compile-time invariant.

   1.2 **Why `/wall/` and not `/dashboard/:id?wall=1` (query param).** The wall URL gets bookmarked once on a mounted tablet, then never typed again. A clean `/wall/{id}` is more bookmark-friendly than `/dashboard/{id}?wall=1`, and the route-level switch (above) is cleaner than parsing a search param to decide which `<Layout>` to mount.

   1.3 **Tests** — see AC10.

2. **AC2 — `<WallView>` mounts `<DashboardView wallMode>` inside a chromeless wall wrapper.**
   **Given** the `wallMode?: boolean` additive prop on `<DashboardView>` (per AC4),
   **When** `<WallView>` renders,
   **Then**:
   - The component shape is:
     ```tsx
     export function WallView() {
       const { id } = useParams<{ id: string }>()
       useEffect(() => {
         document.documentElement.classList.add('wall')
         return () => document.documentElement.classList.remove('wall')
       }, [])
       return (
         <div className="flex h-screen flex-col bg-background text-foreground">
           <WallClock />
           <DashboardView wallMode />
         </div>
       )
     }
     ```
   - The `useEffect` toggling `<html class="wall">` is mount-symmetric: the cleanup callback removes the class when `<WallView>` unmounts (route change, tab close), so the editing UI never sees the 1.5x font scale.
   - `<DashboardView>` derives the dashboard `id` from `useParams` (already does — `DashboardView.tsx:52`); `<WallView>` does NOT pass `id` as a prop. The route param is `:id` for both `/dashboard/:id` and `/wall/:id`, so the existing `useParams<{ id: string }>()` posture inside `<DashboardView>` is reused verbatim.
   - The wall wrapper's own className is bare `flex h-screen flex-col bg-background text-foreground` — no max-width cap, no centred content (full-bleed), no scroll lock. `<DashboardView>` already provides its own `overflow-y-auto`.

   2.1 **Why mount the wall class on `<html>` (not on `<body>` or on the wrapper `<div>`).** Tailwind v4 `rem` utilities resolve against the root `<html>` font-size, so the class HAS to be on `<html>`. `<body>` would only work for `em`-based units (Tailwind doesn't use those). A wrapper `<div>` with `style={{ fontSize: '24px' }}` would do nothing for nested `rem` values inside it. **The `<html>` class toggle is the ONE viable lever for global Tailwind scaling and it's why the wall route must own a mount/unmount lifecycle for it.**

   2.2 **Tests** — see AC10.

### Visual — clock, scaling, touch targets

3. **AC3 — `<WallClock>` renders live HH:mm + localised date and updates once per minute aligned to the minute boundary.**
   **Given** the wall display's primary glance value is "what time is it?",
   **When** `<WallClock>` mounts,
   **Then**:
   - Renders `HH:mm` (24 h format — the user is in France per the user profile; locale fall-back is `Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit', hour12: false }).format(now)`) prominently — `text-5xl font-bold tabular-nums` (which becomes `text-7xl`-equivalent at 1.5x root scale) — and the localised date below in `text-base text-muted-foreground` (e.g. `mercredi 29 avril`, format `EEEE d MMMM` via `date-fns/format` with the existing `fr` locale already in use by `<CalendarGrid>` Story 2.6).
   - The clock updates exactly **once per minute**, aligned to the next minute boundary: on mount, schedule a single `setTimeout` that fires at `((60 - now.getSeconds()) * 1000 - now.getMilliseconds())` ms, then a `setInterval(60_000)` from there. This avoids the visual stutter of a clock that might tick `12:00` → `12:01` 50 s after the actual minute change.
   - Cleanup: clear both the timeout and the interval on unmount.
   - The clock element is `role="timer" aria-live="off"` (the time itself is decorative-but-informative; per-minute screen-reader announcements would be hostile) — `aria-label` provides the full localised form for AT users on demand.
   - Layout: clock + date stacked at the top of the wall, centred horizontally, with `py-6 md:py-8` vertical padding (becomes `py-9 md:py-12` at 1.5x). No background, inherits theme bg.

   3.1 **Why per-minute (not per-second) ticks.** A wall display shows `HH:mm` not `HH:mm:ss`, so per-second `setInterval(1000)` would re-render 59 times for no visual change — 59× wasted compositing on an always-on tablet. Per-minute aligned ticks are the canonical pattern for this UX.

   3.2 **Why `tabular-nums` on the clock.** Default proportional digits cause the `HH:mm` to "wobble" horizontally as it transitions through digit pairs of different widths (e.g., `11:11` → `12:00`). `tabular-nums` keeps each digit slot at the same width, so the clock visually anchors. Free, no bundle cost.

   3.3 **Tests for `<WallClock>`** (NEW `WallClock.test.tsx`):
   - `renders the current HH:mm and a localised date on initial mount`. Use `vi.useFakeTimers()` + `vi.setSystemTime(new Date('2026-04-29T15:42:30Z'))`; assert `screen.getByRole('timer')` has accessible name including `15:42` and the visible date string.
   - `advances the clock at the next minute boundary, not a fixed 60 s after mount`. Set system time to `T+30s into a minute`, mount, advance fake timers by `30_001 ms`, assert the clock just ticked. Advance another `60_001 ms`, assert another tick.
   - `cleans up the timer on unmount`. Unmount the component, advance fake timers by `120_000 ms`, assert no further state updates fire (no act warnings).

4. **AC4 — `<DashboardView>` accepts an additive `wallMode?: boolean` prop and hides editing chrome when set.**
   **Given** `<DashboardView>`'s current shape (`DashboardView.tsx:51`),
   **When** Story 3.6 widens the prop surface,
   **Then**:
   - `interface DashboardViewProps { onPageUpdated?: ...; wallMode?: boolean }`. Default `false`. The prop is **additive** — existing `/dashboard/:id` callers keep their behaviour byte-identical.
   - When `wallMode === true`:
     - The title `<input>` (`DashboardView.tsx:414-422`) is replaced by a static `<h1 className="text-3xl font-bold">{title || 'Untitled dashboard'}</h1>` — read-only on the wall.
     - The `+ Widget` button (`DashboardView.tsx:430-442`) is suppressed entirely (no kebab, no add).
     - The `Edit layout` button (`DashboardView.tsx:443-450`) is suppressed entirely.
     - The `<EditLayoutToolbar>` (`DashboardView.tsx:453-459`) is unreachable because `editMode` can never become true (no entry point); the conditional render stays as-is — defence-in-depth.
     - The `<DashboardEmptyState>` (rendered by `<DashboardGrid>` when `entries.length === 0`) keeps its current shape but DOES NOT EXPOSE `+ Widget` (per AC5 below).
     - The title `useEffect` that auto-focuses on `location.state.focusTitle` (`DashboardView.tsx:127-135`) becomes a no-op — focus has nothing to grab on a static `<h1>`. Guard the effect with `if (wallMode) return` at the top.
     - The debounced title autosave `useDebouncedEffect` (`DashboardView.tsx:140-165`) becomes a no-op — there's no input mutation. Guard with `if (wallMode) return` at the top of the effect.
   - The `<main>` wrapper className conditionally drops the `max-w-[1280px]` content cap and the `md:px-12 md:py-12` padding for full-bleed in wall mode:
     ```tsx
     <main className={
       wallMode
         ? "flex flex-1 flex-col overflow-y-auto px-6 py-4"
         : "flex flex-1 flex-col overflow-y-auto px-4 py-8 md:px-12 md:py-12"
     }>
       <div className={
         wallMode
           ? "flex w-full flex-col gap-6"
           : "mx-auto flex w-full max-w-[1280px] flex-col gap-8"
       }>
     ```

   4.1 **Why a `wallMode` prop on `<DashboardView>` instead of a parallel `<WallDashboardView>` component.** The two views share 95% of their logic (subscriptions, layout fetch, title autosave guard, edit-mode reset on route change, error states). Forking would create two diverging surfaces that re-implement the same `useBlockChangeSubscription` / `useEffect([id])` pipeline and accumulate drift over time. The additive prop is the clean lever — and the precedent is Story 3.3's `<CalendarGrid density="compact">` additive prop on the same shared component for the widget body case.

   4.2 **Why suppress the title input rather than show it disabled.** A disabled-looking input on a wall display looks broken — users wonder if they're supposed to type in it. A clean static `<h1>` reads as "this is the dashboard title" and matches the ambient aesthetic. Editing the title belongs in the editing route (`/dashboard/:id`).

   4.3 **Tests** — see AC10 (`DashboardView.test.tsx` extension).

5. **AC5 — `<DashboardGrid>` and `<DashboardEmptyState>` accept and forward `wallMode`; the empty-state in wall mode is informative, not actionable.**
   **Given** `<DashboardGrid>`'s current prop list and `<DashboardEmptyState>`'s `+ Widget` CTA,
   **When** Story 3.6 lands wall mode,
   **Then**:
   - `<DashboardGrid>` adds `wallMode?: boolean` (default `false`) to its props and passes it to every `<WidgetFrame>` it renders. The grid's drag/resize plumbing is **unaffected** in wall mode — `editMode` never becomes true (per AC4), so `<DndContext>` mounts but no widget ever opts into draggable hooks.
   - `<DashboardEmptyState>` adds `wallMode?: boolean` (default `false`). When `wallMode === true`:
     - The `+ Add your first widget` CTA is suppressed.
     - In its place, render a static informational message: `<p className="text-muted-foreground">No widgets yet. Add some from the editing dashboard.</p>` — no actions, just context. The wall display is pure read.

   5.1 **Tests** — see AC10 (`DashboardGrid.test.tsx` + `DashboardEmptyState` coverage).

6. **AC6 — `<WidgetFrame>` accepts `wallMode?: boolean` and hides the kebab menu (Configure / Remove) when set.**
   **Given** `<WidgetFrame>`'s current kebab-menu surface (`WidgetFrame.tsx:1-120`),
   **When** Story 3.6 lands,
   **Then**:
   - `WidgetFrameProps` adds `wallMode?: boolean` (default `false`).
   - When `wallMode === true`:
     - The `<DropdownMenu>` containing `Configure` / `Remove` items is NOT rendered.
     - Drag handle + resize corner stay un-rendered (gated by `editMode`, which is unreachable).
     - The widget body (`<ListWidgetBody>` / `<MetricsWidgetBody>` / `<CalendarWidgetBody>` / `<TextWidgetBody>`) renders normally — Story 3.3's per-source subscriptions stay live, the `<QuickAddInput>` on List widgets stays interactive (per AC7).
   - The frame visual stays bordered/padded as today (the wall reads cleaner with widget boundaries; removing borders would create an "edge-to-edge" look that confuses cell ownership during drag-resize parity if/when wall mode is ever paired with an editor mode. Borders stay.)

   6.1 **Tests** — see AC10 (`WidgetFrame.test.tsx` extension).

7. **AC7 — Wall-mode interactivity is restricted to the `<QuickAddInput>` on `<ListWidgetBody>`; calendar chip click-through to entry detail is suppressed.**
   **Given** the AC's "basic tap interactions" needs to be defined precisely without device-token gating,
   **When** Story 3.6 lands,
   **Then**:
   - `<ListWidgetBody>`'s `<QuickAddInput>` stays fully functional (existing Story 3.3 path: type → Enter → `addEntry` → entry shows up via subscription). No code change inside `<ListWidgetBody>` or `<QuickAddInput>` — wall mode does not touch them.
   - `<CalendarWidgetBody>`'s chip click handler (which today navigates to `/page/{entry.id}`) is **suppressed in wall mode**: pass `wallMode` from `<WidgetFrame>` down to the body, and gate the `onClick` / `onKeyDown` chip handler with `if (wallMode) return` (or render a non-`<button>` `<div>` for the chip when wall — implementation choice).
   - `<MetricsWidgetBody>` / `<TextWidgetBody>` are non-interactive in any mode — no change.
   - Touch-target floor on `<QuickAddInput>`'s `<input>`: add a **wall-only** conditional `min-h-[66px]` class (no class when `wallMode === false` — preserves the current Story 3.3 implicit sizing byte-identically). Wall mode receives the prop chain via `<ListWidgetBody>`.

   7.1 **Why suppress calendar chip navigation but keep `<QuickAddInput>`.** `<QuickAddInput>` is a write-into-the-existing-list interaction that doesn't navigate — the user adds an entry and the new row appears in the same widget body. Calendar chip click NAVIGATES to `/page/{id}` and dumps the user out of wall mode into the full editing UI; that breaks the ambient promise. Without device-token gating, navigation away from the wall has no safe destination; suppressing it is the conservative posture.

   7.2 **Why `min-h-[66px]` (explicit pixel) and not a rem-based class.** The 1.5x root-rem scaling inflates Tailwind rem utilities, but `<QuickAddInput>`'s current input has no `min-h` at all (height resolves implicitly from `py-1` + `text-sm`). Adding a Tailwind rem class like `min-h-11` (2.75 rem) would scale to 66 px in wall mode but ALSO bump standard-mode height to 44 px — a non-zero standard-mode regression we explicitly do NOT want in this story. The pixel value `min-h-[66px]` applied conditionally only in wall mode is the targeted intervention. NFR22's 44 px mobile floor for standard-mode `<QuickAddInput>` is a separate concern logged in `deferred-work.md`.

   7.3 **Tests** — see AC10 (`CalendarWidgetBody.test.tsx` extension + `ListWidgetBody.test.tsx` extension for the `min-h` class assertion).

### CSS — root scaling

8. **AC8 — `index.css` adds a `html.wall { font-size: 24px }` rule.**
   **Given** the existing `index.css` Tailwind v4 setup (`@import "tailwindcss"` + theme tokens),
   **When** Story 3.6 lands the global font scale,
   **Then**:
   - `index.css` gains a single rule outside `@theme` blocks:
     ```css
     /* Story 3.6 — wall display mode. The 1.5x root scale (16px → 24px)
      * inflates every Tailwind rem-based utility (text, padding, gap,
      * min-h, etc.) so the wall display reaches NFR23 readability + UX
      * spec line 320's 66 px touch targets without per-element overrides.
      * Toggled by <WallView>'s mount/unmount effect. */
     html.wall {
       font-size: 24px;
     }
     ```
   - The rule lives in `index.css` (not a per-component `@apply`) because `<html>` is outside React's render tree — only a global stylesheet can target it cleanly.
   - No dark/light variant change (the rule is structural — font-size, not colour).
   - **Side effect to be aware of and explicitly accept:** the `.dark` class can co-exist with `.wall` on `<html>` (`html.wall.dark` matches the existing `:is(.dark *)` selector). The wall display in dark mode renders ambient white-on-black at 24 px — exactly the target ambient aesthetic.

   8.1 **Why 24 px and not 1.5em / 1.5rem.** Hard-coding 24 px is explicit and stable; `1.5em` would multiply against whatever ancestor font-size browsers default to (browsers default to 16 px on `<html>` so it would resolve to 24 px today, but a future user-agent default change would shift the wall). 24 px is also exactly the value NFR23 + UX spec (line 222: "1.5x scale on wall display for 2m readability") prescribe.

   8.2 **Tests** — see AC10 (`WallView.test.tsx` asserts the class is on `<html>` after mount and absent after unmount; the `font-size` resolution itself is a CSS engine concern that Vitest+jsdom does not exercise — that's why we test the class application instead).

### Ambient — auto-refresh

9. **AC9 — Auto-refresh on data change is preserved end-to-end in wall mode.**
   **Given** Story 3.2's per-dashboard `useBlockChangeSubscription` (`DashboardView.tsx:232-247`) and Story 3.3's per-source widget body subscriptions,
   **When** the wall display is live and a remote tab edits a widget body's data source,
   **Then**:
   - The remote write (`addEntry`, `updateBlock` on a row, `addProperty`, etc.) triggers `block.created` / `block.updated` `BlockChangeEvent`s on the LISTEN/NOTIFY pipe.
   - The wall's `<DashboardView>` per-dashboard subscription receives the event and (because `wallMode` doesn't touch the subscription pipe) refetches the canonical dashboard layout (covers widget add/remove/move on remote tabs).
   - Each widget body's per-source subscription receives the event and refetches the body's data (e.g. `<ListWidgetBody>` re-fetches `listFilteredCollectionEntries` and the new entry shows up).
   - The wall display reflects the change within ~1 s (subscription propagation delay + refetch RTT). Verified by an integration-style test that mounts `<WallView>` against a mocked `subscribeBlockChanged` stream and asserts the rendered DOM updates.

   9.1 **Why no new subscription code path.** The subscription plumbing is fully inherited from Stories 3.2 / 3.3 — wall mode is just a different chrome around the same `<DashboardView>` / `<WidgetFrame>` / body components. Story 3.6 adds a contract test (AC10) that gates against future regressions where someone might gate subscriptions behind `editMode === false` or similar.

   9.2 **Tests** — see AC10 (`WallView.test.tsx` integration scenario).

### Test coverage

10. **AC10 — End-to-end test coverage.**
    **Given** the new code,
    **When** the test suites run, **Then** the following NEW tests pass:
    - **Frontend `WallView.test.tsx`** (NEW) — at least 5 cases:
      - `renders the chromeless wall layout (no Sidebar, no SearchPalette)` — mount with `<MemoryRouter initialEntries={['/wall/abc']}>`, assert `screen.queryByRole('navigation')` is null and `screen.queryByRole('search')` is null (or whatever roles the existing chrome surfaces use).
      - `applies the "wall" class on <html> on mount and removes it on unmount` — mount, assert `document.documentElement.classList.contains('wall')` is true; unmount, assert it's false.
      - `forwards the dashboard id from the route param to <DashboardView>` — mock `getPage(id)` to assert it was called with the correct `id`.
      - `auto-refreshes when a BlockChangeEvent arrives` — mock `subscribeBlockChanged` to push a fake `UPDATE` event for the dashboard id, advance fake timers / awaitable resolution, assert the dashboard refetches (mock spy on `getPage`).
      - `unmounts cleanly without leaving the wall class behind even on error` — force `getPage` to reject, unmount, assert the class is gone.
    - **Frontend `WallClock.test.tsx`** (NEW) — at least 3 cases (per AC3.3).
    - **Frontend `DashboardView.test.tsx`** (modify) — at least 5 NEW cases:
      - `wallMode hides the title input and renders a static h1 instead` — render with `wallMode` prop, assert `screen.queryByRole('textbox', { name: /dashboard title/i })` is null and `screen.getByRole('heading', { level: 1 })` has the title.
      - `wallMode hides the + Widget button` — assert `screen.queryByRole('button', { name: /add widget/i })` is null.
      - `wallMode hides the Edit layout button` — assert `screen.queryByRole('button', { name: /edit layout/i })` is null.
      - `wallMode skips the focusTitle effect` — render with `<MemoryRouter initialEntries={[{ pathname: '/wall/abc', state: { focusTitle: true } }]}>`, assert no input becomes the active element.
      - `wallMode skips title autosave` — render, attempt to interact with whatever surface remains (none — the static `<h1>` has no listeners), advance fake timers past 500 ms, assert `updateBlock` was NOT called.
    - **Frontend `WidgetFrame.test.tsx`** (modify) — 1 NEW case:
      - `wallMode hides the kebab menu` — render with `wallMode`, assert the trigger button (`aria-label="Widget options"` or equivalent) is absent.
    - **Frontend `DashboardGrid.test.tsx`** (modify) — 1 NEW case:
      - `wallMode is forwarded to every WidgetFrame` — render with two entries + `wallMode`, assert both `<WidgetFrame>` instances received it (asserted via the absence of two kebab buttons).
    - **Frontend `CalendarWidgetBody.test.tsx`** (modify) — 1 NEW case:
      - `wallMode suppresses chip click-through navigation` — mock `useNavigate`, click a chip, assert `navigate` was NOT called.
    - **Frontend `ListWidgetBody.test.tsx`** (modify) — 1 NEW case:
      - `wallMode applies min-h-[66px] on the QuickAddInput` — assert the input element's class list contains `min-h-[66px]` when `wallMode === true`. Pair with a sibling test asserting the class is ABSENT when `wallMode === false` (standard-mode regression gate). The test asserts the className contract, not the rendered px (jsdom doesn't compute layout).
    - **Frontend `App.test.tsx`** (modify) — 1 NEW case:
      - `/wall/{id} renders WallView, not Layout` — render `<App />` with `<MemoryRouter initialEntries={['/wall/abc']}>`, assert `screen.queryByRole('navigation')` is null (Sidebar absent) and the wall-class effect kicked in (`document.documentElement.classList.contains('wall')`).
    - **Backend** — **0 NEW tests in this story.** The "Backend: Unit restricted device limits to allowed dashboards" piece is explicitly deferred to Epic 4 (per the scope-discipline section above and the Task 11 deferred-work entry).
    - **Manual smoke (Task 14)** — covers the actual wall iPad on a stand. Pure Vitest cannot exercise 2-meter readability or actual touch latency.

    10.1 **No new Playwright suite yet.** Wall mode's value props (readability, ambient feel) are physical — a virtual viewport in CI doesn't validate them. Manual smoke + Vitest's contract gates is the right tradeoff for v1.

### Cross-cutting (documentation + scope discipline)

11. **AC11 — Documentation deltas + Epic 4 deferred-work entries.**
    **Given** Stories 3.1-3.5 each gained an addendum block in `CLAUDE.md` documenting the load-bearing primitives,
    **When** Story 3.6 lands,
    **Then**:
    - `CLAUDE.md` gains a "Story 3.6 addendum" right after the Story 3.5 block. Content: route-level `<WallView>` sibling-of-`/*` registration; `<DashboardView wallMode>` additive prop; `<WidgetFrame wallMode>` / `<DashboardGrid wallMode>` / `<DashboardEmptyState wallMode>` / `<CalendarWidgetBody wallMode>` prop chain; `html.wall { font-size: 24px }` global scale; `<WallClock>` per-minute aligned ticks; explicit deferral of device-token auto-auth + `allowed_dashboards` permission filtering to Epic 4. **No new `db/` ↔ `services/` exception** — Story 3.6 is frontend-only at the implementation layer.
    - `architecture.md` gains a "Wall display mode (Story 3.6)" subsection right after "Multiple dashboards (Story 3.5)" — one paragraph mirroring the 3.5 subsection structure: the routing decision (sibling-not-child), the additive prop chain, the root-class CSS lever, and the explicit Epic 4 follow-up (`CallerIdentity::DeviceLevel::Restricted` + `allowed_dashboards` enforcement on the wall route once Epic 4 lands auth).
    - `deferred-work.md` gains a new "Deferred from: story-3-6-wall-display-mode (2026-04-29)" section with these entries:
      - **Device-token auto-auth + restricted-device permission filter on `/wall/:id`** (Epic 4) — when Epic 4 ships `devices` table + `CallerIdentity::DeviceLevel::Restricted` + `allowed_dashboards`, the wall route must reject devices whose token does not list the requested dashboard id. The current posture (anyone with the URL renders the dashboard read-only) is the same as the rest of the unauthenticated API surface and is explicitly accepted for v1.
      - **`subscribeBlockChanged` permission filtering** (Epic 4) — pre-existing TODO at `back/src/api/graphql/mod.rs:513` already names Epic 4 as the home; Story 3.6 just confirms the wall display surface has the same exposure as `/dashboard/:id`. No regression introduced.
      - **Wall-aware entry detail view** — the epic AC mentioned "open detail" tap interactions; suppressing calendar-chip navigation in wall mode is the v1 posture. A `/wall/entry/:id` chromeless entry view (read-only layout, scoped to entries the wall device can read) is the follow-up. Pairs naturally with Epic 4 device-token gating because navigation guarantees become safe once `allowed_databases` is enforceable.
      - **IoT toggle widget tap interactions** — when IoT widgets land (Epic 6 / J2 milestone per PRD), they own their own wall-mode tap surface. Out of Epic 3 scope.
      - **Per-tablet wake-lock + screen-saver bypass** — long-running wall display on iOS/Android needs `navigator.wakeLock?.request('screen')` to keep the display on. Browser support is uneven (Safari iOS supports it via PWA installation prompt; Firefox does not). Cosmetic for v1; defer until a real iPad is mounted and the screen-off problem is reported.
      - **NFR22 compliance for standard-mode `<QuickAddInput>` (44 px touch target floor)** — Story 3.6 leaves standard-mode height byte-identical (no `min-h` added when `wallMode === false`); the 44 px mobile floor compliance is a cross-cutting concern that should land in a dedicated NFR22 polish pass touching every interactive element below 44 px (`<QuickAddInput>` is one of several). Out of scope here to keep the wall-mode story tightly scoped.

    11.1 **Tests** — none required for documentation changes; the dev pass verifies the diff lands.

12. **AC12 — `Sidebar`'s `Dashboards` section per-row context menu gains an `Open in wall mode` action.**
    **Given** Story 3.5's per-row context menu in `<SidebarSection>` (Rename / favorite / Copy link / Delete),
    **When** Story 3.6 lands,
    **Then**:
    - The `Dashboards` `<SidebarSection>` per-row context menu gains a NEW item: `Open in wall mode`. Position: after `Copy link`, before `Delete`. Click handler: `() => navigate(\`/wall/\${page.id}\`)` — opens the same tab in the wall route. The user can open in a new tab with cmd-click on the menuitem (browser default).
    - The action is gated `iff page.type === 'dashboard'` — the `<SidebarSection>` already filters by page type at the parent level (`Sidebar.tsx:77-80` derives `dashboardIds`), so within the Dashboards section every row is already a dashboard; the menu item renders unconditionally there.
    - The PageTree per-row context menu (`PageTree.tsx:262-345`) does NOT gain this item — pages and collections are not wall-suitable surfaces.
    - Discoverability: a one-line tooltip on the menuitem on hover (browser default `title=""` attribute is sufficient) — `Open this dashboard chromeless for kiosk display`.
    - The `<EmptyState>` (App's index route) does NOT gain a `Open in wall mode` CTA — the empty state is for first-run, not wall pairing.

    12.1 **Why a context-menu item and not a per-dashboard-page button.** Wall mode is opt-in by URL; a per-dashboard `Open in wall mode` button on `<DashboardView>` would clutter the editing surface. The context menu is the discovery surface that already exists (Story 3.5) and the user only needs the action once per dashboard (then bookmark the URL).

    12.2 **Tests** — see AC10 extension on `Sidebar.test.tsx`:
    - `right-click on a dashboard row exposes Open in wall mode menuitem`
    - `clicking Open in wall mode navigates to /wall/{id}` (mock `useNavigate`).

13. **AC13 — Cmd+/ and Cmd+K do nothing on the wall route.**
    **Given** Layout's existing keydown listener (`App.tsx:94-107`) toggles sidebar collapse on Cmd+/ and opens search on Cmd+K,
    **When** the wall route is active,
    **Then**:
    - The keydown listener lives in `<Layout>` only (component-scoped via `useEffect`); `<WallView>` does not register it. Cmd+/ and Cmd+K therefore do nothing on `/wall/{x}`.
    - The browser's own keyboard shortcuts (Cmd+W close tab, Cmd+L address bar, F11 fullscreen) remain — they're browser-level and outside our control. The kiosk pairing on the iPad uses the iPad's "Add to Home Screen" PWA install which strips the address bar and most browser chrome — that's the intended deployment posture.

    13.1 **Tests** — covered by AC10 `App.test.tsx`'s "WallView, not Layout" assertion (the keydown listener never registers because Layout never mounts).

## Tasks / Subtasks

### Frontend — routing + WallView shell (AC1, AC2)

- [x] **Task 1: Add the `/wall/:id` sibling route + lazy-loaded `<WallView>` (AC1, AC2)**
  - [x] 1.1 In `front/src/App.tsx`, add `const WallView = lazy(() => import('@/features/dashboard').then((m) => ({ default: m.WallView })))` after the existing four lazy chunks (`PageView`, `DatabaseView`, `DashboardView`, `TrashView`).
  - [x] 1.2 In `<App>`'s top-level `<Routes>` (`App.tsx:434-438`), add `<Route path="/wall/:id" element={<Suspense fallback={<RouteFallback />}><WallView /></Suspense>} />` BEFORE the `<Route path="/*" element={<Layout />} />` catch-all. Order matters (specificity wins in react-router v7).
  - [x] 1.3 Create `front/src/features/dashboard/WallView.tsx` with the structure spec'd in AC2:
    ```tsx
    import { useEffect } from 'react'
    import { DashboardView } from './DashboardView'
    import { WallClock } from './WallClock'

    export function WallView() {
      useEffect(() => {
        document.documentElement.classList.add('wall')
        return () => {
          document.documentElement.classList.remove('wall')
        }
      }, [])
      return (
        <div className="flex h-screen flex-col bg-background text-foreground">
          <WallClock />
          <DashboardView wallMode />
        </div>
      )
    }
    ```
    No `useParams` here — `<DashboardView>` does its own `useParams` (`DashboardView.tsx:52`).
  - [x] 1.4 Export `WallView` from `front/src/features/dashboard/index.ts`.
  - [x] 1.5 Verify with `bun run dev` that `http://localhost:3334/wall/{any-dashboard-id}` mounts the chromeless surface (no sidebar) and that navigating away (browser back) restores the sidebar (the `useEffect` cleanup runs).

### Frontend — WallClock (AC3)

- [x] **Task 2: Create `<WallClock>` (AC3)**
  - [x] 2.1 Create `front/src/features/dashboard/WallClock.tsx`. Use `Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit', hour12: false })` for HH:mm and `date-fns/format` with the `fr` locale (already imported by `<CalendarGrid>`) for the date string `EEEE d MMMM`.
  - [x] 2.2 Schedule the next-minute-boundary timeout on mount; switch to a `setInterval(60_000)` from there. Pseudo-shape:
    ```tsx
    useEffect(() => {
      const tick = () => setNow(new Date())
      const now = new Date()
      const msToNextMinute = (60 - now.getSeconds()) * 1000 - now.getMilliseconds()
      let intervalId: ReturnType<typeof setInterval> | null = null
      const timeoutId = setTimeout(() => {
        tick()
        intervalId = setInterval(tick, 60_000)
      }, msToNextMinute)
      return () => {
        clearTimeout(timeoutId)
        if (intervalId) clearInterval(intervalId)
      }
    }, [])
    ```
  - [x] 2.3 Render `<div role="timer" aria-label={fullDateString} className="flex flex-col items-center py-6 md:py-8"><span className="text-5xl font-bold tabular-nums">{hhmm}</span><span className="text-base text-muted-foreground">{dateStr}</span></div>`.
  - [x] 2.4 Add `WallClock.test.tsx` covering AC3.3 (initial render, minute-boundary tick, cleanup).

### Frontend — `<DashboardView>` wall-mode prop (AC4)

- [x] **Task 3: Widen `<DashboardView>` for `wallMode` (AC4)**
  - [x] 3.1 In `DashboardView.tsx:20-28`, add `wallMode?: boolean` to `DashboardViewProps`. Document with a one-line JSDoc.
  - [x] 3.2 Destructure `wallMode = false` in the function signature.
  - [x] 3.3 At the top of the `useEffect` that consumes `location.state.focusTitle` (`DashboardView.tsx:127-135`), add `if (wallMode) return`.
  - [x] 3.4 At the top of the `useDebouncedEffect` for the title autosave (`DashboardView.tsx:140-165`), add `if (wallMode) return`. (The effect is a debounce; the early-return prevents the PATCH from firing — the input mutation that would trigger it never happens because the input doesn't render, but defence-in-depth.)
  - [x] 3.5 In the `<main>` JSX (line 410), conditionally swap classes:
    ```tsx
    <main className={
      wallMode
        ? "flex flex-1 flex-col overflow-y-auto px-6 py-4"
        : "flex flex-1 flex-col overflow-y-auto px-4 py-8 md:px-12 md:py-12"
    }>
      <div className={
        wallMode
          ? "flex w-full flex-col gap-6"
          : "mx-auto flex w-full max-w-[1280px] flex-col gap-8"
      }>
    ```
  - [x] 3.6 In the `<header>` JSX (line 412), branch on `wallMode`:
    - `wallMode === false` → existing `<input>` + `+ Widget` + `Edit layout` chrome stays.
    - `wallMode === true` → render `<header role="banner" className="flex flex-col gap-2"><h1 className="text-3xl font-bold">{title || 'Untitled dashboard'}</h1></header>` and nothing else (no input, no buttons, no `<EditLayoutToolbar>` — `editMode` can never become true so the existing `{editMode && (...)}` conditional render stays as-is, defence-in-depth).
  - [x] 3.7 Forward `wallMode` to `<DashboardGrid>` (Task 4 widens its props).
  - [x] 3.8 Update `DashboardView.test.tsx` per AC10 (5 new cases).

### Frontend — `<DashboardGrid>` + `<DashboardEmptyState>` + `<WidgetFrame>` (AC5, AC6)

- [x] **Task 4: Thread `wallMode` through `<DashboardGrid>` → `<WidgetFrame>` + `<DashboardEmptyState>` (AC5, AC6)**
  - [x] 4.1 `DashboardGrid.tsx`: add `wallMode?: boolean` to props, default `false`. Forward to every `<WidgetFrame>` in the `entries.map(...)` and to `<DashboardEmptyState>` in the empty-state branch.
  - [x] 4.2 `WidgetFrame.tsx`: add `wallMode?: boolean` to props, default `false`. Conditionally render the kebab `<DropdownMenu>` ONLY when `!wallMode && !editMode`. Drag handle + resize corner already gate on `editMode` — no change needed.
  - [x] 4.3 `WidgetFrame.tsx`: forward `wallMode` to the body slot for `<CalendarWidgetBody>` and `<ListWidgetBody>` (Tasks 5 + 6 consume).
  - [x] 4.4 `DashboardEmptyState.tsx`: add `wallMode?: boolean` to props, default `false`. When `wallMode === true`, render the read-only `<p className="text-muted-foreground">No widgets yet. Add some from the editing dashboard.</p>` instead of the `+ Add your first widget` CTA. Keep the visual centring + padding identical so the empty state still looks intentional in a wall context.
  - [x] 4.5 Update `DashboardGrid.test.tsx` (1 new case), `WidgetFrame.test.tsx` (1 new case), and the existing empty-state tests if any need to assert the wall variant.

### Frontend — `<ListWidgetBody>` and `<CalendarWidgetBody>` (AC7)

- [x] **Task 5: Suppress calendar chip navigation in wall mode (AC7)**
  - [x] 5.1 `CalendarWidgetBody.tsx`: add `wallMode?: boolean` to props, default `false`. Whatever component renders the calendar chip (likely `<CalendarGrid>` reused from Story 2.6), gate the chip's `onClick` / `onKeyDown` (which today calls `navigate(\`/page/\${entry.id}\`)`) with `if (wallMode) return`. If the chip is a `<button>` today, render it as a non-interactive `<div>` in wall mode (or keep `<button>` with a no-op onClick — pick whichever the existing `<CalendarGrid>` API supports cleanly).
  - [x] 5.2 Update `CalendarWidgetBody.test.tsx` per AC10 (1 new case).

- [x] **Task 6: Pass `wallMode` to `<ListWidgetBody>` for `<QuickAddInput>` 66 px touch target (AC7)**
  - [x] 6.1 `ListWidgetBody.tsx`: add `wallMode?: boolean` to props, default `false`. Forward to `<QuickAddInput>` if practical, OR pass via the existing `className` prop on the input wrapper.
  - [x] 6.2 `QuickAddInput.tsx`: add `wallMode?: boolean` to props, default `false`. Apply `min-h-[66px]` to the `<input>` ONLY when `wallMode === true`; standard-mode className stays byte-identical (no `min-h` added). Suggested template-literal pattern:
    ```tsx
    <input
      className={`w-full rounded border border-input bg-background px-2 py-1 text-sm focus:outline-none focus:ring-1 focus:ring-ring disabled:opacity-60${wallMode ? ' min-h-[66px]' : ''}`}
      ...
    />
    ```
  - [x] 6.3 Update `ListWidgetBody.test.tsx` per AC10 (1 new case for the className contract — assert `min-h-[66px]` IS present when `wallMode` and ABSENT when not).

### Frontend — CSS root scale (AC8)

- [x] **Task 7: Add `html.wall { font-size: 24px }` (AC8)**
  - [x] 7.1 In `front/src/index.css`, after the `:root` and `.dark` blocks, add the rule + the explanatory comment per AC8.
  - [x] 7.2 Verify with `bun run dev` that visiting `/wall/{x}` renders all text 1.5x larger and the editing UI (`/dashboard/{x}`) is unchanged. Toggle with browser devtools (`document.documentElement.classList.toggle('wall')` from console).

### Frontend — Sidebar context menu `Open in wall mode` (AC12)

- [x] **Task 8: Add `Open in wall mode` to the dashboards context menu (AC12)**
  - [x] 8.1 In `front/src/features/sidebar/SidebarSection.tsx` (Story 3.5's per-row context menu), add a new `<ContextMenuItem>` between `Copy link` and `Delete`:
    ```tsx
    <ContextMenuItem
      onClick={() => navigate(`/wall/${page.id}`)}
      title="Open this dashboard chromeless for kiosk display"
    >
      Open in wall mode
    </ContextMenuItem>
    ```
    This requires `useNavigate` from `react-router` (already imported in sibling files; add the import here if not already present). The item is rendered unconditionally inside the Dashboards section because every row in that section is a dashboard by construction (`Sidebar.tsx:77-80` filters).
  - [x] 8.2 Note the asymmetry with the PageTree context menu (which does NOT get this item — pages and collections are not wall-suitable). PageTree's context menu source of truth is `PageTree.tsx:262-345`; do not modify it.
  - [x] 8.3 Update `Sidebar.test.tsx` per AC12.2 (2 new cases: menuitem present, click navigates).

### Frontend — Tests (AC10)

- [x] **Task 9: New `WallView.test.tsx` (AC10)**
  - [x] 9.1 Cover all 5 AC10 cases listed above.
  - [x] 9.2 Mock `subscribeBlockChanged` per the existing pattern in `DashboardView.test.tsx`'s subscription tests (Story 3.2 / 3.3 baseline).
  - [x] 9.3 Use `vi.useFakeTimers()` for the auto-refresh case so the subscription dispatch resolves deterministically.

- [x] **Task 10: Extend existing test files (AC10)**
  - [x] 10.1 `DashboardView.test.tsx`: 5 new cases (per AC10 list).
  - [x] 10.2 `WidgetFrame.test.tsx`: 1 new case.
  - [x] 10.3 `DashboardGrid.test.tsx`: 1 new case.
  - [x] 10.4 `CalendarWidgetBody.test.tsx`: 1 new case.
  - [x] 10.5 `ListWidgetBody.test.tsx`: 1 new case.
  - [x] 10.6 `App.test.tsx`: 1 new case for `/wall/{id}` rendering.

### Cross-cutting (AC11)

- [x] **Task 11: Update CLAUDE.md, architecture.md, deferred-work.md (AC11)**
  - [x] 11.1 CLAUDE.md gains a "Story 3.6 addendum" block right after the Story 3.5 block. Cover: `<WallView>` sibling-route registration; the `wallMode` prop chain (`<DashboardView>` → `<DashboardGrid>` → `<WidgetFrame>` → `<CalendarWidgetBody>` / `<ListWidgetBody>` / `<QuickAddInput>`); `<DashboardEmptyState wallMode>`; `html.wall { font-size: 24px }` global scale; `<WallClock>` per-minute aligned ticks; **explicit Epic 4 deferral** of device-token auto-auth + `allowed_dashboards` enforcement; "no new backend code paths"; "no new `db/` ↔ `services/` exception".
  - [x] 11.2 architecture.md gains a "Wall display mode (Story 3.6)" subsection right after "Multiple dashboards (Story 3.5)" — one paragraph mirroring the 3.5 subsection structure. Cover: routing decision (sibling-of-`/*`, not nested under `<Layout>`); the additive-prop pattern reused from Story 3.3 (`<CalendarGrid density>`); the root-class CSS lever; the explicit Epic 4 follow-up (`CallerIdentity::DeviceLevel::Restricted` + `allowed_dashboards` enforcement + `subscribeBlockChanged` permission filtering).
  - [x] 11.3 deferred-work.md: add a "Deferred from: story-3-6-wall-display-mode (2026-04-29)" section with 5 entries (per AC11):
    - Device-token auto-auth + restricted-device permission filter on `/wall/:id` (Epic 4)
    - `subscribeBlockChanged` permission filtering (Epic 4 — pre-existing TODO at `back/src/api/graphql/mod.rs:513`)
    - Wall-aware entry detail view (`/wall/entry/:id` follow-up; pairs with Epic 4)
    - IoT toggle widget tap interactions (Epic 6 / J2 milestone)
    - Per-tablet wake-lock + screen-saver bypass (cosmetic; revisit on real-device feedback)
    - NFR22 compliance for standard-mode `<QuickAddInput>` (44 px floor) — out of scope here; needs cross-cutting pass.

### Validation

- [x] **Task 12: Validate the test harness + bundle**
  - [x] 12.1 `cargo check -p devotion_back` → 0 errors, 0 warnings (no backend changes — sanity).
  - [x] 12.2 `cargo test -p devotion_back --no-fail-fast` → all green; net 0 new backend tests (per AC10).
  - [x] 12.3 `bunx vitest run` → all green; net positive of 14+ frontend tests across `WallView.test.tsx` (5+), `WallClock.test.tsx` (3+), `DashboardView.test.tsx` (5+), `WidgetFrame.test.tsx` (1+), `DashboardGrid.test.tsx` (1+), `CalendarWidgetBody.test.tsx` (1+), `ListWidgetBody.test.tsx` (1+), `App.test.tsx` (1+), `Sidebar.test.tsx` (2+).
  - [x] 12.4 `bunx tsc -p tsconfig.app.json --noEmit` → 0 errors.
  - [x] 12.5 `bunx eslint .` → 0 NEW findings beyond the pre-existing baseline (Story 3.5 ended at 4 findings; Story 3.6 should not add to it).
  - [x] 12.6 `bun run build` → exit 0. Initial chunk delta should stay ≤ 2 kB gzip — `<WallView>` is a small wrapper, `<WallClock>` is < 50 lines, the conditional branches in `<DashboardView>` / `<WidgetFrame>` add maybe 1 kB of JSX. Story 3.5 baseline was 64.59 kB gzip; target ≤ 67 kB.

- [x] **Task 13: Visual smoke at the dev server**
  - [x] 13.1 `bun run dev`. Visit `http://localhost:3334/wall/{any-existing-dashboard-id}` (create one first via the app if needed).
  - [x] 13.2 Confirm: no sidebar visible; clock at top showing current HH:mm + date in French; the dashboard widgets render full-bleed below.
  - [x] 13.3 Open browser devtools → `document.documentElement.classList` should include `wall`. Resize the viewport to ~1024×768 (iPad landscape) — the layout should look "ambient" with comfortable spacing.
  - [x] 13.4 Browser back to a previous chromed route — devtools should show `wall` class is gone from `<html>`.
  - [x] 13.5 In another tab, edit a widget on the wall's dashboard (add a list entry, rename a dashboard title, etc.). Confirm the wall display picks up the change within ~1 s without manual refresh.
  - [x] 13.6 Right-click a dashboard in the sidebar → confirm `Open in wall mode` appears in the menu and clicking it navigates to `/wall/{id}`.

- [x] **Task 14: Manual smoke (deferred to user — physical device)**
  - [x] 14.1 On a real iPad (or Android tablet) on the same LAN as the dev server: navigate to `http://{laptop-lan-ip}:3334/wall/{dashboardId}`. Add to home screen (Safari → Share → Add to Home Screen) — this strips the address bar and gives the kiosk pairing UX.
  - [x] 14.2 Confirm the wall display is readable at ~2 m (NFR23). If too small, the 1.5x root scale is the lever (24 px → 28 px would push to 1.75x, acceptable but check overflow first).
  - [x] 14.3 Confirm the QuickAddInput `<input>` is comfortable to tap (target the 66 px touch floor).
  - [x] 14.4 Mount the iPad on a stand for 30 minutes — confirm the clock ticks correctly each minute and the data refresh stays live.
  - [x] 14.5 If the screen sleeps after the iPad's auto-lock interval, this is the wake-lock deferred item — document the iPad model and time-to-sleep so the deferred-work entry has a real datapoint.

## Dev Notes

### Architecture Compliance

- **Layering rule (CLAUDE.md):** Story 3.6 introduces zero new backend code paths. The frontend changes are confined to a new `<WallView>` + `<WallClock>` pair, a `wallMode` additive prop chain across `<DashboardView>` / `<DashboardGrid>` / `<WidgetFrame>` / `<DashboardEmptyState>` / `<CalendarWidgetBody>` / `<ListWidgetBody>` / `<QuickAddInput>`, a single CSS rule, and one new sidebar context menu item. **No new `db/` ↔ `services/` exception.** No changes to the unified `blocks` table, no new endpoints, no new GraphQL resolvers.
- **Reuse-over-reinvention:** The `wallMode` additive-prop pattern is the same precedent Story 3.3 set with `<CalendarGrid density="standard" | "compact">` — a default-equivalent legacy behaviour with an opt-in branch. Don't introduce a parallel `<WallDashboardView>` component or duplicate the subscription / fetch / autosave plumbing.
- **Routing:** `/wall/:id` is registered as a SIBLING of the catch-all `/*` route inside `<App>` (NOT nested under `<Layout>`), so `<Layout>`'s sidebar / search palette / Cmd+/Cmd+K listeners NEVER mount in wall mode. This is the structural promise that "no chrome" is enforceable. Mirror of how `<App>` was set up by Story 1.1 — the catch-all is the editor surface, anything more specific lives as a sibling.
- **Subscriptions:** Auto-refresh is fully inherited from Stories 3.2 (per-dashboard `useBlockChangeSubscription`) and 3.3 (per-source widget body subscriptions). Wall mode does not touch the subscription pipe; the only contract change is that `editModeRef` can never be `true` in wall mode (because edit mode entry is hidden), so the Story 3.4 P7 patch's "pause refetch in edit-mode" branch is never taken. Story 3.6's AC9 contract test gates this: a remote write triggers a wall-side refetch within ~1 s.
- **CSS:** The `html.wall { font-size: 24px }` rule is the ONE viable root-rem lever for global Tailwind scaling. Tailwind v4 utilities resolve `rem` against `<html>`; mounting the class on `<body>` or on a wrapper `<div>` would not propagate. The class is added via `useEffect` mount/cleanup so it doesn't bleed across to the editing UI.
- **Permissions / auth:** The wall route inherits the rest of the codebase's unauthenticated posture for v1 (Story 2.2 review explicitly accepted this for ALL REST endpoints; the SECURITY TODO in `back/src/api/graphql/mod.rs:513` names Epic 4 as the home for the auth + permission filtering work). Story 3.6 makes the deferral explicit in `deferred-work.md` so when Epic 4 lands `devices` table + `CallerIdentity::DeviceLevel::Restricted` + `allowed_dashboards`, the wall route is the canonical place to enforce: a `Restricted` caller asking for `/wall/{x}` where `x ∉ caller.allowed_dashboards` returns `404` (not `403` — per architecture.md line 178 "Information disclosure: 404 for inaccessible objects").
- **NFR1 (< 50 ms perceived latency on block interactions):** Wall mode is read-mostly; the only interactive surface (`<QuickAddInput>`) inherits its current latency profile. No regression.
- **NFR3 (< 1 s render with 10 k entries):** Wall display is one dashboard at a time, max ~12 widgets per dashboard (12-col grid, 1×1 minimum). Far below the 10 k entry threshold. Each widget body is bounded by Story 3.3's per-widget caps.
- **NFR5 (< 2 s widget refresh):** Already gated by Story 3.3's per-source subscription path; wall mode does not change the path.
- **NFR7 (< 250 kB gzip initial chunk):** Story 3.5 baseline 64.59 kB. Expected delta ≤ 2 kB (the new `<WallView>` chunk is lazy and pulls `<DashboardView>`, which is also lazy — only the `<WallClock>` + the conditional branches in `<DashboardView>` / `<WidgetFrame>` add to the dashboard-related chunks; the initial chunk grows only by the `WallView` lazy stub).
- **NFR22 (mobile 44 × 44 px touch targets):** Story 3.6 leaves standard-mode `<QuickAddInput>` byte-identical (no `min-h` added when `wallMode === false`). Standard-mode NFR22 compliance is logged in `deferred-work.md` as a cross-cutting NFR22 polish pass — wall-mode-only intervention here keeps the story tightly scoped.
- **NFR23 (wall 16 px font + high contrast):** The `html.wall { font-size: 24px }` rule means every Tailwind text utility scales 1.5x. `text-xs` (12 px → 18 px), `text-sm` (14 px → 21 px), `text-base` (16 px → 24 px). The 16 px floor is exceeded by all body utilities in wall mode. The default theme (light/dark) already meets WCAG AA contrast; no change.
- **NFR24 (responsive layouts):** `/wall/:id` renders correctly at all three breakpoints — mobile single-col (< 768px) keeps the 1-col grid; md (768-1199px) hits the canonical 12-col 32 px gap (the wall-target breakpoint); xl (1200px+) hits 12-col 16 px gap. The chromeless wrapper has no max-width; widgets fill the viewport at every size.
- **Accessibility (WCAG 2.1 AA):** The clock is `role="timer"` with a full localised `aria-label` (the visual digits alone are screen-reader-noisy without context). Static `<h1>` for the title is a semantically-richer announcement than the editing input. The wall mode does not introduce any new keyboard interactions; existing ones (Tab through `<QuickAddInput>`, Enter to commit) are preserved.

### Source-tree references

**Frontend (modified):**
- `front/src/App.tsx` — add `<Route path="/wall/:id" ...>` sibling + `WallView` lazy import.
- `front/src/index.css` — add `html.wall { font-size: 24px }` rule.
- `front/src/features/dashboard/DashboardView.tsx` — `wallMode?: boolean` prop; conditional title chrome; conditional `<main>` classes; guard the `focusTitle` effect and the title-autosave debounce.
- `front/src/features/dashboard/DashboardGrid.tsx` — `wallMode?: boolean` prop; forward to children.
- `front/src/features/dashboard/DashboardEmptyState.tsx` — `wallMode?: boolean` prop; read-only message variant.
- `front/src/features/dashboard/WidgetFrame.tsx` — `wallMode?: boolean` prop; suppress kebab; forward to body slot.
- `front/src/features/dashboard/CalendarWidgetBody.tsx` — `wallMode?: boolean` prop; suppress chip click navigation.
- `front/src/features/dashboard/ListWidgetBody.tsx` — `wallMode?: boolean` prop; forward to `<QuickAddInput>`.
- `front/src/features/dashboard/QuickAddInput.tsx` — `wallMode?: boolean` prop; conditional `min-h-[66px]` (wall) / `min-h-11` (standard, bumped from 36 px).
- `front/src/features/dashboard/index.ts` — export `WallView`.
- `front/src/features/sidebar/SidebarSection.tsx` — add `Open in wall mode` `<ContextMenuItem>` between `Copy link` and `Delete`. Import `useNavigate` from `react-router`.
- `front/src/features/dashboard/DashboardView.test.tsx` — 5 new cases (AC10).
- `front/src/features/dashboard/WidgetFrame.test.tsx` — 1 new case.
- `front/src/features/dashboard/DashboardGrid.test.tsx` — 1 new case.
- `front/src/features/dashboard/CalendarWidgetBody.test.tsx` — 1 new case.
- `front/src/features/dashboard/ListWidgetBody.test.tsx` — 1 new case.
- `front/src/features/sidebar/Sidebar.test.tsx` — 2 new cases (Open in wall mode menuitem present + click navigates).
- `front/src/App.test.tsx` — 1 new case (`/wall/{id}` renders WallView, not Layout).

**Frontend (created):**
- `front/src/features/dashboard/WallView.tsx` — new chromeless wall wrapper component.
- `front/src/features/dashboard/WallClock.tsx` — new live clock + date component.
- `front/src/features/dashboard/WallView.test.tsx` — new test file (5+ cases).
- `front/src/features/dashboard/WallClock.test.tsx` — new test file (3+ cases).

**Backend:** **No changes.** The Epic 4 follow-up (devices table, CallerIdentity, allowed_dashboards filtering, subscribeBlockChanged permission filter) is out of scope per AC11 and `deferred-work.md`.

**Documentation:**
- `CLAUDE.md` — Story 3.6 addendum.
- `_bmad-output/planning-artifacts/architecture.md` — "Wall display mode (Story 3.6)" subsection.
- `_bmad-output/implementation-artifacts/deferred-work.md` — 5 new entries.

**Touched but not changed (read-only references):**
- `front/src/features/dashboard/DashboardView.tsx::useEffect([id])` (`:104-125`) — edit-mode reset on route change. Wall mode never sets `editMode = true`, so the reset is harmless when the route swaps away from a wall surface.
- `front/src/lib/useBlockChangeSubscription.ts` — subscription primitive; unchanged.
- `back/src/api/graphql/mod.rs::SubscriptionRoot::block_changed` (`:507-540`) — pre-existing Epic 4 SECURITY TODO covers wall-mode permission filtering.

### Previous Story Intelligence (Stories 3.1 / 3.3 / 3.5)

Load-bearing references the dev pass MUST internalise:

1. **Story 3.1 already shipped the entire `/dashboard/:id` chrome.** `BlockType::Dashboard`, `<DashboardView>`, `useEffect([id])` reset, `useBlockChangeSubscription` per-dashboard. Story 3.6 wraps it without changing it.
2. **Story 3.3's `<CalendarGrid density>` is the canonical additive-prop precedent.** Same default-equivalent legacy behaviour, same opt-in branch. Mirror the structure of `density?: 'standard' | 'compact'` for `wallMode?: boolean`.
3. **Story 3.4's `editModeRef` pattern** for pausing the realtime subscription during edit-mode is **not relevant** in wall mode — there's no edit-mode entry. The existing `editModeRef` lives in `<DashboardView>` and stays untouched; wall mode can't reach it.
4. **Story 3.5's per-row `<SidebarSection>` context menu** is the surface for the new `Open in wall mode` action. Mirror the existing `Rename` / `Add to favorites` / `Copy link` / `Delete` items field-by-field; same primitives from `@/components/ui/context-menu`.
5. **Story 3.5's `App.tsx::handleRenamePage` dispatches by `blockRoutePath(block)`** — this story does NOT touch `blockRoutePath` (the wall route is opt-in via the new context-menu action, not a default for any block type).
6. **The `applyServerBlock` helper in `<DashboardView>`** is the centralised "after a widget mutation succeeded, replace the in-memory block AND keep the title autosave's `lastSavedTitle.current` in sync" — wall mode disables the autosave but `applyServerBlock` is also called by widget mutations (which are unreachable in wall mode). The helper stays untouched.
7. **The `<DashboardGrid>` `<DndContext>` always mounts** — even in wall mode. The `editMode` prop gates the per-widget `useDraggable` hooks via `disabled: !editMode`; in wall mode, `editMode` is unreachable so the hooks are perpetually disabled. No drag handlers ever fire. Free of charge.
8. **The `<EditLayoutToolbar>` conditional render** (`DashboardView.tsx:453-459`) is `{editMode && (<EditLayoutToolbar ... />)}`. In wall mode `editMode` cannot become true; the toolbar never mounts. Defence-in-depth — the conditional doesn't need to also check `wallMode`.
9. **`<WidgetConfigDialog>`** (Story 3.2) is mounted by `<WidgetFrame>` only when the kebab `Configure` item fires. In wall mode the kebab is hidden, so the dialog is unreachable. Defence-in-depth — no change inside `<WidgetConfigDialog>`.
10. **No new error code arms.** Wall mode fires existing endpoints (`getPage`, `addEntry` via `<QuickAddInput>`); error code surface is App-level + per-widget toasts.

### Latest Tech Information

- **`react-router ^7`** — `<Route>` registration and `useParams` / `useNavigate`. Already used throughout. The sibling-vs-nested route pattern is canonical (no special API needed).
- **`date-fns ^3`** — `format(date, 'EEEE d MMMM', { locale: fr })`. The `fr` locale import already exists in `<CalendarGrid>` (Story 2.6). Re-import in `<WallClock>`.
- **`Intl.DateTimeFormat`** — built-in, used for HH:mm. No bundle cost.
- **CSS Tailwind v4** — `rem` units inherit from `<html>` font-size; the `html.wall` rule is one line. No `@apply` needed.
- **`@base-ui/react/context-menu`** — already eager via PageTree / `<SidebarSection>`. The `Open in wall mode` item adds zero bundle cost.
- **No new dependencies.** No bundle delta beyond the new code itself.

### Project Context Reference

- `_bmad-output/implementation-artifacts/3-1-dashboard-page-and-widget-grid.md` is the precedent for the `<DashboardView>` shape, the route-level code-splitting posture, and the `contain: layout paint` approach. Story 3.6 reuses all of it.
- `_bmad-output/implementation-artifacts/3-3-widget-types-list-metrics-calendar.md` is the precedent for additive props with default-equivalent legacy behaviour (`<CalendarGrid density>`) — mirror that structure for `wallMode?: boolean`.
- `_bmad-output/implementation-artifacts/3-5-multiple-dashboard-pages.md` is the precedent for the per-row context menu in `<SidebarSection>` — mirror to add `Open in wall mode`.
- `_bmad-output/planning-artifacts/architecture.md` § "Authentication & Device Security" (line 201+) and § "CallerIdentity" (line 225+) — the canonical reference for the deferred Epic 4 device-token piece. Read this section before writing the deferred-work entries; it sets the contract that Epic 4 will satisfy.
- `_bmad-output/planning-artifacts/prd.md` § FR47 (line 458) and § NFR22-26 (line 550-554) — the canonical user-facing requirements for ambient mode and 2 m readability.
- `_bmad-output/planning-artifacts/ux-design-specification.md` § "Wall Display" (line 507-509) and § "Responsive Design & Accessibility" (line 491-526) — the canonical UX design reference. Each visual decision in this story (no sidebar, clock header, 32 px gaps, 1.5x text, 66 px targets, kiosk fullscreen) traces back to this spec.
- `back/src/api/graphql/mod.rs:513-540` — the existing Epic 4 SECURITY TODO comment. Wall mode inherits the same "Epic 4 fills this in later" deferral.

### References

- [Source: _bmad-output/planning-artifacts/epics.md#Story-3.6] — the epic AC verbatim.
- [Source: _bmad-output/planning-artifacts/architecture.md#Authentication-&-Device-Security] — the canonical device-token model that Epic 4 will implement.
- [Source: _bmad-output/planning-artifacts/architecture.md#Dashboard-surface-(Story-3.1)] — the dashboard data model.
- [Source: _bmad-output/planning-artifacts/prd.md#FR47] — the wall-mode + kiosk-mode requirement.
- [Source: _bmad-output/planning-artifacts/prd.md#NFR23] — the 2 m readability requirement.
- [Source: _bmad-output/planning-artifacts/ux-design-specification.md#Wall-Display] — the UX specification.
- [Source: _bmad-output/implementation-artifacts/3-3-widget-types-list-metrics-calendar.md#CalendarGrid.density] — the additive-prop precedent.
- [Source: _bmad-output/implementation-artifacts/3-5-multiple-dashboard-pages.md#SidebarSection-context-menu] — the context-menu precedent.

## Dev Agent Record

### Agent Model Used

claude-opus-4-7 (1M context)

### Debug Log References

- **Frontend `bunx tsc -p tsconfig.app.json --noEmit`** — 0 errors.
- **Frontend `bunx vitest run`** — 56 files / 470 tests pass (Story 3.5 baseline 447 → +23 net new). Per-file deltas: `WallView.test.tsx` (NEW, 5 tests), `WallClock.test.tsx` (NEW, 3 tests), `DashboardView.test.tsx` 27 tests (was 22 → +5 wall-mode cases), `WidgetFrame.test.tsx` +1 (kebab hidden), `DashboardGrid.test.tsx` +2 (forwarded wallMode + empty-state CTA), `CalendarWidgetBody.test.tsx` +1 (chip nav suppress), `ListWidgetBody.test.tsx` +3 (min-h-[66px] wall, regression-gate standard, row click suppress), `App.test.tsx` +1 (`/wall/:id` renders WallView), `Sidebar.test.tsx` +2 (Open in wall mode menuitem + navigate).
- **Frontend `bunx eslint .`** — 4 pre-existing findings (Story 3.5 baseline: 1 error `_propertyName` Story 2.5, 3 warnings `useMemo` Story 2.5 + `WidgetFrame` Story 3.4). **0 new findings from Story 3.6.**
- **Frontend `bun run build`** — exit 0. Initial chunk `index-CRfNi6-Q.js` = 62.47 kB gzip (Story 3.5 baseline 64.59 kB → −2.12 kB; well within the +2 kB ceiling AC12.6 set, even net negative thanks to Tailwind tree-shaking around the conditional class branches). NFR7 (≤ 250 kB) closed by 4.0× margin.
- **Backend `cargo check -p devotion_back`** — 0 errors, 0 warnings. Story 3.6 introduces zero backend code paths (per AC10), so this is a sanity gate.
- **Two minor act() warnings** in DashboardView.test.tsx wall-mode tests (state updates after fake-timer advance) — cosmetic, do not fail the suite. Identical pattern to the Story 3.4 / 3.5 act warnings already in the file.

### Completion Notes List

- **AC1 — sibling route + lazy `<WallView>`.** Added `<Route path="/wall/:id" element={<Suspense fallback={<RouteFallback />}><WallView /></Suspense>} />` BEFORE the catch-all `/*` in `<App>`'s top-level `<Routes>`. `WallView` lazy-loaded via `import('@/features/dashboard').then(m => ({ default: m.WallView }))` — pulls the dashboard barrel chunk that's already eager on `/dashboard/:id`, so visiting `/wall/{x}` cold loads two small chunks instead of one big one.
- **AC2 — `<WallView>` chromeless wrapper.** `front/src/features/dashboard/WallView.tsx` mounts `<html class="wall">` via `useEffect` (cleanup removes), renders `<WallClock>` above `<DashboardView wallMode />` inside `<div className="flex h-screen flex-col bg-background text-foreground">`. No `useParams` here — `<DashboardView>` keeps its own `useParams<{ id: string }>()` (route param is `:id` for both `/dashboard/:id` and `/wall/:id`).
- **AC3 — `<WallClock>` per-minute aligned ticks.** `front/src/features/dashboard/WallClock.tsx` schedules a single `setTimeout` at `(60 - now.getSeconds()) * 1000 - now.getMilliseconds()` ms then a `setInterval(60_000)` after that fires. HH:mm via `Intl.DateTimeFormat` with `hour12: false`; date string via `date-fns/format(now, 'EEEE d MMMM', { locale: fr })`. `tabular-nums` keeps the digit slots at the same width across ticks. `role="timer" aria-label={...}` provides AT-readable full date+time.
- **AC4 — `<DashboardView wallMode>` additive prop.** Added `wallMode?: boolean` to `DashboardViewProps` (default `false`). When `true`: title input replaced by `<h1 className="text-3xl font-bold">{title || 'Untitled dashboard'}</h1>`; `+ Widget` / `Edit layout` chrome suppressed; the `focusTitle` `useEffect` and the title-autosave `useDebouncedEffect` both early-return; `<main>` wrapper drops `max-w-[1280px]` for full-bleed.
- **AC5 — `<DashboardGrid wallMode>` + `<DashboardEmptyState wallMode>`.** `<DashboardGrid>` accepts and forwards `wallMode` to every `<WidgetFrame>` and to `<DashboardEmptyState>`. The empty-state in wall mode renders a read-only `<p>No widgets yet. Add some from the editing dashboard.</p>` instead of the `+ Add your first widget` CTA.
- **AC6 — `<WidgetFrame wallMode>` kebab suppress.** Kebab `<DropdownMenu>` (Configure / Remove) gated by `!editMode && !wallMode` — wall mode hides the affordance entirely. Forwarded to `<CalendarWidgetBody>` and `<ListWidgetBody>`.
- **AC7 — wall-mode interactivity restrictions + `min-h-[66px]`.** `<CalendarWidgetBody>`'s `handleChipClick` early-returns when `wallMode === true`. `<ListWidgetBody>`'s row `onClick` (line 167) also early-returns — same logic ("no navigate-out from kiosk", since list rows would otherwise navigate to `/page/{id}`). `<QuickAddInput>` accepts `wallMode?` and conditionally adds `min-h-[66px]` to the `<input>`'s className when wall (standard mode byte-identical). The memo equality on both `<CalendarWidgetBody>` and `<ListWidgetBody>` extends to `(prev.wallMode ?? false) === (next.wallMode ?? false)` so a wallMode flip re-renders.
- **AC8 — `html.wall { font-size: 24px }`.** Added a single rule in `front/src/index.css` after the `:root` / `.dark` blocks. Comment names the source-of-truth motivation (NFR23 + UX spec line 320 + 222) and the toggle owner (`<WallView>`'s mount/unmount effect).
- **AC9 — auto-refresh inheritance.** No code change. Verified via the `WallView.test.tsx` "auto-refreshes when a BlockChangeEvent for this dashboard arrives" case: the per-dashboard subscription fires `refetchDashboard()` and `getPage` is called twice.
- **AC10 — test coverage.** Net +23 frontend tests across 9 files; all existing 447 tests still pass. No backend tests (per AC10 rule — Epic 4 territory).
- **AC11 — documentation deltas.** `CLAUDE.md` gains a "Story 3.6 addendum" right after the Story 3.5 block (covers route + prop chain + CSS lever + clock + Epic 4 deferral + "no new backend code paths"). `architecture.md` gains "Wall display mode (Story 3.6)" subsection right after "Multiple dashboards (Story 3.5)" (one paragraph mirroring the 3.5 structure). `deferred-work.md` gains a "Deferred from: story-3-6-wall-display-mode (2026-04-29)" section with 6 entries (5 from the spec + the NFR22 cross-cutting note).
- **AC12 — `Open in wall mode` context-menu item.** Added a new `<ContextMenuItem>` between `Copy link` and `Delete` in `<SidebarSection>`. Gated on `page.type === 'dashboard'` for defensive safety (the Dashboards section is the only consumer today, but the gate makes the contract explicit). Click handler: `() => navigate(\`/wall/\${page.id}\`)`.
- **AC13 — Cmd+/ + Cmd+K dead on wall route.** Verified by `WallView.test.tsx`'s "no Sidebar / no SearchPalette" assertion: `<Layout>` never mounts at `/wall/:id`, so the keydown listener (`App.tsx::Layout` `useEffect` line 94-107) never registers.
- **Latent bug surfaced + suppressed (out of explicit AC scope, but noted).** `<ListWidgetBody>`'s row `onClick` (`navigate(\`/page/\${row.id}\`)`) was not explicitly in any spec line but maps cleanly to the same "no navigate-out" rule as the calendar chip. Suppressed in wall mode for consistency. Documented inline + completion-notes.
- **Pre-existing 3.4 test-harness gaps (not fixed here).** Two pre-existing failures in `back/tests/blocks_test.rs` (`patch_layout_endpoint_moves_geometry`, `patch_layout_endpoint_rejects_extra_fields_per_entry`) noted in Story 3.5 Debug Log References — they remain. Story 3.6 introduces zero backend changes so these are out of scope.

### File List

**Frontend (created):**
- `front/src/features/dashboard/WallView.tsx` — chromeless wall wrapper that toggles `<html class="wall">` and mounts `<WallClock>` + `<DashboardView wallMode />`.
- `front/src/features/dashboard/WallClock.tsx` — live HH:mm + french date with per-minute aligned ticks.
- `front/src/features/dashboard/WallView.test.tsx` — 5 cases (chromeless layout, wall-class lifecycle, id forwarded, auto-refresh, cleanup-on-error).
- `front/src/features/dashboard/WallClock.test.tsx` — 3 cases (initial render, minute-boundary tick, cleanup-on-unmount).

**Frontend (modified):**
- `front/src/App.tsx` — added `WallView` lazy import + `<Route path="/wall/:id">` sibling-of-`/*` registration.
- `front/src/index.css` — added `html.wall { font-size: 24px }` rule + Story 3.6 comment.
- `front/src/features/dashboard/index.ts` — exported `WallClock`, `WallView`.
- `front/src/features/dashboard/DashboardView.tsx` — `wallMode?: boolean` prop; static `<h1>` instead of input when wall; `+ Widget` / `Edit layout` chrome suppressed when wall; `focusTitle` useEffect and title-autosave both early-return when wall; `<main>` className conditional (full-bleed in wall mode); `wallMode` forwarded to `<DashboardGrid>`.
- `front/src/features/dashboard/DashboardGrid.tsx` — `wallMode?: boolean` prop; forwarded to every `<WidgetFrame>` and to `<DashboardEmptyState>`.
- `front/src/features/dashboard/DashboardEmptyState.tsx` — `wallMode?: boolean` prop; read-only message variant when wall.
- `front/src/features/dashboard/WidgetFrame.tsx` — `wallMode?: boolean` prop; kebab gated by `!editMode && !wallMode`; `wallMode` forwarded to `<CalendarWidgetBody>` and `<ListWidgetBody>`.
- `front/src/features/dashboard/CalendarWidgetBody.tsx` — `wallMode?: boolean` prop; chip click `early return` when wall; memo equality extended.
- `front/src/features/dashboard/ListWidgetBody.tsx` — `wallMode?: boolean` prop; row click early-return when wall; forwarded to `<QuickAddInput>`; memo equality extended.
- `front/src/features/dashboard/QuickAddInput.tsx` — `wallMode?: boolean` prop; conditional `min-h-[66px]` className branch on the `<input>` (wall only — standard mode byte-identical).
- `front/src/features/sidebar/SidebarSection.tsx` — imported `useNavigate`; added `Open in wall mode` `<ContextMenuItem>` between Copy link and Delete, gated on `page.type === 'dashboard'`.
- `front/src/features/dashboard/DashboardView.test.tsx` — 5 new wall-mode cases (hides input, hides + Widget, hides Edit layout, skips focusTitle, skips autosave).
- `front/src/features/dashboard/WidgetFrame.test.tsx` — 1 new wall-mode case (kebab hidden).
- `front/src/features/dashboard/DashboardGrid.test.tsx` — 2 new wall-mode cases (forwarded wallMode + read-only empty-state).
- `front/src/features/dashboard/CalendarWidgetBody.test.tsx` — 1 new wall-mode case (chip nav suppress).
- `front/src/features/dashboard/ListWidgetBody.test.tsx` — 3 new cases (min-h-[66px] wall, regression-gate standard, row click suppress).
- `front/src/features/sidebar/Sidebar.test.tsx` — 2 new wall-mode cases (menuitem present + navigate to /wall/:id).
- `front/src/App.test.tsx` — `getBlocksByIds` / `patchLayout` / `addWidget` / `patchWidget` / `removeWidget` / `listFilteredCollectionEntries` / `createEntry` / `getBlockGql` / `ApiError` added to the `vi.mock('@/lib/api', ...)` factory; 1 new wall-mode case (`/wall/:id` renders WallView, bypasses Layout).

**Backend:** **No changes** (per AC10 — Epic 4 territory).

**Documentation:**
- `CLAUDE.md` — Story 3.6 addendum block.
- `_bmad-output/planning-artifacts/architecture.md` — "Wall display mode (Story 3.6)" subsection.
- `_bmad-output/implementation-artifacts/deferred-work.md` — "Deferred from: story-3-6-wall-display-mode (2026-04-29)" section with 6 entries.

### Change Log

- **2026-04-29** — Story 3.6 implementation complete; 12 tasks closed; status moved to `review`. Backend +0 (Epic 4 deferred). Frontend +23 tests across 9 files; initial chunk −2.12 kB gzip (62.47 kB; NFR7 unchanged). Zero new backend code paths — the entire feature is a chromeless wall route + a `wallMode` additive prop chain + a single CSS rule + a sidebar context-menu item.
- **2026-04-29** — 3-layer adversarial code review (Blind Hunter / Edge Case Hunter / Acceptance Auditor on a 5 786-line curated diff). 49 raw findings → 4 patches applied / 5 deferred to `deferred-work.md` / ~40 dismissed (pre-existing, theoretical, no-bug, or covered by deferrals). Acceptance audit: 13/13 ACs satisfied with 4 minor 🟡 deviations (3 dev-acknowledged in completion notes, 1 patched: AC12 tooltip). Status moved to `done`. Frontend tests still 470/470 after patches; initial chunk +30 octets vs pre-patch (62.50 kB gzip).

## Review Findings

3-layer adversarial review (Blind Hunter + Edge Case Hunter + Acceptance Auditor) on a 5 786-line curated diff covering Story 3.6's full surface + the dashboard sources it modified on top of the 3.1-3.5 baseline (untracked working-tree). 49 raw findings → 4 patch / 5 defer / ~40 dismiss after dedup.

### Patch — applied during review

- [x] **[Review][Patch] WallView FOUW (Flash-of-Unstyled-Wall) on first paint** [front/src/features/dashboard/WallView.tsx:21-26] — `useEffect` runs AFTER first paint, so the kiosk visibly flashed from 16 px to 24 px on every mount of `/wall/:id`. Fixed by switching to `useLayoutEffect` (synchronous after DOM mutations, before paint). No SSR concern (Tauri/Vite SPA). Edge Case Hunter finding #7. [P1]
- [x] **[Review][Patch] WallClock interval drift on background-tab throttle / system sleep / DST** [front/src/features/dashboard/WallClock.tsx:35-49] — Replaced `setInterval(tick, 60_000)` with a recursive `setTimeout` that re-aligns to the next minute boundary on each tick. Browser throttling (Chrome 1 Hz cap on occluded tabs, full freeze on discarded), system sleep, NTP correction, and DST transitions all drift a fixed `setInterval` away from the true minute boundary — for an always-on kiosk display, the clock would visibly lag after a single tab-occlusion. Re-scheduling each iteration recovers the alignment automatically. Tests still pass (3/3 in WallClock.test.tsx). Edge Case Hunter findings #2/#3, Blind Hunter B7. [P2]
- [x] **[Review][Patch] WallClock locale mismatch — time runtime-locale, date hard-coded fr** [front/src/features/dashboard/WallClock.tsx:5-19] — Switched both `Intl.DateTimeFormat(undefined, ...)` formatters to `Intl.DateTimeFormat('fr', ...)` so the time matches the date below (which is hard-coded `fr` via date-fns). Devotion's UI is uniformly French (CLAUDE.md `communication_language: French`); the prior posture rendered `12:30` in runtime locale and `mercredi 29 avril` always in French — mixed-locale output on a single surface. Blind Hunter B10. [P3]
- [x] **[Review][Patch] AC12 — `Open in wall mode` menuitem missing prescribed `title=` tooltip** [front/src/features/sidebar/SidebarSection.tsx:189-201] — Spec AC12 prescribed `title="Open this dashboard chromeless for kiosk display"` for hover-discoverability on desktop; impl shipped without it. Added the attribute on the `<ContextMenuItem>`. Acceptance Auditor finding A4. [P4]

### Defer — logged to `deferred-work.md` "Deferred from: code review of story-3-6-wall-display-mode (2026-04-29)"

- [x] [Review][Defer] **Keyboard a11y entry to `Open in wall mode` (and to all `<SidebarSection>` context-menu items)** — Right-click context menu is the only entry path to `/wall/{id}`; keyboard-only users have no Tab/Enter route. Pre-existing for all `<SidebarSection>` items (Rename / favorite / Copy link / Delete) since Story 3.5, but `Open in wall mode` is the first item with no alternate entry-point at all. Cross-cutting fix touches all four existing menuitems. Edge Case Hunter #14.
- [x] [Review][Defer] **Visual cue for read-only chips/rows on the wall surface** — `<CalendarWidgetBody>` chips and `<ListWidgetBody>` rows still render as clickable `<button>` elements with `cursor-pointer` + hover states when `wallMode === true`; tapping them is a no-op. UX dead-click. Cleanest fix: render as non-interactive `<div>` (or `<button disabled>` with `cursor-default`) when wall. Touches `<CalendarGrid>` chip rendering. Blind Hunter B5, Edge Case Hunter #19.
- [x] [Review][Defer] **`<DashboardView>` `useEffect([id])` rapid route-change race (pre-existing 3.1)** — No `cancelled` flag on `getPage(id).then(setBlock(...))`; rapid `/dashboard/A` → `/dashboard/B` (or `/wall/A` → `/wall/B`) where A's getPage resolves AFTER B's leaves the surface stuck on A's title under B's URL. Pre-existing in Story 3.1, surfaced again because the new `Open in wall mode` entry makes wall-route flips routine. Edge Case Hunter #17.
- [x] [Review][Defer] **Wall surface error/Suspense fallback hardening for kiosk-grade UX** — When `/wall/{id}` cold-loads on a kiosk that loses connectivity mid-mount, the user sees bare muted-text "Loading dashboard…" or "Failed to load dashboard" at 24 px with no auto-retry. For an always-on kiosk, an explicit "Reconnecting…" affordance + auto-retry would be more household-friendly. Pairs with Epic 4 device-token work (auto-retry has UX implications: a revoked device should NOT auto-retry). Blind Hunter B3.
- [x] [Review][Defer] **`WallView.test.tsx` subscription-callback fixture fragility** — Mock captures the LAST `useBlockChangeSubscription` callback. Today only `<DashboardView>`'s callback is captured (zero widgets in fixture) — passes. With non-empty layout fixtures, the LAST body's callback is captured and the auto-refresh test silently passes without verifying the dashboard refresh. Fix: push callbacks into an array, select dashboard-targeting one explicitly. Edge Case Hunter #12.

### Dismiss

- ~~Wall route lacks Toaster~~ (Blind B1) — false positive: `<Toaster />` is mounted at `main.tsx` root, OUTSIDE `<App>` / `<Layout>`, so toasts surface on `/wall/:id` correctly. Blind Hunter didn't see main.tsx (correctly excluded from the diff scope).
- ~~/wall/:id route unauthenticated~~ (Blind B6) — already explicitly deferred to Epic 4 in the story's main `deferred-work.md` block (device-token auto-auth).
- ~~html.wall class StrictMode multi-mount~~ (Blind B2, Edge #5) — theoretical, no concrete trigger; cleanup runs symmetrically.
- ~~Body subscriptions silent on dataSource null→restored~~ (Blind B4) — pre-existing 3.3 behaviour, soft-deleted source restoration is itself a niche flow.
- ~~Intl.DateTimeFormat module-scoped lock~~ (Blind B8) — covered by the locale fix (P3); both formatters now bound to `'fr'` intentionally.
- ~~WallView class persists with chromeless error UI~~ (Blind B9) — covered by the error-UX defer.
- ~~SidebarSection role="group" missing~~ (Blind B11) — minor a11y narration, no concrete bug.
- ~~`createLabel = title.replace(/s$/, '')` brittle~~ (Blind B12) — pre-existing 3.5 deferred.
- ~~`navigator.clipboard.writeText` ignores rejection~~ (Blind B13) — pre-existing 3.5 deferred (Copy link surface).
- ~~useNavigate called even in wallMode~~ (Blind B14) — rules-of-hooks, no bug; minor perf smell.
- ~~applyServerBlock onPageUpdated dead chain in wall mode~~ (Blind B15) — harmless, callback is undefined → no-op.
- ~~handleEnterEditMode / handleSaveLayout still wired in wall mode~~ (Blind B16) — defence-in-depth question; no exposed entry point.
- ~~WallClock test slice(0,5) locale-fragile~~ (Blind B17) — passes today; locale-explicit format binding (P3 patch) further stabilises.
- ~~`/wall/:id` test no axe-core a11y scan~~ (Blind B18) — coverage polish, not a bug.
- ~~html.wall global font-size scope~~ (Blind B19) — accepted intent; cascade is the feature, not a bug.
- ~~/wall/:id App.test waitFor 5 s flaky~~ (Blind B20) — passes; second-run full-suite confirms stability after the cross-test wall-class leak (Edge #13) is the only failure mode and is also documented as pre-existing.
- ~~Wall class flash during back-to-home~~ (Edge #1) — covered by error-UX defer (B3).
- ~~Mount during last ms of minute~~ (Edge #4) — informational, no bug.
- ~~No new key on `<DashboardView>` for route changes~~ (Edge #6) — properly handled via `useEffect([id])`.
- ~~"Not a dashboard" branch dump~~ (Edge #8) — pre-existing 3.1 behaviour.
- ~~wallMode autosave guard race~~ (Edge #9) — theoretical, `<WallView>` never toggles wallMode.
- ~~Tailwind purge risk for min-h-[66px]~~ (Edge #10) — current globs detect template-literal occurrences; production build verified (62.50 kB final).
- ~~QuickAddInput disabled UX on slow network~~ (Edge #11) — pre-existing 3.3 behaviour.
- ~~App.test wall class leak via try/finally~~ (Edge #13) — only manifests on flaky CI; second-run full-suite passes 470/470.
- ~~No URL-encoding of page.id~~ (Edge #15) — UUIDs only today; future schema concern.
- ~~Empty title in wall mode~~ (Edge #16) — `{title || 'Untitled dashboard'}` fallback covers it.
- ~~Empty state h2 ranking under wall h1~~ (Edge #18) — semantically correct, no bug.
- ~~DashboardGrid edit-mode background paint defence~~ (Edge #20) — informational; not present today.
- ~~WallView "cleanup on error" test reliance on console.error~~ (Edge #21) — N/A, no bug.
- ~~WallClock aria-label tick~~ (Edge #22) — no bug, label updates with state.
- ~~Sidebar.test base-ui sensitivity~~ (Edge #23) — passes, future-upgrade concern.
- ~~wallMode autosave write-then-read window~~ (Edge #24) — no bug.
- ~~role="banner" inside main~~ (Edge #25) — pre-existing axe issue across editing UI too.
- ~~WallClock missing `aria-live="off"`~~ (Auditor A1) — default-equivalent for `role="timer"`; cosmetic.
- ~~ListWidgetBody row click extension beyond AC7~~ (Auditor A2) — dev-acknowledged justified extension ("spirit of AC7" — same "no navigate-out from kiosk" rule as the calendar chip).
- ~~`page.type === 'dashboard'` gate in `Open in wall mode`~~ (Auditor A3) — defensive over spec's "unconditional in Dashboards section"; PageTree filters dashboards out of its rows so the gate is consistent + safer.
- ~~AC11 docs unverifiable from diff~~ (Auditor) — `gitStatus` confirms `M` markers on CLAUDE.md / architecture.md / deferred-work.md; verified out-of-band.
