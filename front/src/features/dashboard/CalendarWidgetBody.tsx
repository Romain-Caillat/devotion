import { memo, useCallback, useMemo, useState } from 'react'
import { useNavigate } from 'react-router'
import { useTranslation } from 'react-i18next'
import { ChevronLeft, ChevronRight } from 'lucide-react'
import { Skeleton } from '@/components/ui/skeleton'
import { useIsMobile } from '@/hooks/use-is-mobile'
import { patchWidget } from '@/lib/api'
import { parseCalendarConfig, type Block, type Property, type WidgetLayoutEntry } from '@/lib/types'
import { apiErrorMessage } from '@/lib/errorMessages'
import { formatTime } from '@/lib/format'
import { blockTitle, cn } from '@/lib/utils'
import { CalendarGrid } from '@/features/database/CalendarGrid'
import { parseSchema } from '@/features/database/schema'
import {
  formatUtcDate,
  formatUtcDayKey,
  timedInstant,
  utcAddDays,
  utcAddMonths,
} from '@/features/database/calendarDate'
import { clearValue, dayKeyOf, formatDayKey } from './entryValues'
import { useSourceEntries } from './useSourceEntries'
import { useToday } from './useToday'
import { DatabaseGone, LoadFailed, StaleNote } from './WidgetNotices'

interface CalendarWidgetBodyProps {
  entry: WidgetLayoutEntry
  dataSource: Block | null
  /** The dashboard id is needed to PATCH the widget when the user
   * picks a date column inline (multi-Date case). */
  dashboardId: string
  /** Called with the updated dashboard block when the inline picker
   * commits a `dateProperty` choice. Mirrors `<WidgetFrame>`'s
   * `onPatched` shape. */
  onPatched?: (updated: Block) => void
  /** Story 3.6 — when true, the calendar chip click handler is a
   * no-op (navigating to `/page/{entry.id}` would dump the user out
   * of wall mode into the full editing UI, breaking the ambient
   * promise). Default `false`. */
  wallMode?: boolean
  /** The date column cannot be picked here. */
  readOnly?: boolean
}

/**
 * Story 3.3 — Calendar widget body.
 *
 * Date-axis selection mirrors Story 2.6 `<CalendarView>`'s heuristic:
 *   - `config.dateProperty` set + matches a Date column → use it.
 *   - `config.dateProperty` null + exactly one Date column → auto-pick.
 *   - `config.dateProperty` null + zero Date columns → empty-state CTA.
 *   - `config.dateProperty` null + multiple Date columns → inline
 *     picker; user choice triggers `patchWidget(dashboardId, entryId,
 *     { config: { dateProperty } })`.
 *
 * With room, renders `<CalendarGrid>` with `density="compact"`; small or on
 * a phone, lists what comes next instead. Drag-to-reschedule is intentionally
 * NOT wired here; see Out of Scope §"drag-to-reschedule on widget".
 */
function CalendarWidgetBodyImpl({
  entry,
  dataSource,
  dashboardId,
  onPatched,
  wallMode = false,
  readOnly = false,
}: CalendarWidgetBodyProps) {
  const { t } = useTranslation(['dashboard', 'common'])
  const navigate = useNavigate()
  const isMobile = useIsMobile()
  const today = useToday()
  // Months away from this one, so a screen left on follows the calendar.
  const [monthOffset, setMonthOffset] = useState(0)
  const [picking, setPicking] = useState(false)
  const [pickError, setPickError] = useState<string | null>(null)

  const cfg = useMemo(() => parseCalendarConfig(entry.config), [entry.config])

  // Resolve the schema + the candidate Date columns from the source.
  const schemaResult = useMemo(
    () => (dataSource ? parseSchema(dataSource.properties) : null),
    [dataSource],
  )
  const dateProperties: Property[] = useMemo(() => {
    if (!schemaResult || schemaResult.kind === 'error') return []
    return schemaResult.value.filter((p) => p.type === 'date')
  }, [schemaResult])

  const dateAxisProperty: Property | null = useMemo(() => {
    if (!cfg.dateProperty) {
      return dateProperties.length === 1 ? dateProperties[0] : null
    }
    const lower = cfg.dateProperty.toLowerCase()
    return dateProperties.find((p) => p.name.toLowerCase() === lower) ?? null
  }, [cfg.dateProperty, dateProperties])

  // Nothing to read until a date column is known.
  const { entries, error, refetch } = useSourceEntries(
    dataSource && dateAxisProperty ? entry.dataSourceId : null,
  )

  const handleChipClick = useCallback(
    (entryId: string) => {
      // Story 3.6 — wall mode suppresses chip-click navigation.
      // Without device-token gating, a navigate(`/page/{id}`) would
      // dump the household member out of the kiosk into the full
      // editing UI; the safe v1 posture is read-only on the wall.
      if (wallMode) return
      navigate(`/page/${entryId}`)
    },
    [navigate, wallMode],
  )

  const handlePickDateProperty = useCallback(
    async (name: string) => {
      if (picking) return
      setPicking(true)
      try {
        const updated = await patchWidget(dashboardId, entry.id, {
          config: { dateProperty: name },
        })
        onPatched?.(updated)
      } catch (err) {
        setPickError(apiErrorMessage(err, 'dashboard') ?? t('calendar.setColumnFailed'))
      } finally {
        setPicking(false)
      }
    },
    [dashboardId, entry.id, onPatched, picking, t],
  )

  // ---- Soft-deleted source guard ----
  if (!dataSource) return <DatabaseGone />

  // ---- Date-axis empty state (zero Date columns) ----
  if (dateProperties.length === 0) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-2 text-center text-xs text-muted-foreground">
        <p>{t('calendar.noDateColumn')}</p>
        <p>{t('calendar.noDateColumnHint')}</p>
      </div>
    )
  }

  // ---- Inline date-property picker (multi-Date + null config OR
  //       configured-but-stale dateProperty after a column rename) ----
  if (!dateAxisProperty && readOnly) {
    return (
      <p className="flex h-full items-center justify-center text-center text-xs text-muted-foreground">
        {t('calendar.notSetUp')}
      </p>
    )
  }
  if (!dateAxisProperty) {
    const staleConfiguredName =
      cfg.dateProperty &&
      !dateProperties.some((p) => p.name.toLowerCase() === cfg.dateProperty!.toLowerCase())
        ? cfg.dateProperty
        : null
    return (
      <div className="flex h-full flex-col items-center justify-center gap-2 text-center text-xs">
        {staleConfiguredName ? (
          <p className="text-muted-foreground">
            {t('calendar.staleColumn', { name: staleConfiguredName })}
          </p>
        ) : (
          <p className="text-muted-foreground">{t('calendar.pickColumn')}</p>
        )}
        <ul className="flex flex-col gap-1">
          {dateProperties.map((p) => (
            <li key={p.name}>
              <button
                type="button"
                onClick={() => void handlePickDateProperty(p.name)}
                disabled={picking}
                className="rounded border border-input px-2 py-0.5 hover:bg-muted disabled:opacity-60"
              >
                {p.name}
              </button>
            </li>
          ))}
        </ul>
        {pickError !== null && (
          <p role="alert" className="text-destructive">
            {pickError}
          </p>
        )}
      </div>
    )
  }

  if (entries === null) {
    return error === null ? (
      <div className="flex h-full flex-col gap-2">
        <Skeleton className="h-6 w-2/3" />
        <Skeleton className="min-h-0 flex-1" />
      </div>
    ) : (
      <LoadFailed message={error || t('widget.loadEntriesFailed')} onRetry={() => void refetch()} />
    )
  }
  const stale = error !== null && <StaleNote onRetry={() => void refetch()} />

  // A month needs room: anything smaller lists what comes next.
  if (isMobile || entry.w === 1 || entry.h <= 2) {
    return (
      <div className="flex h-full flex-col gap-1 overflow-hidden">
        <Upcoming entries={entries} column={dateAxisProperty} today={today} onOpen={handleChipClick} />
        {stale}
      </div>
    )
  }

  const currentMonth = utcAddMonths(new Date(`${today}T00:00:00Z`), monthOffset)
  const monthLabel = formatUtcDate(currentMonth, 'LLLL yyyy')
  const stepMonth = (delta: number) => setMonthOffset((prev) => prev + delta)
  const arrow =
    'flex size-8 items-center justify-center rounded-md hover:bg-muted focus:outline-none focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:size-11'

  return (
    <div className="flex h-full flex-col gap-1 overflow-hidden">
      <div className="flex shrink-0 items-center justify-between gap-2 text-sm">
        <button
          type="button"
          onClick={() => stepMonth(-1)}
          aria-label={t('calendar.previousMonth')}
          className={arrow}
        >
          <ChevronLeft size={16} aria-hidden />
        </button>
        <span className="font-medium capitalize">{monthLabel}</span>
        <button
          type="button"
          onClick={() => stepMonth(1)}
          aria-label={t('calendar.nextMonth')}
          className={arrow}
        >
          <ChevronRight size={16} aria-hidden />
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-auto">
        <CalendarGrid
          entries={entries}
          dateAxisProperty={dateAxisProperty}
          schema={schemaResult?.kind === 'ok' ? schemaResult.value : []}
          currentMonth={currentMonth}
          today={new Date(`${today}T00:00:00Z`)}
          onChipClick={handleChipClick}
          onMonthChange={(direction) => stepMonth(direction)}
          density="compact"
        />
      </div>
      {stale}
    </div>
  )
}

const MAX_UPCOMING = 20

/** What comes from today on, a heading per day. */
function Upcoming({
  entries,
  column,
  today,
  onOpen,
}: {
  entries: Block[]
  column: Property
  today: string
  onOpen: (entryId: string) => void
}) {
  const { t } = useTranslation(['dashboard', 'common'])
  const ahead = entries
    .flatMap((e) => {
      const raw = clearValue(e, column.name)
      const day = dayKeyOf(raw)
      return day && day >= today ? [{ entry: e, day, at: timedInstant(raw) }] : []
    })
    // A whole day comes before that day's hours.
    .sort((a, b) => a.day.localeCompare(b.day) || (a.at?.getTime() ?? 0) - (b.at?.getTime() ?? 0))
  if (ahead.length === 0) {
    return <p className="my-auto text-center text-sm text-muted-foreground">{t('calendar.nothingAhead')}</p>
  }
  const shown = ahead.slice(0, MAX_UPCOMING)
  const tomorrow = formatUtcDayKey(utcAddDays(new Date(`${today}T00:00:00Z`), 1))
  return (
    <ul className="-mx-2 min-h-0 flex-1 list-none overflow-y-auto text-sm">
      {shown.map(({ entry, day, at }, i) => (
        <li key={entry.id}>
          {shown[i - 1]?.day !== day && (
            <p
              className={cn(
                'px-2 pb-0.5 text-xs font-medium first-letter:uppercase',
                i > 0 && 'pt-2',
                day === today ? 'text-foreground' : 'text-muted-foreground',
              )}
            >
              {day === today
                ? t('calendar.today')
                : day === tomorrow
                  ? t('calendar.tomorrow')
                  : formatDayKey(day, { weekday: 'short' })}
            </p>
          )}
          <button
            type="button"
            onClick={() => onOpen(entry.id)}
            className="flex min-h-9 w-full items-center gap-2 rounded-md px-2 text-left hover:bg-muted focus:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring pointer-coarse:min-h-11"
          >
            {at && <span className="shrink-0 text-xs tabular-nums text-muted-foreground">{formatTime(at)}</span>}
            <span className="min-w-0 flex-1 truncate">{blockTitle(entry, t('common:untitled'))}</span>
          </button>
        </li>
      ))}
      {ahead.length > shown.length && (
        <li className="px-2 pt-2 text-xs text-muted-foreground">
          {t('calendar.moreAhead', { count: ahead.length - shown.length })}
        </li>
      )}
    </ul>
  )
}

export const CalendarWidgetBody = memo(
  CalendarWidgetBodyImpl,
  (prev, next) =>
    prev.entry === next.entry &&
    (prev.dataSource?.id ?? null) === (next.dataSource?.id ?? null) &&
    prev.dashboardId === next.dashboardId &&
    (prev.wallMode ?? false) === (next.wallMode ?? false) &&
    (prev.readOnly ?? false) === (next.readOnly ?? false),
)

export { CalendarWidgetBodyImpl as CalendarWidgetBodyForTest }
