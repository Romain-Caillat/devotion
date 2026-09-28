import { useEffect, useId, useMemo, useRef, useState } from 'react'
import { isValid, parseISO } from 'date-fns'
import { CalendarDays, Plus } from 'lucide-react'
import { useTranslation } from 'react-i18next'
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
import { EntryMenu } from './EntryMenu'
import { ItemMenuItem } from '@/components/ui/item-menu'
import type { EntryActions } from './useEntryActions'
import { cellClearValue } from '@/lib/crypto/protect'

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
   * read-only surfaces: the entry menu has no "Move to another day".
   */
  onReschedule?: (entryId: string, newIso: string) => void
  /** Per-row gate on top of `onReschedule` (e.g. one read-only source). */
  canReschedule?: (entry: Block) => boolean
  /** The view's entry menu (Open, Duplicate, Delete); none when omitted. */
  actions?: EntryActions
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
 * A press-and-hold on a row (or a right-click, Shift+F10) opens the
 * shared entry menu. Dragging a chip across a grid has no equivalent in
 * a list, so on a writable surface that menu also offers "Move to
 * another day": a small sheet with the phone's date picker.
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
  createLabel,
  emptyLabel,
  onReschedule,
  canReschedule,
  actions,
}: EntryAgendaProps) {
  const { t } = useTranslation(['databaseLayouts', 'common'])
  const [moving, setMoving] = useState<MoveTarget | null>(null)

  const groups = useMemo(() => {
    const dated: { entry: Block; day: Date; dayKey: string }[] = []
    const start = rangeStart.getTime()
    const end = rangeEnd.getTime()
    for (const entry of entries) {
      const values = entry.properties.values
      const raw = cellClearValue(
        typeof values === 'object' && values !== null
          ? (values as Record<string, unknown>)[dateAxisProperty.name]
          : undefined,
      )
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
          {createLabel ?? t('shared.newEntry')}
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
                {isToday && <span className="sr-only">{t('agenda.todaySuffix')}</span>}
              </h3>
              <ul role="list" className="flex flex-col gap-1.5">
                {items.map((item) => (
                  <AgendaRow
                    key={item.entry.id}
                    entry={item.entry}
                    schema={schema}
                    dateAxisProperty={dateAxisProperty}
                    onOpen={onOpen}
                    actions={actions}
                    onMove={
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
 * The sheet "Move to another day" opens: the entry's current day in the phone's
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
  const { t } = useTranslation(['databaseLayouts', 'common'])
  const inputId = useId()
  const [dayKey, setDayKey] = useState('')
  useEffect(() => {
    if (target) setDayKey(target.dayKey)
  }, [target])
  const title = target ? blockTitle(target.entry, t('common:untitled')) : ''
  const changed = target !== null && DAY_KEY.test(dayKey) && dayKey !== target.dayKey
  return (
    <Dialog open={target !== null} onOpenChange={(open) => !open && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{t('agenda.move.title', { title })}</DialogTitle>
          <DialogDescription>{t('agenda.move.description')}</DialogDescription>
        </DialogHeader>
        <form
          className="flex flex-col gap-3"
          onSubmit={(e) => {
            e.preventDefault()
            if (target && changed) onMove(target.entry.id, dayKey)
          }}
        >
          <label htmlFor={inputId} className="text-sm font-medium text-foreground">
            {t('agenda.move.newDay')}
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
              {t('common:actions.cancel')}
            </button>
            <button
              type="submit"
              disabled={!changed}
              className="min-h-11 rounded-md bg-primary px-4 text-sm font-medium text-primary-foreground hover:bg-primary/90 focus:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-50"
            >
              {t('agenda.move.confirm')}
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  )
}

function AgendaRow({
  entry,
  schema,
  dateAxisProperty,
  onOpen,
  actions,
  onMove,
}: {
  entry: Block
  schema: Property[]
  dateAxisProperty: Property
  onOpen: (entryId: string) => void
  actions?: EntryActions
  /** Omitted when the entry cannot be moved: no "Move to another day". */
  onMove?: () => void
}) {
  const { t } = useTranslation(['databaseLayouts', 'common'])
  const title = blockTitle(entry, t('common:untitled'))
  const previews = pickPreviews(entry, schema, { excludeProperty: dateAxisProperty, cap: 2 })
  // An optimistic placeholder has no page to open yet.
  const pending = entry.id.startsWith('tmp-')
  // The move sheet takes focus when it opens: the menu must not hand it
  // back to the row on its way out.
  const moveChosen = useRef(false)
  const row = (
    <button
      type="button"
      disabled={pending}
      onClick={() => onOpen(entry.id)}
      className="flex min-h-11 w-full flex-col gap-1 rounded-md border border-border bg-background px-3 py-2 text-left text-sm shadow-sm hover:bg-muted focus:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-60"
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
                ariaLabel={t('shared.previewLabel', { name: property.name })}
                variant="card"
              />
            </span>
          ))}
        </span>
      )}
    </button>
  )
  // Nothing to offer (a read-only database, no actions): no menu at all,
  // so the browser keeps its own and nothing can open an empty one.
  if (pending || (!actions && !onMove)) return <li className="list-none">{row}</li>
  return (
    <li className="list-none">
      <EntryMenu
        entry={entry}
        {...actions}
        finalFocus={() => {
          const back = !moveChosen.current
          moveChosen.current = false
          return back
        }}
        render={row}
      >
        {onMove && (
          <ItemMenuItem
            onClick={() => {
              moveChosen.current = true
              onMove()
            }}
          >
            <CalendarDays aria-hidden />
            {t('agenda.moveToAnotherDay')}
          </ItemMenuItem>
        )}
      </EntryMenu>
    </li>
  )
}
