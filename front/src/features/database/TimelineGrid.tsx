import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type MouseEvent,
} from 'react'
import { isValid, parseISO } from 'date-fns'
import { useTranslation } from 'react-i18next'
import { i18n } from '@/i18n'
import { blockTitle } from '@/lib/utils'
import type { Block, Property } from '@/lib/types'
import {
  formatUtcDate,
  formatUtcDayKey,
  utcAddDays,
  utcAddMonths,
  utcAddQuarters,
  utcStartOfMonth,
  utcStartOfQuarter,
  utcStartOfWeekMonday,
} from './calendarDate'
import { TimelineBar } from './TimelineBar'
import type { EntryActions } from './useEntryActions'
import { cellClearValue } from '@/lib/crypto/protect'

/**
 * Story 2.8 — Pure presentational + interactive grid for the
 * Timeline view. Renders a header tick row + an entries lane with
 * absolutely-positioned bars (one per entry, packed greedily into
 * non-overlapping rows).
 *
 * Geometry is parameterized by zoom level: each zoom has a tick-width
 * constant (`LANE_WIDTH_PX`); a bar's `left` derives from
 * `tickIndex(entryDate) * LANE_WIDTH_PX[zoom]`.
 *
 * Interaction:
 *   - bar click → `onBarClick(entryId)` (navigate to entry)
 *   - bar drag → `onBarDrag(entryId, newIso)` after snap-to-tick
 *   - empty lane click → `onLaneClick(snappedIso)` (create at tick)
 *   - keyboard roving focus on the lane: ArrowLeft/Right step ticks,
 *     Home/End jump to viewport bounds, PageUp/PageDown shift viewport
 *     by one zoom-unit, Enter at an empty tick fires `onLaneClick`.
 */

export type TimelineZoom = 'day' | 'week' | 'month' | 'quarter'

export const LANE_WIDTH_PX: Record<TimelineZoom, number> = {
  day: 48,
  week: 96,
  month: 160,
  quarter: 240,
}

const BAR_HEIGHT_PX = 28
const ROW_GAP_PX = 4
const HEADER_HEIGHT_PX = 28
const MAX_VISIBLE_ROWS = 8
const BAR_GUTTER_PX = 4

interface TimelineGridProps {
  entries: Block[]
  dateAxisProperty: Property
  zoom: TimelineZoom
  /** First tick of the visible viewport (inclusive). */
  viewportStart: Date
  /** Last tick of the visible viewport (inclusive). */
  viewportEnd: Date
  /** Override "today" — used by tests with `vi.setSystemTime`. */
  today?: Date
  /** Map of entryId → temp visual-busy state during PATCH. */
  optimisticEntryIds?: ReadonlySet<string>
  onBarClick: (entryId: string) => void
  /**
   * Drag committed. The grid passes `deltaTicks` (signed integer, the
   * number of zoom-units the bar travelled); the parent re-reads the
   * entry's *current* date from its own state before computing the
   * new ISO — so a subscription event that updated the entry mid-drag
   * isn't clobbered by a stale closure (E3 fix).
   */
  onBarDrag: (entryId: string, deltaTicks: number) => void
  /** Pre-drag signal: parent should capture rollback snapshot, set
   *  `localDirty.current = true`, and mark the entry optimistic. */
  onBarDragStart?: (entryId: string) => void
  /** Drag aborted (Escape / pointer-cancel): parent should restore
   *  the snapshot and clear localDirty. */
  onBarDragCancel?: (entryId: string) => void
  onLaneClick: (snappedIso: string) => void
  /**
   * Called when ArrowKey navigation runs off the visible viewport
   * edge — parent shifts viewport by one zoom-unit.
   */
  onViewportShift?: (direction: -1 | 1) => void
  /** Entry menu on each bar; none when omitted. */
  entryActions?: EntryActions
}

// ---------------------------------------------------------------------
// Zoom-aware date primitives. All UTC.
// ---------------------------------------------------------------------

export function snapToZoom(d: Date, zoom: TimelineZoom): Date {
  switch (zoom) {
    case 'day':
      return new Date(
        Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate(), 0, 0, 0),
      )
    case 'week':
      return utcStartOfWeekMonday(d)
    case 'month':
      return utcStartOfMonth(d)
    case 'quarter':
      return utcStartOfQuarter(d)
  }
}

export function addZoomUnits(d: Date, zoom: TimelineZoom, units: number): Date {
  switch (zoom) {
    case 'day':
      return utcAddDays(d, units)
    case 'week':
      return utcAddDays(d, units * 7)
    case 'month':
      return utcAddMonths(d, units)
    case 'quarter':
      return utcAddQuarters(d, units)
  }
}

/**
 * `d` moved by whole zoom units, day kept: the 15th of a month dragged one
 * month on is the 15th, and the 31st lands on the last day of a shorter month.
 */
export function moveByZoomUnits(d: Date, zoom: TimelineZoom, units: number): Date {
  if (zoom === 'day' || zoom === 'week') return utcAddDays(d, units * (zoom === 'week' ? 7 : 1))
  const year = d.getUTCFullYear()
  const month = d.getUTCMonth() + units * (zoom === 'quarter' ? 3 : 1)
  const lastDay = new Date(Date.UTC(year, month + 1, 0)).getUTCDate()
  return new Date(Date.UTC(year, month, Math.min(d.getUTCDate(), lastDay)))
}

function ticksBetween(start: Date, end: Date, zoom: TimelineZoom): number {
  const a = snapToZoom(start, zoom)
  const b = snapToZoom(end, zoom)
  switch (zoom) {
    case 'day':
      return Math.round((b.getTime() - a.getTime()) / 86_400_000)
    case 'week':
      return Math.round((b.getTime() - a.getTime()) / (7 * 86_400_000))
    case 'month':
      return (
        (b.getUTCFullYear() - a.getUTCFullYear()) * 12 +
        (b.getUTCMonth() - a.getUTCMonth())
      )
    case 'quarter':
      return (
        (b.getUTCFullYear() - a.getUTCFullYear()) * 4 +
        Math.floor(b.getUTCMonth() / 3) -
        Math.floor(a.getUTCMonth() / 3)
      )
  }
}

function tickKey(d: Date, zoom: TimelineZoom): string {
  switch (zoom) {
    case 'day':
      return formatUtcDayKey(d)
    case 'week':
      return formatUtcDayKey(utcStartOfWeekMonday(d))
    case 'month':
      return `${d.getUTCFullYear()}-${String(d.getUTCMonth() + 1).padStart(2, '0')}`
    case 'quarter': {
      const q = Math.floor(d.getUTCMonth() / 3) + 1
      return `${d.getUTCFullYear()}-Q${q}`
    }
  }
}

function tickLabel(d: Date, zoom: TimelineZoom): string {
  switch (zoom) {
    case 'day':
      return formatUtcDate(d, 'EEE d')
    case 'week':
      return i18n.t('databaseLayouts:timeline.grid.weekTick', { week: formatUtcDate(d, 'I') })
    case 'month':
      return formatUtcDate(d, 'LLL yyyy')
    case 'quarter': {
      const q = Math.floor(d.getUTCMonth() / 3) + 1
      return i18n.t('databaseLayouts:timeline.quarterLabel', { quarter: q, year: d.getUTCFullYear() })
    }
  }
}

function readEntryValue(entry: Block, propertyName: string): unknown {
  const values = entry.properties.values
  if (typeof values !== 'object' || values === null) return undefined
  // A protected date is placed by its clear hint (a date too).
  return cellClearValue((values as Record<string, unknown>)[propertyName])
}

interface PlacedBar {
  entry: Block
  date: Date
  tickIndex: number
  row: number
}

export function TimelineGrid({
  entries,
  dateAxisProperty,
  zoom,
  viewportStart,
  viewportEnd,
  today,
  optimisticEntryIds,
  onBarClick,
  onBarDrag,
  onBarDragStart,
  onBarDragCancel,
  onLaneClick,
  onViewportShift,
  entryActions,
}: TimelineGridProps) {
  const { t } = useTranslation(['databaseLayouts', 'common'])
  const todayDate = useMemo(() => today ?? new Date(), [today])
  const startSnapped = useMemo(
    () => snapToZoom(viewportStart, zoom),
    [viewportStart, zoom],
  )
  const endSnapped = useMemo(
    () => snapToZoom(viewportEnd, zoom),
    [viewportEnd, zoom],
  )

  // Build the visible tick array.
  const ticks = useMemo<Date[]>(() => {
    const count = ticksBetween(startSnapped, endSnapped, zoom) + 1
    const safeCount = Math.max(1, Math.min(count, 200))
    const result: Date[] = []
    for (let i = 0; i < safeCount; i++) {
      result.push(addZoomUnits(startSnapped, zoom, i))
    }
    return result
  }, [startSnapped, endSnapped, zoom])

  const laneWidth = LANE_WIDTH_PX[zoom]
  const barWidth = laneWidth - BAR_GUTTER_PX
  const totalWidth = ticks.length * laneWidth

  // Bucket entries with valid date values + greedy first-fit row pack.
  const placements = useMemo<PlacedBar[]>(() => {
    const valid: { entry: Block; date: Date; tickIndex: number }[] = []
    for (const entry of entries) {
      const raw = readEntryValue(entry, dateAxisProperty.name)
      if (typeof raw !== 'string' || !raw) continue
      const parsed = parseISO(raw)
      if (!isValid(parsed)) continue
      const snapped = snapToZoom(parsed, zoom)
      const tickIndex = ticksBetween(startSnapped, snapped, zoom)
      // Skip entries outside the visible viewport.
      if (tickIndex < 0 || tickIndex >= ticks.length) continue
      valid.push({ entry, date: snapped, tickIndex })
    }
    // Sort by tickIndex so first-fit packing is deterministic.
    // Same-tick entries break ties by their raw stored ISO date
    // string (deterministic across browsers and import order),
    // then by entry id as a final tiebreaker.
    valid.sort((a, b) => {
      if (a.tickIndex !== b.tickIndex) return a.tickIndex - b.tickIndex
      const aRaw = readEntryValue(a.entry, dateAxisProperty.name)
      const bRaw = readEntryValue(b.entry, dateAxisProperty.name)
      const aStr = typeof aRaw === 'string' ? aRaw : ''
      const bStr = typeof bRaw === 'string' ? bRaw : ''
      if (aStr !== bStr) return aStr.localeCompare(bStr)
      return a.entry.id.localeCompare(b.entry.id)
    })
    const rowOccupancy: number[] = [] // last tickIndex occupied per row
    const result: PlacedBar[] = []
    for (const item of valid) {
      let row = -1
      for (let r = 0; r < rowOccupancy.length; r++) {
        if (rowOccupancy[r] < item.tickIndex) {
          row = r
          break
        }
      }
      if (row === -1) {
        row = rowOccupancy.length
        rowOccupancy.push(item.tickIndex)
      } else {
        rowOccupancy[row] = item.tickIndex
      }
      // Cap visible rows; entries beyond fold collapse onto the last row
      // (best-effort overflow indicator left as a deferred polish).
      if (row >= MAX_VISIBLE_ROWS) row = MAX_VISIBLE_ROWS - 1
      result.push({ ...item, row })
    }
    return result
  }, [entries, dateAxisProperty.name, ticks.length, startSnapped, zoom])

  const usedRows = Math.max(1, ...placements.map((p) => p.row + 1))
  const laneHeight = usedRows * (BAR_HEIGHT_PX + ROW_GAP_PX)

  // Roving focus on the lane (single tabIndex=0 ghost cursor).
  const initialFocusTick = useMemo(() => {
    const todayTick = ticksBetween(startSnapped, todayDate, zoom)
    if (todayTick >= 0 && todayTick < ticks.length) return todayTick
    return 0
  }, [startSnapped, todayDate, zoom, ticks.length])
  const [focusedTick, setFocusedTick] = useState(initialFocusTick)
  // Re-anchor the roving cursor whenever zoom or viewport shifts —
  // useState ignores subsequent initialiser changes, so without this
  // effect the cursor jumps to an arbitrary tick after zoom switches
  // (E1 fix).
  useEffect(() => {
    setFocusedTick(initialFocusTick)
  }, [initialFocusTick])
  const laneRef = useRef<HTMLDivElement | null>(null)

  const handleLaneKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    switch (e.key) {
      case 'ArrowLeft':
        e.preventDefault()
        if (focusedTick === 0) {
          onViewportShift?.(-1)
        } else {
          setFocusedTick((t) => Math.max(0, t - 1))
        }
        break
      case 'ArrowRight':
        e.preventDefault()
        if (focusedTick === ticks.length - 1) {
          onViewportShift?.(1)
        } else {
          setFocusedTick((t) => Math.min(ticks.length - 1, t + 1))
        }
        break
      case 'Home':
        e.preventDefault()
        setFocusedTick(0)
        break
      case 'End':
        e.preventDefault()
        setFocusedTick(ticks.length - 1)
        break
      case 'PageUp':
        e.preventDefault()
        onViewportShift?.(-1)
        break
      case 'PageDown':
        e.preventDefault()
        onViewportShift?.(1)
        break
      case 'Enter':
      case ' ':
        e.preventDefault()
        // Only fire a create when no bar overlaps the focused tick.
        if (!placements.some((p) => p.tickIndex === focusedTick)) {
          const date = ticks[focusedTick]
          onLaneClick(toIso(date))
        }
        break
    }
  }

  const handleLaneClick = (e: MouseEvent<HTMLDivElement>) => {
    // Only react when the click hit the lane background — uses an
    // explicit data-attribute so a future interactive child added
    // inside the lane without `pointer-events: none` doesn't silently
    // trigger entry creation (B6 fix). The decorative tick column
    // dividers are pointer-events-none so this still matches them.
    const target = e.target as HTMLElement
    if (target.dataset.laneBackground !== 'true') return
    const rect = e.currentTarget.getBoundingClientRect()
    const x = e.clientX - rect.left
    const tickIndex = Math.floor(x / laneWidth)
    if (tickIndex < 0 || tickIndex >= ticks.length) return
    const date = ticks[tickIndex]
    onLaneClick(toIso(date))
  }

  const todayTickIndex = useMemo(() => {
    const t = ticksBetween(startSnapped, todayDate, zoom)
    return t >= 0 && t < ticks.length ? t : null
  }, [startSnapped, todayDate, zoom, ticks.length])

  return (
    // Sideways scrolling is intended here: a thin scrollbar (not hidden, so
    // mouse users without a trackpad keep it) and bottom padding so an
    // overlay scrollbar never sits on the last row of bars.
    <div className="relative overflow-x-auto rounded border border-border bg-background pb-2 [scrollbar-width:thin]">
      {/* Header tick row — purely visual; semantic structure lives on
          the entries list below. */}
      <div
        data-testid="timeline-header"
        className="sticky top-0 z-10 flex border-b border-border bg-muted/30"
        style={{ height: `${HEADER_HEIGHT_PX}px`, width: `${totalWidth}px` }}
      >
        {ticks.map((d, idx) => (
          <div
            key={tickKey(d, zoom)}
            data-testid="timeline-tick"
            className="flex items-center justify-center overflow-hidden whitespace-nowrap border-r border-border px-1 text-[11px] text-muted-foreground"
            style={{ width: `${laneWidth}px`, flex: '0 0 auto' }}
            aria-current={idx === todayTickIndex ? 'date' : undefined}
          >
            <span className="truncate">{tickLabel(d, zoom)}</span>
          </div>
        ))}
      </div>

      {/* Entries lane — focusable region with keyboard nav. The
          `data-lane-background` attribute tags this exact element as
          the click target for empty-tick entry creation; clicks on
          children (bars, ghost cursor, dividers) are filtered out by
          `handleLaneClick`. */}
      <div
        ref={laneRef}
        data-lane-background="true"
        aria-label={t('timeline.grid.laneLabel', {
          bars: t('timeline.grid.barCount', { count: placements.length }),
          ticks: t(`timeline.grid.tickCount.${zoom}`, { count: ticks.length }),
        })}
        tabIndex={0}
        onKeyDown={handleLaneKeyDown}
        onClick={handleLaneClick}
        className="relative cursor-crosshair focus:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        style={{
          width: `${totalWidth}px`,
          height: `${Math.max(laneHeight, BAR_HEIGHT_PX + ROW_GAP_PX)}px`,
        }}
      >
        {/* Tick column dividers (decorative) */}
        {ticks.map((d, idx) => (
          <div
            key={`col-${tickKey(d, zoom)}`}
            aria-hidden
            className={`pointer-events-none absolute top-0 bottom-0 border-r border-border/40 ${
              idx === todayTickIndex ? 'bg-primary/5' : ''
            }`}
            style={{ left: `${idx * laneWidth}px`, width: `${laneWidth}px` }}
          />
        ))}

        {/* Focused-tick ghost cursor */}
        <div
          aria-hidden
          className="pointer-events-none absolute top-0 bottom-0 border-x border-ring/40 bg-ring/5"
          style={{ left: `${focusedTick * laneWidth}px`, width: `${laneWidth}px` }}
        />

        {/* Bars — semantic list of entry buttons. We use explicit
            `role="list"` / `role="listitem"` so the ARIA tree carries
            the list semantics even though the layout is absolutely
            positioned (Chrome/Safari/Firefox can strip implicit list
            roles when `display: contents` or absolute positioning is
            applied — E8 fix). The wrapper sits on top of the lane
            without affecting hit-testing thanks to
            `pointer-events: none` (the bars re-enable pointer-events
            for themselves). */}
        <div
          role="list"
          aria-label={t('timeline.grid.barsLabel', { count: placements.length })}
          className="pointer-events-none absolute inset-0"
        >
          {placements.map((p) => (
            <div
              key={p.entry.id}
              role="listitem"
              className="pointer-events-auto absolute"
              style={{
                left: `${p.tickIndex * laneWidth}px`,
                top: `${p.row * (BAR_HEIGHT_PX + ROW_GAP_PX)}px`,
                width: `${barWidth}px`,
                height: `${BAR_HEIGHT_PX}px`,
              }}
            >
              <TimelineBar
                entryId={p.entry.id}
                title={blockTitle(p.entry, t('common:untitled'))}
                dateLabel={formatUtcDate(p.date, 'd MMMM yyyy')}
                barWidthPx={barWidth}
                isOptimistic={optimisticEntryIds?.has(p.entry.id) ?? false}
                onClick={() => onBarClick(p.entry.id)}
                entry={p.entry}
                actions={entryActions}
                onDragStart={() => onBarDragStart?.(p.entry.id)}
                onDrag={() => undefined}
                onDragEnd={(deltaX) => {
                  const deltaTicks = Math.round(deltaX / laneWidth)
                  if (deltaTicks === 0) {
                    // No-op gate: cancel rather than commit an empty
                    // move so the parent's localDirty / snapshot are
                    // cleared (the drag-start path armed them).
                    onBarDragCancel?.(p.entry.id)
                    return
                  }
                  onBarDrag(p.entry.id, deltaTicks)
                }}
                onDragCancel={() => onBarDragCancel?.(p.entry.id)}
              />
            </div>
          ))}
        </div>
      </div>
    </div>
  )
}

/** Canonical UTC-midnight ISO format used by Story 2.6 / 2.8. */
export function toIso(d: Date): string {
  return d.toISOString().replace(/\.\d{3}Z$/, 'Z')
}
