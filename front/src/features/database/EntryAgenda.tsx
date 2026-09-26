import { useEffect, useId, useMemo, useRef, useState } from 'react'
import { isValid, parseISO } from 'date-fns'
import { Plus } from 'lucide-react'
import type { Block, Property } from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { CellRenderer } from './cells'
import { pickPreviews } from './cardPreviews'
import { formatUtcDayKey } from './calendarDate'

/**
 * How long a finger rests on an agenda row before the "move to another
 * day" sheet opens. Longer than the drag lift delay: this is a menu
 * gesture, and a slow tap must still open the page.
 */
export const AGENDA_LONG_PRESS_MS = 500
/** A finger that moves farther than this is scrolling, not pressing. */
const LONG_PRESS_TOLERANCE_PX = 8

export interface AgendaBucket {
  /** Stable key of the period an entry falls in (a day, a week…). */
  key: string
  /** Heading shown above the period's entries. */
  label: string
}

interface EntryAgendaProps {
  entries: Block[]
  dateAxisProperty: Property
  schema: Property[]
  /** First instant shown (inclusive), UTC. */
  rangeStart: Date
  /** First instant no longer shown (exclusive), UTC. */
  rangeEnd: Date
  /** Maps an entry's date (UTC midnight of its day) to its period. */
  bucket: (day: Date) => AgendaBucket
  /** Key of the period holding today, highlighted in the list. */
  todayKey?: string
  onOpen: (entryId: string) => void
  /** Omitted on read-only surfaces: no create button. */
  onCreate?: () => void
  createLabel?: string
  emptyLabel: string
  /**
   * Moves an entry to another day, `newIso` being that day's UTC
   * midnight (the convention of the desktop grid's drop). Omitted on
   * read-only surfaces: a long press does nothing.
   */
  onReschedule?: (entryId: string, newIso: string) => void
  /** Per-row gate on top of `onReschedule` (e.g. one read-only source). */
  canReschedule?: (entry: Block) => boolean
}

interface MoveTarget {
  entry: Block
  dayKey: string
}

const NOOP = () => {}

/**
 * `platform/adapt-mobile-layout` — the Calendar and Timeline views on a
 * phone.
 *
 * A month grid or a horizontal time axis squeezed to 375px leaves day
 * cells and bars too small to read or tap. On a phone both views list
 * their entries instead, in date order under a heading per period (a
 * day for the calendar, the zoom unit for the timeline), each entry a
 * full-width row that opens its page. The period navigation above the
 * list stays the view's own, so phone and desktop show the same range.
 *
 * Dragging a chip across a grid has no equivalent in a list, so on a
 * writable surface a press-and-hold on a row opens a small sheet with
 * the phone's date picker to move the entry to another day.
 *
 * Dates are bucketed on their UTC day, like the desktop grids (entries
 * are stored as UTC midnight), so an entry never lands on a different
 * day here than it does on the month grid.
 */
export function EntryAgenda({
  entries,
  dateAxisProperty,
  schema,
  rangeStart,
  rangeEnd,
  bucket,
  todayKey,
  onOpen,
  onCreate,
  createLabel = 'New entry',
  emptyLabel,
  onReschedule,
  canReschedule,
}: EntryAgendaProps) {
  const [moving, setMoving] = useState<MoveTarget | null>(null)

  const groups = useMemo(() => {
    const dated: { entry: Block; day: Date; dayKey: string }[] = []
    const start = rangeStart.getTime()
    const end = rangeEnd.getTime()
    for (const entry of entries) {
      const values = entry.properties.values
      const raw =
        typeof values === 'object' && values !== null
          ? (values as Record<string, unknown>)[dateAxisProperty.name]
          : undefined
      if (typeof raw !== 'string' || !raw) continue
      const parsed = parseISO(raw)
      if (!isValid(parsed)) continue
      const day = new Date(
        Date.UTC(parsed.getUTCFullYear(), parsed.getUTCMonth(), parsed.getUTCDate()),
      )
      if (day.getTime() < start || day.getTime() >= end) continue
      dated.push({ entry, day, dayKey: formatUtcDayKey(day) })
    }
    // Date order; entries on the same day keep the view's own order
    // (its sorts), which `Array.prototype.sort` preserves (stable).
    dated.sort((a, b) => a.day.getTime() - b.day.getTime())
    const result: { bucket: AgendaBucket; items: MoveTarget[] }[] = []
    for (const { entry, day, dayKey } of dated) {
      const b = bucket(day)
      const last = result[result.length - 1]
      if (last && last.bucket.key === b.key) last.items.push({ entry, dayKey })
      else result.push({ bucket: b, items: [{ entry, dayKey }] })
    }
    return result
  }, [entries, dateAxisProperty.name, rangeStart, rangeEnd, bucket])

  return (
    // Bottom padding keeps the last row clear of the floating create button.
    <div className="flex flex-col gap-3 pb-20">
      {onCreate && (
        <button
          type="button"
          onClick={onCreate}
          className="flex min-h-11 items-center justify-center gap-1.5 rounded-md border border-dashed border-border text-sm text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          <Plus size={16} aria-hidden />
          {createLabel}
        </button>
      )}
      {groups.length === 0 ? (
        <p role="status" className="px-1 py-6 text-center text-sm text-muted-foreground">
          {emptyLabel}
        </p>
      ) : (
        groups.map(({ bucket: b, items }) => {
          const headingId = `agenda-${b.key}`
          const isToday = todayKey !== undefined && b.key === todayKey
          return (
            <section key={b.key} aria-labelledby={headingId} className="flex flex-col gap-1.5">
              <h3
                id={headingId}
                className={`sticky top-0 z-10 bg-background py-1 text-xs font-semibold uppercase tracking-wide ${
                  isToday ? 'text-primary' : 'text-muted-foreground'
                }`}
              >
                {b.label}
                {isToday && <span className="sr-only"> (today)</span>}
              </h3>
              <ul role="list" className="flex flex-col gap-1.5">
                {items.map((item) => (
                  <AgendaRow
                    key={item.entry.id}
                    entry={item.entry}
                    schema={schema}
                    dateAxisProperty={dateAxisProperty}
                    onOpen={onOpen}
                    onLongPress={
                      onReschedule && (canReschedule?.(item.entry) ?? true)
                        ? () => setMoving(item)
                        : undefined
                    }
                  />
                ))}
              </ul>
            </section>
          )
        })
      )}
      {onReschedule && (
        <MoveToDaySheet
          target={moving}
          onClose={() => setMoving(null)}
          onMove={(entryId, dayKey) => {
            setMoving(null)
            onReschedule(entryId, `${dayKey}T00:00:00Z`)
          }}
        />
      )}
    </div>
  )
}

const DAY_KEY = /^\d{4}-\d{2}-\d{2}$/

/**
 * The sheet a long press opens: the entry's current day in the phone's
 * own date picker, and a button to move the entry there.
 */
function MoveToDaySheet({
  target,
  onClose,
  onMove,
}: {
  target: MoveTarget | null
  onClose: () => void
  onMove: (entryId: string, dayKey: string) => void
}) {
  const inputId = useId()
  const [dayKey, setDayKey] = useState('')
  useEffect(() => {
    if (target) setDayKey(target.dayKey)
  }, [target])
  const title = target ? blockTitle(target.entry, 'Untitled') : ''
  const changed = target !== null && DAY_KEY.test(dayKey) && dayKey !== target.dayKey
  return (
    <Dialog open={target !== null} onOpenChange={(open) => !open && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Move {title}</DialogTitle>
          <DialogDescription>Pick the day this entry moves to.</DialogDescription>
        </DialogHeader>
        <form
          className="flex flex-col gap-3"
          onSubmit={(e) => {
            e.preventDefault()
            if (target && changed) onMove(target.entry.id, dayKey)
          }}
        >
          <label htmlFor={inputId} className="text-sm font-medium text-foreground">
            New day
          </label>
          <input
            id={inputId}
            type="date"
            required
            value={dayKey}
            onChange={(e) => setDayKey(e.target.value)}
            className="min-h-11 rounded-md border border-border bg-background px-3 text-base text-foreground focus:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          />
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={onClose}
              className="min-h-11 rounded-md border border-border px-4 text-sm text-foreground hover:bg-muted focus:outline-none focus-visible:ring-2 focus-visible:ring-ring"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={!changed}
              className="min-h-11 rounded-md bg-primary px-4 text-sm font-medium text-primary-foreground hover:bg-primary/90 focus:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-50"
            >
              Move
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  )
}

/**
 * Press-and-hold on a row. Moving the finger (a scroll) or lifting it
 * early cancels; once the hold fires, the click that follows the lift
 * is swallowed so the row does not also open its page. The context-menu
 * event (Android's own long press, the keyboard Menu key, a right
 * click) opens it too.
 */
function useLongPress(onLongPress: (() => void) | undefined) {
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null)
  const origin = useRef<{ x: number; y: number } | null>(null)
  // Set while a finger that triggered the hold is still down.
  const swallowNextClick = useRef(false)
  const cancel = () => {
    if (timer.current) clearTimeout(timer.current)
    timer.current = null
    origin.current = null
  }
  useEffect(() => cancel, [])
  if (!onLongPress) return { handlers: {}, swallowClick: () => false }
  const fire = () => {
    // A finger still resting on the row lifts after the sheet opens.
    swallowNextClick.current = origin.current !== null
    cancel()
    onLongPress()
  }
  return {
    handlers: {
      onPointerDown: (e: React.PointerEvent) => {
        // Primary button or a finger only (a right click is the context menu).
        if (e.button > 0) return
        swallowNextClick.current = false
        origin.current = { x: e.clientX, y: e.clientY }
        if (timer.current) clearTimeout(timer.current)
        timer.current = setTimeout(fire, AGENDA_LONG_PRESS_MS)
      },
      onPointerMove: (e: React.PointerEvent) => {
        const o = origin.current
        if (!o) return
        if (Math.hypot(e.clientX - o.x, e.clientY - o.y) > LONG_PRESS_TOLERANCE_PX) cancel()
      },
      onPointerUp: cancel,
      onPointerCancel: cancel,
      onContextMenu: (e: React.MouseEvent) => {
        e.preventDefault()
        // The hold already fired for this press: nothing more to do.
        if (swallowNextClick.current && !timer.current) return
        fire()
      },
    },
    swallowClick: () => {
      if (!swallowNextClick.current) return false
      swallowNextClick.current = false
      return true
    },
  }
}

function AgendaRow({
  entry,
  schema,
  dateAxisProperty,
  onOpen,
  onLongPress,
}: {
  entry: Block
  schema: Property[]
  dateAxisProperty: Property
  onOpen: (entryId: string) => void
  /** Omitted when the entry cannot be moved: no press-and-hold. */
  onLongPress?: () => void
}) {
  const title = blockTitle(entry, 'Untitled')
  const previews = pickPreviews(entry, schema, { excludeProperty: dateAxisProperty, cap: 2 })
  // An optimistic placeholder has no page to open yet.
  const pending = entry.id.startsWith('tmp-')
  const movable = !pending && onLongPress !== undefined
  const longPress = useLongPress(movable ? onLongPress : undefined)
  return (
    <li className="list-none">
      <button
        type="button"
        disabled={pending}
        onClick={() => {
          if (longPress.swallowClick()) return
          onOpen(entry.id)
        }}
        {...longPress.handlers}
        className={`flex min-h-11 w-full flex-col gap-1 rounded-md border border-border bg-background px-3 py-2 text-left text-sm shadow-sm hover:bg-muted focus:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-60 ${
          movable ? 'select-none [-webkit-touch-callout:none]' : ''
        }`}
      >
        <span className="font-medium text-foreground">{title}</span>
        {previews.length > 0 && (
          <span className="flex flex-wrap gap-x-3 gap-y-0.5 text-xs text-muted-foreground">
            {previews.map(({ property, value }) => (
              <span key={property.name} className="min-w-0 truncate">
                <CellRenderer
                  property={property}
                  value={value}
                  onCommit={NOOP}
                  ariaLabel={`${property.name}: preview`}
                  variant="card"
                />
              </span>
            ))}
          </span>
        )}
      </button>
    </li>
  )
}
