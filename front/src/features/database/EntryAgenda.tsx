import { useMemo } from 'react'
import { isValid, parseISO } from 'date-fns'
import { Plus } from 'lucide-react'
import type { Block, Property } from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { CellRenderer } from './cells'
import { pickPreviews } from './cardPreviews'
import { formatUtcDayKey } from './calendarDate'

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
}: EntryAgendaProps) {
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
    const result: { bucket: AgendaBucket; entries: Block[] }[] = []
    for (const { entry, day } of dated) {
      const b = bucket(day)
      const last = result[result.length - 1]
      if (last && last.bucket.key === b.key) last.entries.push(entry)
      else result.push({ bucket: b, entries: [entry] })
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
        groups.map(({ bucket: b, entries: items }) => {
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
                {items.map((entry) => (
                  <AgendaRow
                    key={entry.id}
                    entry={entry}
                    schema={schema}
                    dateAxisProperty={dateAxisProperty}
                    onOpen={onOpen}
                  />
                ))}
              </ul>
            </section>
          )
        })
      )}
    </div>
  )
}

function AgendaRow({
  entry,
  schema,
  dateAxisProperty,
  onOpen,
}: {
  entry: Block
  schema: Property[]
  dateAxisProperty: Property
  onOpen: (entryId: string) => void
}) {
  const title = blockTitle(entry, 'Untitled')
  const previews = pickPreviews(entry, schema, { excludeProperty: dateAxisProperty, cap: 2 })
  // An optimistic placeholder has no page to open yet.
  const pending = entry.id.startsWith('tmp-')
  return (
    <li className="list-none">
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
