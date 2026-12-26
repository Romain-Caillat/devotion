import { useCallback, useRef } from 'react'
import {
  DndContext,
  KeyboardSensor,
  PointerSensor,
  useSensor,
  useSensors,
  type DragEndEvent,
} from '@dnd-kit/core'
import { type Block, type WidgetLayoutEntry } from '@/lib/types'
import { DashboardEmptyState } from './DashboardEmptyState'
import { ROW_HEIGHT_PX, snapDragDelta, useGridGeometry } from './useGridGeometry'
import { WidgetFrame } from './WidgetFrame'

interface DashboardGridProps {
  entries: WidgetLayoutEntry[]
  /** Maps a widget's `dataSourceId` to the resolved Block (or `null`
   * when the target is missing/soft-deleted). `DashboardView` populates
   * this via the batched `blocksByIds` resolver (Story 2.10 carryover).
   * Only the data sources that the visible widget set actually points
   * at need to land here; missing ids fall back to "Unknown source"
   * inside `<WidgetFrame>`.
   */
  dataSources?: Map<string, Block | null>
  /** Identifier of the parent dashboard — passed through to each
   * `<WidgetFrame>` so the frame's mutations can target the right
   * resource. */
  dashboardId: string
  /** Called after `removeWidget` settles — the parent (`DashboardView`)
   * uses it to refetch and re-render the canonical layout (per
   * AC10.3 — never optimistic-only on remove). */
  onWidgetRemoved?: () => void
  /** Called after `patchWidget` settles with the updated dashboard
   * `Block`; the parent applies it to its in-memory state via
   * `applyServerBlock`. */
  onWidgetPatched?: (updated: Block) => void
  /** Story 3.4 — when true, the grid shows dashed grid lines, mounts
   * a `<DndContext>` with active sensors, and forwards geometry
   * commits via `onGeometryChange`. Default `false`. */
  editMode?: boolean
  /** Story 3.4 — called once per widget gesture commit (drag-end,
   * resize-end, or arrow keypress). The parent (`<DashboardView>`)
   * updates its `editingDraft` state. */
  onGeometryChange?: (
    widgetId: string,
    geom: { x: number; y: number; w: number; h: number },
  ) => void
  /** Story 3.6 — when true, forwarded to every `<WidgetFrame>` (header menu
   * suppressed) and to `<DashboardEmptyState>` (read-only message).
   * Mutually exclusive with `editMode` in practice (wall mode hides
   * the entry point). Default `false`. */
  wallMode?: boolean
  /** access/register-devices — forwarded to every `<WidgetFrame>`.
   *  Default `false`. */
  readOnly?: boolean
}

/**
 * Story 3.1 — 12-column responsive CSS Grid container for dashboard
 * widgets. Story 3.4 layers an edit-mode `<DndContext>` on top:
 * `<WidgetFrame>` widgets register `useDraggable` hooks for body drag
 * AND resize-corner drag; the grid's `onDragEnd` reads pointer deltas
 * from the dnd-kit event and calls `snapDragDelta` (pure fn) to
 * produce snapped geometry. The geometry commit goes through
 * `onGeometryChange` to the parent.
 *
 * Mobile (`< 768px`) inherits Story 3.1's single-column flow; mobile
 * gating of edit-mode happens at `<DashboardView>` (the "Edit layout"
 * trigger is hidden via `hidden md:inline-flex`).
 *
 * `contain: layout paint` and `gridAutoRows: ROW_HEIGHT_PX` are inline
 * (Tailwind v4 ships neither utility yet); the values are intentional.
 */
export function DashboardGrid({
  entries,
  dataSources,
  dashboardId,
  onWidgetRemoved,
  onWidgetPatched,
  editMode = false,
  onGeometryChange,
  wallMode = false,
  readOnly = false,
}: DashboardGridProps) {
  const gridRef = useRef<HTMLDivElement | null>(null)
  const geometry = useGridGeometry(gridRef)

  // Sensors mirror Kanban's posture (5 px activation distance, keyboard
  // sensor for accessibility — though our keyboard a11y is implemented
  // at `<WidgetFrame>` via `onKeyDown`, the dnd-kit KeyboardSensor is
  // included so dnd-kit doesn't warn about a11y-incomplete contexts).
  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 5 } }),
    useSensor(KeyboardSensor),
  )

  const handleDragEnd = useCallback(
    (event: DragEndEvent) => {
      // **Review patch P4** — `activeDragId` state was lifted in a
      // first draft to feed AC7.3's drag-ghost overlay; the overlay
      // itself is deferred to `deferred-work.md`. Dropped the orphan
      // state to avoid drift.
      const data = event.active.data.current as
        | { kind: 'move' | 'resize'; widgetId: string }
        | undefined
      if (!data) return
      const entry = entries.find((e) => e.id === data.widgetId)
      if (!entry) return
      const next = snapDragDelta(
        { x: event.delta.x, y: event.delta.y },
        geometry,
        { x: entry.x, y: entry.y, w: entry.w, h: entry.h },
        data.kind,
      )
      if (
        next.x === entry.x &&
        next.y === entry.y &&
        next.w === entry.w &&
        next.h === entry.h
      ) {
        // No-op gesture (the user dropped within the snap threshold of
        // the original cell). Don't push a redundant update through.
        return
      }
      onGeometryChange?.(data.widgetId, next)
    },
    [entries, geometry, onGeometryChange],
  )

  // Edit-mode visual: dashed column / row guides via a repeating
  // linear-gradient background. Cheap (no per-cell DOM) and only paints
  // when edit-mode is on. **Review patch P6** — `--grid-gap` is fed
  // from the geometry hook's measured gap (16 px desktop / 32 px wall)
  // so the guides track the actual `column-gap` rather than a
  // hardcoded 32 px.
  const editModeStyle: React.CSSProperties = editMode
    ? {
        backgroundImage:
          'repeating-linear-gradient(to right, transparent, transparent calc((100% - 11 * var(--grid-gap)) / 12), color-mix(in srgb, currentColor 8%, transparent) calc((100% - 11 * var(--grid-gap)) / 12 + 1px), transparent calc((100% - 11 * var(--grid-gap)) / 12 + var(--grid-gap)))',
      }
    : {}
  const measuredGapPx = geometry.gap > 0 ? geometry.gap : 32

  // access/hide-inaccessible-objects — a widget whose source resolved to
  // nothing (a database the viewer cannot read, or a deleted one: the
  // server answers both the same way) is absent, not greyed out. Edit
  // mode still shows it so an editor can remove or re-target it.
  const shownEntries = editMode
    ? entries
    : entries.filter(
        (e) =>
          !e.dataSourceId ||
          !dataSources?.has(e.dataSourceId) ||
          dataSources.get(e.dataSourceId) !== null,
      )

  const gridContent = (
    <div
      ref={gridRef}
      data-testid="dashboard-grid"
      data-edit-mode={editMode || undefined}
      className="grid grid-flow-row-dense grid-cols-2 gap-4 md:grid-cols-12 md:gap-8 xl:gap-4"
      style={{
        contain: 'layout paint',
        gridAutoRows: `${ROW_HEIGHT_PX}px`,
        ['--grid-gap' as unknown as string]: `${measuredGapPx}px`,
        ...editModeStyle,
      }}
    >
      {shownEntries.map((entry) => (
        <WidgetFrame
          key={entry.id}
          entry={entry}
          dataSource={
            entry.dataSourceId ? dataSources?.get(entry.dataSourceId) ?? null : null
          }
          dashboardId={dashboardId}
          onRemoved={onWidgetRemoved}
          onPatched={onWidgetPatched}
          editMode={editMode}
          onGeometryChange={onGeometryChange}
          wallMode={wallMode}
          readOnly={readOnly}
        />
      ))}
    </div>
  )

  return (
    <DndContext sensors={sensors} onDragEnd={handleDragEnd}>
      {gridContent}
      {/* The empty state sits outside the grid: `gridAutoRows` makes
       *  the grid one 120 px row tall when empty, and `contain: paint`
       *  would clip the centred CTA out of view. */}
      {shownEntries.length === 0 && (
        <DashboardEmptyState
          dashboardId={dashboardId}
          onWidgetAdded={onWidgetPatched}
          wallMode={wallMode || readOnly}
        />
      )}
    </DndContext>
  )
}
