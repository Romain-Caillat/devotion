import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useNavigate } from 'react-router'
import { toast } from 'sonner'
import { Calendar as CalendarIcon, ChevronLeft, ChevronRight } from 'lucide-react'
import {
  createEntry,
  getDefaultCollectionView,
  listFilteredCollectionEntries,
  updateViewConfig,
} from '@/lib/api'
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription'
import { useDebouncedEffect } from '@/lib/useDebouncedEffect'
import {
  emptyViewConfig,
  parseViewConfig,
  type Block,
  type EntryValues,
  type Property,
  type ViewConfig,
  type ViewType,
} from '@/lib/types'
import { blockTitle, errorMessage } from '@/lib/utils'
import { Skeleton } from '@/components/ui/skeleton'
import { parseSchema } from './schema'
import { DatabaseToolbar } from './DatabaseToolbar'
import { ActiveFilterChips } from './ActiveFilterChips'
import { PropertyEditor } from './PropertyEditor'
import { CalendarGrid } from './CalendarGrid'
import { DatePropertyPicker } from './DatePropertyPicker'
import {
  formatUtcDate,
  utcAddMonths,
  utcStartOfCurrentMonth,
} from './calendarDate'

interface CalendarViewProps {
  collection: Block
  onCollectionUpdated: (block: Block) => void
  /** Notifies the parent DatabaseView immediately when the user
   *  toggles the view type via the toolbar, so the dispatch flips
   *  before the debounced PATCH + subscription roundtrip lands. */
  onViewTypeChange?: (next: ViewType) => void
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
  onCollectionUpdated,
  onViewTypeChange,
}: CalendarViewProps) {
  const schemaResult = useMemo(
    () => parseSchema(collection.properties),
    [collection.properties],
  )

  const [viewBlock, setViewBlock] = useState<Block | null>(null)
  const [viewConfig, setViewConfig] = useState<ViewConfig>(() => emptyViewConfig())
  const [viewLoadError, setViewLoadError] = useState<string | null>(null)

  const [entries, setEntries] = useState<Block[]>([])
  const [loadingEntries, setLoadingEntries] = useState(true)
  const [entriesError, setEntriesError] = useState<string | null>(null)

  const [currentMonth, setCurrentMonth] = useState<Date>(() => utcStartOfCurrentMonth())
  const [announcement, setAnnouncement] = useState('')

  const localDirty = useRef(false)
  const mountedRef = useRef(true)
  useEffect(() => {
    mountedRef.current = true
    return () => {
      mountedRef.current = false
    }
  }, [])

  const navigate = useNavigate()

  const prevViewTypeRef = useRef<ViewConfig['viewType']>('calendar')
  const userChangeViewConfig = useCallback(
    (next: ViewConfig) => {
      localDirty.current = true
      // Notify parent OUTSIDE the setState updater (Story 2.5
      // KanbanView precedent — calling the parent setter from inside
      // the updater triggers React's "Cannot update a component while
      // rendering" warning under StrictMode).
      if (next.viewType !== prevViewTypeRef.current) {
        prevViewTypeRef.current = next.viewType
        onViewTypeChange?.(next.viewType)
      }
      setViewConfig(next)
    },
    [onViewTypeChange],
  )

  // --- Load default view ---
  useEffect(() => {
    let cancelled = false
    getDefaultCollectionView(collection.id)
      .then((view) => {
        if (cancelled) return
        setViewBlock(view)
        const parsed = parseViewConfig(view.properties)
        // Force viewType to 'calendar' since the parent dispatched
        // here. Persisted may still be 'table'/'kanban' if the parent's
        // immediate PATCH hasn't roundtripped yet.
        setViewConfig({ ...parsed, viewType: 'calendar' })
        setViewLoadError(null)
      })
      .catch((err) => {
        if (cancelled) return
        setViewLoadError(errorMessage(err, 'Failed to load view'))
      })
    return () => {
      cancelled = true
    }
  }, [collection.id])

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
      const msg = errorMessage(err, 'Failed to load entries')
      setEntriesError(msg)
      // Persistent toast (no auto-dismiss) so the user always knows
      // something went wrong even if the inline alert is scrolled
      // off-screen.
      toast.error(msg, { id: 'calendar-entries-error', duration: Infinity })
    } finally {
      if (mountedRef.current && seq === refetchSeq.current) setLoadingEntries(false)
    }
  }, [collection.id, viewConfig])

  useEffect(() => {
    void refetchEntries()
  }, [refetchEntries])

  useBlockChangeSubscription(
    useCallback(
      (event) => {
        if (event.blockType === 'page') {
          // Pre-existing architectural limitation (`BlockChangeEvent`
          // ships no `parent_id`): every page/entry change anywhere
          // refetches on every open Calendar view. Tracked in
          // `deferred-work.md` from Story 2.4 review; closes when the
          // subscription primitive grows a parent_id.
          if (localDirty.current) return
          void refetchEntries()
        } else if (viewBlock && event.id === viewBlock.id) {
          if (localDirty.current) return
          getDefaultCollectionView(collection.id)
            .then((v) => {
              if (localDirty.current) return
              setViewBlock(v)
              const parsed = parseViewConfig(v.properties)
              setViewConfig({ ...parsed, viewType: 'calendar' })
            })
            .catch(() => {
              /* ignore — stale until next refresh */
            })
        }
      },
      [collection.id, refetchEntries, viewBlock],
    ),
  )

  // --- Debounced persistence ---
  useDebouncedEffect(
    () => {
      if (!localDirty.current) return
      if (!viewBlock) return
      updateViewConfig(viewBlock.id, viewConfig)
        .then((updated) => {
          setViewBlock(updated)
          localDirty.current = false
        })
        .catch((err) => {
          toast.error(errorMessage(err, 'Failed to save view config'), {
            id: 'view-config-error',
          })
        })
    },
    [viewConfig, viewBlock],
    400,
  )

  if (schemaResult.kind === 'error') {
    return (
      <div
        role="alert"
        className="flex flex-1 items-center justify-center text-sm text-destructive"
      >
        <p>Database schema is malformed: {schemaResult.message}</p>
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
      encryptionTier: 4,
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
      `Created entry on ${formatUtcDate(utcMidnight, 'd MMMM yyyy')}`,
    )
    try {
      const created = await createEntry(collection.id, {
        values: { [dateAxisProperty.name]: iso } satisfies EntryValues,
      })
      if (!mountedRef.current) {
        localDirty.current = false
        return
      }
      refetchSeq.current++
      setEntries((prev) => prev.map((e) => (e.id === tempId ? created : e)))
      localDirty.current = false
      navigate(`/page/${created.id}`)
    } catch (err) {
      if (!mountedRef.current) {
        localDirty.current = false
        return
      }
      // Rollback the placeholder on failure.
      setEntries((prev) => prev.filter((e) => e.id !== tempId))
      localDirty.current = false
      toast.error(errorMessage(err, 'Failed to create entry'))
    }
  }

  const goToMonth = (next: Date) => {
    setCurrentMonth(next)
    setAnnouncement(`Moved to ${formatUtcDate(next, 'LLLL yyyy')}`)
  }

  const handleChipClick = (entryId: string) => {
    navigate(`/page/${entryId}`)
  }

  const monthLabel = formatUtcDate(currentMonth, 'LLLL yyyy')

  return (
    <div className="flex flex-1 flex-col overflow-auto px-4 py-6 md:px-12 md:py-8">
      <div className="mx-auto flex w-full max-w-[1440px] flex-col">
        <div className="mb-4 flex items-center justify-between gap-3">
          <h1 className="text-2xl font-semibold text-foreground">
            {blockTitle(collection, 'Untitled database')}
          </h1>
          <div className="flex items-center gap-2">
            <DatabaseToolbar
              schema={schema}
              config={viewConfig}
              onConfigChange={userChangeViewConfig}
              disabled={!viewBlock}
              disabledReason={viewLoadError ?? 'View is still loading…'}
            />
            <PropertyEditor
              collectionId={collection.id}
              existingSchema={schema}
              onPropertyAdded={onCollectionUpdated}
            />
          </div>
        </div>

        {viewLoadError && (
          <div
            role="alert"
            className="mb-3 rounded border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-destructive"
          >
            <strong>Changes won't be saved — </strong>
            {viewLoadError}
          </div>
        )}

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
          <section role="region" aria-label="Calendar view">
            <div className="mb-3 flex items-center justify-between gap-2">
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => goToMonth(utcAddMonths(currentMonth, -1))}
                  aria-label="Previous month"
                  className="rounded border border-border bg-background p-1.5 text-muted-foreground hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
                >
                  <ChevronLeft className="h-4 w-4" aria-hidden />
                </button>
                <button
                  type="button"
                  onClick={() => goToMonth(utcStartOfCurrentMonth())}
                  className="rounded border border-border bg-background px-2 py-1 text-xs text-foreground hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
                >
                  Today
                </button>
                <button
                  type="button"
                  onClick={() => goToMonth(utcAddMonths(currentMonth, 1))}
                  aria-label="Next month"
                  className="rounded border border-border bg-background p-1.5 text-muted-foreground hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
                >
                  <ChevronRight className="h-4 w-4" aria-hidden />
                </button>
              </div>
              <h2 className="text-sm font-medium capitalize text-foreground">
                {monthLabel}
              </h2>
              <p className="text-xs text-muted-foreground">
                {entries.length === 0
                  ? '0 entries'
                  : entries.length === 1
                    ? '1 entry'
                    : `${entries.length} entries`}
              </p>
            </div>

            {loadingEntries && entries.length === 0 ? (
              <CalendarSkeleton />
            ) : (
              <CalendarGrid
                entries={entries}
                dateAxisProperty={dateAxisProperty}
                currentMonth={currentMonth}
                onCellClick={handleCellClick}
                onChipClick={handleChipClick}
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
              Retry
            </button>
          </div>
        )}
      </div>
    </div>
  )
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
  return (
    <div className="mt-4 flex flex-col items-center justify-center gap-3 rounded border border-dashed border-border px-6 py-10 text-center">
      <CalendarIcon size={32} aria-hidden className="text-muted-foreground" />
      <div>
        <p className="text-sm font-medium text-foreground">
          Calendar needs a Date column — Add one?
        </p>
        <p className="mt-1 text-xs text-muted-foreground">
          Calendar renders entries on a month grid based on a Date property.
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
  return (
    <div
      role="status"
      aria-busy="true"
      aria-label="Loading calendar entries"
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
              className="min-h-[88px] border-b border-r border-border p-1.5"
            >
              <Skeleton className="h-3 w-4" />
            </div>
          ))}
        </div>
      ))}
    </div>
  )
}
