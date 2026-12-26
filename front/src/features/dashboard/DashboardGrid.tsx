import { useCallback, useLayoutEffect, useMemo, useRef, useState, type RefObject } from 'react'
import {
  DndContext,
  MouseSensor,
  TouchSensor,
  useSensor,
  useSensors,
  type DragEndEvent,
  type DragMoveEvent,
} from '@dnd-kit/core'
import { type Block, type WidgetLayoutEntry } from '@/lib/types'
import { DashboardEmptyState } from './DashboardEmptyState'
import { placeWidget, ROW_HEIGHT_PX, snapDragDelta, useGridGeometry } from './useGridGeometry'
import { WidgetFrame } from './WidgetFrame'

interface DashboardGridProps {
  entries: WidgetLayoutEntry[]
  /** Maps a widget's `dataSourceId` to the resolved Block (or `null`
   * when the target is missing/soft-deleted). `DashboardView` populates
   * this via the batched `blocksByIds` resolver (Story 2.10 carryover).
   * Only the data sources that the visible widget set actually points
   * at need to land here; an id that is not in the map yet shows as
   * loading.
   */
  dataSources?: Map<string, Block | null>
  /** Set when `dataSources` could not be read: asks again. */
  onRetrySources?: () => void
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
  /** When true, widgets can be dragged and resized; each commit goes
   * through `onGeometryChange`. Default `false`. */
  editMode?: boolean
  /** Called when a gesture ends (drag, resize or arrow key), once per
   * widget it moved: the others step aside. The parent (`<DashboardView>`)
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

interface Geometry {
  x: number
  y: number
  w: number
  h: number
}

interface Gesture {
  id: string
  kind: 'move' | 'resize'
  geom: Geometry
}

function sameGeometry(a: Geometry, b: Geometry): boolean {
  return a.x === b.x && a.y === b.y && a.w === b.w && a.h === b.h
}

const GLIDE: KeyframeAnimationOptions = {
  duration: 280,
  easing: 'cubic-bezier(0.2, 0.8, 0.2, 1)',
}

/**
 * Widgets glide to their new cells instead of jumping. It animates
 * `translate`, which leaves `transform` to the drag and `rotate` to the
 * jiggle. The carried widget is skipped until its release, when it glides
 * from under the pointer (`releasedRef`) into its place.
 */
function useGlide(
  gridRef: RefObject<HTMLDivElement | null>,
  enabled: boolean,
  carriedId: string | null,
  releasedRef: RefObject<{ id: string; x: number; y: number } | null>,
) {
  const boxes = useRef(new Map<string, { x: number; y: number; w: number; h: number }>())
  const running = useRef(new Map<string, Animation>())

  useLayoutEffect(() => {
    if (!enabled) {
      boxes.current.clear()
      return
    }
    const still = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches
    const drop = releasedRef.current
    releasedRef.current = null
    gridRef.current?.querySelectorAll<HTMLElement>('[data-widget-id]').forEach((el) => {
      const id = el.dataset.widgetId!
      const to = { x: el.offsetLeft, y: el.offsetTop, w: el.offsetWidth, h: el.offsetHeight }
      const glide = running.current.get(id)
      const from = boxes.current.get(id)
      const dropped = drop?.id === id ? drop : null
      // `offsetWidth` follows a size animation in progress: compare with
      // the settled size.
      if (glide?.playState === 'running') {
        const [x = 0, y = 0] = getComputedStyle(el).translate.split(' ').map((v) => parseFloat(v) || 0)
        const shown = { w: to.w, h: to.h }
        glide.cancel()
        const settled = { x: el.offsetLeft, y: el.offsetTop, w: el.offsetWidth, h: el.offsetHeight }
        boxes.current.set(id, settled)
        if (from) start(el, id, { x: from.x + x, y: from.y + y, ...shown }, settled)
        return
      }
      boxes.current.set(id, to)
      if (from && id !== carriedId) {
        start(el, id, { ...from, x: from.x + (dropped?.x ?? 0), y: from.y + (dropped?.y ?? 0) }, to)
      }
    })

    function start(el: HTMLElement, id: string, from: Geometry, to: Geometry) {
      if (still || !el.animate) return
      const resized = from.w !== to.w || from.h !== to.h
      if (!resized && from.x === to.x && from.y === to.y) return
      const size = (g: Geometry) => (resized ? { width: `${g.w}px`, height: `${g.h}px` } : {})
      running.current.set(
        id,
        el.animate(
          [
            { translate: `${from.x - to.x}px ${from.y - to.y}px`, ...size(from) },
            { translate: '0px 0px', ...size(to) },
          ],
          GLIDE,
        ),
      )
    }
  })
}

/**
 * Story 3.1 — 12-column responsive CSS Grid container for dashboard
 * widgets. Story 3.4 layers an edit-mode `<DndContext>` on top:
 * `<WidgetFrame>` widgets register `useDraggable` hooks for body drag
 * AND resize-corner drag. While the pointer moves, `snapDragDelta` gives
 * the target cells and `placeWidget` moves the other widgets out of the
 * way; the release commits what is on screen via `onGeometryChange`.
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
  onRetrySources,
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

  // A finger scrolls the page unless it rests on the widget first, as on
  // a phone's home screen. Keyboard moves live in `<WidgetFrame>`.
  const sensors = useSensors(
    useSensor(MouseSensor, { activationConstraint: { distance: 5 } }),
    useSensor(TouchSensor, { activationConstraint: { delay: 180, tolerance: 8 } }),
  )

  // The gesture in progress and where its widget would land.
  const [gesture, setGesture] = useState<Gesture | null>(null)
  const layout = useMemo(
    () => (gesture && placeWidget(entries, gesture.id, gesture.geom)) || entries,
    [entries, gesture],
  )
  const releasedRef = useRef<{ id: string; x: number; y: number } | null>(null)
  useGlide(gridRef, editMode, gesture?.kind === 'move' ? gesture.id : null, releasedRef)

  const commit = useCallback(
    (id: string, geom: Geometry) => {
      placeWidget(entries, id, geom)?.forEach((e, i) => {
        if (e !== entries[i]) onGeometryChange?.(e.id, { x: e.x, y: e.y, w: e.w, h: e.h })
      })
    },
    [entries, onGeometryChange],
  )

  const handleDragMove = useCallback(
    (event: DragMoveEvent) => {
      const data = event.active.data.current as
        | { kind: 'move' | 'resize'; widgetId: string }
        | undefined
      const entry = entries.find((e) => e.id === data?.widgetId)
      if (!data || !entry) return
      const geom = snapDragDelta(
        event.delta,
        geometry,
        { x: entry.x, y: entry.y, w: entry.w, h: entry.h },
        data.kind,
      )
      setGesture((prev) => {
        if (prev && sameGeometry(prev.geom, geom)) return prev
        // No room for the others there: stay on the last place that worked.
        if (!placeWidget(entries, entry.id, geom)) return prev
        return { id: entry.id, kind: data.kind, geom }
      })
    },
    [entries, geometry],
  )

  const handleDragEnd = useCallback(
    (event: DragEndEvent) => {
      setGesture(null)
      if (!gesture) return
      if (gesture.kind === 'move') releasedRef.current = { id: gesture.id, ...event.delta }
      const entry = entries.find((e) => e.id === gesture.id)
      if (entry && !sameGeometry(entry, gesture.geom)) commit(gesture.id, gesture.geom)
    },
    [commit, entries, gesture],
  )

  // access/hide-inaccessible-objects — a widget whose source resolved to
  // nothing (a database the viewer cannot read, or a deleted one: the
  // server answers both the same way) is absent, not greyed out. Edit
  // mode still shows it so an editor can remove or re-target it.
  const shownEntries = editMode
    ? layout.map((e, i) =>
        // The carried widget follows the pointer from where it started.
        gesture?.kind === 'move' && e.id === gesture.id ? entries[i] : e,
      )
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
        // The first widgets' lifted edges and resize arcs reach past the grid.
        contain: editMode ? 'layout' : 'layout paint',
        // The wall's root text is half as big again (`html.wall`): rows
        // follow it, or they would cut what they hold.
        gridAutoRows: wallMode ? `${ROW_HEIGHT_PX / 16}rem` : `${ROW_HEIGHT_PX}px`,
      }}
    >
      {gesture?.kind === 'move' && (
        <div
          aria-hidden
          data-testid="drop-target"
          className="rounded-2xl bg-muted"
          style={{
            gridColumn: `${gesture.geom.x + 1} / span ${gesture.geom.w * 3}`,
            gridRow: `${gesture.geom.y + 1} / span ${gesture.geom.h}`,
          }}
        />
      )}
      {shownEntries.map((entry) => (
        <WidgetFrame
          key={entry.id}
          entry={entry}
          dataSource={entry.dataSourceId ? dataSources?.get(entry.dataSourceId) : null}
          onRetrySource={onRetrySources}
          dashboardId={dashboardId}
          onRemoved={onWidgetRemoved}
          onPatched={onWidgetPatched}
          editMode={editMode}
          onGeometryChange={commit}
          wallMode={wallMode}
          readOnly={readOnly}
        />
      ))}
    </div>
  )

  return (
    <DndContext
      sensors={sensors}
      onDragMove={handleDragMove}
      onDragEnd={handleDragEnd}
      onDragCancel={() => setGesture(null)}
    >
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
