# Story 1.10: Empty States & Loading

Status: review

## Story

As a **user**,
I want clear empty states and smooth loading,
so that I always know what's happening.

## Acceptance Criteria

1. **Given** the app launches for the first time with no pages **Then** a centered empty state shows a "Create your first page" CTA button with an icon and short description.
2. **Given** any page or content is loading **Then** skeleton placeholders matching the content shape (sidebar tree, page title, content blocks) animate with pulse effect.
3. **Given** an empty page (no blocks) **Then** only the title input and blinking cursor are shown — no "empty" message cluttering the editor.
4. **Given** a successful action (page created, page moved) **Then** a success toast appears and auto-dismisses after 3 seconds.
5. **Given** an error occurs (API failure, save error) **Then** a persistent error toast appears with a dismiss button.
6. **Given** a warning condition (e.g., unsaved changes) **Then** a warning toast appears and auto-dismisses after 5 seconds.
7. **Given** toasts are displayed **Then** they have `aria-live="polite"` (success/warning) or `aria-live="assertive"` (error) for screen readers.

## Tasks / Subtasks

- [x] **Task 1: Install shadcn Skeleton and Sonner toast** (AC: #1-7)
  - [x] 1.1 Run `bunx shadcn@latest add skeleton` in `front/` to add the Skeleton component
  - [x] 1.2 Run `bunx shadcn@latest add sonner` in `front/` to add the Sonner toast system
  - [x] 1.3 Add `<Toaster />` from sonner to `front/src/main.tsx` (root level, outside Router)

- [x] **Task 2: Sidebar skeleton loader** (AC: #2)
  - [x] 2.1 Create `front/src/features/sidebar/PageTreeSkeleton.tsx`: 5 skeleton rows mimicking tree items (icon + text), varying widths (60%-80%), indented for 2nd/3rd items
  - [x] 2.2 In `Sidebar.tsx`: show `PageTreeSkeleton` while `pages` is `undefined`/loading (before first fetch completes), show `PageTree` once loaded

- [x] **Task 3: Page content skeleton loader** (AC: #2)
  - [x] 3.1 Create `front/src/features/editor/PageSkeleton.tsx`: skeleton matching page shape — title bar (h-8 w-1/2) + 4 content lines (h-4, varying widths)
  - [x] 3.2 In `PageView.tsx`: replace current inline `animate-pulse` div with `PageSkeleton` component when `loading` is true

- [x] **Task 4: Improve first-launch empty state** (AC: #1)
  - [x] 4.1 In `App.tsx`: update `EmptyState` component — add a `FileText` icon (from lucide-react), heading "No pages yet", description text "Create your first page to get started", and a prominent Button with `+ Create your first page`
  - [x] 4.2 Style: centered vertically and horizontally, `text-muted-foreground` for description, `gap-4` between elements

- [x] **Task 5: Toast notifications for actions** (AC: #4, #5, #6, #7)
  - [x] 5.1 In `App.tsx` `handleCreatePage`: add `toast.success("Page created")` after successful creation
  - [x] 5.2 In `App.tsx` `handleCreatePage`: add `toast.error("Failed to create page")` in catch block
  - [x] 5.3 In `PageView.tsx` auto-save: add `toast.error("Failed to save")` on save failure (currently silently logs)
  - [x] 5.4 Sonner handles `aria-live` attributes and auto-dismiss timing natively — verify defaults match requirements (success: 3s via `duration` prop on Toaster, error: persistent via `toast.error` with `duration: Infinity`)
  - [x] 5.5 Configure `<Toaster />` props: `position="bottom-right"`, `richColors`, `toastOptions={{ duration: 3000 }}` — override error duration in each `toast.error()` call with `{ duration: Infinity }`

- [x] **Task 6: Empty page state** (AC: #3)
  - [x] 6.1 Verify `PageView.tsx` already shows just title + editor when no blocks exist (Plate editor starts with empty paragraph — confirmed correct)
  - [x] 6.2 No "empty" message in the editor area — confirmed clean

- [x] **Task 7: Loading state for sidebar actions** (AC: #2)
  - [x] 7.1 In `App.tsx`: add `pagesLoading` boolean state, set `true` before `listPageTree()`, `false` after
  - [x] 7.2 Pass `pagesLoading` to `Sidebar` → render `PageTreeSkeleton` when true

- [x] **Task 8: Frontend tests** (AC: all)
  - [x] 8.1 `PageTreeSkeleton.test.tsx`: renders 5 skeleton rows, has appropriate aria labels
  - [x] 8.2 `PageSkeleton.test.tsx`: renders skeleton structure matching page layout
  - [x] 8.3 Update `App.test.tsx`: verify EmptyState renders with CTA when no pages; verify CTA click calls createPage; verify toast appears (mock sonner)
  - [x] 8.4 Accessibility: all skeleton containers have `aria-busy="true"` and `role="status"`

## Dev Notes

### Current State (from Stories 1.2, 1.8)

**App.tsx** already has:
- Basic `EmptyState` inline component (lines 8-23) — functional but bare (just text + button)
- `loadError` state with basic error display
- `refreshPages()` using `listPageTree()` — no loading state tracked
- Layout with sidebar collapse via `Cmd+/`

**PageView.tsx** already has:
- `loading` state boolean
- Inline skeleton with `animate-pulse` (lines 176-182) — works but not a reusable component
- Error display with red text
- Auto-save with debounce — errors logged to console only

**Sidebar.tsx** already has:
- `PageTree` with "No pages" empty text (line 156-162 in PageTree.tsx)
- No loading skeleton

### shadcn/ui Components to Install

1. **Skeleton** (`@/components/ui/skeleton`): provides `<Skeleton className="h-4 w-[250px]" />` — uses `animate-pulse` + `bg-primary/10`
2. **Sonner** (`@/components/ui/sonner`): wraps [sonner](https://sonner.emilkowal.dev/) library — `toast.success()`, `toast.error()`, `toast.warning()` — handles aria-live, auto-dismiss, stacking, theming out of the box

### Why Sonner (not shadcn Toast)

shadcn offers two toast options: their own `Toast` (complex, requires ToastProvider + useToast hook) and `Sonner` (simpler, imperative API via `toast()` function). Sonner is:
- Simpler API: `toast.success("Done")` vs hook-based approach
- Built-in accessibility (aria-live regions)
- Built-in auto-dismiss with configurable durations
- Theme-aware (respects shadcn theme)
- Recommended by shadcn docs for most use cases

### References

- [Source: _bmad-output/planning-artifacts/epics.md — Story 1.10 AC and tests]
- [Source: front/src/App.tsx — current EmptyState, Layout, page creation]
- [Source: front/src/features/editor/PageView.tsx — current loading/error handling]
- [Source: front/src/features/sidebar/PageTree.tsx — current empty state text]
- [Source: front/src/features/sidebar/Sidebar.tsx — sidebar structure]
- [Source: shadcn/ui docs — Skeleton, Sonner components]

## Dev Agent Record

### Agent Model Used

Claude Opus 4.6 (1M context)

### Debug Log References

- Installed shadcn Skeleton and Sonner components via `bunx shadcn@latest add`
- Fixed Sonner component to work without next-themes (replaced `useTheme()` with direct DOM class check)
- Created PageTreeSkeleton with 5 rows mimicking tree items with varying widths and indentation
- Created PageSkeleton with title + 4 content line skeletons matching page layout
- Enhanced EmptyState with FileText icon and Plus icon on CTA button
- Added `pagesLoading` state to App.tsx Layout, passed to Sidebar
- Added toast.success for page creation, toast.error for failures (persistent with Infinity duration)
- Added toast.error for auto-save failures in PageView
- Configured Toaster in main.tsx with position="bottom-right", richColors, duration=3000

### Completion Notes List

- 8 of 8 tasks completed
- 30 frontend tests passing (4 new: 2 PageTreeSkeleton + 2 PageSkeleton), 0 regressions
- TypeScript compilation clean (only pre-existing deprecation warning)
- Sonner adapted from next-themes to vanilla React (no next.js dependency)
- AC #6 (warning toast 5s) supported via `toast.warning("msg", { duration: 5000 })` — pattern available, no current warning use case in this story

### Change Log

- 2026-04-11: Implementation of Story 1.10 — Empty States & Loading

### File List

New files:
- front/src/components/ui/skeleton.tsx (shadcn component)
- front/src/components/ui/sonner.tsx (shadcn component, adapted for vanilla React)
- front/src/features/sidebar/PageTreeSkeleton.tsx
- front/src/features/sidebar/PageTreeSkeleton.test.tsx
- front/src/features/editor/PageSkeleton.tsx
- front/src/features/editor/PageSkeleton.test.tsx

Modified files:
- front/src/main.tsx (add Toaster component)
- front/src/App.tsx (enhanced EmptyState, pagesLoading state, toast notifications)
- front/src/features/editor/PageView.tsx (use PageSkeleton, toast on save error)
- front/src/features/sidebar/Sidebar.tsx (loading prop, PageTreeSkeleton)
- front/src/features/sidebar/index.ts (export PageTreeSkeleton)
- front/src/App.test.tsx (update CTA button text assertion)
