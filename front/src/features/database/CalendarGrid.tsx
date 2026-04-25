import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react'
import { format, isValid, parseISO } from 'date-fns'
import { fr } from 'date-fns/locale'
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from '@/components/ui/popover'
import { blockTitle } from '@/lib/utils'
import type { Block, Property } from '@/lib/types'
import {
  formatUtcDate,
  formatUtcDayKey,
  isSameUtcMonth,
  utcAddDays,
  utcStartOfMonth,
  utcStartOfWeekMonday,
} from './calendarDate'

interface CalendarGridProps {
  entries: Block[]
  dateAxisProperty: Property
  /** First day of the visible month (any time on that day). */
  currentMonth: Date
  /**
   * Override "today" — used by tests with `vi.setSystemTime`. Defaults
   * to `new Date()`.
   */
  today?: Date
  onCellClick: (date: Date) => void
  onChipClick: (entryId: string) => void
  /**
   * PageUp / PageDown navigation: PageUp jumps to the previous month,
   * PageDown to the next. The grid itself does not own the visible
   * month, so the parent owns the state mutation.
   */
  onMonthChange?: (direction: -1 | 1) => void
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

export function CalendarGrid({
  entries,
  dateAxisProperty,
  currentMonth,
  today,
  onCellClick,
  onChipClick,
  onMonthChange,
}: CalendarGridProps) {
  const todayDate = today ?? new Date()
  const todayKey = formatUtcDayKey(todayDate)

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
        // Activating an empty cell creates an entry; activating a cell
        // with chips is a no-op (each chip is its own tab stop).
        if ((entriesByDay.get(formatUtcDayKey(date)) ?? []).length === 0) {
          onCellClick(date)
        }
        break
    }
  }

  // Build weekday header from a fixed Monday-first sequence so the
  // labels stay aligned even though the grid math is UTC. We build a
  // synthetic local-time Monday and step through the week, formatting
  // with `date-fns` + the `fr` locale to get "lu", "ma", "me", ...
  const weekdayLabels = useMemo(() => {
    // 2026-01-05 is a Monday in any timezone (mid-day to avoid DST
    // edge cases). Use it purely as a label generator, not stored.
    const seed = new Date(2026, 0, 5, 12, 0, 0)
    return Array.from({ length: 7 }, (_, i) => {
      const d = new Date(seed)
      d.setDate(seed.getDate() + i)
      return format(d, 'EEEEEE', { locale: fr })
    })
  }, [])

  return (
    <div
      role="grid"
      aria-label={`Calendar for ${formatUtcDate(currentMonth, 'LLLL yyyy')}`}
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
                dayEntries.length - MAX_VISIBLE_CHIPS,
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
                  tabIndex={isFocused ? 0 : -1}
                  aria-label={ariaLabel}
                  aria-current={isToday ? 'date' : undefined}
                  onClick={(e) => {
                    setFocusedKey(key)
                    // Only fire create-on-empty if the click landed on
                    // the cell itself, not on a nested chip / popover.
                    if (e.target !== e.currentTarget) return
                    if (dayEntries.length === 0) onCellClick(date)
                  }}
                  onFocus={() => setFocusedKey(key)}
                  onKeyDown={handleCellKeyDown(date)}
                  className={[
                    'flex min-h-[88px] flex-col items-stretch gap-1 border border-transparent border-b border-r border-border p-1.5 text-left cursor-pointer',
                    'focus:outline-none focus:ring-2 focus:ring-ring focus:z-10',
                    isCurrentMonth ? 'bg-background' : 'bg-muted/20',
                    isToday
                      ? 'ring-2 ring-primary ring-inset font-semibold text-primary'
                      : '',
                    'hover:bg-muted/40',
                  ].join(' ')}
                >
                  <span
                    className={`text-xs ${
                      isCurrentMonth
                        ? 'text-foreground'
                        : 'text-muted-foreground/60'
                    } ${isToday ? 'text-primary' : ''}`}
                  >
                    {date.getUTCDate()}
                  </span>

                  <div
                    className="flex flex-col gap-0.5"
                    onClick={(e) => e.stopPropagation()}
                  >
                    {dayEntries.slice(0, MAX_VISIBLE_CHIPS).map((entry) => (
                      <EntryChip
                        key={entry.id}
                        entry={entry}
                        onClick={onChipClick}
                      />
                    ))}
                    {overflowCount > 0 && (
                      <OverflowPill
                        entries={dayEntries.slice(MAX_VISIBLE_CHIPS)}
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
  onClick: (entryId: string) => void
}

function EntryChip({ entry, onClick }: EntryChipProps) {
  const title = blockTitle(entry, 'Untitled')
  return (
    <button
      type="button"
      onClick={(e) => {
        // The parent gridcell also handles clicks; stop propagation so
        // a chip-click never fires the cell's empty-cell-creation path.
        e.stopPropagation()
        onClick(entry.id)
      }}
      onKeyDown={(e) => {
        // Same stop — Enter/Space on a chip activates the chip, not
        // the gridcell's keydown handler.
        if (e.key === 'Enter' || e.key === ' ') {
          e.stopPropagation()
        }
      }}
      className="truncate rounded bg-primary/10 px-1.5 py-0.5 text-left text-[11px] text-primary hover:bg-primary/20 focus:outline-none focus:ring-1 focus:ring-ring"
      aria-label={`Open ${title}`}
    >
      {title}
    </button>
  )
}

interface OverflowPillProps {
  entries: Block[]
  date: Date
  onChipClick: (entryId: string) => void
}

function OverflowPill({ entries, date, onChipClick }: OverflowPillProps) {
  const [open, setOpen] = useState(false)
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        type="button"
        onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          if (e.key === 'Enter' || e.key === ' ') e.stopPropagation()
        }}
        className="rounded bg-muted px-1.5 py-0.5 text-left text-[11px] text-muted-foreground hover:bg-muted-foreground/10 focus:outline-none focus:ring-1 focus:ring-ring"
        aria-label={`Show ${entries.length} more on ${formatUtcDate(date, 'd MMM yyyy')}`}
      >
        + {entries.length} more
      </PopoverTrigger>
      <PopoverContent
        align="start"
        sideOffset={4}
        className="w-56 p-2"
      >
        <p className="mb-2 text-[11px] text-muted-foreground">
          {formatUtcDate(date, 'd MMMM yyyy')}
        </p>
        <div className="flex flex-col gap-1">
          {entries.map((entry) => (
            <button
              key={entry.id}
              type="button"
              onClick={() => {
                setOpen(false)
                onChipClick(entry.id)
              }}
              className="truncate rounded px-1.5 py-1 text-left text-xs hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
            >
              {blockTitle(entry, 'Untitled')}
            </button>
          ))}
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
  return (values as Record<string, unknown>)[propertyName]
}

function formatCellLabel(date: Date, entryCount: number): string {
  const dateLabel = formatUtcDate(date, 'EEEE d MMMM yyyy')
  if (entryCount === 0) return `${dateLabel}, no entries`
  if (entryCount === 1) return `${dateLabel}, 1 entry`
  return `${dateLabel}, ${entryCount} entries`
}
