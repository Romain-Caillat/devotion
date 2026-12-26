import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
} from 'react'
import { format, isValid, parseISO } from 'date-fns'
import { Plus } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { i18n } from '@/i18n'
import { dateFnsLocale } from '@/lib/format'
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from '@/components/ui/popover'
import { blockTitle } from '@/lib/utils'
import type { Block, OptionColor, Property } from '@/lib/types'
import { OPTION_COLOR_CLASSES, ORPHAN_CHIP_CLASSES } from './optionColors'
import { EntryMenu } from './EntryMenu'
import type { EntryActions } from './useEntryActions'
import {
  formatUtcDate,
  formatUtcDayKey,
  isSameUtcMonth,
  utcAddDays,
  utcStartOfMonth,
  utcStartOfWeekMonday,
} from './calendarDate'
import { cellClearValue } from '@/lib/crypto/protect'

interface CalendarGridProps {
  entries: Block[]
  dateAxisProperty: Property
  /** Full schema so chips can render extra property values (Notion-
   *  style "Properties shown") AND so the colour-coding picks the
   *  first Select property automatically. */
  schema?: Property[]
  /** First day of the visible month (any time on that day). */
  currentMonth: Date
  /**
   * Override "today" — used by tests with `vi.setSystemTime`. Defaults
   * to `new Date()`.
   */
  today?: Date
  /** Creates an entry on that day. Omitted: the grid only shows. */
  onCellClick?: (date: Date) => void
  onChipClick: (entryId: string) => void
  /**
   * PageUp / PageDown navigation: PageUp jumps to the previous month,
   * PageDown to the next. The grid itself does not own the visible
   * month, so the parent owns the state mutation.
   */
  onMonthChange?: (direction: -1 | 1) => void
  /**
   * Drag-to-reschedule: fires when the user drops a chip onto a
   * different day cell. `newIso` is canonical UTC midnight
   * (`YYYY-MM-DDT00:00:00Z`) of the destination day. The parent owns
   * the optimistic update + PATCH + rollback (mirrors TimelineView's
   * `handleBarDrag`).
   */
  onChipDrop?: (entryId: string, newIso: string) => void
  /**
   * Story 3.3 — render density. `'standard'` (default) keeps Story 2.6
   * behavior: full chip cap (3 per cell), `p-2` cell padding. `'compact'`
   * is for the Calendar widget body: 1 chip per cell, `p-1` padding,
   * smaller chip text. The Calendar widget reuses the same grid math
   * via a one-prop knob so we don't fork a parallel grid component.
   */
  density?: 'standard' | 'compact'
  /**
   * `platform/unify-item-menus` — the entry menu on each chip
   * (right-click, Shift+F10). Omitted (e.g. the dashboard widget): no
   * menu. The rows of the "+ N more" popover carry none: a menu opened
   * from inside the popover would close it.
   */
  entryActions?: EntryActions
}

/**
 * Pure 6×7 month grid. Buckets entries by UTC day-key
 * (`yyyy-MM-dd`) so a Parisian creating an entry on April 15 always
 * sees it on April 15 regardless of where the database is read from.
 *
 * Up to {@link MAX_VISIBLE_CHIPS} chips render in a cell; the rest
 * collapse into a "+N more" pill that opens a Popover listing all
 * that day's entries.
 *
 * Accessibility: `role="grid"` + `role="row"` + `role="gridcell"`,
 * `aria-current="date"` on today, single-tab-stop roving focus
 * (arrow keys, Home/End, PageUp/PageDown). `Enter` / `Space` activate
 * the focused cell.
 */
const MAX_VISIBLE_CHIPS = 3
/** Story 3.3 — compact density caps chips at 1/cell so a 6-row grid
 *  stays readable at the smaller widget footprint. Standard density
 *  keeps Story 2.6's 3/cell cap untouched. */
const COMPACT_MAX_VISIBLE_CHIPS = 1

export function CalendarGrid({
  entries,
  dateAxisProperty,
  schema,
  currentMonth,
  today,
  onCellClick,
  onChipClick,
  onMonthChange,
  onChipDrop,
  density = 'standard',
  entryActions,
}: CalendarGridProps) {
  const { t, i18n: i18nInstance } = useTranslation(['databaseLayouts', 'common'])
  const todayDate = today ?? new Date()
  const todayKey = formatUtcDayKey(todayDate)
  const isCompact = density === 'compact'
  const visibleChipCap = isCompact ? COMPACT_MAX_VISIBLE_CHIPS : MAX_VISIBLE_CHIPS

  // Auto-detect the colour-by Select property: the first declared
  // Select column wins. Notion's "Color by" defaults to the same
  // heuristic, with an explicit override later — we ship the
  // auto-pick first; an explicit `viewConfig.colorBy` is a follow-up
  // (no schema growth needed for v1).
  const colorByProperty = useMemo(
    () => schema?.find((p) => p.type === 'select'),
    [schema],
  )

  // Auto-pick the secondary properties to display under the title:
  // up to 2 properties that aren't the date axis and aren't the
  // colour-by Select (already rendered as the chip's background).
  // Order follows the schema declaration so users see consistent
  // chips across days.
  const visibleSecondaryProperties = useMemo(
    () =>
      (schema ?? [])
        .filter(
          (p) =>
            p.name !== dateAxisProperty.name &&
            p.name !== colorByProperty?.name,
        )
        .slice(0, 2),
    [schema, dateAxisProperty.name, colorByProperty?.name],
  )

  // Bucket entries by their day-key. Skip entries with missing or
  // unparseable date values — orphan-safe.
  const entriesByDay = useMemo(() => {
    const map = new Map<string, Block[]>()
    for (const entry of entries) {
      const raw = readEntryValue(entry, dateAxisProperty.name)
      if (typeof raw !== 'string' || !raw) continue
      const parsed = parseISO(raw)
      if (!isValid(parsed)) continue
      const key = formatUtcDayKey(parsed)
      const bucket = map.get(key) ?? []
      bucket.push(entry)
      map.set(key, bucket)
    }
    return map
  }, [entries, dateAxisProperty.name])

  // Build the visible 42-cell array (6 weeks × 7 days) using strict
  // UTC math so each cell sits at UTC midnight on its day. We render
  // and bucket exclusively in UTC because entries are stored as
  // canonical UTC midnight (see `DateCell.tsx`). Local-time arithmetic
  // would shift cells across day boundaries for non-UTC timezones.
  // `weekStartsOn` is fixed to Monday (the European / French
  // convention; the `fr` locale on the weekday header keeps it
  // consistent visually).
  const cells = useMemo(() => {
    const monthStart = utcStartOfMonth(currentMonth)
    const gridStart = utcStartOfWeekMonday(monthStart)
    const result: Date[] = []
    for (let i = 0; i < 42; i++) {
      result.push(utcAddDays(gridStart, i))
    }
    return result
  }, [currentMonth])

  // Roving focus: a single tabIndex=0 cell. Initialize on today when
  // visible, else on the first day of the visible month.
  const initialFocusKey = useMemo(() => {
    if (cells.some((c) => formatUtcDayKey(c) === todayKey)) return todayKey
    return formatUtcDayKey(utcStartOfMonth(currentMonth))
  }, [cells, currentMonth, todayKey])
  const [focusedKey, setFocusedKey] = useState(initialFocusKey)

  // Re-anchor `focusedKey` whenever the visible cells change. Without
  // this, clicking Next/Prev/Today shifts the grid but the previously-
  // focused day-key (e.g. today) is no longer in the new 42-cell range
  // — no cell renders `tabIndex=0` and keyboard users lose the
  // entry-point. Snap to today (if visible) or the 1st of the visible
  // month otherwise.
  useEffect(() => {
    const visibleKeys = new Set(cells.map(formatUtcDayKey))
    if (visibleKeys.has(focusedKey)) return
    if (visibleKeys.has(todayKey)) {
      setFocusedKey(todayKey)
    } else {
      setFocusedKey(formatUtcDayKey(utcStartOfMonth(currentMonth)))
    }
  }, [cells, currentMonth, focusedKey, todayKey])

  const cellRefs = useRef<Map<string, HTMLDivElement>>(new Map())
  const setCellRef = (key: string) => (el: HTMLDivElement | null) => {
    if (el) cellRefs.current.set(key, el)
    else cellRefs.current.delete(key)
  }

  const moveFocus = (target: Date) => {
    const key = formatUtcDayKey(target)
    setFocusedKey(key)
    const el = cellRefs.current.get(key)
    el?.focus()
  }

  const handleCellKeyDown = (date: Date) => (e: KeyboardEvent<HTMLDivElement>) => {
    switch (e.key) {
      case 'ArrowLeft':
        e.preventDefault()
        moveFocus(utcAddDays(date, -1))
        break
      case 'ArrowRight':
        e.preventDefault()
        moveFocus(utcAddDays(date, 1))
        break
      case 'ArrowUp':
        e.preventDefault()
        moveFocus(utcAddDays(date, -7))
        break
      case 'ArrowDown':
        e.preventDefault()
        moveFocus(utcAddDays(date, 7))
        break
      case 'Home':
        e.preventDefault()
        moveFocus(utcStartOfWeekMonday(date))
        break
      case 'End':
        e.preventDefault()
        moveFocus(utcAddDays(utcStartOfWeekMonday(date), 6))
        break
      case 'PageUp':
        e.preventDefault()
        onMonthChange?.(-1)
        break
      case 'PageDown':
        e.preventDefault()
        onMonthChange?.(1)
        break
      case 'Enter':
      case ' ':
        e.preventDefault()
        // Activating a cell creates an entry on that day, chips or not:
        // this is the keyboard path to the "+" button, which stays out
        // of the tab order. Enter on a chip is stopped by the chip.
        onCellClick?.(date)
        break
    }
  }

  // Build weekday header from a fixed Monday-first sequence so the
  // labels stay aligned even though the grid math is UTC. We build a
  // synthetic local-time Monday and step through the week, formatting
  // with `date-fns` + the locale on screen ("lu", "ma"… / "Mo", "Tu"…).
  const weekdayLabels = useMemo(() => {
    // 2026-01-05 is a Monday in any timezone (mid-day to avoid DST
    // edge cases). Use it purely as a label generator, not stored.
    const seed = new Date(2026, 0, 5, 12, 0, 0)
    return Array.from({ length: 7 }, (_, i) => {
      const d = new Date(seed)
      d.setDate(seed.getDate() + i)
      return format(d, 'EEEEEE', { locale: dateFnsLocale() })
    })
    // Re-derive the labels when the language changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [i18nInstance.language])

  return (
    <div
      role="grid"
      aria-label={t('calendar.grid.label', { month: formatUtcDate(currentMonth, 'LLLL yyyy') })}
      className="rounded border border-border bg-background"
    >
      {/* Weekday header */}
      <div role="row" className="grid grid-cols-7 border-b border-border bg-muted/30">
        {weekdayLabels.map((label, idx) => (
          <div
            key={`header-${idx}`}
            role="columnheader"
            className="px-2 py-1.5 text-center text-xs font-medium text-muted-foreground"
          >
            {label}
          </div>
        ))}
      </div>

      {/* 6 rows × 7 cells */}
      {Array.from({ length: 6 }, (_, rowIdx) => (
        <div
          key={`row-${rowIdx}`}
          role="row"
          className="grid grid-cols-7"
        >
          {cells
            .slice(rowIdx * 7, rowIdx * 7 + 7)
            .map((date) => {
              const key = formatUtcDayKey(date)
              const dayEntries = entriesByDay.get(key) ?? []
              const isCurrentMonth = isSameUtcMonth(date, currentMonth)
              const isToday = key === todayKey
              const isFocused = key === focusedKey
              const overflowCount = Math.max(
                0,
                dayEntries.length - visibleChipCap,
              )
              const ariaLabel = formatCellLabel(date, dayEntries.length)

              return (
                // Story 2.6 review: `<div role="gridcell">` (NOT a
                // `<button>`) so chips/popover-triggers nested inside
                // are valid HTML. Roving focus handled with
                // `tabIndex` + onKeyDown; click-on-empty creates an
                // entry; click-on-non-empty cell is a no-op so the
                // chip's own click handler decides.
                <div
                  key={key}
                  ref={setCellRef(key)}
                  role="gridcell"
                  data-day-key={key}
                  tabIndex={isFocused ? 0 : -1}
                  aria-label={ariaLabel}
                  aria-current={isToday ? 'date' : undefined}
                  onClick={(e) => {
                    setFocusedKey(key)
                    // Only fire create-on-empty if the click landed on
                    // the cell itself, not on a nested chip / popover.
                    if (e.target !== e.currentTarget) return
                    if (dayEntries.length === 0) onCellClick?.(date)
                  }}
                  onFocus={() => setFocusedKey(key)}
                  onKeyDown={handleCellKeyDown(date)}
                  className={[
                    'group relative flex flex-col items-stretch gap-1 border-b border-r border-border text-left transition-colors',
                    onCellClick ? 'cursor-pointer' : '',
                    isCompact
                      ? 'min-h-[44px] p-1'
                      : 'min-h-[112px] p-1.5',
                    'focus:outline-none focus:ring-2 focus:ring-ring focus:z-10',
                    isCurrentMonth ? 'bg-background' : 'bg-muted/15',
                    isToday ? 'bg-primary/5' : '',
                    'hover:bg-muted/40',
                  ].join(' ')}
                >
                  {/* Day-number row: number on the left (Notion-style),
                      "+" affordance on the right, shown on hover/focus
                      of the cell and always on touch (no hover there).
                      The "+" lets the user add a new entry to a day
                      that already has chips — the empty-cell click path
                      stops working as soon as a chip is rendered. It
                      stays out of the tab order: Enter on the focused
                      cell does the same. */}
                  <div className="flex items-center justify-between">
                    <span
                      className={[
                        'inline-flex h-6 min-w-[1.5rem] items-center justify-center rounded-full px-1 text-sm font-medium tabular-nums',
                        isToday
                          ? 'bg-primary text-primary-foreground'
                          : isCurrentMonth
                            ? 'text-foreground'
                            : 'text-muted-foreground/60',
                      ].join(' ')}
                    >
                      {date.getUTCDate()}
                    </span>
                    {onCellClick && (
                      <button
                        type="button"
                        tabIndex={-1}
                        onClick={(e) => {
                          e.stopPropagation()
                          onCellClick(date)
                        }}
                        aria-label={t('calendar.grid.addEntryOn', {
                          date: formatUtcDate(date, 'd MMMM yyyy'),
                        })}
                        className="flex h-5 w-5 items-center justify-center rounded text-muted-foreground opacity-0 transition-opacity hover:bg-muted hover:text-foreground focus:opacity-100 focus:outline-none focus:ring-1 focus:ring-ring group-hover:opacity-100 pointer-coarse:opacity-100"
                      >
                        <Plus className="h-3.5 w-3.5" aria-hidden />
                      </button>
                    )}
                  </div>

                  <div
                    className="flex flex-col gap-1"
                    onClick={(e) => e.stopPropagation()}
                  >
                    {dayEntries.slice(0, visibleChipCap).map((entry) => (
                      <EntryChip
                        key={entry.id}
                        entry={entry}
                        colorByProperty={colorByProperty}
                        secondaryProperties={visibleSecondaryProperties}
                        onClick={onChipClick}
                        onDrop={onChipDrop}
                        actions={entryActions}
                      />
                    ))}
                    {overflowCount > 0 && (
                      <OverflowPill
                        entries={dayEntries.slice(visibleChipCap)}
                        colorByProperty={colorByProperty}
                        onChipClick={onChipClick}
                        date={date}
                      />
                    )}
                  </div>
                </div>
              )
            })}
        </div>
      ))}
    </div>
  )
}

interface EntryChipProps {
  entry: Block
  /** Auto-detected first Select property — drives the chip background
   *  colour from the option's declared OptionColor. Pass `undefined`
   *  for the legacy primary-tinted chip. */
  colorByProperty?: Property
  /** Up to 2 properties whose values appear on a second line below
   *  the title (Notion's "Properties shown"). */
  secondaryProperties?: Property[]
  onClick: (entryId: string) => void
  /** Entry menu; none when omitted. The drag starts on the primary
   *  button only, so a right-click never moves the chip. */
  actions?: EntryActions
  /** Drag-and-drop reschedule handler. Drop target is resolved via
   *  `document.elementFromPoint` against the nearest cell with a
   *  `data-day-key` attribute. */
  onDrop?: (entryId: string, newIso: string) => void
}

const DRAG_ACTIVATION_PX = 5

function EntryChip({
  entry,
  colorByProperty,
  secondaryProperties,
  onClick,
  onDrop,
  actions,
}: EntryChipProps) {
  const { t } = useTranslation(['databaseLayouts', 'common'])
  const title = blockTitle(entry, t('common:untitled'))
  const colorClasses = chipColorClasses(entry, colorByProperty)
  // Drag state lives in refs so the pointerup handler reads the
  // synchronous current value (state setters are batched and
  // pointerup on touch-derived pointers can fire in the same
  // microtask as pointermove — same gotcha TimelineBar fixed in
  // patch HIGH).
  const dragState = useRef<{
    pointerId: number
    startX: number
    startY: number
    didDrag: boolean
  } | null>(null)
  const [translate, setTranslate] = useState<{ x: number; y: number } | null>(
    null,
  )
  // Review patch — `translate` is reset to null inside `resetDrag` (so
  // the bar snaps back) BEFORE the synthetic post-drag click bubbles
  // up. The onClick guard `if (translate !== null)` therefore misses
  // the click after a `pointerCancel` and the user navigates to the
  // entry by accident. `didDragRef` survives `resetDrag` and is read
  // (and cleared) by the click handler — same pattern as TimelineBar.
  const didDragRef = useRef(false)

  const handlePointerDown = (e: PointerEvent<HTMLButtonElement>) => {
    // Multi-touch / pen / non-primary pointers must NOT start a drag.
    // A second finger landing on the chip while the first is mid-drag
    // would otherwise hijack `dragState.current.pointerId` and strand
    // the original drag (its pointerup arrives for the wrong id).
    if (e.button !== 0) return
    if (!e.isPrimary) return
    dragState.current = {
      pointerId: e.pointerId,
      startX: e.clientX,
      startY: e.clientY,
      didDrag: false,
    }
    if (
      typeof (e.currentTarget as HTMLElement).setPointerCapture === 'function'
    ) {
      try {
        e.currentTarget.setPointerCapture(e.pointerId)
      } catch {
        /* JSDOM / browsers without pointer capture — fail open. */
      }
    }
  }

  const handlePointerMove = (e: PointerEvent<HTMLButtonElement>) => {
    const s = dragState.current
    if (!s || s.pointerId !== e.pointerId) return
    const dx = e.clientX - s.startX
    const dy = e.clientY - s.startY
    if (!s.didDrag && Math.hypot(dx, dy) >= DRAG_ACTIVATION_PX) {
      s.didDrag = true
      // Latch a separate ref the click handler reads — see comment
      // on `didDragRef` declaration. Cleared in the click handler.
      didDragRef.current = true
    }
    if (s.didDrag) {
      setTranslate({ x: dx, y: dy })
    }
  }

  const resetDrag = (target: HTMLElement | null, pointerId: number) => {
    setTranslate(null)
    if (
      target &&
      typeof target.releasePointerCapture === 'function' &&
      typeof target.hasPointerCapture === 'function'
    ) {
      try {
        if (target.hasPointerCapture(pointerId)) {
          target.releasePointerCapture(pointerId)
        }
      } catch {
        /* fail open */
      }
    }
  }

  const handlePointerUp = (e: PointerEvent<HTMLButtonElement>) => {
    const s = dragState.current
    if (!s || s.pointerId !== e.pointerId) return
    const didDrag = s.didDrag
    dragState.current = null
    if (didDrag) {
      // Native click is suppressed via `didDragRef` in onClick. We
      // resolve the drop target ourselves here. `elementFromPoint`
      // returns null when the pointer is outside the viewport (or
      // when the test runtime stubs return null) — treat that as a
      // cancelled drag and reset the chip without firing onDrop.
      const targetEl = document.elementFromPoint(e.clientX, e.clientY)
      const cell = targetEl?.closest(
        '[role="gridcell"][data-day-key]',
      ) as HTMLElement | null
      const dayKey = cell?.getAttribute('data-day-key') ?? null
      resetDrag(e.currentTarget, e.pointerId)
      if (dayKey && onDrop) {
        // dayKey is `yyyy-MM-dd`; convert to canonical UTC midnight
        // ISO. Same wire format CalendarView's handleCellClick emits.
        onDrop(entry.id, `${dayKey}T00:00:00Z`)
      }
      // No-op when `dayKey` is null — the bar snaps back via
      // `resetDrag(...)` and the user can retry. didDragRef stays
      // true so the synthetic click that follows is suppressed.
    } else {
      resetDrag(e.currentTarget, e.pointerId)
    }
  }

  const handlePointerCancel = (e: PointerEvent<HTMLButtonElement>) => {
    const s = dragState.current
    if (!s || s.pointerId !== e.pointerId) return
    // Keep `didDragRef.current` set if the cancel happened past the
    // drag activation threshold — the synthetic click that follows
    // would otherwise navigate the user to the chip's entry. The
    // click handler clears the ref after consuming it.
    dragState.current = null
    resetDrag(e.currentTarget, e.pointerId)
  }

  const handleKeyDown = (e: KeyboardEvent<HTMLButtonElement>) => {
    // Same stop — Enter/Space on a chip activates the chip, not the
    // gridcell's keydown handler.
    if (e.key === 'Enter' || e.key === ' ') {
      e.stopPropagation()
    }
    if (e.key === 'Escape' && dragState.current) {
      e.preventDefault()
      const s = dragState.current
      dragState.current = null
      resetDrag(e.currentTarget, s.pointerId)
    }
  }

  return (
    <EntryMenu
      entry={entry}
      {...actions}
      // An optimistic placeholder has no block on the server yet.
      disabled={!actions || entry.id.startsWith('tmp-')}
      render={
        <button
          type="button"
          onClick={(e) => {
            // Suppress click after a drag — pointerdown→drag→pointerup
            // synthesises a click in some browsers. We use a dedicated
            // ref (`didDragRef`) rather than the `translate` state because
            // `resetDrag(...)` clears `translate` BEFORE the synthetic
            // click bubbles up; the ref survives the reset and is
            // consumed exactly once here.
            if (didDragRef.current) {
              didDragRef.current = false
              e.stopPropagation()
              return
            }
            // The parent gridcell also handles clicks; stop propagation so
            // a chip-click never fires the cell's empty-cell-creation path.
            e.stopPropagation()
            onClick(entry.id)
          }}
          onPointerDown={handlePointerDown}
          onPointerMove={handlePointerMove}
          onPointerUp={handlePointerUp}
          onPointerCancel={handlePointerCancel}
          onKeyDown={handleKeyDown}
          style={
            translate
              ? {
                  transform: `translate3d(${translate.x}px, ${translate.y}px, 0)`,
                  zIndex: 20,
                  position: 'relative',
                }
              : undefined
      }
      className={[
        'flex flex-col gap-0.5 truncate rounded-md px-2 py-1 text-left transition-colors focus:outline-none focus:ring-1 focus:ring-ring',
        colorClasses,
        translate
          ? 'cursor-grabbing shadow-md'
          : 'cursor-grab hover:brightness-95 dark:hover:brightness-110',
      ].join(' ')}
      aria-label={t('shared.openEntry', { title })}
    >
      <span className="truncate text-xs font-medium">{title}</span>
      {secondaryProperties && secondaryProperties.length > 0 && (
        <ChipSecondaryValues
          entry={entry}
          properties={secondaryProperties}
        />
      )}
    </button>
      }
    />
  )
}

/** Look up the chip's background classes from the colour-by Select
 *  property + the entry's stored value. Falls back to the legacy
 *  primary-tinted chip when no Select column exists OR the entry's
 *  value is empty / matches no declared option (orphan-safe). */
function chipColorClasses(
  entry: Block,
  colorByProperty: Property | undefined,
): string {
  if (!colorByProperty) {
    return 'bg-primary/10 text-primary hover:bg-primary/20'
  }
  const raw = readEntryValue(entry, colorByProperty.name)
  if (typeof raw !== 'string' || !raw) {
    return 'bg-primary/10 text-primary hover:bg-primary/20'
  }
  const option = colorByProperty.options?.find((o) => o.name === raw)
  if (!option) {
    return ORPHAN_CHIP_CLASSES
  }
  return option.color ? OPTION_COLOR_CLASSES[option.color] : ORPHAN_CHIP_CLASSES
}

interface ChipSecondaryValuesProps {
  entry: Block
  properties: Property[]
}

/** Renders up to 2 secondary property values under the chip title.
 *  Compact format: text/number/date as plain text; select as a tiny
 *  dot+label; boolean as ✓/blank. Properties without a value are
 *  skipped to avoid a wall of "—" placeholders. */
function ChipSecondaryValues({ entry, properties }: ChipSecondaryValuesProps) {
  const { t } = useTranslation(['databaseLayouts', 'common'])
  const lines: { key: string; node: ReactNode }[] = []
  for (const prop of properties) {
    const raw = readEntryValue(entry, prop.name)
    if (raw === undefined || raw === null || raw === '') continue
    if (prop.type === 'select') {
      const option = prop.options?.find((o) => o.name === raw)
      if (option) {
        lines.push({
          key: prop.name,
          node: (
            <span className="flex items-center gap-1 truncate">
              <span
                className={`inline-block h-1.5 w-1.5 shrink-0 rounded-full ${
                  option.color
                    ? optionDotClass(option.color)
                    : 'bg-muted-foreground/40'
                }`}
                aria-hidden
              />
              <span className="truncate">{String(raw)}</span>
            </span>
          ),
        })
      } else {
        lines.push({
          key: prop.name,
          node: <span className="truncate italic">{String(raw)}</span>,
        })
      }
    } else if (prop.type === 'date' && typeof raw === 'string') {
      const parsed = parseISO(raw)
      lines.push({
        key: prop.name,
        node: (
          <span className="truncate">
            {isValid(parsed) ? formatUtcDate(parsed, 'd MMM') : String(raw)}
          </span>
        ),
      })
    } else if (prop.type === 'boolean') {
      if (raw === true) {
        lines.push({
          key: prop.name,
          node: <span aria-label={t('shared.checkedValue', { name: prop.name })}>✓</span>,
        })
      }
    } else {
      lines.push({
        key: prop.name,
        node: <span className="truncate">{String(raw)}</span>,
      })
    }
  }
  if (lines.length === 0) return null
  return (
    <span className="flex flex-col gap-0.5 truncate text-[10px] opacity-75">
      {lines.map((l) => (
        <span key={l.key} className="truncate">
          {l.node}
        </span>
      ))}
    </span>
  )
}

/** Solid colour dots — paired with the lighter background classes
 *  in `OPTION_COLOR_CLASSES` for the chip itself. Tailwind needs
 *  literal class names at build time, so we keep this as a static
 *  switch rather than `bg-${color}-500` interpolation. */
function optionDotClass(color: OptionColor): string {
  switch (color) {
    case 'gray':
      return 'bg-gray-400'
    case 'red':
      return 'bg-red-500'
    case 'orange':
      return 'bg-orange-500'
    case 'yellow':
      return 'bg-yellow-400'
    case 'green':
      return 'bg-green-500'
    case 'blue':
      return 'bg-blue-500'
    case 'purple':
      return 'bg-purple-500'
    case 'pink':
      return 'bg-pink-500'
  }
}

interface OverflowPillProps {
  entries: Block[]
  date: Date
  /** Used to render a tiny colour dot next to each entry in the
   *  popover, matching the chip palette in the cell. */
  colorByProperty?: Property
  onChipClick: (entryId: string) => void
}

function OverflowPill({
  entries,
  date,
  colorByProperty,
  onChipClick,
}: OverflowPillProps) {
  const { t } = useTranslation(['databaseLayouts', 'common'])
  const [open, setOpen] = useState(false)
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        type="button"
        onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          if (e.key === 'Enter' || e.key === ' ') e.stopPropagation()
        }}
        className="rounded-md px-2 py-1 text-left text-xs font-medium text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus:ring-1 focus:ring-ring"
        aria-label={t('calendar.grid.showMore', {
          count: entries.length,
          date: formatUtcDate(date, 'd MMM yyyy'),
        })}
      >
        {t('calendar.grid.moreCount', { count: entries.length })}
      </PopoverTrigger>
      <PopoverContent
        sheet
        align="start"
        sideOffset={4}
        className="w-56 p-2"
      >
        <p className="mb-2 text-[11px] text-muted-foreground">
          {formatUtcDate(date, 'd MMMM yyyy')}
        </p>
        <div className="flex flex-col gap-1">
          {entries.map((entry) => {
            const optionForEntry = (() => {
              if (!colorByProperty) return undefined
              const raw = readEntryValue(entry, colorByProperty.name)
              if (typeof raw !== 'string' || !raw) return undefined
              return colorByProperty.options?.find((o) => o.name === raw)
            })()
            return (
              <button
                key={entry.id}
                type="button"
                onClick={() => {
                  setOpen(false)
                  onChipClick(entry.id)
                }}
                className="flex items-center gap-2 truncate rounded px-1.5 py-1 text-left text-xs hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
              >
                {optionForEntry?.color && (
                  <span
                    className={`inline-block h-2 w-2 shrink-0 rounded-full ${optionDotClass(
                      optionForEntry.color,
                    )}`}
                    aria-hidden
                  />
                )}
                <span className="truncate">{blockTitle(entry, t('common:untitled'))}</span>
              </button>
            )
          })}
        </div>
      </PopoverContent>
    </Popover>
  )
}

// ---------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------

function readEntryValue(entry: Block, propertyName: string): unknown {
  const values = entry.properties.values
  if (typeof values !== 'object' || values === null) return undefined
  // A protected date is placed by its clear hint (a date too).
  return cellClearValue((values as Record<string, unknown>)[propertyName])
}

function formatCellLabel(date: Date, entryCount: number): string {
  const dateLabel = formatUtcDate(date, 'EEEE d MMMM yyyy')
  if (entryCount === 0) {
    return i18n.t('databaseLayouts:calendar.grid.cellLabelEmpty', { date: dateLabel })
  }
  return i18n.t('databaseLayouts:calendar.grid.cellLabel', { date: dateLabel, count: entryCount })
}
