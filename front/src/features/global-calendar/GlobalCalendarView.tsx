import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useNavigate } from 'react-router'
import { toast } from 'sonner'
import { Calendar as CalendarIcon, ChevronLeft, ChevronRight } from 'lucide-react'
import {
  createEntry,
  listGlobalQuerySources,
  queryAcrossDatabases,
  updateEntryValues,
  type GlobalMatch,
  type GlobalQueryResult,
  type GlobalQuerySource,
} from '@/lib/api'
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription'
import { useDebouncedEffect } from '@/lib/useDebouncedEffect'
import {
  OPTION_COLORS,
  type Block,
  type Property,
  type SelectOption,
  type SemanticTag,
} from '@/lib/types'
import { errorMessage } from '@/lib/utils'
import { useIsMobile } from '@/hooks/use-is-mobile'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { CalendarGrid } from '@/features/database/CalendarGrid'
import { EntryAgenda } from '@/features/database/EntryAgenda'
import { OPTION_COLOR_CLASSES } from '@/features/database/optionColors'
import {
  formatUtcDate,
  formatUtcDayKey,
  isSameUtcMonth,
  utcAddDays,
  utcAddMonths,
  utcStartOfCurrentMonth,
  utcStartOfMonth,
  utcStartOfWeekMonday,
} from '@/features/database/calendarDate'

/** The dates the global calendar shows: deadlines and events. */
export const CALENDAR_TAGS: SemanticTag[] = ['is-deadline', 'is-event']

/** Synthetic properties of the rows handed to the shared grid/agenda. */
const DATE_KEY = 'Date'
const SOURCE_KEY = 'Database'
const DATE_PROPERTY: Property = { name: DATE_KEY, type: 'date' }
/** Chip colours cycle through these, one per source database. */
const SOURCE_COLORS = OPTION_COLORS.filter((c) => c !== 'gray')
/** The grid shows six weeks from the Monday on or before the 1st. */
const GRID_DAYS = 42

interface GlobalCalendarViewProps {
  /** Pushes a freshly created entry into the layout's page list. */
  onEntryCreated?: (entry: Block) => void
}

interface CreateTarget {
  databaseId: string
  databaseTitle: string
  property: string
}

/**
 * global-query/build-global-calendar — one page with every deadline and
 * event of every database the user can read, one colour per database.
 * A click on an entry opens it; a click on an empty day asks which
 * database (and which date column) the new entry goes to. New and
 * changed entries show up live.
 *
 * It reuses the database calendar's month grid and phone agenda: each
 * matched date becomes a row carrying two synthetic columns, its date
 * and its database as a Select option, so the grid's colour-by-Select
 * gives one colour per source for free.
 */
export function GlobalCalendarView({ onEntryCreated }: GlobalCalendarViewProps) {
  const navigate = useNavigate()
  const isMobile = useIsMobile()
  const [month, setMonth] = useState<Date>(() => utcStartOfCurrentMonth())
  const [result, setResult] = useState<GlobalQueryResult | null>(null)
  const [sources, setSources] = useState<GlobalQuerySource[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [choosingFor, setChoosingFor] = useState<Date | null>(null)
  const [creating, setCreating] = useState(false)

  const mountedRef = useRef(true)
  useEffect(() => {
    mountedRef.current = true
    return () => {
      mountedRef.current = false
    }
  }, [])

  // The phone agenda lists the month; the grid also shows the leading
  // and trailing days of the neighbouring months.
  const range = useMemo(() => {
    if (isMobile) return { from: month, to: utcAddMonths(month, 1) }
    const from = utcStartOfWeekMonday(utcStartOfMonth(month))
    return { from, to: utcAddDays(from, GRID_DAYS) }
  }, [isMobile, month])

  // Newest request wins.
  const querySeq = useRef(0)
  const refetch = useCallback(async () => {
    const seq = ++querySeq.current
    try {
      const r = await queryAcrossDatabases({
        tags: CALENDAR_TAGS,
        conditions: [
          { kind: 'date', op: 'gte', value: wireDate(range.from) },
          { kind: 'date', op: 'lt', value: wireDate(range.to) },
        ],
      })
      if (!mountedRef.current || seq !== querySeq.current) return
      setResult(r)
      setError(null)
    } catch (err) {
      if (!mountedRef.current || seq !== querySeq.current) return
      setError(errorMessage(err, 'Failed to load the calendar'))
    }
  }, [range])

  const sourcesSeq = useRef(0)
  const refetchSources = useCallback(async () => {
    const seq = ++sourcesSeq.current
    try {
      const list = await listGlobalQuerySources(CALENDAR_TAGS)
      if (!mountedRef.current || seq !== sourcesSeq.current) return
      setSources(list)
    } catch (err) {
      if (!mountedRef.current || seq !== sourcesSeq.current) return
      setError(errorMessage(err, 'Failed to load the calendar'))
    }
  }, [])

  useDebouncedEffect(() => void refetch(), [refetch], 150)
  useEffect(() => {
    void refetchSources()
  }, [refetchSources])

  // Live: an entry written in any database, or a database whose
  // columns, title or trash state changed.
  const pendingLive = useRef<{ query: boolean; sources: boolean }>({ query: false, sources: false })
  const [liveTick, setLiveTick] = useState(0)
  useBlockChangeSubscription(
    useCallback((event) => {
      if (event.blockType === 'collection') {
        pendingLive.current = { query: true, sources: true }
      } else if (event.blockType === 'page' && event.collectionId) {
        pendingLive.current.query = true
      } else {
        return
      }
      setLiveTick((t) => t + 1)
    }, []),
  )
  useDebouncedEffect(
    () => {
      const pending = pendingLive.current
      pendingLive.current = { query: false, sources: false }
      if (pending.query) void refetch()
      if (pending.sources) void refetchSources()
    },
    [liveTick],
    200,
  )

  const view = useMemo(() => buildRows(result, sources), [result, sources])

  const targets: CreateTarget[] = useMemo(
    () =>
      (sources ?? [])
        .filter((s) => s.canWrite)
        .flatMap((s) =>
          s.properties
            .filter((p) => p.type === 'date')
            .map((p) => ({
              databaseId: s.id,
              databaseTitle: s.title || 'Untitled database',
              property: p.name,
            })),
        ),
    [sources],
  )

  const openEntry = (rowId: string) => {
    const entryId = view.entryOf.get(rowId)?.entryId
    if (entryId) navigate(`/page/${entryId}`)
  }

  // Phone agenda: a long press moves a date to another day, only in a
  // database the user can write to.
  const writable = useMemo(
    () => new Set((sources ?? []).filter((s) => s.canWrite).map((s) => s.id)),
    [sources],
  )
  const canReschedule = (row: Block) => {
    const origin = view.entryOf.get(row.id)
    return origin !== undefined && writable.has(origin.databaseId)
  }
  const reschedule = async (rowId: string, newIso: string) => {
    const origin = view.entryOf.get(rowId)
    if (!origin || !writable.has(origin.databaseId)) return
    try {
      await updateEntryValues(origin.entryId, { [origin.property]: newIso })
      if (!mountedRef.current) return
      toast.success(`Moved to ${formatUtcDate(new Date(newIso), 'd MMMM yyyy')}`)
      void refetch()
    } catch (err) {
      toast.error(errorMessage(err, 'Failed to reschedule entry'))
    }
  }

  const askWhereToCreate = (day: Date) => {
    if (targets.length === 0) {
      toast.info('None of the databases on this calendar lets you add entries.')
      return
    }
    setChoosingFor(day)
  }

  const create = async (target: CreateTarget) => {
    if (!choosingFor || creating) return
    const day = choosingFor
    const iso = `${formatUtcDayKey(day)}T00:00:00Z`
    setCreating(true)
    try {
      const created = await createEntry(target.databaseId, {
        values: { [target.property]: iso },
      })
      if (!mountedRef.current) return
      setChoosingFor(null)
      onEntryCreated?.(created)
      navigate(`/page/${created.id}`)
    } catch (err) {
      toast.error(errorMessage(err, 'Failed to create entry'))
    } finally {
      if (mountedRef.current) setCreating(false)
    }
  }

  const loading = result === null || sources === null
  const noSource = sources !== null && sources.length === 0

  return (
    <div className="flex flex-1 flex-col overflow-auto px-4 py-6 md:px-12 md:py-8">
      <div className="mx-auto flex w-full max-w-[1440px] flex-col">
        <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
          <h1 className="text-2xl font-semibold text-foreground">Calendar</h1>
          <div className="flex items-center gap-1">
            <button
              type="button"
              onClick={() => setMonth(utcStartOfCurrentMonth())}
              className="rounded border border-border bg-background px-2.5 py-1 pointer-coarse:min-h-11 pointer-coarse:min-w-11 text-xs font-medium text-foreground hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
            >
              Today
            </button>
            <button
              type="button"
              onClick={() => setMonth((m) => utcAddMonths(m, -1))}
              aria-label="Previous month"
              className="rounded border border-border bg-background p-1.5 pointer-coarse:min-h-11 pointer-coarse:min-w-11 text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring"
            >
              <ChevronLeft className="h-4 w-4" aria-hidden />
            </button>
            <button
              type="button"
              onClick={() => setMonth((m) => utcAddMonths(m, 1))}
              aria-label="Next month"
              className="rounded border border-border bg-background p-1.5 pointer-coarse:min-h-11 pointer-coarse:min-w-11 text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring"
            >
              <ChevronRight className="h-4 w-4" aria-hidden />
            </button>
          </div>
        </div>

        <div className="mb-3 flex flex-wrap items-baseline gap-x-4 gap-y-2">
          <h2 className="text-lg font-semibold capitalize text-foreground">
            {formatUtcDate(month, 'LLLL yyyy')}
          </h2>
          {view.legend.length > 0 && (
            <ul aria-label="Databases" className="flex flex-wrap gap-1.5">
              {view.legend.map((o) => (
                <li
                  key={o.id}
                  className={`rounded px-1.5 py-0.5 text-xs ${
                    o.color ? OPTION_COLOR_CLASSES[o.color] : ''
                  }`}
                >
                  {o.name}
                </li>
              ))}
            </ul>
          )}
        </div>

        {result?.truncated && (
          <p role="status" className="mb-3 text-xs text-muted-foreground">
            Too many dates this month: only the first ones are shown.
          </p>
        )}

        {error && (
          <div
            role="alert"
            className="mb-3 flex items-center justify-between gap-3 rounded border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-destructive"
          >
            <span>{error}</span>
            <button
              type="button"
              onClick={() => {
                setError(null)
                void refetch()
                void refetchSources()
              }}
              className="rounded-md border border-destructive/40 px-2 py-1 text-xs text-destructive hover:bg-destructive/20 focus:outline-none focus:ring-2 focus:ring-ring"
            >
              Retry
            </button>
          </div>
        )}

        {noSource ? (
          <div className="mt-4 flex flex-col items-center justify-center gap-3 rounded border border-dashed border-border px-6 py-10 text-center">
            <CalendarIcon size={32} aria-hidden className="text-muted-foreground" />
            <p className="text-sm font-medium text-foreground">No database is on the calendar yet</p>
            <p className="max-w-md text-xs text-muted-foreground">
              To show a database here, edit one of its date columns and mark it as a deadline or
              an event.
            </p>
          </div>
        ) : loading && !error ? (
          <p role="status" aria-busy="true" className="py-10 text-center text-sm text-muted-foreground">
            Loading the calendar…
          </p>
        ) : isMobile ? (
          <EntryAgenda
            entries={view.rows}
            dateAxisProperty={DATE_PROPERTY}
            schema={view.schema}
            rangeStart={range.from}
            rangeEnd={range.to}
            bucket={dayBucket}
            todayKey={formatUtcDayKey(localToday())}
            onOpen={openEntry}
            onCreate={targets.length > 0 ? () => askWhereToCreate(defaultCreateDay(month)) : undefined}
            createLabel={`New entry on ${formatUtcDate(defaultCreateDay(month), 'd MMMM')}`}
            emptyLabel="Nothing this month"
            onReschedule={(rowId, newIso) => void reschedule(rowId, newIso)}
            canReschedule={canReschedule}
          />
        ) : (
          <CalendarGrid
            entries={view.rows}
            dateAxisProperty={DATE_PROPERTY}
            schema={view.schema}
            currentMonth={month}
            onCellClick={askWhereToCreate}
            onChipClick={openEntry}
            onMonthChange={(direction) => setMonth((m) => utcAddMonths(m, direction))}
          />
        )}
      </div>

      <Dialog open={choosingFor !== null} onOpenChange={(open) => !open && setChoosingFor(null)}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>
              New entry on {choosingFor ? formatUtcDate(choosingFor, 'd MMMM yyyy') : ''}
            </DialogTitle>
            <DialogDescription>Choose where to add it.</DialogDescription>
          </DialogHeader>
          <ul className="flex flex-col gap-1.5">
            {targets.map((t) => (
              <li key={`${t.databaseId}:${t.property}`}>
                <button
                  type="button"
                  disabled={creating}
                  onClick={() => void create(t)}
                  className="flex min-h-11 w-full items-center justify-between gap-3 rounded-md border border-border px-3 py-2 text-left text-sm hover:bg-muted focus:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-60"
                >
                  <span className="font-medium text-foreground">{t.databaseTitle}</span>
                  <span className="text-xs text-muted-foreground">{t.property}</span>
                </button>
              </li>
            ))}
          </ul>
        </DialogContent>
      </Dialog>
    </div>
  )
}

interface RowOrigin {
  entryId: string
  databaseId: string
  property: string
}

interface CalendarRows {
  rows: Block[]
  schema: Property[]
  legend: SelectOption[]
  /** Row id → its entry and date column (an entry has one row per dated column). */
  entryOf: Map<string, RowOrigin>
}

/** One row per (entry, date column), whatever tags that column carries. */
function buildRows(
  result: GlobalQueryResult | null,
  sources: GlobalQuerySource[] | null,
): CalendarRows {
  // Every database of the answer or of the source list gets a stable
  // colour: sorted by id, cycling through the palette.
  const titles = new Map<string, string>()
  for (const s of sources ?? []) titles.set(s.id, s.title)
  for (const d of result?.databases ?? []) titles.set(d.id, d.title)
  const ids = [...titles.keys()].sort()
  const usedNames = new Map<string, number>()
  const optionOf = new Map<string, SelectOption>()
  ids.forEach((id, i) => {
    const base = titles.get(id) || 'Untitled database'
    // The grid matches options by name: two databases with the same
    // title must still get two colours.
    const n = (usedNames.get(base) ?? 0) + 1
    usedNames.set(base, n)
    optionOf.set(id, {
      id,
      name: n === 1 ? base : `${base} (${n})`,
      color: SOURCE_COLORS[i % SOURCE_COLORS.length],
    })
  })

  const rows: Block[] = []
  const entryOf = new Map<string, RowOrigin>()
  for (const m of result?.matches ?? []) {
    if (!m.valueDate) continue
    const rowId = rowIdOf(m)
    if (entryOf.has(rowId)) continue
    const option = optionOf.get(m.databaseId)
    if (!option) continue
    entryOf.set(rowId, { entryId: m.entryId, databaseId: m.databaseId, property: m.property })
    rows.push({
      id: rowId,
      type: 'page',
      parentId: m.databaseId,
      sortOrder: rows.length,
      version: 0,
      properties: {
        title: m.entryTitle,
        values: { [DATE_KEY]: m.valueDate, [SOURCE_KEY]: option.name },
      },
      encryptionTier: 4,
      alive: true,
      createdBy: null,
      updatedBy: null,
      createdAt: m.valueDate,
      updatedAt: m.valueDate,
    })
  }
  const options = ids.map((id) => optionOf.get(id)!)
  return {
    rows,
    schema: [DATE_PROPERTY, { name: SOURCE_KEY, type: 'select', options }],
    legend: options,
    entryOf,
  }
}

/** Whole-second UTC instant, the storage convention of Date values. */
function wireDate(d: Date): string {
  return d.toISOString().replace(/\.\d{3}Z$/, 'Z')
}

function rowIdOf(m: GlobalMatch): string {
  return `${m.entryId}:${m.property}`
}

function dayBucket(day: Date) {
  return { key: formatUtcDayKey(day), label: formatUtcDate(day, 'EEEE d MMMM') }
}

function localToday(): Date {
  const now = new Date()
  return new Date(Date.UTC(now.getFullYear(), now.getMonth(), now.getDate()))
}

function defaultCreateDay(month: Date): Date {
  const today = localToday()
  return isSameUtcMonth(today, month) ? today : utcStartOfMonth(month)
}
