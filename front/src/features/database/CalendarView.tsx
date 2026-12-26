import type { ReactNode } from 'react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useNavigate } from 'react-router'
import { toast } from 'sonner'
import { Calendar as CalendarIcon, ChevronLeft, ChevronRight } from 'lucide-react'
import { isValid, parseISO } from 'date-fns'
import { useTranslation } from 'react-i18next'
import { useEntryPath } from '@/lib/entryPath'
import { i18n } from '@/i18n'
import {
  listFilteredCollectionEntries,
} from '@/lib/api'
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription'
import { useDebouncedEffect } from '@/lib/useDebouncedEffect'
import {
  parseViewConfig,
  type Block,
  type EntryValues,
  type Property,
  type ViewConfig,
} from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { keepRefusedCell } from '@/lib/offline/kept'
import { saveEntryValues } from '@/features/offline/writes'
import { layoutErrorMessage } from './layoutErrors'
import { Skeleton } from '@/components/ui/skeleton'
import { parseSchema, rollupSourceIds } from './schema'
import { DatabaseHeader } from './DatabaseHeader'
import { useCreateEntryInView, useViewSource } from './viewSource'
import { ActiveFilterChips } from './ActiveFilterChips'
import { PropertyEditor } from './PropertyEditor'
import { CalendarGrid } from './CalendarGrid'
import { EntryAgenda } from './EntryAgenda'
import { useEntryActions } from './useEntryActions'
import { useIsMobile } from '@/hooks/use-is-mobile'
import { DatePropertyPicker } from './DatePropertyPicker'
import {
  formatUtcDate,
  formatUtcDayKey,
  moveToDay,
  isSameUtcMonth,
  utcAddMonths,
  utcStartOfCurrentMonth,
  utcStartOfMonth,
} from './calendarDate'
import { isProtected } from '@/lib/crypto/values'

interface CalendarViewProps {
  collection: Block
  /** Story 2.9: parent-owned view block for this viewType. */
  viewBlock: Block
  onCollectionUpdated: (block: Block) => void
  /** `databases/manage-named-views` — the strip of named views,
   *  owned by `DatabaseView` and rendered at the head of the toolbar. */
  viewTabs?: ReactNode
  /** Story 2.9: bubble PATCH-success blocks back to the parent's cache. */
  onViewBlockChanged?: (updated: Block) => void
  /** Pushes a freshly-created entry into App.tsx's global `pages`
   *  state so Breadcrumbs / sidebar reflect the new block before the
   *  realtime subscription catches up. */
  onEntryCreated?: (entry: Block) => void
  /** Story 4.4 — read-only guest surface. */
  readOnly?: boolean
  /** `databases/nest-in-pages` — renders without page chrome (frame,
   *  bounded height, big title) when true, for the in-page nested
   *  surface. */
  embedded?: boolean
  /** `databases/nest-in-pages` — extra control rendered in the title row
   *  next to the toolbar (the host page's "open as full page" link).
   *  Placed here rather than absolutely positioned by the host so it
   *  cannot overlap the toolbar buttons. */
  titleAction?: ReactNode
}

/**
 * Story 2.6 — Calendar view. Same data flow as TableView/KanbanView
 * (default view, filtered entries, debounced PATCH, realtime
 * subscription); different rendering (month grid + entry chips per
 * day cell).
 *
 * Date-axis selection mirrors Kanban's `groupBy` heuristic:
 *   - `viewConfig.groupBy` set + matches a Date property → use it.
 *   - groupBy null + exactly one Date property → implicit auto-pick.
 *   - groupBy null + zero Date properties → empty state with CTA.
 *   - groupBy null + multiple Date properties → DatePropertyPicker.
 *
 * The current month is **transient** — not persisted to viewConfig
 * (no schema growth). Reload returns to the current calendar month.
 */
export function CalendarView({
  collection,
  viewBlock,
  onCollectionUpdated,
  viewTabs,
  onViewBlockChanged,
  onEntryCreated,
  readOnly = false,
  embedded = false,
  titleAction,
}: CalendarViewProps) {
  const { t } = useTranslation(['databaseLayouts', 'common'])
  const schemaResult = useMemo(
    () => parseSchema(collection.properties),
    [collection.properties],
  )
  // compute-columns — refetch when a database our rollups read changes.
  const rollupSources = useMemo(
    () => (schemaResult.kind === 'ok' ? rollupSourceIds(schemaResult.value) : new Set<string>()),
    [schemaResult],
  )

  // Story 2.9 — viewBlock is parent-owned. Seed local viewConfig
  // from the prop; re-seed on prop change unless localDirty.
  const [viewConfig, setViewConfig] = useState<ViewConfig>(() => {
    const parsed = parseViewConfig(viewBlock.properties)
    return { ...parsed, viewType: 'calendar' }
  })
  // databases/embed-linked-views — where settings are saved and whether
  // they may be; new entries go through the view (prefill, hidden hint).
  const viewSource = useViewSource()
  const createEntryInView = useCreateEntryInView(collection, viewBlock, viewConfig)

  const [entries, setEntries] = useState<Block[]>([])
  const [loadingEntries, setLoadingEntries] = useState(true)
  const [entriesError, setEntriesError] = useState<string | null>(null)

  const [currentMonth, setCurrentMonth] = useState<Date>(() => utcStartOfCurrentMonth())
  const [announcement, setAnnouncement] = useState('')

  const localDirty = useRef(false)
  const mountedRef = useRef(true)
  const preDragEntriesRef = useRef<Map<string, Block[]>>(new Map())
  useEffect(() => {
    mountedRef.current = true
    return () => {
      mountedRef.current = false
    }
  }, [])

  const navigate = useNavigate()

  const entryPath = useEntryPath()

  const isMobile = useIsMobile()

  /** Entry point for user-initiated config edits (toolbar popovers,
   *  chip removal). Marks the config as dirty so the debounced PATCH
   *  can fire. */
  const userChangeViewConfig = useCallback((next: ViewConfig) => {
    localDirty.current = true
    setViewConfig(next)
  }, [])

  // Story 2.9 — sync local viewConfig from parent-pushed viewBlock.
  useEffect(() => {
    if (localDirty.current) return
    const parsed = parseViewConfig(viewBlock.properties)
    setViewConfig({ ...parsed, viewType: 'calendar' })
  }, [viewBlock])

  // Bug D guard from Story 2.4 — newest refetch wins.
  const refetchSeq = useRef(0)

  const refetchEntries = useCallback(async () => {
    const seq = ++refetchSeq.current
    try {
      const list = await listFilteredCollectionEntries(collection.id, viewConfig)
      if (!mountedRef.current) return
      if (seq !== refetchSeq.current) return
      setEntries(list)
      setEntriesError(null)
    } catch (err) {
      if (!mountedRef.current) return
      if (seq !== refetchSeq.current) return
      const msg = layoutErrorMessage(err, i18n.t('databaseLayouts:shared.loadEntriesFailed'))
      setEntriesError(msg)
      // Persistent toast (no auto-dismiss) so the user always knows
      // something went wrong even if the inline alert is scrolled
      // off-screen.
      toast.error(msg, { id: 'calendar-entries-error', duration: Infinity })
    } finally {
      if (mountedRef.current && seq === refetchSeq.current) setLoadingEntries(false)
    }
  }, [collection.id, viewConfig])

  const entryActions = useEntryActions({
    readOnly,
    setEntries,
    refetchSeqRef: refetchSeq,
    refetchEntries,
  })

  // Story 2.9 — debounce GET fetches at 200ms.
  useDebouncedEffect(
    () => {
      void refetchEntries()
    },
    [refetchEntries],
    200,
  )

  useBlockChangeSubscription(
    useCallback(
      (event) => {
        // Story 2.9 — filter at the client edge; closes the N×M fan-out.
        if (
          event.collectionId &&
          event.collectionId !== collection.id &&
          !rollupSources.has(event.collectionId)
        )
          return
        if (event.blockType === 'page') {
          if (localDirty.current) return
          void refetchEntries()
        }
      },
      [collection.id, refetchEntries, rollupSources],
    ),
  )

  // --- Debounced persistence of view-config edits ---
  useDebouncedEffect(
    () => {
      if (!localDirty.current) return
      if (!viewSource.canEditConfig) return
      viewSource.saveConfig(viewBlock, viewConfig)
        .then((updated) => {
          onViewBlockChanged?.(updated)
          localDirty.current = false
        })
        .catch((err) => {
          toast.error(layoutErrorMessage(err, i18n.t('databaseLayouts:shared.saveViewFailed')), {
            id: 'view-config-error',
          })
        })
    },
    [viewConfig, viewBlock, onViewBlockChanged, viewSource],
    400,
    { flushOnUnmount: true },
  )

  if (schemaResult.kind === 'error') {
    return (
      <div
        role="alert"
        className="flex flex-1 items-center justify-center text-sm text-destructive"
      >
        <p>{t('shared.schemaMalformed', { message: schemaResult.message })}</p>
      </div>
    )
  }

  const schema = schemaResult.value
  const dateProperties = schema.filter((p) => p.type === 'date')

  // Resolve the date-axis property (mirrors Kanban groupBy heuristic).
  const dateAxisProperty: Property | null = (() => {
    if (viewConfig.groupBy) {
      const found = schema.find(
        (p) =>
          p.name.toLowerCase() === viewConfig.groupBy!.toLowerCase() &&
          p.type === 'date',
      )
      if (found) return found
    }
    if (dateProperties.length === 1) return dateProperties[0]
    return null
  })()

  // Click on an empty cell creates an entry with that date pre-filled
  // and navigates to its full page. Truly optimistic: a placeholder
  // chip is pushed BEFORE the await so slow networks still render the
  // new entry instantly. `localDirty` blocks subscription overrides
  // for the duration of the round-trip.
  const handleCellClick = async (date: Date) => {
    if (readOnly) return
    if (!dateAxisProperty) return
    const utcMidnight = new Date(
      Date.UTC(
        date.getUTCFullYear(),
        date.getUTCMonth(),
        date.getUTCDate(),
        0,
        0,
        0,
      ),
    )
    const iso = utcMidnight.toISOString().replace(/\.\d{3}Z$/, 'Z')
    const tempId = `tmp-${
      typeof crypto !== 'undefined' && 'randomUUID' in crypto
        ? crypto.randomUUID()
        : Math.random().toString(36).slice(2)
    }`
    const placeholder: Block = {
      id: tempId,
      type: 'page',
      parentId: collection.id,
      sortOrder: Number.MAX_SAFE_INTEGER,
      version: 0,
      properties: {
        title: '',
        values: { [dateAxisProperty.name]: iso },
      },
      alive: true,
      createdBy: null,
      updatedBy: null,
      createdAt: new Date().toISOString(),
      updatedAt: new Date().toISOString(),
    }
    localDirty.current = true
    refetchSeq.current++
    setEntries((prev) => [...prev, placeholder])
    setAnnouncement(
      t('calendar.createdOn', { date: formatUtcDate(utcMidnight, 'd MMMM yyyy') }),
    )
    try {
      const created = await createEntryInView({
        values: { [dateAxisProperty.name]: iso } satisfies EntryValues,
      })
      if (!mountedRef.current) {
        localDirty.current = false
        return
      }
      refetchSeq.current++
      setEntries((prev) => prev.map((e) => (e.id === tempId ? created : e)))
      localDirty.current = false
      onEntryCreated?.(created)
      navigate(entryPath(created.id))
    } catch (err) {
      if (!mountedRef.current) {
        localDirty.current = false
        return
      }
      // Rollback the placeholder on failure.
      setEntries((prev) => prev.filter((e) => e.id !== tempId))
      localDirty.current = false
      toast.error(layoutErrorMessage(err, t('shared.createEntryFailed')))
    }
  }

  const goToMonth = (next: Date) => {
    setCurrentMonth(next)
    setAnnouncement(t('calendar.movedToMonth', { month: formatUtcDate(next, 'LLLL yyyy') }))
  }

  const handleChipClick = (entryId: string) => {
    navigate(entryPath(entryId))
  }

  // Drag-to-reschedule. Mirrors TimelineView's handleBarDrag flow:
  // capture the pre-drag entries snapshot, optimistically rewrite the
  // dragged entry's date axis value, fire the PATCH, and roll back
  // the snapshot on failure. M14 no-op gate skips entries that
  // already sit on the destination day to avoid pointless writes.
  //
  // Plain arrow function (not `useCallback`) because this lives below
  // the `schemaResult.kind === 'error'` early return — wrapping it in
  // a hook would violate `react-hooks/rules-of-hooks`. The handler is
  // forwarded into `<CalendarGrid>` once per render, which is fine:
  // CalendarGrid only re-renders when its props change, and the chip
  // drag state is local to each chip anyway.
  //
  // Review patches landed here:
  //   - HIGH: rapid second drag of the same entry MUST NOT overwrite
  //     the in-flight pre-drag snapshot (Bug-1). Guard with a
  //     `has(entryId)` early return — the drop is silently ignored;
  //     the user's previous drag is still committing.
  //   - HIGH: no-op gate via raw `slice(0, 10)` mis-classifies non-UTC
  //     timezone-bearing ISO strings (a Paris evening like
  //     `2026-04-15T23:30:00+02:00` has UTC day-key `2026-04-16`).
  //     Use `formatUtcDayKey(parseISO(...))` to be consistent with the
  //     rest of the calendar's UTC bucketing.
  //   - HIGH: rollback path was non-idempotent — if the snapshot was
  //     deleted by an interleaved success path, the `.catch` left the
  //     UI mutated and `localDirty.current = false`, dropping the
  //     user's intent. The early-return guard above ensures we only
  //     ever have one in-flight drag per entry, so the snapshot is
  //     always present in `.catch` (we deleted it explicitly only on
  //     success).
  const handleChipDrop = (entryId: string, dayIso: string) => {
    if (readOnly) return
    if (!dateAxisProperty) return
    // Bug-1 guard: a previous drag of this entry is still committing.
    // Drop the new gesture silently — the user can retry once the
    // first PATCH resolves.
    if (preDragEntriesRef.current.has(entryId)) return
    const target = entries.find((e) => e.id === entryId)
    if (!target) return
    const values = target.properties.values
    const currentRaw =
      typeof values === 'object' && values !== null
        ? (values as Record<string, unknown>)[dateAxisProperty.name]
        : undefined
    // access/enforce-encryption-tiers — a protected date is never moved
    // by drag: the move would write it back in clear.
    if (dateAxisProperty.protection || isProtected(currentRaw)) return
    // No-op gate via UTC day-keys (was slice(0,10)). Both sides go
    // through `formatUtcDayKey(parseISO(...))` so timezone-bearing
    // strings normalise consistently.
    let currentDayKey: string | null = null
    if (typeof currentRaw === 'string' && currentRaw.length > 0) {
      const parsed = parseISO(currentRaw)
      if (isValid(parsed)) currentDayKey = formatUtcDayKey(parsed)
    }
    const parsedNew = parseISO(dayIso)
    if (!isValid(parsedNew)) return
    const newDayKey = formatUtcDayKey(parsedNew)
    if (currentDayKey === newDayKey) return // M14 no-op gate
    const newIso = moveToDay(currentRaw, dayIso)
    preDragEntriesRef.current.set(entryId, entries)
    refetchSeq.current++
    setEntries((prev) =>
      prev.map((e) =>
        e.id === entryId
          ? {
              ...e,
              properties: {
                ...e.properties,
                values: {
                  ...((e.properties.values as Record<string, unknown>) ?? {}),
                  [dateAxisProperty.name]: newIso,
                },
              },
            }
          : e,
      ),
    )
    localDirty.current = true
    const title = blockTitle(target, t('common:untitled'))
    const newDateLabel = formatUtcDate(parsedNew, 'd MMMM yyyy')
    setAnnouncement(t('calendar.movedEntry', { title, date: newDateLabel }))
    saveEntryValues(target, { [dateAxisProperty.name]: newIso } satisfies EntryValues, { collection })
      .then((updated) => {
        preDragEntriesRef.current.delete(entryId)
        if (!mountedRef.current) {
          localDirty.current = false
          return
        }
        refetchSeq.current++
        setEntries((prev) =>
          prev.map((e) => (e.id === entryId ? updated : e)),
        )
        localDirty.current = false
      })
      .catch((err) => {
        const snapshot = preDragEntriesRef.current.get(entryId)
        preDragEntriesRef.current.delete(entryId)
        if (!mountedRef.current) {
          localDirty.current = false
          return
        }
        // Always restore — the Bug-1 guard above guarantees the
        // snapshot is still present in this branch (it is only
        // deleted on success or on this catch path itself).
        if (snapshot) setEntries(snapshot)
        localDirty.current = false
        setAnnouncement(t('shared.moveCancelled', { title }))
        const kept = keepRefusedCell(err, {
          entryId,
          entryTitle: blockTitle(target, ''),
          column: dateAxisProperty.name,
          value: newIso,
        })
        if (!kept) toast.error(layoutErrorMessage(err, t('shared.rescheduleFailed')))
      })
  }

  const monthLabel = formatUtcDate(currentMonth, 'LLLL yyyy')

  return (
    <div
        className={
          embedded
            ? 'group/db w-full'
            : 'flex flex-1 flex-col overflow-auto px-4 py-6 md:px-12 md:py-8'
        }
      >
      <div className={embedded ? 'w-full' : "mx-auto flex w-full max-w-[1440px] flex-col"}>
        <DatabaseHeader
          collection={collection}
          schema={schema}
          config={viewConfig}
          onConfigChange={userChangeViewConfig}
          onCollectionUpdated={onCollectionUpdated}
          embedded={embedded}
          viewTabs={viewTabs}
          titleAction={titleAction}
        />

        <ActiveFilterChips
          filters={viewConfig.filters}
          onRemove={(idx) =>
            userChangeViewConfig({
              ...viewConfig,
              filters: viewConfig.filters.filter((_, i) => i !== idx),
            })
          }
        />

        {dateProperties.length === 0 ? (
          <CalendarEmptyState
            collection={collection}
            schema={schema}
            onPropertyAdded={onCollectionUpdated}
          />
        ) : !dateAxisProperty ? (
          <DatePropertyPicker
            dateProperties={dateProperties}
            onPick={(name) =>
              userChangeViewConfig({ ...viewConfig, groupBy: name })
            }
          />
        ) : (
          <section role="region" aria-label={t('calendar.region')}>
            {/* Wraps on a narrow screen; the navigation buttons stay
                grouped at the right edge of whichever line they land on. */}
            <div className="mb-3 flex flex-wrap items-center justify-between gap-x-3 gap-y-2">
              <div className="flex min-w-0 items-baseline gap-3">
                <h2 className="text-lg font-semibold capitalize text-foreground">
                  {monthLabel}
                </h2>
                <p className="text-xs text-muted-foreground">
                  {t('shared.entryCount', { count: entries.length })}
                </p>
              </div>
              <div data-testid="calendar-month-nav" className="ml-auto flex shrink-0 items-center gap-1">
                <button
                  type="button"
                  onClick={() => goToMonth(utcStartOfCurrentMonth())}
                  className="rounded border border-border bg-background px-2.5 py-1 pointer-coarse:min-h-11 pointer-coarse:min-w-11 text-xs font-medium text-foreground hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
                >
                  {t('common:dates.today')}
                </button>
                <button
                  type="button"
                  onClick={() => goToMonth(utcAddMonths(currentMonth, -1))}
                  aria-label={t('calendar.previousMonth')}
                  className="rounded border border-border bg-background p-1.5 pointer-coarse:min-h-11 pointer-coarse:min-w-11 text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring"
                >
                  <ChevronLeft className="h-4 w-4" aria-hidden />
                </button>
                <button
                  type="button"
                  onClick={() => goToMonth(utcAddMonths(currentMonth, 1))}
                  aria-label={t('calendar.nextMonth')}
                  className="rounded border border-border bg-background p-1.5 pointer-coarse:min-h-11 pointer-coarse:min-w-11 text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring"
                >
                  <ChevronRight className="h-4 w-4" aria-hidden />
                </button>
              </div>
            </div>

            {loadingEntries && entries.length === 0 ? (
              <CalendarSkeleton />
            ) : isMobile ? (
              <EntryAgenda
                entries={entries}
                dateAxisProperty={dateAxisProperty}
                schema={schema}
                rangeStart={currentMonth}
                rangeEnd={utcAddMonths(currentMonth, 1)}
                bucket={calendarDayBucket}
                todayKey={formatUtcDayKey(localToday())}
                onOpen={handleChipClick}
                onCreate={
                  readOnly
                    ? undefined
                    : () => void handleCellClick(defaultCreateDay(currentMonth))
                }
                createLabel={t('calendar.newEntryOn', {
                  date: formatUtcDate(defaultCreateDay(currentMonth), 'd MMMM'),
                })}
                emptyLabel={t('calendar.emptyMonth')}
                onReschedule={readOnly ? undefined : handleChipDrop}
                actions={entryActions}
              />
            ) : (
              <CalendarGrid
                entries={entries}
                dateAxisProperty={dateAxisProperty}
                schema={schema}
                currentMonth={currentMonth}
                onCellClick={handleCellClick}
                onChipClick={handleChipClick}
                onChipDrop={handleChipDrop}
                entryActions={entryActions}
                onMonthChange={(direction) =>
                  goToMonth(utcAddMonths(currentMonth, direction))
                }
              />
            )}

            <div role="status" aria-live="polite" className="sr-only">
              {announcement}
            </div>
          </section>
        )}

        {entriesError && (
          <div
            role="alert"
            className="mt-3 flex items-center justify-between gap-3 rounded border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-destructive"
          >
            <span>{entriesError}</span>
            <button
              type="button"
              onClick={() => {
                setEntriesError(null)
                void refetchEntries()
              }}
              className="rounded-md border border-destructive/40 px-2 py-1 text-xs text-destructive hover:bg-destructive/20 focus:outline-none focus:ring-2 focus:ring-ring"
            >
              {t('common:actions.retry')}
            </button>
          </div>
        )}
      </div>
    </div>
  )
}

/** Phone agenda: one heading per day. */
function calendarDayBucket(day: Date) {
  return { key: formatUtcDayKey(day), label: formatUtcDate(day, 'EEEE d MMMM') }
}

/** Today's calendar day as the user sees it, at UTC midnight (the
 *  storage convention of Date values). */
function localToday(): Date {
  const now = new Date()
  return new Date(Date.UTC(now.getFullYear(), now.getMonth(), now.getDate()))
}

/** The phone "new entry" button creates on today when today is in the
 *  month shown, else on the month's first day, so the entry lands in
 *  the list the user is looking at. */
function defaultCreateDay(month: Date): Date {
  const today = localToday()
  return isSameUtcMonth(today, month) ? today : utcStartOfMonth(month)
}

interface CalendarEmptyStateProps {
  collection: Block
  schema: Property[]
  onPropertyAdded: (updated: Block) => void
}

function CalendarEmptyState({
  collection,
  schema,
  onPropertyAdded,
}: CalendarEmptyStateProps) {
  const { t } = useTranslation(['databaseLayouts', 'common'])
  return (
    <div className="mt-4 flex flex-col items-center justify-center gap-3 rounded border border-dashed border-border px-6 py-10 text-center">
      <CalendarIcon size={32} aria-hidden className="text-muted-foreground" />
      <div>
        <p className="text-sm font-medium text-foreground">
          {t('calendar.empty.title')}
        </p>
        <p className="mt-1 text-xs text-muted-foreground">
          {t('calendar.empty.hint')}
        </p>
      </div>
      <PropertyEditor
        collectionId={collection.id}
        existingSchema={schema}
        onPropertyAdded={onPropertyAdded}
      />
    </div>
  )
}

function CalendarSkeleton() {
  const { t } = useTranslation(['databaseLayouts', 'common'])
  return (
    <div
      role="status"
      aria-busy="true"
      aria-label={t('calendar.loading')}
      className="rounded border border-border"
    >
      <div className="grid grid-cols-7 border-b border-border bg-muted/30">
        {Array.from({ length: 7 }).map((_, i) => (
          <Skeleton key={`hdr-${i}`} className="m-1 h-3 w-6" />
        ))}
      </div>
      {Array.from({ length: 6 }).map((_, row) => (
        <div key={`row-${row}`} className="grid grid-cols-7">
          {Array.from({ length: 7 }).map((_, col) => (
            <div
              key={`cell-${row}-${col}`}
              className="min-h-[112px] border-b border-r border-border p-1.5"
            >
              <Skeleton className="h-3 w-4" />
            </div>
          ))}
        </div>
      ))}
    </div>
  )
}
