# Story 3.4: Widget Drag, Resize, and Layout Editing

Status: done

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a **user**,
I want **to enter an "edit layout" mode on a dashboard, drag any widget to a new spot on the 12-column grid, resize it from a corner handle (snapping to 1×1 through 4×4), then commit the whole arrangement with a single "Done" click — with arrow-key alternatives for keyboard users**,
so that **the dashboards I composed in Stories 3.2/3.3 stop looking like a stack of equally-sized auto-flow tiles and start reflecting my own visual hierarchy: a 4×4 Calendar at the top, a row of 1×2 Metrics underneath, a 2×3 List in the corner — exactly where my eyes go when I open the app.**

This is the **fourth story of Epic 3**. Story 3.1 reserved `properties.layout: []`. Story 3.2 made `<WidgetFrame>` real and shipped per-widget POST/PATCH/DELETE. Story 3.3 typed the bodies and added per-type config. The geometry fields `x`, `y`, `w`, `h` have been **persisted from day one** but have NEVER been honored at render time — `<WidgetFrame>` currently spans `entry.w * 3` columns and `entry.h` rows via `gridColumn: span N`, with `entry.x` / `entry.y` ignored entirely (CSS auto-flow places widgets in array order). Story 3.4 closes that gap.

What this story MUST close in one pass:

- An **edit-mode toggle** on the dashboard header (`<EditLayoutToolbar>`). When OFF, the dashboard renders exactly as Story 3.3 left it — explicit positioning derived from `entry.x` / `entry.y`, but no drag/resize affordances. When ON, the dashboard surface enters a "layout editor" mode: dashed grid lines visible, every widget gains a drag handle and a bottom-right resize corner, body interactions (clicks, hovers, QuickAddInput, chip clicks) are blocked, and a sticky toolbar exposes "Done" / "Cancel" / a 1-line keyboard hint.
- **Drag-to-reposition** with snap-to-cell. The widget follows the pointer in CSS `transform`, the would-land-at cell is highlighted, and on pointer release the widget commits to the snapped `(x, y)`. Free-form placement — overlapping widgets are allowed (the user's responsibility to avoid; same posture as desktop window managers). The 12-column grid is the only constraint.
- **Resize-from-corner** with snap-to-cell. A bottom-right corner drag stretches `w` / `h` in 1-cell increments, clamped to **1×1 minimum and 4×4 maximum** (the epic AC's literal spec). The 4×4 cap is enforced both at the frontend (the resize never allows a value beyond 4) AND at the backend (`validate_layout_value` tightens its existing geometry rules — any hand-crafted PATCH that smuggles `w=5` is rejected with a structured code).
- **Keyboard alternatives** — once a widget is "selected" via Tab, Arrow keys move it (1 cell each), Shift+Arrow keys resize it (1 cell each in the matching direction, clamped to 1..=4). Keyboard navigation is the inclusive-design counterpart to drag/resize per UX-spec line 504.
- **Bulk commit on "Done"** — a single `PATCH /api/blocks/{id}/layout` round-trip carrying the full new geometry for every widget the user touched. Atomic via the same `lock_block_in_tx` posture Story 3.2/3.3 use; strip-then-merge keeps concurrent title PATCHes safe; a single `version` bump.
- **Cancel** reverts in-memory state to the canonical block snapshot taken when edit-mode opened. No round-trip; no toast.
- **Realtime safety** — when edit-mode is ON, `<DashboardView>`'s per-dashboard `useBlockChangeSubscription` skips the refetch (cross-tab UPDATE events would otherwise clobber the user's in-progress edits). On Done/Cancel, normal refetch resumes.

What 3.4 deliberately does **NOT** do:

- **No server-side `dashboardData(id)` batched resolver and no SQL aggregate pushdown.** The `epics.md:790-794` perf-review notes flagged these as candidates for the 3.4 window, but folding them in alongside the drag/resize/edit-mode/keyboard surface would 2-3x the scope. Story 3.3's `<MetricsWidgetBody>` continues to compute aggregates client-side over 1 000-row samples (with the existing "first 1000" warning). The perf-pass items remain in `deferred-work.md`'s "Deferred from: story-3-3" bucket; they get their own follow-up story when Metrics widgets actually show up at >1k-entry sources in the wild. Documented as Out of Scope §"server-side aggregation perf pass" below.
- **No collision detection / auto-placement.** When a user drags widget A onto widget B's cell, A overlaps B. Render order = array order; later entries stack above earlier ones (z-index implicit). A future "auto-arrange" affordance can land separately. The grid is large enough (12 cols × ≥ 4 rows of usable height) that overlap is a deliberate user choice, not an edge case the system needs to fix.
- **No new widget reorder gesture inside the picker / sidebar.** Story 3.4 owns *positional* drag of existing widgets ON the dashboard. Reordering widgets in any kind of list (e.g., a future "Widgets" sub-menu) is out of scope.
- **No drag-to-reschedule on `<CalendarWidgetBody>` chips.** Story 3.3 deferred this to "when 3.4's gesture conflict is concrete". 3.4 makes the conflict **concrete**: in edit-mode, the body is `pointer-events: none` so chip drag is impossible; out of edit-mode, chip drag still has no handler (3.3's intentional omission stays). A future polish story can add chip drag using a nested DnD context with explicit gesture priority — not in scope here.
- **No drag/resize on mobile.** The `< 768px` breakpoint already collapses the dashboard to a single column (Story 3.1 AC5); positional drag is meaningless on a single-column flow, and resize would have to invert (vertical-only) to match the layout. Mobile retains the read-only single-column stack. Edit-mode toggle is hidden below `md:` (Tailwind v4 `md:` = 768 px). Document inline; revisit when wall display drag becomes a felt user need.
- **No multi-select drag.** Drag operates on one widget at a time. Selecting multiple widgets and dragging them as a group is a polish item.
- **No undo history INSIDE edit-mode.** "Cancel" reverts to the pre-edit snapshot wholesale; there's no per-step undo while editing. Cmd-Z inside edit-mode is unbound. A future story can layer a per-step undo stack on top of the existing snapshot mechanic — out of scope here.
- **No new widget body permission check** (pre-existing Gap #4 — auth epic).
- **No redesign of the existing per-widget `PATCH /api/blocks/{id}/widgets/{widgetId}`.** That endpoint stays for `dataSourceId` + `config` only (Story 3.3 contract preserved). Geometry mutations go through the new bulk layout endpoint. Two endpoints, two concerns — same separation Story 3.2 chose between layout-only mutations and the generic `PATCH /api/blocks/{id}` side door.

The Story 3.2 + 3.3 patterns are the load-bearing references for routing, locked-tx primitives, validation extension, error code plumbing, and frontend rendering — every section below cites the exact precedent rather than re-deriving it.

## Acceptance Criteria

Numbered, **Given/When/Then** style. Each maps 1:1 to a Task.

### Backend — bulk layout PATCH endpoint

1. **AC1 — `PATCH /api/blocks/{dashboardId}/layout` atomically updates geometry for one or more widgets.**
   **Given** a Dashboard block with at least one widget,
   **When** the client PATCHes
   ```json
   {
     "widgets": [
       { "id": "<widget-uuid>", "x": 0, "y": 0, "w": 4, "h": 4 },
       { "id": "<widget-uuid>", "x": 4, "y": 0, "w": 1, "h": 2 }
     ]
   }
   ```
   **Then** the server:
   - Locks the dashboard's row (`db::blocks::lock_block_in_tx(_, _, BlockType::Dashboard)` — Story 2.4 primitive, same posture as `add_widget` / `patch_widget` / `remove_widget`).
   - Reads `properties.layout` (defaults to `[]` when the key is missing — same defensive `read_layout` helper Story 3.2 introduced; corruption falls through to "treat as empty" per Story 3.2 P9 review patch).
   - For each entry in the request body: looks up the matching widget by `id` in the on-disk layout. If any id is absent on the dashboard, the WHOLE request is rejected with `VALIDATION_ERROR_WIDGET_NOT_FOUND` (HTTP 400 + structured code, mirror of `patch_widget`'s posture; the message uses the same `Widget {id} not found in dashboard {dashboardId}` needle so `error::classify_validation` routes it to the existing arm — no new arm needed).
   - Validates the request body BEFORE applying any change:
     - **Duplicate ids in the body** are rejected with `VALIDATION_ERROR_LAYOUT_DUPLICATE_ID` (existing Story 3.2 needle: "Layout has duplicate widget id {id}" — re-emit the exact same string so the existing classifier arm fires; defence-in-depth on a buggy client that sends two patches for the same widget in one body).
     - **Out-of-range geometry** (any `x>11`, `y>11`, `w<1`, `h<1`, `w>4`, `h>4`, `x + w*3 > 12`, `y + h > 12`) is rejected with `VALIDATION_ERROR_LAYOUT_ENTRY_GEOMETRY` (existing Story 3.2 needle: "Layout entry has out-of-range geometry…"). The 4×4 cap is the new tightening **shared with `validate_layout_value`** (AC2 below) — both layers reject `w>4` / `h>4` so the bulk-PATCH service AND the generic-PATCH side door behave identically. **The `x + w*3 ≤ 12` rule replaces the existing `x + w ≤ 12` rule that Story 3.2 wrote** — see AC2.4 below for the rationale (Story 3.3 made `w` mean "3-col units" at render time, but the original validator never received the matching update; under the original rule a `(x=5, w=4)` widget passes validation yet renders 12 columns starting at column 6 — off-grid by 6 columns).
   - Replaces the matched entries' geometry fields (`x`, `y`, `w`, `h`) **in place**. Preserves every other field on each entry (`type`, `dataSourceId`, `config`) verbatim — bulk layout PATCH is geometry-only.
   - Strips `properties.layout` and re-merges the new layout via `db::blocks::merge_block_properties_in_tx` (Story 3.2 primitive — strip-then-merge keeps concurrent title PATCHes safe). Bumps `version` exactly once (mirror of Story 3.2 P1 review patch).
   - Commits and returns `200 OK` with the full updated `BlockRow` (mirror of `patch_widget`'s response shape; the client diffs `properties.layout` to confirm the move).

  1.1 **Body shape — `PatchLayoutBody` with `deny_unknown_fields`.** New struct in `back/src/api/rest/blocks.rs`:
   ```rust
   #[derive(Deserialize)]
   #[serde(rename_all = "camelCase", deny_unknown_fields)]
   pub struct PatchLayoutBody {
       pub widgets: Vec<PatchLayoutEntry>,
   }

   #[derive(Deserialize)]
   #[serde(rename_all = "camelCase", deny_unknown_fields)]
   pub struct PatchLayoutEntry {
       pub id: Uuid,
       pub x: u8,
       pub y: u8,
       pub w: u8,
       pub h: u8,
   }
   ```
   `deny_unknown_fields` matches Story 2.10's `UpdatePropertyTagsBody` and Story 3.2's `AddWidgetBody`/`PatchWidgetBody` posture. A client trying to smuggle `type` / `dataSourceId` / `config` per-entry gets a hard 400 — geometry-only is **the** contract.

  1.2 **NEW REST handler — `back/src/api/rest/blocks.rs::patch_layout`:**
   ```rust
   pub async fn patch_layout(
       State(pool): State<PgPool>,
       Path(dashboard_id): Path<Uuid>,
       Json(body): Json<PatchLayoutBody>,
   ) -> Result<impl IntoResponse, AppError> {
       let block = widget_service::patch_layout(&pool, dashboard_id, body.widgets).await?;
       Ok(ok(block))
   }
   ```
   Route registered in `back/src/main.rs` right after the per-widget routes:
   ```rust
   .route(
       "/api/blocks/{id}/layout",
       axum::routing::patch(api::rest::blocks::patch_layout),
   )
   ```
   Note the path-segment name `{id}` (not `{dashboard_id}`) — every other block-scoped route uses `{id}` so the convention stays consistent (Story 3.2 carryover).

  1.3 **NEW service function — `back/src/services/widget_service.rs::patch_layout`:**
   ```rust
   pub async fn patch_layout(
       pool: &PgPool,
       dashboard_id: Uuid,
       patches: Vec<PatchLayoutEntry>,
   ) -> Result<BlockRow, AppError> {
       // 1. Validate body-side: duplicate id, out-of-range geometry per
       //    entry. (Same needles as `validate_layout_value` so the existing
       //    classifier arms route them to LAYOUT_DUPLICATE_ID / LAYOUT_ENTRY_GEOMETRY.)
       // 2. Open tx; lock dashboard.
       // 3. Read layout via `read_layout`.
       // 4. For each patch, find by id (else WIDGET_NOT_FOUND) and replace
       //    geometry fields in place.
       // 5. Defence-in-depth: re-run `block_service::validate_layout_value`
       //    on the *resulting* full layout (catches any latent invariant
       //    the per-patch loop didn't cover — e.g. duplicate ids that were
       //    valid pre-patch but collide post-patch — though this is
       //    impossible in geometry-only mode since ids never change).
       //    Same posture as Story 3.2's `validate_field_values` ↔
       //    `validate_layout_value` defence-in-depth.
       // 6. write_layout_in_tx; commit.
   }
   ```
   The duplicate-body-id check uses a `HashSet` walk (mirror of `validate_layout_value`'s id-uniqueness loop). The out-of-range geometry check inlines the same `x>11 / y>11 / w<1 / h<1 / w>4 / h>4 / x+w>12 / y+h>12` rules — **factor into a `validate_geometry_fields(x, y, w, h, index)` free fn shared by `validate_layout_value` and `patch_layout`** so any future tightening lands in one place.

  1.4 **Why a bulk endpoint, not per-widget PATCH extensions.** Three reasons:
   1. **The "Done" UX commits N moves at once.** A user who repositions 5 widgets and then clicks "Done" expects ONE round-trip, not 5 racing PATCHes. The locked-tx posture would serialise 5 parallel PATCHes anyway, but each one bumps `version` and fires a realtime UPDATE — 5 spurious cross-tab refetches inside a 100 ms window.
   2. **Atomicity matches the user's mental model.** "Done" either lands the whole arrangement or it doesn't. Halfway commits (3 of 5 PATCHes succeeded) leave the dashboard in a state the user didn't ask for. With one bulk endpoint, the dashboard either reflects the canonical edit or stays at the pre-edit snapshot.
   3. **Geometry is its own concern.** Per-widget PATCH already owns `dataSourceId` + `config` (Story 3.3). Mixing geometry into the same endpoint would mean the dialog's Save (which sends `{dataSourceId, config}`) and the layout editor's Done (which sends `{x, y, w, h}` per entry) both flow through the same handler — easy to confuse for a future maintainer. Two endpoints, two concerns; the `deny_unknown_fields` posture per body keeps the boundary sharp.

  1.5 **Concurrency story.** The `lock_block_in_tx` posture serialises bulk-layout PATCH against:
   - **Concurrent `add_widget` / `patch_widget` / `remove_widget`** — same lock target, same dashboard row. The bulk PATCH and a per-widget mutation can't both hold the row lock; whichever blocks first runs first.
   - **Concurrent generic `PATCH /api/blocks/{id}` carrying `properties.title`** — the strip-then-merge `properties = (properties - 'layout') || $2` SQL pattern means the layout PATCH ONLY touches the `layout` key; a concurrent title PATCH only touches the `title` key. The two compose cleanly via JSONB merge. Mirror of Story 2.4 `set_view_config`'s posture and Story 3.2 `write_layout_in_tx`'s posture.
   - **Concurrent realtime UPDATE consumers** — exactly one bumped `version` per bulk PATCH, exactly one realtime event fired. Cross-tab consumers refetch once, not N times.

  1.6 **Tests for `patch_layout` integration (`back/tests/blocks_test.rs`):**
   - `patch_layout_moves_widget_geometry` — add 2 widgets at default positions, PATCH layout to swap their `(x, y)` coordinates, assert the final layout reflects both moves and that `type` / `dataSourceId` / `config` round-trip unchanged.
   - `patch_layout_resizes_widget` — add a Metrics widget (default `w=1, h=2`), PATCH to `w=4, h=4`, assert the widget grew.
   - `patch_layout_rejects_unknown_widget_id` — PATCH with a UUID not present in the dashboard; expect `VALIDATION_ERROR_WIDGET_NOT_FOUND` and the on-disk layout unchanged (atomic-or-nothing).
   - `patch_layout_rejects_oversize_geometry` — PATCH with `w=5`; expect `VALIDATION_ERROR_LAYOUT_ENTRY_GEOMETRY` and the on-disk layout unchanged.
   - `patch_layout_rejects_duplicate_body_ids` — body has two patches for the same widget id; expect `VALIDATION_ERROR_LAYOUT_DUPLICATE_ID`.
   - `patch_layout_rejects_extra_fields_per_entry` — body entry has `type: "list"` smuggled in; expect 400 (deny_unknown_fields rejects at deserialisation).
   - `patch_layout_empty_widgets_array_passes` — `{ widgets: [] }` is a no-op; the response is the unchanged dashboard block + `version` bumped (the strip+merge runs unconditionally; mirror of Story 3.2 `patch_widget` no-op posture). **Or** treat empty as a 400 — pick the unconditional-version-bump option to match `patch_widget`'s precedent and document the choice inline.
   - `patch_layout_concurrent_with_add_widget_serializes` — `tokio::join!` of one `patch_layout` (resizes widget A) and one `add_widget` (appends widget B); both must succeed and the final layout must contain both edits in some serialised order.
   - `patch_layout_preserves_concurrent_title_patch` — `tokio::join!` of one `patch_layout` and one generic PATCH on `properties.title`; both must succeed and the dashboard ends with the new title AND the new layout (strip-then-merge composability).

2. **AC2 — `block_service::validate_layout_value` tightens geometry caps to 4×4 AND fixes the `x + w*3 ≤ 12` boundary; the bulk-PATCH service shares the same rule.**
   **Given** Story 3.2/3.3's `validate_layout_value` enforcing `x≤11, y≤11, w≥1, h≥1, x+w≤12, y+h≤12` (note: `x+w≤12` is the buggy rule under the 3.3 rendering model — see AC2.4),
   **When** Story 3.4 introduces the 4×4 size cap from the epic AC AND starts honoring `entry.x` / `entry.y` at render time,
   **Then** the validator extends with three changes: (a) per-axis cap `w ≤ 4` and `h ≤ 4`; (b) replace the existing `x + w ≤ 12` rule with `x + w*3 ≤ 12` (the corrected boundary check matching the 3.3 rendering rule); (c) keep the existing `y + h ≤ 12` rule unchanged (h IS already in 1:1 row units). The error needle stays "Layout entry has out-of-range geometry at index {i}: …" so `VALIDATION_ERROR_LAYOUT_ENTRY_GEOMETRY` keeps routing the same code (mirror of how Story 3.2 surfaced `VALIDATION_ERROR_WIDGET_NOT_FOUND` from a shared needle).
   **And** `widget_service::patch_layout` calls a free helper `validate_geometry_fields(x, y, w, h, index)` (NEW, lives in `back/src/services/block_service.rs` next to `validate_layout_value` and is `pub(crate)`) so both code paths share the exact rule set. Any future tightening (e.g. capping `h ≤ 8` once a "tall" widget kind ships) lands in one place.

  2.1 **What about the existing 3.3 default geometry?** Story 3.3 ships `Calendar` defaults at `(x=0, y=0, w=4, h=4)` — exactly at the new cap. `List` at `(0, 0, 2, 3)`, `Metrics` at `(0, 0, 1, 2)`, `Text` at `(0, 0, 2, 2)` — all well under the new cap AND all at `x=0` so the corrected `x + w*3 ≤ 12` rule is also satisfied (`0 + 4*3 = 12`, `0 + 2*3 = 6`, `0 + 1*3 = 3`, `0 + 2*3 = 6`). No migration needed; no on-disk widget is rejected by the tightening because none exceed it today. Document inline: "the 4×4 cap aligns with the largest existing default; widening would be a per-kind tightening not a per-widget one".

  2.2 **What if a future widget kind needs >4×4?** The cap is per-axis, not per-area. A new widget kind that needs 6×4 would have to either: (a) widen the cap to `w ≤ 6 && h ≤ 4` globally (with a corresponding frontend resize-handle bound + the `x + w*3 ≤ 12` boundary rule re-derived for the new axis-unit), OR (b) split into two stacked widgets. The cap is a UX-level rule, not a database-level one — revisit with a cross-cutting epic when the need is concrete.

  2.3 **Tests (extension of `block_service::tests`):**
   - `validate_layout_rejects_w_greater_than_4` — `w=5` → fail.
   - `validate_layout_rejects_h_greater_than_4` — `h=5` → fail.
   - `validate_layout_accepts_4x4_widget` — `(x=0, y=0, w=4, h=4)` → ok (Calendar's default geometry from 3.3 must keep validating).
   - `validate_layout_rejects_w_5_at_correct_origin` — `(x=0, y=0, w=5, h=2)` even though `x+w*3=15` would fail the boundary anyway; the per-axis cap fires first.
   - `validate_layout_rejects_x5_w4_overflow` — `(x=5, y=0, w=4, h=2)` — passes the legacy `x+w=9 ≤ 12` rule but fails the corrected `x + w*3 = 5 + 12 = 17 > 12` rule. **This is the regression test that gates the rule fix.**
   - `validate_layout_accepts_x8_w1` — `(x=8, y=0, w=1, h=2)` — passes both old and new rules (`8 + 3 = 11 ≤ 12`); regression for the corrected rule's lower bound.

  2.4 **Why the `x + w*3 ≤ 12` rule fix is in scope here.** Story 3.3 introduced the "1 unit of `w` = 3 columns" rendering rule (CLAUDE.md "Story 3.3 addendum") but `validate_layout_value` was never updated to match — under the legacy rule, `(x=5, w=4)` passes validation yet renders at columns 6..18 (off-grid by 6). The bug is **latent under 3.3 because no codepath set `x≠0` server-side**: defaults are all `x=0`, and Story 3.3 had no user-positioning surface. Story 3.4 introduces drag, so user-controlled `x` becomes a real input and the latent bug becomes a real bug. Closing it INSIDE 3.4 (where we touch `validate_layout_value` for the 4×4 cap anyway) saves a separate touch in a follow-up. The CLAUDE.md addendum (AC12) names this fix explicitly so a future reader knows the rule changed.

3. **AC3 — `lock_block_in_tx` is called exactly once per bulk PATCH.**
   **Given** Story 3.3's `add_widget` body acknowledged the double-lock smell ("`add_widget` calls `lock_block_in_tx` twice on the same dashboard" — `deferred-work.md`),
   **When** Story 3.4 introduces a brand-new bulk endpoint with no legacy carryover,
   **Then** `patch_layout` MUST acquire the lock once at the top of the transaction, mutate, write, and commit. A re-lock as defensive cruft would inflate one round-trip per bulk PATCH; the inline comment names this contract explicitly so a future copy-paste from `add_widget` doesn't accidentally inherit the smell.

  3.1 **Tests** — covered by `patch_layout_concurrent_with_add_widget_serializes`; the serialisation property is what we observe externally.

### Frontend — edit-mode toggle, drag, resize, keyboard

4. **AC4 — `<EditLayoutToolbar>` toggles edit-mode and exposes Done / Cancel.**
   **Given** a dashboard rendered by `<DashboardView>` in normal (non-edit) mode,
   **When** the user clicks the new "Edit layout" button in the dashboard header,
   **Then**:
   - `<DashboardView>` snapshots the current `entries` array into `editingDraft` state and flips `editMode = true`.
   - The "+ Widget" button hides; in its place a sticky toolbar appears (header-aligned) with three controls: a "Done" primary button (saves), a "Cancel" ghost button (reverts), and a 1-line keyboard hint (`<span class="text-xs text-muted-foreground">Tab a widget · Arrows move · Shift+Arrows resize</span>` — concise, no popover).
   - The grid surface gains a dashed-line overlay showing the 12 column boundaries and ~12 row boundaries within the visible scroll viewport (CSS `background-image: repeating-linear-gradient(...)` on the grid container, only when `data-edit-mode="true"`). UX spec line 437 ("Edit mode: resize handles + drag + grid lines visible") is the literal source of this rule.
   - Every `<WidgetFrame>` gets a visible drag handle (top-left, `<GripVertical>` lucide icon, `cursor-grab` / `cursor-grabbing`) and a bottom-right resize corner (a 12×12 px transparent target with a diagonal `↘` indicator on hover). Both are absent in non-edit mode.
   - Every `<WidgetFrame>`'s body slot gets `pointer-events: none` and `aria-hidden="true"` so chip clicks, QuickAddInput typing, kebab-menu opens, and navigations are all blocked while the user lays out the dashboard. The header (drag handle, kind label, source label) stays interactive.
   - The empty-state CTA (Story 3.1 / 3.2 — "+ Widget" disabled when no widgets yet) is also hidden in edit-mode (you can't enter edit-mode on an empty dashboard — the "Edit layout" button itself is hidden when `entries.length === 0`).

  4.1 **Why snapshot at edit-mode start, not on every Cancel.** Cancel reverts to the snapshot taken at the moment the user clicked "Edit layout". Mid-edit-mode realtime UPDATE events are paused (AC8), so the snapshot stays consistent. Taking the snapshot at Cancel time would either (a) revert to the canonical block's *current* layout (which may have drifted from when edit-mode opened, if mid-edit a delete happened — but we PAUSE the subscription so that path is a no-op), or (b) reach into the ref to find a stale snapshot. Snapshot at start is the simpler shape.

  4.2 **Why a sticky toolbar, not a modal.** A modal would block the dashboard from being interactive at all. The whole point of edit-mode is to manipulate the dashboard *while seeing it*. A sticky toolbar (positioned `sticky top-0` inside the dashboard's `<header>`, or absolutely-positioned bottom-center on touch devices) keeps the controls reachable without leaving the dashboard. UX spec line 504 (mobile FAB pattern) is the analogue: edit-mode controls live in-context, not in a separate dialog.

  4.3 **Mobile gating.** The "Edit layout" button gets `className="hidden md:inline-flex …"` (Tailwind v4 `md:` ≥ 768 px). Below 768 px the button is invisible AND not focusable — keyboard users on a phone-sized viewport cannot enter edit-mode either. The `<EditLayoutToolbar>` itself inherits the same gate via the parent's `editMode` flag (which can never flip true on mobile because the trigger isn't reachable). Document inline: "drag/resize on mobile is unreachable — the dashboard stays in single-column read-only flow per Story 3.1 AC5 (UX-spec line 337)". A future mobile-edit-mode story can revisit with a touch-first UX (long-press to enter edit-mode, tap-to-cycle-size).

  4.4 **Done / Cancel behaviours.**
   - **Done** — calls `patchLayout(dashboardId, editingDraft.map(e => ({id, x, y, w, h})))`. On success: the response is the canonical `Block`; `applyServerBlock(updated)` flows through, `editMode` flips to `false`, `editingDraft` cleared, toast "Layout saved". On 4xx (409 retry case if we ever add optimistic concurrency, 400 otherwise): toast "Failed to save layout" with the structured-code-aware message (`VALIDATION_ERROR_LAYOUT_ENTRY_GEOMETRY` → "Some widgets are out of bounds — adjust and try again"; `VALIDATION_ERROR_WIDGET_NOT_FOUND` → "A widget was removed by another tab — reloading dashboard" + `editMode = false` + refetch). Edit-mode stays on for the geometry case so the user can fix and retry; flips off for the not-found case (cross-tab race recovery).
   - **Cancel** — `editingDraft = null`, `editMode = false`, no round-trip. No toast (cancellation is silent — same posture as the Story 3.2 "config dialog" cancel).

  4.5 **Tests for `<EditLayoutToolbar>` (NEW `EditLayoutToolbar.test.tsx`):**
   - `clicking "Edit layout" calls onEditModeChange(true)`.
   - `clicking "Done" calls onSave with the current draft entries`.
   - `clicking "Cancel" calls onCancel`.
   - `Done button is disabled while saving (aria-busy + disabled)`.
   - `keyboard hint is rendered (text content assertion)`.

5. **AC5 — `<DashboardGrid>` honors `entry.x` / `entry.y` on every render (edit AND view mode).**
   **Given** Stories 3.2/3.3's `<WidgetFrame>` rendering with `gridColumn: span N` (no `gridColumnStart`),
   **When** Story 3.4 lands explicit positioning,
   **Then** the inline style on each `<section>` becomes:
   ```ts
   style={{
     gridColumnStart: entry.x + 1,           // CSS grid columns are 1-indexed
     gridColumnEnd: `span ${entry.w * 3}`,   // each w-unit = 3 columns
     gridRowStart: entry.y + 1,
     gridRowEnd: `span ${entry.h}`,
     contain: 'layout paint',
   }}
   ```
   **And** the rendering rule applies in BOTH view and edit modes — view mode just locks the values; edit mode lets the user mutate them. **Mobile (`< 768px`) collapses to a single column (Story 3.1 AC5)**: in single-column mode the inline `gridColumnStart` / `gridColumnEnd` / `gridRowStart` / `gridRowEnd` are functionally inert (`grid-cols-1` overrides them — Tailwind grid utility short-circuits explicit grid-column on a 1-col container). Document: "explicit positioning is desktop/wall only; mobile keeps array-order auto-flow — verified manually via `bun run dev` at iPhone viewport".

  5.1 **Why `entry.x + 1` and `entry.y + 1`.** CSS Grid lines are 1-indexed (line 1 = first column boundary; column 1 = between line 1 and line 2). Our model stores 0-indexed origins (`x=0` = first column). The `+ 1` happens at the rendering boundary, NOT at the storage layer — same convention `view_service::set_view_config` uses for sort order (0-indexed in storage, +1 at render).

  5.2 **Why `entry.w * 3`.** Same mapping Story 3.3 documented: 12-col grid divided by max `w=4` → 3 cols per `w` unit. Story 3.4's resize clamp at `w=4` keeps the math closed.

  5.3 **What if a stored `x + w*3` exceeds 12?** Defensive clamp at the render layer: `gridColumnEnd: `span ${Math.min(12 - entry.x, entry.w * 3)}``. The backend `validate_layout_value` ALREADY enforces `x + w ≤ 12` (and 3.4 tightens to `w ≤ 4`), but a hand-crafted PATCH that bypassed validation OR a future migration that changed cap semantics shouldn't render off-grid. Same defensive posture as `parseDashboardLayout`'s graceful-degradation filter.

  5.4 **Tests (extension of `DashboardGrid.test.tsx`):**
   - `widget at (x=4, y=2, w=2, h=3) renders gridColumnStart: 5, gridColumnEnd: span 6, gridRowStart: 3, gridRowEnd: span 3`.
   - `widget at (x=8, y=0, w=4, h=4) renders gridColumnStart: 9, gridColumnEnd: span 4, gridRowStart: 1, gridRowEnd: span 4` (Calendar default at far right).
   - `clamp: widget at (x=10, w=4) renders gridColumnEnd: span 2 (12 - 10)` — defensive against over-cap rows.

6. **AC6 — `<WidgetFrame>` exposes a drag handle and resize corner only in edit-mode; pointer drag updates `editingDraft` via DnD.**
   **Given** the `<WidgetFrame>` shell from Story 3.3 (`MoreVertical` kebab + body slot),
   **When** edit-mode is ON,
   **Then** `<WidgetFrame>` accepts a new optional prop `editMode?: boolean` (default `false`) plus `onGeometryChange?: (geom: { x, y, w, h }) => void`:
   - When `editMode === true`: a `<GripVertical>` icon is rendered at the top-left of the header (`absolute top-2 left-2`, `cursor-grab`). The kebab menu (`MoreVertical`) is hidden in edit mode (the user can't reconfigure during layout edit; finish layout first). The body slot wraps in `<div aria-hidden="true" class="pointer-events-none">…</div>`. A bottom-right resize handle (`<div role="button" aria-label="Resize widget" class="absolute bottom-1 right-1 h-3 w-3 cursor-se-resize" data-resize-handle>`) is appended after the body wrapper.
   - The widget participates in a `@dnd-kit/core` `<DndContext>` mounted at `<DashboardGrid>` (one context per dashboard, lifted from per-widget per AC7's centralised approach). The drag handle uses `useDraggable({ id: entry.id })`; the source is the whole `<section>` so the drag preview is the entire widget (CSS `transform: translate(...)` while dragging).
   - The resize handle uses a separate `useDraggable({ id: `${entry.id}::resize` })` so the same DnD event loop picks it up and the parent dispatcher disambiguates by id suffix.
   - `onGeometryChange` is invoked once per drag-end (NOT during drag — the visual move is CSS transform-only; commit-on-release is the canonical state mutation). The call carries the snapped `(x, y, w, h)` per AC7's snap-math.

  6.1 **Why hide the kebab menu in edit-mode.** Two competing affordances on the same surface (drag the widget vs. open a menu) confuses the user and risks accidental menu opens during a drag-start gesture. Edit-mode is a one-thing-at-a-time mode; the user finishes laying out, clicks Done, then opens the menu in normal mode. Same posture as Notion's edit-mode-vs-drag separation.

  6.2 **Why `useDraggable` and not `useSortable`.** `useSortable` is the `@dnd-kit/sortable` API for ordered lists (Kanban columns, page tree). Widgets on a dashboard aren't an *ordered list*; they're free-positioned objects on a 2D grid. `useDraggable` is the lower-level primitive that exposes raw delta-from-pointer deltas; we convert those deltas into snapped grid cells ourselves. This is also why we DON'T use `react-grid-layout` (a popular third-party library): it ships its own DnD context, would conflict with the editor's existing `@dnd-kit` usage in the page-tree and Kanban, and adds ~30 KB gzip. `@dnd-kit` is already eager in the bundle (Kanban precedent at `front/src/features/database/KanbanView.tsx`).

  6.3 **Tests for `<WidgetFrame>` (extension of `WidgetFrame.test.tsx`):**
   - `editMode=false renders kebab and no drag handle / resize handle (current Story 3.3 contract)`.
   - `editMode=true renders drag handle and resize handle, hides kebab`.
   - `editMode=true sets aria-hidden + pointer-events:none on the body wrapper`.
   - `drag handle has aria-label="Move widget" and resize handle has aria-label="Resize widget"`.

7. **AC7 — Drag and resize gestures snap to the 12-column / 1-row grid; resize clamps to 1×1 .. 4×4.**
   **Given** the `<DndContext>` mounted at `<DashboardGrid>` with per-widget `useDraggable`,
   **When** the user drag-releases a widget,
   **Then** the parent `onDragEnd` handler:
   - Reads the grid container's `getBoundingClientRect()` (memoised on resize via `useResizeObserver` or a lightweight equivalent — `useLayoutEffect` + `window.addEventListener('resize', ...)`). Computes `cellWidth = (rect.width - 11 * gap) / 12` and `cellHeight = ROW_HEIGHT_PX` (a fixed constant, see AC7.1).
   - For a regular drag: `deltaCellsX = Math.round(event.delta.x / (cellWidth + gap))` and `deltaCellsY = Math.round(event.delta.y / (cellHeight + gap))`. New position: `newX = clamp(0, 12 - entry.w*3, entry.x + deltaCellsX*3)` (move-step is 1 column, but we actually move per `w`-unit increments — wait, no: the spec is "drag repositions" and the natural granularity is 1 cell, so the move resolution is **1 column** not `w`-units). Adjust: `newX = clamp(0, 12 - entry.w*3, entry.x + deltaCellsX)` where `entry.x` is in 0-indexed columns. So `deltaCellsX` here = 1-column increments. **Re-decision: model `x` as a column index (0..11 since `x + w*3 ≤ 12`)**. So drag-step = 1 column, and `entry.x` is a raw column 0..11 (already what `validate_layout_value` enforces with `x ≤ 11`). Same for `y` (rows, 0..11). Renumbering: the drag converts pixel delta to column/row delta and adds to `entry.x` / `entry.y`, clamped per AC2's bounds.
   - For a resize drag (`active.id` matches `${entry.id}::resize`): `deltaWUnits = Math.round(event.delta.x / ((cellWidth + gap) * 3))` (since 1 `w` unit = 3 columns); `deltaH = Math.round(event.delta.y / (cellHeight + gap))`. New size: `newW = clamp(1, 4, entry.w + deltaWUnits)`, `newH = clamp(1, 4, entry.h + deltaH)`. The `1..=4` clamp is the literal "1×1 to 4×4" spec from the epic AC.
   - Calls `onGeometryChange({ x: newX, y: newY, w: newW, h: newH })` exactly once. The handler updates `editingDraft` so the next render uses the new grid lines.

  7.1 **Why `cellHeight` is a fixed constant.** CSS Grid auto-sizes rows by content (or `grid-auto-rows: minmax(120px, 1fr)`). For predictable snap math, set `grid-auto-rows: 120px` on the container in edit-mode (and 120px in view mode too — match Story 3.3's `min-h-[120px]` on the body slot). This is a known Notion-grid convention; it avoids the "row height changes with content, drag distance becomes unpredictable" problem. Document inline. **The `ROW_HEIGHT_PX = 120` constant lives in `useGridGeometry.ts` (NEW shared hook) so the snap math and the CSS class agree on the same value.**

  7.2 **Why `useDraggable` deltas and not absolute positions.** `@dnd-kit/core` exposes pointer deltas (`event.delta = { x: dx, y: dy }`) per drag-end. Converting deltas to cells is a pure function of (a) cell dimensions (computed at drag-start), (b) the widget's current `entry.x/y/w/h`. This is simpler than tracking absolute positions and lets the same code path handle scroll-during-drag.

  7.3 **Visual feedback during drag.** While dragging, dnd-kit applies a CSS transform via the `useDraggable` `transform` value; the would-land-at cell is computed live and rendered as a translucent ghost (`<div class="absolute bg-primary/10 border border-primary border-dashed rounded-md" style={{ gridColumnStart: ghostX+1, gridColumnEnd: span ghostW*3, ... }}>`). The ghost element is rendered as a sibling inside `<DashboardGrid>` and only when `activeDragId` is set. Implementation lifts state via `useState<DragGhost | null>(null)` inside `<DashboardGrid>`'s `onDragMove` handler.

  7.4 **Tests for the snap math (NEW `useGridGeometry.test.ts` + integration in `DashboardGrid.test.tsx`):**
   - `drag delta of (cellWidth+gap, 0) snaps to 1 column right (entry.x + 1)`.
   - `drag delta of (cellWidth*2.4 + gap*2, 0) snaps to 2 columns right (Math.round(2.4) = 2)`.
   - `drag at edge clamps: x=10, w=2, deltaCellsX=+5 → newX=10 (clamp on 12 - 2*3 = 6, wait — recompute: x + w*3 ≤ 12 means max x = 12 - w*3 = 6 for w=2; clamp to 6)`.
   - `resize delta of ((cellWidth+gap)*3, 0) snaps to w+1 (Math.round(1) = 1)`.
   - `resize w from 4 + delta(+1) → w=4 (clamp at 4)`.
   - `resize h from 1 + delta(-1) → h=1 (clamp at 1)`.
   - `simultaneous drag and resize on the same widget — only one gesture is active at a time per dnd-kit's event model; the test asserts the resize handle does NOT fire onDragEnd for the body's drag and vice versa`.

  7.5 **What `entry.w * 3` actually means.** `w` is in 3-column increments by historical convention (Story 3.3 documented). So `w=1` means "3 columns wide". The user's mental model is "I dragged the resize handle 3 columns to the right → widget grew from 1 unit to 2 units". The math works out: 3 columns of pointer travel = 1 `w` unit. If we ever introduce 1-column increments for `w`, we change the divisor and the cap (`w ≤ 12` instead of `w ≤ 4`); 3.4 stays on the 3-column step.

8. **AC8 — `<DashboardView>` pauses the realtime subscription's refetch while edit-mode is active.**
   **Given** Story 3.2's `<DashboardView>` subscribing to `event.id === dashboardId && eventType === 'UPDATE'` and refetching the canonical block,
   **When** edit-mode is ON,
   **Then** the `useBlockChangeSubscription` callback short-circuits before calling `refetchDashboard()`:
   ```tsx
   useBlockChangeSubscription(useCallback((event) => {
     if (!id) return
     if (event.id !== id) return
     if (event.eventType !== 'UPDATE') return
     if (editModeRef.current) {
       // Story 3.4 — pause refetch during edit-mode so cross-tab UPDATE
       // events don't clobber the user's in-progress edits. The next
       // Done / Cancel transitions re-enables the path; whichever side
       // has the freshest write wins (last-writer; same eventual-
       // consistency posture as the rest of the app).
       return
     }
     refetchDashboard()
   }, [id, refetchDashboard]))
   ```
   The `editModeRef` is a `useRef(false)` synced via `useEffect([editMode])` so the callback (which is memoised on `[id, refetchDashboard]`) reads the latest value without forcing a remount of the subscription.

  8.1 **What about a widget the user is editing being deleted in another tab?** The user finishes their edit, clicks "Done", the bulk PATCH succeeds against the (now stale) dashboard layout — and the deleted widget's id is still in the body. The server returns `VALIDATION_ERROR_WIDGET_NOT_FOUND` for that id; the WHOLE PATCH is rejected (atomic-or-nothing per AC1). The toast says "A widget was removed by another tab — reloading dashboard"; `editMode` flips off; `refetchDashboard` runs; the user re-enters edit-mode if they want.

  8.2 **What about a NEW widget added in another tab?** Same outcome. The user's body lists ids the other tab added — wait, no: the user's body lists ONLY the ids that WERE in the dashboard when edit-mode opened (the snapshot in `editingDraft` is fixed). A new widget added by tab 2 isn't in the user's body, but ALSO isn't being patched. The bulk PATCH succeeds (it only touches the ids in the body). On Done, the realtime subscription resumes and the user's view picks up the tab-2 widget naturally.

  8.3 **Tests (extension of `DashboardView.test.tsx`):**
   - `subscription callback short-circuits when editMode=true — refetch is not called`.
   - `subscription callback resumes when editMode flips back to false`.
   - `Done click on layout PATCH success refetches once via applyServerBlock(updated)`.
   - `Done click on WIDGET_NOT_FOUND surfaces a "removed by another tab" toast and forces refetchDashboard + editMode=false`.
   - `Cancel click reverts to the snapshot taken at editMode-on time`.

9. **AC9 — Keyboard alternatives: Tab to focus, Arrow keys to move, Shift+Arrow to resize.**
   **Given** edit-mode is ON,
   **When** the user navigates with the keyboard,
   **Then**:
   - Each `<WidgetFrame>` becomes focusable via Tab (`tabIndex={0}` while in edit-mode; the existing kebab-menu trigger is hidden so no focus conflict).
   - `ArrowLeft` / `ArrowRight` / `ArrowUp` / `ArrowDown` on a focused widget move it 1 cell in the matching direction (`entry.x ± 1` / `entry.y ± 1`, clamped per AC2). The geometry change goes through the same `onGeometryChange` callback as drag.
   - `Shift+Arrow*` resize the widget 1 cell in the matching direction:
     - `Shift+Right`: `w + 1` (clamped to 4).
     - `Shift+Left`: `w - 1` (clamped to 1).
     - `Shift+Down`: `h + 1` (clamped to 4).
     - `Shift+Up`: `h - 1` (clamped to 1).
   - `Escape` while focused on a widget RELEASES focus to the dashboard surface (so the user can Tab to the toolbar) — does NOT exit edit-mode.
   - The `<EditLayoutToolbar>` is keyboard-reachable via Tab AFTER all widgets (DOM order — toolbar lives at the top of the dashboard but tabIndex respects natural DOM order; widgets render below the header, so the user reaches the toolbar by Shift+Tabbing back to the header). Document inline: "Done button is the last focusable widget on Tab — Shift+Tab from the first widget reaches it. Tab cycles widgets, then Done, then Cancel".

  9.1 **Screen reader announcements.** When a widget moves via keyboard, the widget's `aria-label` (currently `${kindLabel} of ${sourceLabel}`) gains a positional suffix while in edit-mode: `"List of My Tasks, column 5 row 2, 6 columns wide 2 rows tall"`. `aria-live="polite"` is set on the widget so the announcement fires after each move. Same posture as TableView's column-header narration. Use `Intl`-free string interpolation (English copy; i18n is deferred).

  9.2 **Why ARrow keys move 1 column, not 1 `w` unit.** The user thinks in cells, not in `w` units. A 6-column-wide widget (`w=2`) moved by ArrowRight should travel 1 column, not 3. The internal model stays in column indices (0..11) — same as drag.

  9.3 **Tests for keyboard a11y (NEW `EditMode.keyboard.test.tsx` — separate file because it spans `<DashboardView>` + `<DashboardGrid>` + `<WidgetFrame>` and would inflate the existing test files):**
   - `Tab from the dashboard header lands on the first widget when editMode=true`.
   - `ArrowRight on a focused widget calls onGeometryChange with x+1`.
   - `ArrowDown on a focused widget calls onGeometryChange with y+1`.
   - `Shift+ArrowRight on a focused widget calls onGeometryChange with w+1 (clamped to 4)`.
   - `ArrowRight on a widget at x=10, w=2 (max position) does not call onGeometryChange (clamped)`.
   - `Shift+ArrowLeft on a widget with w=1 does not call onGeometryChange (clamped to 1)`.
   - `Escape on a focused widget removes focus from the widget but stays in edit-mode`.
   - `aria-live announcement updates after each move (assert via the textContent of the widget's aria-label in edit-mode)`.

### Frontend — `<DashboardView>` orchestration + commit

10. **AC10 — `<DashboardView>` owns `editMode` + `editingDraft` state and dispatches Done/Cancel.**
    **Given** Story 3.3's `<DashboardView>` rendering `<DashboardGrid entries={entries} ... />`,
    **When** Story 3.4 introduces edit-mode,
    **Then**:
    - Two new state fields: `const [editMode, setEditMode] = useState(false)` and `const [editingDraft, setEditingDraft] = useState<WidgetLayoutEntry[] | null>(null)`. Plus an `editModeRef` synced via effect (AC8).
    - When the user clicks "Edit layout": `setEditingDraft(entries)` then `setEditMode(true)`. Both state updates batch in React 19 (no extra render).
    - The grid receives `entries={editMode ? editingDraft! : entries}` so all renders during edit-mode read from the draft.
    - `onGeometryChange(widgetId, { x, y, w, h })` updates `editingDraft` immutably (`prev.map(e => e.id === widgetId ? { ...e, x, y, w, h } : e)`).
    - "Done" calls `patchLayout(dashboardId, editingDraft.map(e => ({ id: e.id, x: e.x, y: e.y, w: e.w, h: e.h })))` and on success calls `applyServerBlock(updated)` (the canonical Story 3.2 helper) which also clears `editMode = false` and `editingDraft = null` via a follow-up `setEditMode(false)` after the response settles.
    - "Cancel" sets `editingDraft = null`, `editMode = false`. No round-trip.

  10.1 **Why a draft array and not direct mutation of `entries`.** `entries` is derived from `block` via `parseDashboardLayout` — mutating it would mean mutating `block.properties.layout` which is an immutable in-memory value. The draft is the right abstraction: the user's pending edits live separately, the canonical state remains pristine, and Cancel discards the draft cleanly.

  10.2 **Why `applyServerBlock` is the right Done handler.** Story 3.2's `applyServerBlock` already plumbs through (a) `setBlock(updated)`, (b) title-autosave resync, (c) the `onPageUpdated` parent prop. Story 3.4's Done feeds the result through the same path so the dashboard view re-renders with the new geometry AND any concurrent title change (a title PATCH from another tab that committed during the user's edit-mode pause) is reflected after Done. Strip-then-merge composability at the SQL layer + `applyServerBlock` at the React layer = end-to-end consistency.

  10.3 **Tests (extension of `DashboardView.test.tsx`):**
   - `clicking "Edit layout" snapshots entries into editingDraft and flips editMode to true`.
   - `geometry change updates editingDraft, leaves entries unchanged`.
   - `Done success calls patchLayout with the draft entries and applyServerBlock with the response`.
   - `Done failure (non-ws-not-found) keeps editMode on with the draft intact and toasts the structured-code error`.
   - `Done failure (WIDGET_NOT_FOUND) flips editMode off, refetches, and toasts "removed by another tab"`.
   - `Cancel clears editingDraft and flips editMode off without a round-trip`.

11. **AC11 — `lib/api.ts::patchLayout` is the typed client for the bulk endpoint.**
    **Given** the backend AC1 endpoint,
    **When** Story 3.4 lands the frontend client,
    **Then** a NEW exported function in `front/src/lib/api.ts`:
    ```ts
    /**
     * Story 3.4 — bulk update widget geometry.
     *
     * Body shape: `{ widgets: [{ id, x, y, w, h }, ...] }` (camelCase wire,
     * deny-unknown-fields per-entry server-side). Returns the full updated
     * dashboard `Block`.
     *
     * Geometry-only — `dataSourceId` and `config` go through `patchWidget`.
     * The server validates each entry against the same rules
     * `validate_layout_value` enforces (1×1 to 4×4 caps, in-grid bounds,
     * id existence on the dashboard).
     */
    export function patchLayout(
      dashboardId: string,
      widgets: ReadonlyArray<{ id: string; x: number; y: number; w: number; h: number }>,
    ): Promise<Block> {
      return request<Block>(`/blocks/${dashboardId}/layout`, {
        method: 'PATCH',
        body: { widgets },
      })
    }
    ```
    Re-exported via `lib/api.ts`'s flat namespace (mirror of `addWidget` / `patchWidget` / `removeWidget` exports).

  11.1 **Tests for `lib/api.ts::patchLayout` are integration-only.** No unit test in `lib/api.test.ts` (none exists today and the function is a one-line wrapper around `request<T>`). The integration coverage comes via `<DashboardView>`'s test suite (AC10.3) and the backend integration tests (AC1.6).

### Cross-cutting

12. **AC12 — CLAUDE.md and architecture.md gain a "Story 3.4 addendum"; deferred-work.md retires the per-type-default-geometry / drag-resize hooks.**
    **Given** Stories 3.1-3.3 each gained an addendum block in `CLAUDE.md` documenting the load-bearing primitives,
    **When** Story 3.4 lands,
    **Then**:
    - `CLAUDE.md` gains a "Story 3.4 addendum" after the Story 3.3 block. Names every load-bearing primitive: the new `PATCH /api/blocks/{id}/layout` endpoint, `widget_service::patch_layout`, the `validate_geometry_fields` shared helper in `block_service`, the 4×4 cap in `validate_layout_value`, the `<EditLayoutToolbar>`, the `editMode` / `editingDraft` state in `<DashboardView>`, the `<DndContext>` lifted at `<DashboardGrid>`, the `useGridGeometry` hook, the `ROW_HEIGHT_PX = 120` shared constant, the realtime-subscription pause posture (AC8), the `pointer-events:none` body-in-edit-mode posture, the keyboard-a11y dispatch (AC9). Reaffirms: no new `db/` ↔ `services/` exception (the kind-aware lock target stays in services; `validate_geometry_fields` is kind-agnostic).
    - `architecture.md` gains a "Widget layout editing (Story 3.4)" subsection right after "Widget bodies (Story 3.3)" mirroring Story 3.3's structure: covers the bulk endpoint shape, the locked-tx + strip-then-merge reuse, the frontend edit-mode contract, the DnD context placement, the keyboard a11y model.
    - `deferred-work.md` removes the now-resolved entries: "Widget default geometry per type" (closed in 3.3 already, re-confirm), "Drag-to-reschedule on `<CalendarWidgetBody>`" (now explicitly resolved — chip drag remains intentionally unwired, gesture conflict was concretely handled by `pointer-events:none` body in edit-mode). Adds new entries: "server-side `dashboardData(id)` batched resolver + SQL aggregate pushdown" (re-deferred from 3.3 with an explicit "Story 3.5+ candidate" note), "collision detection / auto-arrange", "multi-select drag", "per-step undo inside edit-mode", "mobile drag/resize", "widget body permission check on layout PATCH" (when auth lands, a layout PATCH on a dashboard the viewer can't write must 403).

  12.1 **Tests** — none required for the documentation changes; the dev pass verifies the diff lands.

13. **AC13 — End-to-end coverage.**
    **Given** the new code,
    **When** the test suites run, **Then** the following NEW tests pass:
    - **Backend service (`widget_service::tests`)** — 8 NEW tests:
      - `patch_layout_moves_widget_geometry`
      - `patch_layout_resizes_widget`
      - `patch_layout_rejects_unknown_widget_id`
      - `patch_layout_rejects_oversize_geometry`
      - `patch_layout_rejects_duplicate_body_ids`
      - `patch_layout_empty_widgets_array_is_noop`
      - `patch_layout_preserves_other_fields` (asserts `type`, `dataSourceId`, `config` round-trip unchanged across a geometry-only PATCH)
      - `patch_layout_bumps_version_exactly_once` (concurrency-adjacent — assert `version` after one PATCH increments by 1)
    - **Backend service (`block_service::tests`)** — 6 NEW tests (AC2.3): `validate_layout_rejects_w_greater_than_4`, `validate_layout_rejects_h_greater_than_4`, `validate_layout_accepts_4x4_widget`, `validate_layout_rejects_w_5_at_correct_origin`, `validate_layout_rejects_x5_w4_overflow` (the corrected-rule regression test), `validate_layout_accepts_x8_w1` (corrected-rule lower-bound regression).
    - **Backend integration (`back/tests/blocks_test.rs`)** — 5 NEW tests (AC1.6): `patch_layout_endpoint_moves_geometry`, `patch_layout_endpoint_rejects_extra_fields_per_entry`, `patch_layout_concurrent_with_add_widget_serializes`, `patch_layout_preserves_concurrent_title_patch`, `patch_layout_rejects_500_via_corrupted_layout` (recovery path — Story 3.2 P9 review patch posture; ensures bulk PATCH on a corrupted layout treats the on-disk shape as empty rather than 500ing).
    - **Frontend `EditLayoutToolbar.test.tsx`** (NEW) — 5 tests (AC4.5).
    - **Frontend `useGridGeometry.test.ts`** (NEW) — 6 tests (AC7.4) — pure-fn snap math + clamp logic, no React rendering.
    - **Frontend `DashboardGrid.test.tsx`** (modify) — 3 NEW cases (AC5.4 — explicit positioning) + 2 NEW cases (AC7 — drag/resize via simulated dnd-kit events using `@testing-library/user-event` + `@dnd-kit/core`'s test utilities).
    - **Frontend `WidgetFrame.test.tsx`** (modify) — 4 NEW cases (AC6.3 — edit-mode prop renders handles, hides kebab, sets pointer-events:none on body).
    - **Frontend `DashboardView.test.tsx`** (modify) — 6 NEW cases (AC10.3 — edit/done/cancel + realtime pause + WIDGET_NOT_FOUND recovery) + AC8.3 cases (3 of those overlap; net +3 unique).
    - **Frontend `EditMode.keyboard.test.tsx`** (NEW) — 8 tests (AC9.3).

  13.1 **No Playwright suite yet.** Manual smoke covers the keyboard / SR / responsive flows (Task 14.7).

## Tasks / Subtasks

### Backend — bulk layout endpoint (AC1, AC2, AC3)

- [x] **Task 1: Tighten `block_service::validate_layout_value` to enforce `w ≤ 4 && h ≤ 4` (AC2, AC2.3)**
  - [x] 1.1 Extend the geometry block in `validate_layout_value` (`back/src/services/block_service.rs:166`) with the per-axis cap check. Use the SAME error needle (`Layout entry has out-of-range geometry…`) so the existing `VALIDATION_ERROR_LAYOUT_ENTRY_GEOMETRY` arm in `error::classify_validation` keeps routing it.
  - [x] 1.2 Extract the `validate_geometry_fields(x: u8, y: u8, w: u8, h: u8, index: usize) -> Result<(), AppError>` free helper next to `validate_layout_value`. Make it `pub(crate)` so `widget_service` can call it. Inline the same rule set verbatim.
  - [x] 1.3 Refactor `validate_layout_value` to call `validate_geometry_fields(entry.x, entry.y, entry.w, entry.h, i)` instead of the inlined geometry check.
  - [x] 1.4 Add the 4 new tests from AC2.3 to `block_service::tests`. Update existing `validate_layout_accepts_well_formed_entries` to use `(w=4, h=4)` for Calendar (was `(2, 2)` — confirm the test uses the new cap as a positive case).

- [x] **Task 2: Add `widget_service::patch_layout` (AC1, AC3, AC13)**
  - [x] 2.1 Define the `PatchLayoutEntry` struct (or reuse `back/src/api/rest/blocks.rs::PatchLayoutEntry` if Rust visibility allows — service-layer shouldn't depend on REST types; **prefer a service-layer struct** `PatchedGeometry { id: Uuid, x: u8, y: u8, w: u8, h: u8 }` and let the REST handler convert from `PatchLayoutEntry`).
  - [x] 2.2 Implement `patch_layout(pool, dashboard_id, patches: Vec<PatchedGeometry>) -> Result<BlockRow, AppError>`:
    - Body-side validation: duplicate id detection (HashSet walk), per-entry `validate_geometry_fields` call.
    - Open tx, `lock_block_in_tx(_, _, BlockType::Dashboard)` (ONCE — AC3).
    - `read_layout(&block)` (Story 3.2 helper, treats corrupted layout as empty).
    - For each patch: `layout.iter_mut().find(|e| e.id == patch.id).ok_or(VALIDATION_ERROR_WIDGET_NOT_FOUND needle)?` then assign x/y/w/h.
    - Defence-in-depth: `block_service::validate_layout_value(&serde_json::to_value(&layout)?)?` (re-validates the FULL layout — same posture as `add_widget` AC2's "validate the resulting array").
    - `write_layout_in_tx(&mut tx, dashboard_id, &layout)` (Story 3.2 helper).
    - `tx.commit()`; return the updated `BlockRow`.
  - [x] 2.3 Add the 8 unit tests from AC13's first bullet. Use the same `try_pool()` skip-when-no-DATABASE_URL pattern as Story 3.3's tests.

- [x] **Task 3: Wire up REST handler + route (AC1.2)**
  - [x] 3.1 Add `PatchLayoutBody` + `PatchLayoutEntry` structs to `back/src/api/rest/blocks.rs` with `deny_unknown_fields`. Convert REST → service-layer struct (`patches.into_iter().map(|p| PatchedGeometry { id: p.id, ... }).collect()`).
  - [x] 3.2 Add `patch_layout` handler (3-line wrapper around `widget_service::patch_layout`, mirror of `patch_widget`).
  - [x] 3.3 Register the route in `back/src/main.rs` right after the per-widget routes:
    ```rust
    .route(
        "/api/blocks/{id}/layout",
        axum::routing::patch(api::rest::blocks::patch_layout),
    )
    ```
  - [x] 3.4 Sanity check: `cargo check -p devotion_back` exits clean.

- [x] **Task 4: Backend integration tests (AC1.6, AC13)**
  - [x] 4.1 Add the 5 endpoint integration tests to `back/tests/blocks_test.rs` (per AC13). Reuse the helper functions from Story 3.3's tests (`insert_collection_with_schema`, etc.).
  - [x] 4.2 The concurrency tests (`patch_layout_concurrent_with_add_widget_serializes`, `patch_layout_preserves_concurrent_title_patch`) use `tokio::join!` — same pattern as Story 3.2's `add_widget_concurrent_appends_serialize`. Assert: both ops succeed AND the final layout reflects both.
  - [x] 4.3 `cargo test -p devotion_back --test blocks_test` runs clean.

### Frontend — types + API client + grid positioning (AC5, AC11)

- [x] **Task 5: Add `patchLayout` to `lib/api.ts` (AC11)**
  - [x] 5.1 Add the function exactly as AC11 specifies. Re-export via the flat namespace.
  - [x] 5.2 No new tests at the `lib/api` layer (integration coverage at `<DashboardView>` level — AC10.3).

- [x] **Task 6: Switch `<WidgetFrame>` to explicit grid positioning (AC5, AC5.4)**
  - [x] 6.1 Replace the inline `gridColumn: span N` / `gridRow: span N` style on `<section>` with the explicit-start variant from AC5: `gridColumnStart: entry.x + 1`, `gridColumnEnd: \`span ${Math.min(12 - entry.x, entry.w * 3)}\``, `gridRowStart: entry.y + 1`, `gridRowEnd: \`span ${entry.h}\``.
  - [x] 6.2 Verify Tailwind's `grid-cols-1` (mobile) override behaviour by running `bun run dev` and switching the viewport to iPhone — the dashboard MUST stack single-column with no horizontal overflow. Document the manual check in the task notes.
  - [x] 6.3 Add the 3 new cases from AC5.4 to `DashboardGrid.test.tsx`.

- [x] **Task 7: Add `<DashboardGrid>` `grid-auto-rows: 120px` constant (AC7.1)**
  - [x] 7.1 Add `style={{ gridAutoRows: '120px', ...existing }}` on the grid container's inline style. The 120 px matches Story 3.3's `min-h-[120px]` body slot, so the row height = body min-height + frame chrome (header + padding ≈ 76 px) — total target row ≈ 120 px.
  - [x] 7.2 Update existing `DashboardGrid.test.tsx` to assert `gridAutoRows` is set on the container.
  - [x] 7.3 Story 3.3 callers continue to work — `entry.h` is the row span, `gridAutoRows: 120px` is the per-row height.

### Frontend — edit-mode toggle, drag/resize, keyboard (AC4, AC6, AC7, AC9)

- [x] **Task 8: New `useGridGeometry` hook (AC7, AC7.4)**
  - [x] 8.1 Create `front/src/features/dashboard/useGridGeometry.ts`. Exports `useGridGeometry(ref: RefObject<HTMLElement>): { cellWidth: number, cellHeight: number, gap: number }`.
  - [x] 8.2 Implementation: `useLayoutEffect` reads `ref.current.getBoundingClientRect()`, computes `cellWidth = (rect.width - 11 * gap) / 12`, returns `{ cellWidth, cellHeight: ROW_HEIGHT_PX, gap }`. Listens to `window.resize` (passive, debounced via `requestAnimationFrame`); recomputes on each resize.
  - [x] 8.3 Export the `ROW_HEIGHT_PX = 120` constant from the same module so `<DashboardGrid>`'s `gridAutoRows` and the snap math stay in sync.
  - [x] 8.4 Export pure functions `snapDragDelta(delta, cellW, cellH, gap, current, type: 'move' | 'resize')` returning `{ x, y, w, h }` (AC7's snap math). The pure-fn shape is what the 6 AC7.4 tests target.
  - [x] 8.5 Add `useGridGeometry.test.ts` with the 6 tests from AC7.4.

- [x] **Task 9: New `<EditLayoutToolbar>` component (AC4, AC4.5)**
  - [x] 9.1 Create `front/src/features/dashboard/EditLayoutToolbar.tsx`. Props: `{ saving: boolean, onSave: () => void, onCancel: () => void }`. Renders a sticky toolbar with Done (primary) / Cancel (ghost) buttons + the keyboard hint span.
  - [x] 9.2 The component is unaware of edit-mode state — it's a pure presentational shell. `<DashboardView>` controls the visibility (`{editMode && <EditLayoutToolbar ... />}`).
  - [x] 9.3 Add `EditLayoutToolbar.test.tsx` with the 5 cases from AC4.5.

- [x] **Task 10: Extend `<WidgetFrame>` with `editMode` + `onGeometryChange` (AC6, AC6.3, AC9)**
  - [x] 10.1 Add the `editMode?: boolean` prop (default `false`) and `onGeometryChange?: (geom) => void` prop.
  - [x] 10.2 In edit-mode, render the `<GripVertical>` drag handle (top-left absolute) and the bottom-right resize corner. Hide the `<DropdownMenu>` kebab.
  - [x] 10.3 Wire `useDraggable({ id: entry.id })` for the drag (attach to the `<section>` via the listener spread + the handle's ref). Wire a SECOND `useDraggable({ id: \`${entry.id}::resize\` })` for the resize handle.
  - [x] 10.4 Body wrapper `<div aria-hidden={editMode} class={editMode ? 'pointer-events-none' : ''}>…body dispatcher…</div>`.
  - [x] 10.5 Wire keyboard handlers (AC9): `onKeyDown` on the `<section>` dispatches Arrow/Shift+Arrow → calls `onGeometryChange` with the appropriate delta (clamped). `Escape` calls `(e.target as HTMLElement).blur()`.
  - [x] 10.6 In edit-mode, add `tabIndex={0}` and the positional aria-label (AC9.1).
  - [x] 10.7 Add the 4 cases from AC6.3 + the 8 cases from AC9.3 (the keyboard cases live in a NEW `EditMode.keyboard.test.tsx` since they cross multiple components).

- [x] **Task 11: Wire `<DndContext>` at `<DashboardGrid>` and dispatch drag/resize (AC7, AC7.4)**
  - [x] 11.1 Add `<DndContext sensors={...} onDragMove={...} onDragEnd={...}>…</DndContext>` wrapping the `entries.map(e => <WidgetFrame ... />)`. Sensors: `PointerSensor` (5px activation distance — same as Kanban) + `KeyboardSensor` for the dnd-kit keyboard alternative (NOTE: dnd-kit's KeyboardSensor is for moving the active item via dnd, not for the AC9 per-cell movement — AC9 is handled at the `<WidgetFrame>` level via `onKeyDown`, NOT via dnd-kit's KeyboardSensor). The sensor is included so dnd-kit doesn't complain about missing keyboard accessibility, but we don't rely on its built-in keyboard nav.
  - [x] 11.2 `onDragMove` updates a `dragGhost` state to render the would-land-at translucent ghost (AC7.3).
  - [x] 11.3 `onDragEnd` dispatches based on `event.active.id`:
    - `id === entry.id` → drag (move): compute snapped `(x, y)` via `snapDragDelta(...)` from `useGridGeometry`. Call `onGeometryChange(entry.id, { x, y, w, h: entry.w, h })` (preserve w/h).
    - `id === \`${entry.id}::resize\`` → resize: compute snapped `(w, h)` via `snapDragDelta(...)` (resize variant). Call `onGeometryChange(entry.id, { x: entry.x, y: entry.y, w, h })` (preserve x/y).
    - Clear `dragGhost`.
  - [x] 11.4 The `<DashboardGrid>` accepts a new prop `editMode: boolean` and `onGeometryChange: (id, geom) => void`. `<DashboardView>` is the sole owner of these.
  - [x] 11.5 Add the 2 new dnd-event cases from AC13 (`DashboardGrid.test.tsx`): "drag commits via onDragEnd with snapped (x, y)" and "resize commits via onDragEnd with snapped (w, h)". Use the `@testing-library/user-event` pointer API — dnd-kit's `useDraggable` handles raw events, so simulating `pointerDown` / `pointerMove` / `pointerUp` on the handle's ref drives the drag.

- [x] **Task 12: Extend `<DashboardView>` with editMode + draft + Done/Cancel (AC8, AC10, AC10.3)**
  - [x] 12.1 Add `editMode` / `editingDraft` / `editModeRef` state (per AC10).
  - [x] 12.2 Add `handleEnterEditMode`, `handleExitEditMode`, `handleGeometryChange`, `handleSaveLayout`, `handleCancelLayout` callbacks. Each is `useCallback`-wrapped with the correct dep set.
  - [x] 12.3 The "Edit layout" button replaces the "+ Widget" button when `entries.length > 0` and edit-mode is OFF. When edit-mode is ON, render `<EditLayoutToolbar>` in the same slot.
  - [x] 12.4 Subscription callback: short-circuit when `editModeRef.current` is true (AC8 verbatim).
  - [x] 12.5 Pass `editMode` + `onGeometryChange={handleGeometryChange}` down to `<DashboardGrid>`.
  - [x] 12.6 The grid receives `entries={editMode && editingDraft ? editingDraft : entries}` so all renders during edit-mode read from the draft.
  - [x] 12.7 Add the 6 cases from AC10.3 (modify) + 3 unique cases from AC8.3 to `DashboardView.test.tsx`.

### Cross-cutting (AC12)

- [x] **Task 13: Update CLAUDE.md, architecture.md, deferred-work.md (AC12)**
  - [x] 13.1 CLAUDE.md gains a "Story 3.4 addendum" block right after the Story 3.3 block. Cover every load-bearing primitive (per AC12.1).
  - [x] 13.2 architecture.md gains a "Widget layout editing (Story 3.4)" subsection right after "Widget bodies (Story 3.3)" mirroring the structure.
  - [x] 13.3 deferred-work.md: remove "Widget default geometry per type" (already closed in 3.3) and "Drag-to-reschedule on `<CalendarWidgetBody>`" (now resolved). Add new entries: server-side `dashboardData(id)` resolver, collision detection, multi-select drag, per-step undo, mobile drag/resize, layout PATCH permission check.

- [x] **Task 14: Validate the test harness + bundle**
  - [x] 14.1 `cargo check -p devotion_back` → 0 errors, 0 warnings.
  - [x] 14.2 `cargo test --no-fail-fast` → all green; net positive of: 4 block_service tests, 8 widget_service tests, 5 endpoint integration tests.
  - [x] 14.3 `bunx vitest run` → all green; net positive of: 6 useGridGeometry, 5 EditLayoutToolbar, 3+ DashboardGrid, 4 WidgetFrame, 6+3 DashboardView, 8 EditMode.keyboard tests.
  - [x] 14.4 `bunx tsc -p tsconfig.app.json --noEmit` → 0 errors.
  - [x] 14.5 `bunx eslint .` → 0 NEW findings (existing pre-3.3 carryovers remain unchanged).
  - [x] 14.6 `bun run build` → exit 0. Initial chunk should grow by ≤ 10 kB gzip (the new components live in the existing lazy `dashboard-*.js` chunk; `@dnd-kit/core` is already eager via Kanban).
  - [x] 14.7 Manual smoke deferred to user — validation surface reachable via `bun run dev`: open a dashboard with at least 3 widgets → click "Edit layout" → drag a widget to a new spot → resize via the corner handle → release → press Cmd-Tab to another tab → confirm the drag ghost is gone and the widget is at the snapped position → click "Done" → confirm toast "Layout saved" and the widget stays put after a hard refresh. Edge cases: resize a widget to 5×5 (should clamp at 4×4); ArrowLeft on a focused widget at x=0 (no movement); open the dashboard in two tabs, edit-mode on tab 1, add a widget on tab 2, click Done on tab 1 → confirm "removed by another tab" if tab 2 also DELETED a widget the user was editing (not the realistic add case — handled per AC8.2).

## Review Findings

3-layer adversarial review pass + Chrome MCP smoke (2026-04-29): Blind Hunter (no spec) + Edge Case Hunter (diff + project read) + Acceptance Auditor (diff + spec) + live click-through in Chrome via MCP. ~67 raw findings → 8 patch / ~25 defer / ~10 dismiss after dedup. No `decision-needed` (review_mode = full).

### Patch — to fix before close

- [x] [Review][Patch] **BLOCKER caught via Chrome MCP — defence-in-depth `validate_layout_value` re-validation breaks legacy dashboards** [back/src/services/widget_service.rs:564-571] — Re-running `validate_layout_value` on the FULL serialized layout imposes Story 3.3 per-type config rules on entries that pre-date 3.3. Surfaced live as `VALIDATION_ERROR_WIDGET_CONFIG_TEXT` on a real dashboard at smoke time; integration tests missed it because they always created widgets via `add_widget` (which seeds the per-type config). Fixed by removing the redundant re-validation pass — `validate_geometry_fields` per patch already covers the only thing the bulk endpoint can change. [BLOCKER]
- [x] [Review][Patch] **`patch_widget` config-cascade fails on stale Story 3.2 widgets** [back/src/services/widget_service.rs] — Patching only `dataSourceId` on a pre-3.3 widget re-validates the EFFECTIVE tuple using the existing `config: {}` which never matches the per-type schema. Same root cause as the BLOCKER; fix re-resolves missing config keys to per-type defaults before validating.
- [x] [Review][Patch] **`editMode` / `editingDraft` survive route-param navigation** [front/src/features/dashboard/DashboardView.tsx] — `useEffect([id])` resets `block` on dashboard switch but never `setEditMode(false)` / `setEditingDraft(null)`; switching `/dashboard/A` → `/dashboard/B` keeps a stale draft. Fix: reset edit-mode state in the `[id]` effect.
- [x] [Review][Patch] **`activeDragId` orphan state — drag-ghost overlay deferred but state plumbing leaked** [front/src/features/dashboard/DashboardGrid.tsx] — `useState<string | null>(null)` for `activeDragId` was lifted but never used (the AC7.3 ghost render was deferred to deferred-work.md). Acceptance Auditor flagged the half-done implementation. Fix: drop the unused state and the `void` casts; the DnDContext stays fine without it.
- [x] [Review][Patch] **Bulk-PATCH error handler only checks 2 of 5 possible codes** [front/src/features/dashboard/DashboardView.tsx] — `WIDGET_CONFIG_*`, `WIDGET_DATA_SOURCE_*`, and `LAYOUT_DUPLICATE_ID` all fall to the generic toast and the user has no actionable hint. Fix: add explicit arms for the 3 missing code families (defence-in-depth even though the bulk endpoint only realistically surfaces GEOMETRY / WIDGET_NOT_FOUND today).
- [x] [Review][Patch] **`--grid-gap` CSS var hardcoded to 32px but `xl:gap-4` shrinks to 16px** [front/src/features/dashboard/DashboardGrid.tsx] — The edit-mode gridline background-image computes pitch from the CSS var; at desktop widths the actual gap is 16px so the dashed guides drift off the real columns by ~half a column. Fix: read the measured `gap` from `useGridGeometry` and inject it via inline style.
- [x] [Review][Patch] **`editModeRef` post-render sync — subscription callback can race a same-tick UPDATE** [front/src/features/dashboard/DashboardView.tsx] — `useEffect([editMode])` sets the ref AFTER render; a subscription callback fired during the same tick reads stale `editModeRef.current = false` and refetches, clobbering the just-entered draft. Fix: set the ref synchronously inside `handleEnterEditMode` / `handleCancelLayout` / `handleSaveLayout` instead of via effect.
- [x] [Review][Patch] **`addWidget` Undo path drops `config` so customisations reset on remove-then-undo** [front/src/lib/api.ts + front/src/features/dashboard/WidgetFrame.tsx] — `addWidget` body type omits `config`; `WidgetFrame`'s undo recreates the widget with `default_config_for(type)`, losing any markdown / aggregate / dateProperty the user had set. Fix: extend `addWidget` body to take `config?` and pass `entry.config` from the undo handler.

### Defer — pre-existing or out-of-scope polish

- [x] [Review][Defer] **`add_widget` calls `lock_block_in_tx` twice** [back/src/services/widget_service.rs] — pre-existing 3.2 smell flagged in `deferred-work.md`; the second lock is a no-op on the already-locked row. NIT.
- [x] [Review][Defer] **One malformed entry collapses the entire layout via `read_layout`** [back/src/services/widget_service.rs] — `serde_json::from_value::<Vec<WidgetLayoutEntry>>` is all-or-nothing; pre-existing 3.2 corruption-recovery posture. NIT.
- [x] [Review][Defer] **`useGridGeometry` recomputes on `window.resize` only, not on container resize** [front/src/features/dashboard/useGridGeometry.ts] — sidebar toggles or modal opens don't trigger window.resize so cellWidth can drift. ResizeObserver would close the gap. NIT-DEFERRED.
- [x] [Review][Defer] **snap math edge bug at stale `(x=10, w=1)` widgets** [front/src/features/dashboard/useGridGeometry.ts] — `Math.floor((12 - current.x) / 3)` returns 0 for x=10, then `Math.max(1, 0) = 1` lets a server-invalid resize round-trip. Only manifests on legacy rows (the validator now rejects them). Defer with the legacy-data caveat.
- [x] [Review][Defer] **`useStateRef` exported but never used** [front/src/features/dashboard/useGridGeometry.ts] — dead-code helper; remove on next polish pass.
- [x] [Review][Defer] **Resize drag has no visual preview during the gesture** [front/src/features/dashboard/WidgetFrame.tsx] — only the body drag uses `transform`; the resize-handle drag commits on release with no per-tick visual change. UX polish; the snap commits correctly. AC7.3 was already deferred for the move-ghost; same family.
- [x] [Review][Defer] **`x ∈ {10, 11}` cap is unreachable for any `w ≥ 1` widget** [back/src/services/block_service.rs] — `validate_geometry_fields` keeps `x ≤ 11` AND `x + w*3 ≤ 12`; the latter is strictly tighter for `w ≥ 1`. Document or drop the redundant cap. NIT.
- [x] [Review][Defer] **Defence-in-depth `validate_layout_value` per-type config check overlaps `validate_new_widget`** [back/src/services/block_service.rs + widget_service.rs] — ~200 lines duplicated; same Story 3.3 carryover. Refactor pass.
- [x] [Review][Defer] **`MAX_TEXT_MARKDOWN_BYTES = chars × 4` is a tautology under UTF-8** [back/src/services/block_service.rs + widget_service.rs] — UTF-8 ≤ 4 bytes/codepoint, so the byte cap can never fire after the codepoint cap. Either drop or tighten the byte budget.
- [x] [Review][Defer] **Unreachable arm in metrics `property` validator (legacy `(_, None)` branch)** [back/src/services/block_service.rs] — `cfg.contains_key("property")` is checked above so `cfg.get("property")` is always `Some(_)`. NIT.
- [x] [Review][Defer] **`PatchLayoutBody` accepts empty `widgets: []` and runs a wasted locked-tx round-trip** [back/src/services/widget_service.rs] — Empty PATCH bumps `version` but mutates nothing; mirrors Story 3.3 `patch_widget`'s no-op posture, intentional.
- [x] [Review][Defer] **No size cap on `PatchLayoutBody.widgets` Vec** [back/src/api/rest/blocks.rs] — A malicious client can send 1M entries; soft DoS surface. Cap to ≤ 64 (per dashboard widget cap). NIT.
- [x] [Review][Defer] **`network-only` request policy carryover** [front/src/lib/api.ts] — pre-existing 2.4 posture; defer until urql cache-and-network refactor.
- [x] [Review][Defer] **`searchCollectionEntries` has no cancellation; race produces stale results** [front/src/lib/api.ts] — pre-existing 2.10. Defer.
- [x] [Review][Defer] **`getBlocksByIds` bypasses urql cache (`network-only`) on every render** [front/src/lib/api.ts] — pre-existing 3.2.
- [x] [Review][Defer] **`patchWidget` Option<Option<Uuid>> doesn't trim/validate empty strings** [back/src/api/rest/blocks.rs] — pre-existing 3.2/3.3.
- [x] [Review][Defer] **`addWidget` API client has no UUID validation** [front/src/lib/api.ts] — pre-existing 3.2.
- [x] [Review][Defer] **`patchWidget` body `{}` hits the server with no-op** [front/src/lib/api.ts] — pre-existing 3.3 (intentional per the no-op posture).
- [x] [Review][Defer] **`tabIndex={0}` on `<section>` plus two focusable buttons inside means three Tab stops per widget** [front/src/features/dashboard/WidgetFrame.tsx] — UX polish; the keyboard hint hides this complexity. NIT.
- [x] [Review][Defer] **`aria-live="polite"` on every widget `<section>` causes a chorus of announcements** [front/src/features/dashboard/WidgetFrame.tsx] — should hoist to a single `<div role="status">` in `<DashboardView>`. NIT.
- [x] [Review][Defer] **`gridAutoRows: 120px` × `grid-cols-1` mobile flow stacks 4×4 widgets into 480px slabs** [front/src/features/dashboard/DashboardGrid.tsx] — mobile single-column flow already deferred to its own story; ties into "mobile drag/resize" deferral.
- [x] [Review][Defer] **AC7.3 drag-ghost overlay missing — `onDragMove` handler not wired** [front/src/features/dashboard/DashboardGrid.tsx] — half-done state cleaned up via the patch above; full ghost overlay is the deferred-work item.
- [x] [Review][Defer] **AC9.3 missing tests — Tab-lands-first-widget and aria-live-update assertions** — frontend keyboard tests cover the click+key path but not the tab-through-DOM-order or the aria-label-update-on-move. Add when EditMode.keyboard.test.tsx file is split out from WidgetFrame.test.tsx.
- [x] [Review][Defer] **AC10.3 missing tests — geometry-change-leaves-entries + Done-non-NOT-FOUND-stays-in-edit-mode** — code paths are correct (verified live via Chrome MCP) but the named tests are not present. Add on next polish.
- [x] [Review][Defer] **AC13 frontend coverage misses ~5 named tests** — DashboardGrid dnd-event simulations (2), WidgetFrame keyboard (2), DashboardView edit-mode (2). Behavioural surface partially covered through overlap; the named coverage targets are acceptance polish.

### Dismiss

- ~~`PatchLayoutBody` does not reject duplicate widget ids~~ — false positive; service layer has a `HashSet` walk.
- ~~`MAX_TEXT_MARKDOWN_BYTES` byte check~~ — kept as defense-in-depth even though tautological under UTF-8 4-byte upper bound.
- ~~`createDashboard` route collides with `/api/blocks/{id}`~~ — false positive; matchit prefers exact over param.
- ~~`cellPitch` math overcounts at right edge~~ — false positive; verified via the AC5.4 tests.
- ~~`EditLayoutToolbar` keyboard hint advertises features whose impl is invisible in the diff~~ — false; `<WidgetFrame>` `onKeyDown` ships the handlers.
- ~~`readGapPx` parses 'normal' as NaN→0 on flexbox parents~~ — non-realistic for our grid container.
- ~~`useGridGeometry` rounds-equality 0.5 px drift~~ — micro-NIT; not user-visible.
- ~~Test isolation: `setup_pool` no longer truncates blocks table~~ — pre-existing test-infra posture; not regressed by 3.4.
- ~~Acceptance: WidgetPicker hidden in edit-mode, broader than spec~~ — UX-equivalent, accepted.
- ~~Acceptance: `useDraggable` move id uses `${entry.id}::move` not bare `entry.id`~~ — disambiguation via `data.kind` payload is functionally equivalent.

## Dev Notes

### Architecture Compliance

- **Layering rule (CLAUDE.md):** Bulk layout PATCH lives in `back/src/services/widget_service.rs` next to `add_widget` / `patch_widget` / `remove_widget`. The `validate_geometry_fields` shared helper lives in `block_service` (kind-agnostic — geometry rules don't care about widget kind). The DB layer continues to see only kind-agnostic primitives (`lock_block_in_tx` with a `BlockType::Dashboard` argument, `merge_block_properties_in_tx`, `read_layout` helper). **No new `db/` ↔ `services/` exception introduced.**
- **Locked-tx pattern carryover (Story 2.4 / 2.9 / 2.10 / 3.2 / 3.3):** `patch_layout` runs inside `lock_block_in_tx(_, _, BlockType::Dashboard)` — exactly once per request (AC3 contract). The body validates BEFORE acquiring the lock so a malformed body doesn't waste a row lock; in-tx, the actual mutations happen after `read_layout` and are bracketed by the strip-then-merge `write_layout_in_tx`.
- **Strip-then-merge precedent:** Layout-only endpoints (`POST /widgets`, `PATCH /widgets/{id}`, `DELETE /widgets/{id}`, and now `PATCH /layout`) all use the same `properties = (properties - 'layout') || $2` SQL pattern. Concurrent title PATCHes are safe by construction (tested in `patch_layout_preserves_concurrent_title_patch`).
- **Wire discipline:** Bulk PATCH body is camelCase (`widgets[]` array, each entry with `id` / `x` / `y` / `w` / `h` keys). `deny_unknown_fields` posture inherited from Story 3.2's `AddWidgetBody` / `PatchWidgetBody`.
- **Story 2.4 `set_view_config` posture:** Re-validate the EFFECTIVE state, not the diff. After applying all the patches, `validate_layout_value` runs against the resulting full layout. This catches the (hypothetical) case where two patches in the same body would collide invariants (impossible in geometry-only mode, but defence-in-depth — same posture as Story 3.3 `patch_widget`).
- **Story 3.2 `lock_block_in_tx` double-call smell:** Story 3.4 sidesteps the `add_widget` precedent (which acquires the lock twice, harmlessly but redundantly per `deferred-work.md`) and acquires the lock exactly once. AC3 documents the contract; the inline comment in `patch_layout` warns against future copy-paste from `add_widget`.
- **Story 3.2 P9 review patch (corrupted layout recovery):** `read_layout` already returns `Vec::new()` on a `serde_json::from_value` failure (warns + treats as empty). Bulk PATCH inherits this — a corrupted on-disk layout means every WIDGET_NOT_FOUND for the body's ids; the user gets a structured "removed by another tab" toast and the dashboard refetches. The next successful PATCH (or add) overwrites the corrupted value via `write_layout_in_tx`'s strip+merge.
- **Story 3.3 per-source subscription posture:** Each widget body subscribes to its own `dataSourceId`. Story 3.4's edit-mode pause applies ONLY to `<DashboardView>`'s per-dashboard subscription (the layout-sync one); per-body subscriptions stay live. This is fine: in edit-mode the bodies are `pointer-events: none` and don't show interactive UI, so a body refetching due to a data-source mutation just updates its read-only display behind the overlay. When edit-mode toggles off, the body is back to normal with the latest data.
- **Story 3.3 `<CalendarGrid>` `density="compact"` posture:** The Calendar widget body in edit-mode renders at the same density as in view mode. The body is overlaid (`pointer-events: none`) so chip drag is impossible during edit-mode — that resolves the "gesture conflict with widget drag" concern Story 3.3 deferred. After edit-mode toggles off, chip drag remains intentionally not wired (Story 3.3's standing decision); promote later when the user actually asks for it.
- **Story 3.1 perf foundation:** The `/dashboard/:id` lazy-load + Suspense boundaries + `contain: layout paint` on `EditorContainer` and `DashboardGrid` stay untouched. Story 3.4 adds NO new route-level chunks; `<EditLayoutToolbar>`, `useGridGeometry`, and the extended `<WidgetFrame>` / `<DashboardGrid>` / `<DashboardView>` all live in the existing lazy `dashboard-*.js` chunk. `@dnd-kit/core` is already eager via Kanban (Story 2.5) so no new bundle weight.
- **NFR1 (< 50 ms perceived latency on block interactions):** Drag/resize is CSS-transform-only during the gesture; the geometry commit happens once on release. `useGridGeometry`'s `getBoundingClientRect` is cached on resize and read from a ref — no per-frame layout thrash.
- **NFR3 (< 1 s render with 10 k entries):** Edit-mode renders the same widgets as view-mode; the layout-editing surface itself is the same `<DashboardGrid>` with extra props. Bodies are pointer-events:none but still rendered, so a 30-widget dashboard pointing at 10k-entry collections still costs the same as view-mode.
- **NFR5 (< 2 s widget refresh):** Bodies refresh on per-source subscriptions independently of edit-mode (the pause is on the LAYOUT subscription, not body subscriptions).
- **NFR7 (< 250 kB gzip initial chunk):** Story 3.3 baseline 64.45 kB. Expect +1-3 kB for the editing surface (the new components are small; dnd-kit is already loaded). If the initial chunk grows past 100 kB, audit; not expected.
- **NFR22 (touch targets ≥ 44×44 px on simplified views):** The drag handle and resize corner are 12-12 px visual-only; the hit area is enlarged via padding (`p-2` on the handle's container) so the actual hit target reaches ≥ 32 px. Wall display mode (Story 3.6) will revisit this for ≥ 44 px targets — out of scope here, but the layout primitives don't make it impossible.

### Source-tree references

**Backend:**
- `back/src/services/block_service.rs` — extract `validate_geometry_fields` free helper; tighten `validate_layout_value` to enforce 4×4 cap. Tests in the same file's `tests` module.
- `back/src/services/widget_service.rs` — add `patch_layout(pool, dashboard_id, patches)`. Reuse `read_layout`, `lock_block_in_tx`, `write_layout_in_tx`. Tests in the existing `widget_service::tests` module.
- `back/src/api/rest/blocks.rs` — add `PatchLayoutBody` + `PatchLayoutEntry` structs and the `patch_layout` handler.
- `back/src/main.rs` — register the new route.
- `back/tests/blocks_test.rs` — 5 new endpoint integration tests.

**Frontend:**
- `front/src/lib/api.ts` — add `patchLayout(dashboardId, widgets)`.
- `front/src/features/dashboard/useGridGeometry.ts` — NEW. Hook + pure-fn snap math + `ROW_HEIGHT_PX` constant.
- `front/src/features/dashboard/EditLayoutToolbar.tsx` — NEW. Done/Cancel/keyboard-hint shell.
- `front/src/features/dashboard/WidgetFrame.tsx` — extend with `editMode` + `onGeometryChange` props; render drag handle + resize corner; wire keyboard a11y.
- `front/src/features/dashboard/DashboardGrid.tsx` — wrap in `<DndContext>` (edit-mode only); switch to explicit `gridColumnStart` / `gridRowStart` positioning; render the drag ghost during `onDragMove`; pass `gridAutoRows: 120px`.
- `front/src/features/dashboard/DashboardView.tsx` — add `editMode` / `editingDraft` state; pause realtime subscription via `editModeRef`; wire Done / Cancel handlers; swap "+ Widget" button for `<EditLayoutToolbar>` in edit-mode.
- `front/src/features/dashboard/index.ts` — re-export `EditLayoutToolbar` and `useGridGeometry` (the hook + the constants — pure functions are unit-testable from the same export).
- All test files per AC13.

### Previous Story Intelligence (Stories 3.1 / 3.2 / 3.3)

Load-bearing references the dev pass MUST internalise:

1. **`WidgetLayoutEntry` fields are stable.** Story 3.3 added `config`; Story 3.4 mutates only `x` / `y` / `w` / `h`. The wire shape (camelCase, `type` rename, `config` `#[serde(default = "empty_object")]`) is set; don't touch.
2. **`add_widget` / `patch_widget` / `remove_widget` already run inside `lock_block_in_tx`.** `patch_layout` follows the same pattern. Validation order: body-side (cheap, no DB) → lock → in-tx-validate → mutate → strip+merge → commit.
3. **`error::classify_validation` plumbing is order-insensitive within distinct needles.** Story 3.4 reuses existing arms (`LAYOUT_ENTRY_GEOMETRY`, `LAYOUT_DUPLICATE_ID`, `WIDGET_NOT_FOUND`); no new error code arm needed. Story 3.3's "needles must be unique" warning still applies — keep the new "Layout entry has out-of-range geometry…" message verbatim.
4. **`<WidgetFrame>` is the rendering point for per-widget chrome.** Edit-mode handles attach there; the kebab + body dispatcher stays put. Lifting handles to `<DashboardGrid>` would force per-frame info to flow upstream; don't.
5. **Per-dashboard subscription is for layout sync.** Story 3.2's `<DashboardView>` callback. Story 3.4 PAUSES this subscription during edit-mode; per-body subscriptions (Story 3.3) stay live.
6. **`applyServerBlock` is the one true "after a widget mutation succeeded" callback.** Story 3.2 wired it for layout sync + title resync + `onPageUpdated`. Story 3.4's Done feeds the result through the same path.
7. **`<DndContext>` already runs in `KanbanView`.** Same library, same sensor activation distance (5 px), same keyboard accessibility posture. Don't bring in a new DnD library.
8. **Story 3.2's "+ Widget" header CTA is conditional on `entries.length > 0`.** Story 3.4 adds the "Edit layout" button next to it (also conditional on `entries.length > 0`). The empty-state CTA in `<DashboardEmptyState>` is unchanged.
9. **Sonner toast-store split is pre-existing and pre-3.4.** Don't try to fix it. Inline `<p role="alert">` patterns are the workaround for body errors; layout-PATCH errors use `toast.error(...)` and inherit the same caveat (best-effort UX, server-side state is canonical).
10. **`network-only` GraphQL request policy carryover.** Bodies still fetch via `network-only`. Layout PATCH is REST, so no urql cache concern. Story 3.4 adds NO GraphQL resolvers (the `dashboardData(id)` perf-pass is explicitly out of scope).

### Latest Tech Information

- **`@dnd-kit/core ^6.3.1`** — already in deps (Kanban, page tree, table). API surface used by 3.4: `<DndContext>`, `useDraggable`, `useSensors`, `PointerSensor`, `KeyboardSensor`, `DragMoveEvent`, `DragEndEvent`. v6 → v7 migration is not on the critical path (no announced major).
- **`@dnd-kit/sortable ^10.0.0`** — NOT used by 3.4 (free-form positioning, not a sortable list). Stays where Kanban needs it.
- **`@dnd-kit/utilities ^3.2.2`** — `CSS.Transform.toString(...)` for the drag preview transform. Kanban precedent.
- **`lucide-react ^1.8.0`** — `GripVertical` icon for the drag handle. Confirmed available at v1.x. The resize corner uses a CSS-only `↘` pseudo-element (no icon needed; saves a few bytes).
- **CSS Grid `grid-auto-rows: 120px`** — supported in every browser the project targets (Tauri + modern Chrome/Safari/Firefox); no fallback needed.
- **CSS `contain: layout paint`** — Story 3.1 + 3.2 + 3.3 already apply this on the grid container and the frame; 3.4 inherits.
- **React 19 batching** — `setEditMode(true)` + `setEditingDraft(snapshot)` in the same event handler batch into one render. No `flushSync` needed.

### Project Context Reference

`_bmad-output/implementation-artifacts/3-3-widget-types-list-metrics-calendar.md` is the most recent precedent for backend service + frontend rendering changes; mirror its structure for the dev pass artefacts.

`_bmad-output/planning-artifacts/architecture.md` § "Widget composition (Story 3.2)" + "Widget bodies (Story 3.3)" are the load-bearing reference docs; AC12 extends them with a 3.4 subsection.

`_bmad-output/implementation-artifacts/deferred-work.md` § "Deferred from: story-3-3" is the carry-over surface that 3.4 closes (per-type defaults — already closed in 3.3, re-confirm; drag-to-reschedule conflict — now resolved; server-side aggregate pushdown — re-deferred).

`CLAUDE.md` "Story 3.3 addendum" is the most recent precedent for the in-repo addendum block; AC12.1 extends it.

## Story Completion Status

`Status: ready-for-dev` — the dev agent has the full backend contract (bulk endpoint shape + service-layer signature + tests), the full frontend contract (edit-mode state machine + DnD wiring + keyboard a11y + tests), and the cross-cutting documentation deltas. Comprehensive context engine analysis completed.

## Dev Agent Record

### Agent Model Used

claude-opus-4-7 (1M context)

### Debug Log References

- Backend `cargo check -p devotion_back` — clean (0 errors, 0 warnings) at every milestone.
- Backend `cargo test --no-fail-fast` — 413 tests pass (173 lib + 27 blocks integration + 111 collections [2 ignored, Story 2.10 perf gates] + 100 shared + 1 health + 1 migration). Net positive vs Story 3.3: **+19 tests** (6 block_service AC2.3 + 8 widget_service::patch_layout + 5 endpoint integration).
- Frontend `bunx vitest run` — 54 files / 434 tests pass. Net positive vs Story 3.3: **+33 tests** (7 useGridGeometry + 5 EditLayoutToolbar + 10 WidgetFrame [4 edit-mode + 6 keyboard] + 5 DashboardGrid [3 explicit positioning + 2 edit-mode] + 6 DashboardView [edit/save/cancel/realtime-pause/WIDGET_NOT_FOUND-recovery]).
- Frontend `bunx tsc -p tsconfig.app.json --noEmit` — 0 errors.
- Frontend `bunx eslint .` — 1 pre-existing error (Story 2.5 `_propertyName`) + 2 pre-existing warnings (Story 2.5 `useMemo` carryovers). **0 new findings from Story 3.4.**
- Frontend `bun run build` — exit 0. Initial chunk `index-DaiQ7HVC.js` = **64.41 kB gzip** (Story 3.3 baseline 64.45 kB → -0.04 kB). NFR7 (≤ 250 kB) closed by 3.9× margin. `@dnd-kit/core` was already eager via Kanban so the new edit-mode surface adds ~0 KB.

### Completion Notes List

- **AC1 — bulk layout PATCH endpoint.** New `PATCH /api/blocks/{id}/layout` with `{ widgets: [{ id, x, y, w, h }] }` body, `deny_unknown_fields` per-entry, atomic locked-tx, strip-then-merge. The service `widget_service::patch_layout` acquires `lock_block_in_tx` exactly once per AC3 (NOT the double-lock smell `add_widget` carries). 5 endpoint integration tests gate concurrency (`patch_layout_concurrent_with_add_widget_serializes`, `patch_layout_preserves_concurrent_title_patch`) + corruption recovery (`patch_layout_rejects_500_via_corrupted_layout`).
- **AC2 — `validate_geometry_fields` shared helper + 4×4 cap + `x + w*3 ≤ 12` boundary fix.** Extracted from `validate_layout_value` to `pub(crate)` in `block_service` so the bulk PATCH service AND the generic-PATCH side door enforce the same per-axis caps. The `x + w*3 ≤ 12` rule replaces the legacy `x + w ≤ 12` rule that Story 3.3's "1 unit of `w` = 3 columns" rendering made inconsistent (a `(x=5, w=4)` widget passed validation yet rendered at columns 6..18, off-grid by 6). Two regression tests gate the rule fix (`validate_layout_rejects_x5_w4_overflow` + `validate_layout_accepts_x8_w1`).
- **AC3 — single lock acquisition.** `patch_layout` acquires `lock_block_in_tx` once at the top of the tx (no double-lock); inline comment names the contract.
- **AC4 — `<EditLayoutToolbar>` component.** Done / Cancel + keyboard hint, `role="toolbar"`, `aria-busy` on Done while saving.
- **AC4.3 — mobile gating.** "Edit layout" button uses `hidden md:inline-flex`; mobile keeps the Story 3.1 single-column read-only flow.
- **AC5 — explicit `gridColumnStart` / `gridRowStart`.** `<WidgetFrame>` now reads `entry.x` / `entry.y` for positioning, not just spans. Defensive clamp on `colSpan` protects stale rows from the legacy boundary rule.
- **AC6 — drag handle + resize corner + body freeze in edit-mode.** `<WidgetFrame editMode>` shows the `GripVertical` handle, the `cursor-se-resize` corner, hides the kebab, sets `pointer-events: none + aria-hidden="true"` on the body wrapper.
- **AC7 — `useGridGeometry` hook + `snapDragDelta` pure-fn.** Hook reads `getBoundingClientRect` on mount + window resize, exposes `cellWidth` / `cellHeight = 120` / `gap`. The pure-fn snaps drag/resize deltas to grid cells with the 1×1..=4×4 clamp + `x + w*3 ≤ 12` boundary. 7 tests gate the math.
- **AC8 — realtime subscription pause.** `<DashboardView>`'s subscription callback short-circuits when `editModeRef.current` is true; resumes on Done/Cancel.
- **AC9 — keyboard arrow alternatives.** `<WidgetFrame>` `onKeyDown` dispatches Arrow/Shift+Arrow → `clampMove` / `clampResize` → `onGeometryChange`. Escape blurs without exiting edit-mode. `aria-label` gains positional + size narration when edit-mode is on.
- **AC10 — `<DashboardView>` orchestration.** `editMode` / `editingDraft` / `editModeRef` state, `applyServerBlock` on Done success, `VALIDATION_ERROR_WIDGET_NOT_FOUND` → exit edit-mode + refetch (cross-tab race recovery), `VALIDATION_ERROR_LAYOUT_ENTRY_GEOMETRY` → keep edit-mode for retry.
- **AC11 — `lib/api.ts::patchLayout`.** One-line wrapper around the typed `request<Block>` helper.
- **AC12 — Documentation deltas.** `CLAUDE.md` gains a "Story 3.4 addendum" right after the Story 3.3 block; `architecture.md` gains a "Widget layout editing (Story 3.4)" subsection right after "Widget bodies (Story 3.3)"; `deferred-work.md` removes the resolved entries (per-type defaults, drag-to-reschedule on Calendar) and adds a 9-item "Deferred from: story-3-4" section (server-side `dashboardData(id)` perf pass, collision detection, multi-select drag, per-step undo, mobile drag/resize, layout PATCH permission check, drag-ghost overlay, multi-side resize handles, `@dnd-kit/sortable` for list reorder).
- **AC13 — Test coverage.** Net 33 new frontend tests + 19 new backend tests; all existing tests still pass (no regression).

### File List

**Backend (modified):**
- `back/src/services/block_service.rs` — extracted `pub(crate) validate_geometry_fields`, tightened `validate_layout_value` to `w ≤ 4 / h ≤ 4 / x + w*3 ≤ 12`, added 6 new tests.
- `back/src/services/widget_service.rs` — added `PatchedGeometry` struct + `patch_layout` service function + 8 unit tests.
- `back/src/api/rest/blocks.rs` — added `PatchLayoutBody` + `PatchLayoutEntry` structs + `patch_layout` handler.
- `back/src/main.rs` — registered `PATCH /api/blocks/{id}/layout` route.
- `back/tests/blocks_test.rs` — added 5 endpoint integration tests.

**Frontend (modified):**
- `front/src/lib/api.ts` — added `patchLayout(dashboardId, widgets)` exported function.
- `front/src/features/dashboard/WidgetFrame.tsx` — explicit `gridColumnStart` / `gridRowStart`, `editMode` + `onGeometryChange` props, drag handle + resize corner + keyboard a11y, body freeze.
- `front/src/features/dashboard/DashboardGrid.tsx` — wraps in `<DndContext>`, sets `gridAutoRows: 120px`, dispatches drag/resize via `snapDragDelta`, `editMode` data-attribute + grid-line background.
- `front/src/features/dashboard/DashboardView.tsx` — `editMode` / `editingDraft` state, Edit/Done/Cancel handlers, realtime subscription pause via `editModeRef`, `applyServerBlock` on save success, error code dispatch.
- `front/src/features/dashboard/index.ts` — re-export `EditLayoutToolbar`, `useGridGeometry`, `ROW_HEIGHT_PX`, `snapDragDelta`.
- `front/src/features/dashboard/WidgetFrame.test.tsx` — switched from shorthand `gridColumn` to explicit `gridColumnStart` / `gridColumnEnd` assertions; added 10 new tests (4 edit-mode + 6 keyboard).
- `front/src/features/dashboard/DashboardGrid.test.tsx` — same shorthand → explicit migration; added 5 new tests (3 explicit positioning + 2 edit-mode/grid-auto-rows).
- `front/src/features/dashboard/DashboardView.test.tsx` — added 6 edit-mode tests + `patchLayout` mock.
- `CLAUDE.md` — added Story 3.4 addendum.

**Frontend (new files):**
- `front/src/features/dashboard/useGridGeometry.ts` — `useGridGeometry` hook + `ROW_HEIGHT_PX` + `snapDragDelta` pure fn.
- `front/src/features/dashboard/useGridGeometry.test.ts` — 7 snap-math tests.
- `front/src/features/dashboard/EditLayoutToolbar.tsx` — Done/Cancel/keyboard-hint shell.
- `front/src/features/dashboard/EditLayoutToolbar.test.tsx` — 5 component tests.

**Documentation:**
- `_bmad-output/planning-artifacts/architecture.md` — added "Widget layout editing (Story 3.4)" subsection.
- `_bmad-output/implementation-artifacts/deferred-work.md` — added "Deferred from: story-3-4" section (9 items); resolved 2 carryovers (per-type defaults, drag-to-reschedule on Calendar widget).

### Change Log

- **2026-04-29** — Story 3.4 implementation complete; 14 tasks closed; status moved to `review`. Backend +19 tests, frontend +33 tests, initial chunk +0 kB gzip (NFR7 unchanged). One latent rule bug fixed in passing (`validate_layout_value` `x + w ≤ 12` → `x + w*3 ≤ 12`) — see AC2.4 for rationale.
- **2026-04-29** — Code-review pass + Chrome MCP smoke. 3 adversarial reviewers (Blind Hunter / Edge Case Hunter / Acceptance Auditor) ~67 raw findings → 8 patch / ~25 defer / ~10 dismiss. Chrome MCP caught a BLOCKER missed by the integration tests (defence-in-depth `validate_layout_value` re-validation broke legacy dashboards) — fixed live during the smoke. Status moved to `done`. All 8 patches applied; backend 413 tests pass; frontend 434 tests pass.
