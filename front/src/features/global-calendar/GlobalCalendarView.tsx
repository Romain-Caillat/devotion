import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useNavigate } from 'react-router'
import { toast } from 'sonner'
import { Calendar as CalendarIcon, CalendarPlus, ChevronLeft, ChevronRight } from 'lucide-react'
import {
  createEntry,
  listExternalEvents,
  listGlobalQuerySources,
  queryAcrossDatabases,
  updateEntryValues,
  type ExternalEvent,
  type ExternalEvents,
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
import { useTranslation } from 'react-i18next'
import { useDocumentTitle } from '@/lib/documentTitle'
import { i18n } from '@/i18n'
import { formatDate, formatTime } from '@/lib/format'
import { layoutErrorMessage } from '@/features/database/layoutErrors'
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
import { ExternalCalendarsDialog } from './ExternalCalendarsDialog'

/** The dates the global calendar shows: deadlines and events. */
export const CALENDAR_TAGS: SemanticTag[] = ['is-deadline', 'is-event']

/** Synthetic properties of the rows handed to the shared grid/agenda. */
const DATE_KEY = 'Date'
/** Named in the language on screen: the agenda reads it out with each row. */
const sourceKey = () => i18n.t('globalCalendar:sourceColumn')
const DATE_PROPERTY: Property = { name: DATE_KEY, type: 'date' }
/** Chip colours cycle through these, one per source database. */
const SOURCE_COLORS = OPTION_COLORS.filter((c) => c !== 'gray')
/** The grid shows six weeks from the Monday on or before the 1st. */
const GRID_DAYS = 42
/** A multi-day all-day external event shows on this many days at most. */
const MAX_SPAN_DAYS = 62
const DAY_MS = 24 * 60 * 60 * 1000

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
  const { t, i18n: i18nInstance } = useTranslation(['globalCalendar', 'common', 'sidebar'])
  // The tab says what the sidebar says (owner's choice).
  useDocumentTitle(t('sidebar:nav.calendar'))
  const navigate = useNavigate()
  const isMobile = useIsMobile()
  const [month, setMonth] = useState<Date>(() => utcStartOfCurrentMonth())
  const [result, setResult] = useState<GlobalQueryResult | null>(null)
  const [sources, setSources] = useState<GlobalQuerySource[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [choosingFor, setChoosingFor] = useState<Date | null>(null)
  const [creating, setCreating] = useState(false)
  const [external, setExternal] = useState<ExternalEvents | null>(null)
  const [externalError, setExternalError] = useState<string | null>(null)
  const [managingExternal, setManagingExternal] = useState(false)
  const [showing, setShowing] = useState<ShownExternal | null>(null)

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
      setError(loadError(err))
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
      setError(loadError(err))
    }
  }, [])

  // External calendars never block the page: a failure is a note.
  const externalSeq = useRef(0)
  const refetchExternal = useCallback(async () => {
    const seq = ++externalSeq.current
    try {
      // A day of slack either side: timed events land on the reader's
      // local day, which may differ from their UTC day.
      const r = await listExternalEvents(
        wireDate(utcAddDays(range.from, -1)),
        wireDate(utcAddDays(range.to, 1)),
      )
      if (!mountedRef.current || seq !== externalSeq.current) return
      setExternal(r)
      setExternalError(null)
    } catch (err) {
      if (!mountedRef.current || seq !== externalSeq.current) return
      setExternalError(
        layoutErrorMessage(err, i18n.t('globalCalendar:errors.loadExternal'), 'globalCalendar'),
      )
    }
  }, [range])

  useDebouncedEffect(() => void refetch(), [refetch], 150)
  useDebouncedEffect(() => void refetchExternal(), [refetchExternal], 150)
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

  const view = useMemo(
    () => buildRows(result, sources, external),
    // The row titles carry text ("Untitled event"): rebuild on a language change.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [result, sources, external, i18nInstance.language],
  )

  const targets: CreateTarget[] = useMemo(
    () =>
      (sources ?? [])
        .filter((s) => s.canWrite)
        .flatMap((s) =>
          s.properties
            .filter((p) => p.type === 'date')
            .map((p) => ({
              databaseId: s.id,
              databaseTitle: s.title || t('common:untitledDatabase'),
              property: p.name,
            })),
        ),
    [sources, t],
  )

  const openEntry = (rowId: string) => {
    const shown = view.externalOf.get(rowId)
    if (shown) {
      setShowing(shown)
      return
    }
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
    return origin !== undefined && !origin.protected && writable.has(origin.databaseId)
  }
  const reschedule = async (rowId: string, newIso: string) => {
    const origin = view.entryOf.get(rowId)
    if (!origin || origin.protected || !writable.has(origin.databaseId)) return
    try {
      await updateEntryValues(origin.entryId, { [origin.property]: newIso })
      if (!mountedRef.current) return
      toast.success(t('movedTo', { date: formatUtcDate(new Date(newIso), 'd MMMM yyyy') }))
      void refetch()
    } catch (err) {
      toast.error(layoutErrorMessage(err, t('errors.reschedule'), 'globalCalendar'))
    }
  }

  const askWhereToCreate = (day: Date) => {
    if (targets.length === 0) {
      toast.info(t('noWritableDatabase'))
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
      toast.error(layoutErrorMessage(err, t('errors.create'), 'globalCalendar'))
    } finally {
      if (mountedRef.current) setCreating(false)
    }
  }

  const loading = result === null || sources === null
  const noSource =
    sources !== null && sources.length === 0 && (external?.calendars.length ?? 0) === 0

  return (
    <div className="flex flex-1 flex-col overflow-auto px-4 py-6 md:px-12 md:py-8">
      <div className="mx-auto flex w-full max-w-[1440px] flex-col">
        <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
          <h1 className="text-2xl font-semibold text-foreground">{t('title')}</h1>
          <div className="flex items-center gap-1">
            <button
              type="button"
              onClick={() => setManagingExternal(true)}
              className="mr-2 flex items-center gap-1.5 rounded border border-border bg-background px-2.5 py-1 pointer-coarse:min-h-11 text-xs font-medium text-foreground hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
            >
              <CalendarPlus className="h-4 w-4" aria-hidden />
              {t('externalButton')}
            </button>
            <button
              type="button"
              onClick={() => setMonth(utcStartOfCurrentMonth())}
              className="rounded border border-border bg-background px-2.5 py-1 pointer-coarse:min-h-11 pointer-coarse:min-w-11 text-xs font-medium text-foreground hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
            >
              {t('common:dates.today')}
            </button>
            <button
              type="button"
              onClick={() => setMonth((m) => utcAddMonths(m, -1))}
              aria-label={t('previousMonth')}
              className="rounded border border-border bg-background p-1.5 pointer-coarse:min-h-11 pointer-coarse:min-w-11 text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring"
            >
              <ChevronLeft className="h-4 w-4" aria-hidden />
            </button>
            <button
              type="button"
              onClick={() => setMonth((m) => utcAddMonths(m, 1))}
              aria-label={t('nextMonth')}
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
            <ul aria-label={t('legend')} className="flex flex-wrap gap-1.5">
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

        {externalError && (
          <p role="status" className="mb-3 text-xs text-destructive">
            {externalError}
          </p>
        )}

        {(result?.truncated || external?.truncated) && (
          <p role="status" className="mb-3 text-xs text-muted-foreground">
            {t('truncated')}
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
              {t('common:actions.retry')}
            </button>
          </div>
        )}

        {noSource ? (
          <div className="mt-4 flex flex-col items-center justify-center gap-3 rounded border border-dashed border-border px-6 py-10 text-center">
            <CalendarIcon size={32} aria-hidden className="text-muted-foreground" />
            <p className="text-sm font-medium text-foreground">{t('empty.title')}</p>
            <p className="max-w-md text-xs text-muted-foreground">{t('empty.hint')}</p>
          </div>
        ) : loading && !error ? (
          <p role="status" aria-busy="true" className="py-10 text-center text-sm text-muted-foreground">
            {t('loading')}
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
            createLabel={t('newEntryOn', { date: formatUtcDate(defaultCreateDay(month), 'd MMMM') })}
            emptyLabel={t('emptyMonth')}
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

      <ExternalCalendarsDialog
        open={managingExternal}
        onOpenChange={setManagingExternal}
        onChanged={() => void refetchExternal()}
      />

      <Dialog open={showing !== null} onOpenChange={(open) => !open && setShowing(null)}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>{showing?.event.title || t('untitledEvent')}</DialogTitle>
            <DialogDescription>
              {t('event.description', { calendar: showing?.calendarName ?? '' })}
            </DialogDescription>
          </DialogHeader>
          {showing && (
            <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1.5 text-sm">
              <dt className="text-muted-foreground">{t('event.when')}</dt>
              <dd className="text-foreground">{describeWhen(showing.event)}</dd>
              {showing.event.location && (
                <>
                  <dt className="text-muted-foreground">{t('event.where')}</dt>
                  <dd className="text-foreground">{showing.event.location}</dd>
                </>
              )}
            </dl>
          )}
        </DialogContent>
      </Dialog>

      <Dialog open={choosingFor !== null} onOpenChange={(open) => !open && setChoosingFor(null)}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>
              {t('newEntryOn', {
                date: choosingFor ? formatUtcDate(choosingFor, 'd MMMM yyyy') : '',
              })}
            </DialogTitle>
            <DialogDescription>{t('chooseTarget')}</DialogDescription>
          </DialogHeader>
          <ul className="flex flex-col gap-1.5">
            {targets.map((target) => (
              <li key={`${target.databaseId}:${target.property}`}>
                <button
                  type="button"
                  disabled={creating}
                  onClick={() => void create(target)}
                  className="flex min-h-11 w-full items-center justify-between gap-3 rounded-md border border-border px-3 py-2 text-left text-sm hover:bg-muted focus:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-60"
                >
                  <span className="font-medium text-foreground">{target.databaseTitle}</span>
                  <span className="text-xs text-muted-foreground">{target.property}</span>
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
  /** Encrypted: only its hint is known here, so it is opened, never moved. */
  protected: boolean
}

interface ShownExternal {
  event: ExternalEvent
  calendarName: string
}

interface CalendarRows {
  rows: Block[]
  schema: Property[]
  legend: SelectOption[]
  /** Row id → its entry and date column (an entry has one row per dated column). */
  entryOf: Map<string, RowOrigin>
  /** Row id → external event: shown read-only, never opened as a page. */
  externalOf: Map<string, ShownExternal>
}

/**
 * One row per (entry, date column), whatever tags that column carries,
 * plus one row per external event (per day for a multi-day all-day
 * one). External calendars get their own colours, after the databases.
 */
function buildRows(
  result: GlobalQueryResult | null,
  sources: GlobalQuerySource[] | null,
  external: ExternalEvents | null,
): CalendarRows {
  // Every database of the answer or of the source list gets a stable
  // colour: sorted by id, cycling through the palette.
  const titles = new Map<string, string>()
  for (const s of sources ?? []) titles.set(s.id, s.title)
  for (const d of result?.databases ?? []) titles.set(d.id, d.title)
  const ids = [...titles.keys()].sort()
  // External calendars: `ext:` ids never collide with a database id.
  const externalNames = new Map<string, string>()
  for (const c of external?.calendars ?? []) externalNames.set(c.id, c.name)
  const externalIds = [...externalNames.keys()].sort()
  for (const id of externalIds) {
    titles.set(
      `ext:${id}`,
      i18n.t('globalCalendar:externalSource', {
        name: externalNames.get(id) || i18n.t('common:untitled'),
      }),
    )
  }
  ids.push(...externalIds.map((id) => `ext:${id}`))
  const usedNames = new Map<string, number>()
  const optionOf = new Map<string, SelectOption>()
  ids.forEach((id, i) => {
    const base = titles.get(id) || i18n.t('common:untitledDatabase')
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
    entryOf.set(rowId, {
      entryId: m.entryId,
      databaseId: m.databaseId,
      property: m.property,
      protected: m.protected === true,
    })
    rows.push(syntheticRow(rowId, m.databaseId, m.entryTitle, m.valueDate, option.name, rows.length))
  }
  const externalOf = new Map<string, ShownExternal>()
  for (const ev of external?.events ?? []) {
    const option = optionOf.get(`ext:${ev.calendarId}`)
    if (!option) continue
    const shown = { event: ev, calendarName: externalNames.get(ev.calendarId) ?? '' }
    externalDays(ev).forEach((day, i) => {
      const rowId = `ext:${ev.calendarId}:${ev.uid}:${ev.start}:${i}`
      if (externalOf.has(rowId)) return
      externalOf.set(rowId, shown)
      rows.push(
        syntheticRow(
          rowId,
          `ext:${ev.calendarId}`,
          ev.title || i18n.t('globalCalendar:untitledEvent'),
          day,
          option.name,
          rows.length,
        ),
      )
    })
  }

  const options = ids.map((id) => optionOf.get(id)!)
  return {
    rows,
    schema: [DATE_PROPERTY, { name: sourceKey(), type: 'select', options }],
    legend: options,
    entryOf,
    externalOf,
  }
}

function syntheticRow(
  id: string,
  parentId: string,
  title: string,
  date: string,
  source: string,
  sortOrder: number,
): Block {
  return {
    id,
    type: 'page',
    parentId,
    sortOrder,
    version: 0,
    properties: { title, values: { [DATE_KEY]: date, [sourceKey()]: source } },
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: date,
    updatedAt: date,
  }
}

/**
 * The days an external event shows on, as UTC-midnight instants (the
 * grid's day buckets). All-day events cover their dates (end
 * exclusive); a timed event shows on the reader's local start day.
 */
function externalDays(ev: ExternalEvent): string[] {
  if (!ev.allDay) {
    const d = new Date(ev.start)
    if (Number.isNaN(d.getTime())) return []
    return [wireDate(new Date(Date.UTC(d.getFullYear(), d.getMonth(), d.getDate())))]
  }
  const start = new Date(ev.start).getTime()
  const end = new Date(ev.end).getTime()
  if (Number.isNaN(start)) return []
  const count = Math.min(MAX_SPAN_DAYS, Math.max(1, Math.round((end - start) / DAY_MS)))
  return Array.from({ length: count }, (_, i) => wireDate(new Date(start + i * DAY_MS)))
}

function describeWhen(ev: ExternalEvent): string {
  const start = new Date(ev.start)
  const end = new Date(ev.end)
  if (ev.allDay) {
    const fmt = (d: Date) => formatUtcDate(d, 'd MMMM yyyy')
    const last = new Date(Math.max(start.getTime(), end.getTime() - DAY_MS))
    const days = fmt(start) === fmt(last) ? fmt(start) : `${fmt(start)} – ${fmt(last)}`
    return i18n.t('globalCalendar:event.allDay', { days })
  }
  const date: Intl.DateTimeFormatOptions = {
    weekday: 'long',
    day: 'numeric',
    month: 'long',
    year: 'numeric',
  }
  const time: Intl.DateTimeFormatOptions = { hour: '2-digit', minute: '2-digit' }
  // Timed events read in the reader's own time zone.
  const at = (d: Date) =>
    i18n.t('globalCalendar:event.dateAtTime', { date: formatDate(d, date), time: formatTime(d, time) })
  const from = at(start)
  if (end.getTime() <= start.getTime()) return from
  const sameDay = start.toDateString() === end.toDateString()
  const to = sameDay ? formatTime(end, time) : at(end)
  return `${from} – ${to}`
}

function loadError(err: unknown): string {
  return layoutErrorMessage(err, i18n.t('globalCalendar:errors.load'), 'globalCalendar')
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
