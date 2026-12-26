import { memo, useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useNavigate } from 'react-router'
import { useTranslation } from 'react-i18next'
import { ChevronLeft, ChevronRight } from 'lucide-react'
import { Skeleton } from '@/components/ui/skeleton'
import { listFilteredCollectionEntries, patchWidget } from '@/lib/api'
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription'
import {
  emptyViewConfig,
  parseCalendarConfig,
  type Block,
  type Property,
  type WidgetLayoutEntry,
} from '@/lib/types'
import { apiErrorMessage } from '@/lib/errorMessages'
import { CalendarGrid } from '@/features/database/CalendarGrid'
import { parseSchema } from '@/features/database/schema'
import {
  formatUtcDate,
  utcAddMonths,
  utcStartOfCurrentMonth,
} from '@/features/database/calendarDate'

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
 * Renders the existing 2.6 `<CalendarGrid>` with `density="compact"`
 * (added in Story 3.3 — no fork). Drag-to-reschedule is intentionally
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
  const [entries, setEntries] = useState<Block[] | null>(null)
  // The server's translated wording for a failure, '' when none is
  // known (the generic text is picked at render, in the current language).
  const [error, setError] = useState<string | null>(null)
  const [currentMonth, setCurrentMonth] = useState<Date>(() => utcStartOfCurrentMonth())
  const [picking, setPicking] = useState(false)
  const refetchSeq = useRef(0)
  const mountedRef = useRef(true)

  useEffect(() => {
    mountedRef.current = true
    return () => {
      mountedRef.current = false
    }
  }, [])

  const sourceId = entry.dataSourceId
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

  const refetchEntries = useCallback(async () => {
    if (!sourceId) return
    const seq = ++refetchSeq.current
    try {
      const list = await listFilteredCollectionEntries(sourceId, emptyViewConfig())
      if (!mountedRef.current || seq !== refetchSeq.current) return
      setEntries(list)
      setError(null)
    } catch (err) {
      if (!mountedRef.current || seq !== refetchSeq.current) return
      setError(apiErrorMessage(err, 'dashboard') ?? '')
    }
  }, [sourceId])

  const dataSourceAlive = dataSource !== null
  // Skip the fetch when there is no resolvable date axis — either the
  // source has zero Date columns (empty-state CTA below) or the user
  // hasn't picked one yet (multi-Date picker below). No round-trip
  // burned on a state that wouldn't render entries anyway.
  const hasResolvableDateAxis = dateAxisProperty !== null
  useEffect(() => {
    if (!sourceId || !dataSourceAlive || !hasResolvableDateAxis) return
    setEntries(null)
    setError(null)
    void refetchEntries()
  }, [sourceId, dataSourceAlive, hasResolvableDateAxis, refetchEntries])

  useBlockChangeSubscription(
    useCallback(
      (event) => {
        if (!sourceId) return
        if (event.collectionId !== sourceId) return
        if (event.blockType !== 'page') return
        void refetchEntries()
      },
      [sourceId, refetchEntries],
    ),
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
        setError(apiErrorMessage(err, 'dashboard') ?? t('calendar.setColumnFailed'))
      } finally {
        setPicking(false)
      }
    },
    [dashboardId, entry.id, onPatched, picking, t],
  )

  // ---- Soft-deleted source guard ----
  if (!dataSource) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-2 text-center text-xs text-muted-foreground">
        <p>{t('widget.databaseNotFound')}</p>
      </div>
    )
  }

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
        {error !== null && (
          <p role="alert" className="text-destructive">
            {error || t('widget.loadEntriesFailed')}
          </p>
        )}
      </div>
    )
  }

  // ---- Loading ----
  if (entries === null && error === null) {
    return (
      <div className="flex h-full flex-col gap-2">
        <Skeleton className="h-6 w-2/3" />
        <Skeleton className="h-40 w-full" />
      </div>
    )
  }

  // ---- Error ----
  if (error !== null) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-1 text-center text-xs">
        <p role="alert" className="text-destructive">
          {error || t('widget.loadEntriesFailed')}
        </p>
        <button
          type="button"
          onClick={() => void refetchEntries()}
          className="rounded border border-input px-2 py-0.5 hover:bg-muted"
        >
          {t('common:actions.retry')}
        </button>
      </div>
    )
  }

  // ---- Calendar grid ----
  const monthLabel = formatUtcDate(currentMonth, 'LLLL yyyy')
  // Functional setState — guards against stale closures on rapid double-
  // clicks of the prev/next buttons (React batches and the closure-read
  // `currentMonth` would otherwise stay frozen between renders → only
  // one of the two clicks would actually advance the month).
  const stepMonth = (delta: number) =>
    setCurrentMonth((prev) => utcAddMonths(prev, delta))

  return (
    <div className="flex h-full flex-col gap-1 overflow-hidden">
      <div className="flex items-center justify-between gap-2 text-xs">
        <button
          type="button"
          onClick={() => stepMonth(-1)}
          aria-label={t('calendar.previousMonth')}
          className="rounded p-1 hover:bg-muted focus:outline-none focus:ring-1 focus:ring-ring"
        >
          <ChevronLeft size={14} aria-hidden />
        </button>
        <span className="font-medium capitalize">{monthLabel}</span>
        <button
          type="button"
          onClick={() => stepMonth(1)}
          aria-label={t('calendar.nextMonth')}
          className="rounded p-1 hover:bg-muted focus:outline-none focus:ring-1 focus:ring-ring"
        >
          <ChevronRight size={14} aria-hidden />
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-auto">
        <CalendarGrid
          entries={entries ?? []}
          dateAxisProperty={dateAxisProperty}
          schema={schemaResult?.kind === 'ok' ? schemaResult.value : []}
          currentMonth={currentMonth}
          onCellClick={() => {
            // The widget body is read-only on date axis. Clicking an
            // empty cell is a no-op (CalendarGrid's chip click handles
            // the navigate flow). See Out of Scope rationale.
          }}
          onChipClick={handleChipClick}
          onMonthChange={(direction) => stepMonth(direction)}
          density="compact"
        />
      </div>
    </div>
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
