import type { ReactNode } from 'react'
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
} from 'react'
import { useNavigate } from 'react-router'
import { toast } from 'sonner'
import { isValid, parseISO } from 'date-fns'
import { useTranslation } from 'react-i18next'
import { i18n } from '@/i18n'
import { Clock, ChevronLeft, ChevronRight } from 'lucide-react'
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
import { DatePropertyPicker } from './DatePropertyPicker'
import {
  formatUtcDate,
  formatUtcDayKey,
  moveToDay,
  utcAddDays,
  utcAddMonths,
  utcAddQuarters,
  utcStartOfMonth,
  utcStartOfQuarter,
  utcStartOfWeekMonday,
} from './calendarDate'
import {
  TimelineGrid,
  addZoomUnits,
  snapToZoom,
  toIso,
  type TimelineZoom,
} from './TimelineGrid'
import { EntryAgenda, type AgendaBucket } from './EntryAgenda'
import { useEntryActions } from './useEntryActions'
import { useIsMobile } from '@/hooks/use-is-mobile'
import { isProtected } from '@/lib/crypto/values'

const ZOOM_LEVELS: readonly TimelineZoom[] = ['day', 'week', 'month', 'quarter'] as const

interface TimelineViewProps {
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
 * Story 2.8 — Timeline view. Same data flow as Calendar / Kanban /
 * Gallery (default view, filtered entries, debounced PATCH, realtime
 * subscription); horizontal-axis bar layout with zoom-aware ticks.
 *
 * Reuses Calendar's Date-axis convention: `viewConfig.groupBy`
 * doubles as the date-axis selector (auto-pick when exactly one Date
 * property exists; `<DatePropertyPicker>` when multiple; empty state
 * when none). The current zoom + viewport anchor are TRANSIENT (not
 * persisted to viewConfig) — same precedent as Calendar's `currentMonth`.
 */
export function TimelineView({
  collection,
  viewBlock,
  onCollectionUpdated,
  viewTabs,
  onViewBlockChanged,
  onEntryCreated,
  readOnly = false,
  embedded = false,
  titleAction,
}: TimelineViewProps) {
  const { t, i18n: i18nInstance } = useTranslation(['databaseLayouts', 'common'])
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
    return { ...parsed, viewType: 'timeline' }
  })
  // databases/embed-linked-views — where settings are saved and whether
  // they may be; new entries go through the view (prefill, hidden hint).
  const viewSource = useViewSource()
  const createEntryInView = useCreateEntryInView(collection, viewBlock, viewConfig)

  const [entries, setEntries] = useState<Block[]>([])
  const [loadingEntries, setLoadingEntries] = useState(true)
  const [entriesError, setEntriesError] = useState<string | null>(null)

  const [zoom, setZoom] = useState<TimelineZoom>('month')
  const [viewportAnchor, setViewportAnchor] = useState<Date>(() =>
    utcStartOfMonth(new Date()),
  )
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
  const isMobile = useIsMobile()
  // Phone agenda headings follow the zoom unit (stable per zoom so the
  // agenda's grouping is not recomputed on every render).
  // The bucket labels are text: rebuild them when the language changes.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const agendaBucket = useMemo(() => timelineBucket(zoom), [zoom, i18nInstance.language])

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
    setViewConfig({ ...parsed, viewType: 'timeline' })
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
      // Dismiss any prior persistent error toast on success.
      toast.dismiss('timeline-entries-error')
    } catch (err) {
      if (!mountedRef.current) return
      if (seq !== refetchSeq.current) return
      const msg = layoutErrorMessage(err, i18n.t('databaseLayouts:shared.loadEntriesFailed'))
      setEntriesError(msg)
      toast.error(msg, { id: 'timeline-entries-error', duration: Infinity })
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

  // Dismiss the persistent error toast on unmount so it does not
  // outlive the Timeline view.
  useEffect(() => {
    return () => {
      toast.dismiss('timeline-entries-error')
    }
  }, [])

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

  // Schema may be malformed; fall back so all hooks stay unconditional.
  const schema: Property[] = useMemo(
    () => (schemaResult.kind === 'ok' ? schemaResult.value : []),
    [schemaResult],
  )

  // Resolve the date-axis property — Calendar-mirroring heuristic.
  const dateProperties = useMemo(
    () => schema.filter((p) => p.type === 'date'),
    [schema],
  )
  const dateAxisProperty: Property | null = useMemo(() => {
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
  }, [schema, dateProperties, viewConfig.groupBy])

  // Viewport bounds derived from anchor + zoom.
  const { viewportStart, viewportEnd } = useMemo(() => {
    switch (zoom) {
      case 'day':
        return {
          viewportStart: utcAddDays(viewportAnchor, -15),
          viewportEnd: utcAddDays(viewportAnchor, 15),
        }
      case 'week':
        return {
          viewportStart: utcStartOfWeekMonday(utcAddDays(viewportAnchor, -7 * 12)),
          viewportEnd: utcStartOfWeekMonday(utcAddDays(viewportAnchor, 7 * 12)),
        }
      case 'month':
        return {
          viewportStart: utcStartOfMonth(utcAddMonths(viewportAnchor, -6)),
          viewportEnd: utcStartOfMonth(utcAddMonths(viewportAnchor, 6)),
        }
      case 'quarter':
        return {
          viewportStart: utcStartOfQuarter(utcAddQuarters(viewportAnchor, -4)),
          viewportEnd: utcStartOfQuarter(utcAddQuarters(viewportAnchor, 4)),
        }
    }
  }, [viewportAnchor, zoom])

  // Per-drag rollback snapshots, keyed by entryId — concurrent drags
  // rollback independently (mirrors KanbanView's preDragSnapshots).
  const preDragSnapshots = useRef(new Map<string, Block[]>())
  const [optimisticEntryIds, setOptimisticEntryIds] = useState<Set<string>>(
    () => new Set(),
  )
  // Gate `handleLaneClick` so a double-click doesn't push two
  // placeholders + race two `createEntry` requests (E6 fix).
  const isCreatingLaneEntryRef = useRef(false)

  const markOptimistic = (id: string, on: boolean) => {
    setOptimisticEntryIds((prev) => {
      const next = new Set(prev)
      if (on) next.add(id)
      else next.delete(id)
      return next
    })
  }

  // All hooks above. Conditional returns and event handlers below.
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

  const handleBarClick = (entryId: string) => {
    navigate(`/page/${entryId}`)
  }

  // Drag pre-roll: capture rollback snapshot + arm localDirty BEFORE
  // any optimistic mutation so a subscription event arriving mid-drag
  // is correctly ignored, and an Escape during the drag has a
  // snapshot to restore (B9 / A5 fix).
  const handleBarDragStart = (entryId: string) => {
    preDragSnapshots.current.set(entryId, entries)
    localDirty.current = true
  }

  const handleBarDragCancel = (entryId: string) => {
    const snapshot = preDragSnapshots.current.get(entryId)
    if (snapshot && mountedRef.current) {
      setEntries(snapshot)
      preDragSnapshots.current.delete(entryId)
    }
    localDirty.current = false
    markOptimistic(entryId, false)
    const entry = entries.find((e) => e.id === entryId)
    if (entry) {
      const title = blockTitle(entry, t('common:untitled'))
      // Spec wording: "Move cancelled, {title} returned to {date}"
      // (A7) — we may not have the original date string handy if the
      // snapshot was already restored, so the simpler phrasing is
      // fine and matches the live-region's character budget.
      setAnnouncement(t('timeline.moveCancelled', { title }))
    }
  }

  const handleBarDrag = async (entryId: string, deltaTicks: number) => {
    if (readOnly) return
    if (!dateAxisProperty) return
    if (deltaTicks === 0) {
      // No-op — also clean up any snapshot/dirty state armed in
      // handleBarDragStart.
      handleBarDragCancel(entryId)
      return
    }
    // Re-read the entry's CURRENT date from state — a subscription
    // event may have updated it during the drag (E3 fix).
    const entry = entries.find((e) => e.id === entryId)
    if (!entry) {
      handleBarDragCancel(entryId)
      return
    }
    const rawValue =
      entry.properties.values &&
      typeof entry.properties.values === 'object'
        ? (entry.properties.values as Record<string, unknown>)[dateAxisProperty.name]
        : undefined
    // access/enforce-encryption-tiers — a protected date is never moved
    // by drag (it would be written back in clear); a string only here.
    if (typeof rawValue !== 'string' || !rawValue) {
      handleBarDragCancel(entryId)
      return
    }
    const currentDate = parseISO(rawValue)
    if (!isValid(currentDate)) {
      handleBarDragCancel(entryId)
      return
    }
    const currentSnapped = snapToZoom(currentDate, zoom)
    const newDate = addZoomUnits(currentSnapped, zoom, deltaTicks)
    const newIso = toIso(newDate)
    // Snapped-vs-snapped no-op (E10): handles non-midnight stored
    // ISOs that would otherwise differ from `newIso` after snapping.
    if (toIso(currentSnapped) === newIso) {
      handleBarDragCancel(entryId)
      return
    }
    await commitMove(entry, newIso)
  }

  // `platform/adapt-mobile-layout` — the phone agenda's "move to another
  // day" sheet. Same write as a bar drag; the pre-roll a drag start does
  // (snapshot + localDirty) happens here, and a second move of an entry
  // whose first move is still saving is ignored.
  const handleAgendaReschedule = async (entryId: string, newIso: string) => {
    if (readOnly) return
    if (!dateAxisProperty) return
    if (preDragSnapshots.current.has(entryId)) return
    const entry = entries.find((e) => e.id === entryId)
    if (!entry) return
    const current = (entry.properties.values as Record<string, unknown> | undefined)?.[dateAxisProperty.name]
    if (dateAxisProperty.protection || isProtected(current)) return
    handleBarDragStart(entryId)
    await commitMove(entry, newIso)
  }

  // Optimistic write of a new date, rolled back on failure. The caller
  // has already stored the rollback snapshot and armed localDirty.
  const commitMove = async (entry: Block, dayIso: string) => {
    if (!dateAxisProperty) return
    const newIso = moveToDay(
      (entry.properties.values as Record<string, unknown> | undefined)?.[dateAxisProperty.name],
      dayIso,
    )
    const entryId = entry.id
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
    const dateLabel = formatUtcDate(new Date(dayIso), 'd MMMM yyyy')
    setAnnouncement(
      t('calendar.movedEntry', { title: blockTitle(entry, t('common:untitled')), date: dateLabel }),
    )
    markOptimistic(entryId, true)
    try {
      const updated = await saveEntryValues(
        entry,
        { [dateAxisProperty.name]: newIso } satisfies EntryValues,
        { collection },
      )
      if (!mountedRef.current) {
        localDirty.current = false
        markOptimistic(entryId, false)
        return
      }
      refetchSeq.current++
      setEntries((prev) => prev.map((e) => (e.id === entryId ? updated : e)))
      preDragSnapshots.current.delete(entryId)
      localDirty.current = false
      markOptimistic(entryId, false)
      // Reconcile any subscription events suppressed during the
      // drag's localDirty window (B2 / E2 fix). A concurrent write
      // from another client would otherwise be silently discarded.
      void refetchEntries()
    } catch (err) {
      const snapshot = preDragSnapshots.current.get(entryId)
      if (snapshot && mountedRef.current) {
        setEntries(snapshot)
        preDragSnapshots.current.delete(entryId)
      }
      localDirty.current = false
      markOptimistic(entryId, false)
      const entryTitle = blockTitle(entry, t('common:untitled'))
      setAnnouncement(t('timeline.moveCancelled', { title: entryTitle }))
      const kept = keepRefusedCell(err, {
        entryId,
        entryTitle: blockTitle(entry, ''),
        column: dateAxisProperty.name,
        value: newIso,
      })
      if (!kept) toast.error(layoutErrorMessage(err, t('shared.rescheduleFailed')))
    }
  }

  const handleLaneClick = async (snappedIso: string) => {
    if (readOnly) return
    if (!dateAxisProperty) return
    // Race guard: a second click while the first `createEntry` is in
    // flight would push another placeholder and start a parallel
    // request — short-circuit (E6 fix).
    if (isCreatingLaneEntryRef.current) return
    isCreatingLaneEntryRef.current = true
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
        values: { [dateAxisProperty.name]: snappedIso },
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
    const dateLabel = formatUtcDate(new Date(snappedIso), 'd MMMM yyyy')
    // Announce pre-await so SR users hear the action during the
    // network round-trip rather than only after navigation (A6 fix).
    setAnnouncement(t('calendar.createdOn', { date: dateLabel }))
    try {
      const created = await createEntryInView({
        values: { [dateAxisProperty.name]: snappedIso } satisfies EntryValues,
      })
      if (!mountedRef.current) {
        localDirty.current = false
        isCreatingLaneEntryRef.current = false
        return
      }
      refetchSeq.current++
      setEntries((prev) => prev.map((e) => (e.id === tempId ? created : e)))
      localDirty.current = false
      isCreatingLaneEntryRef.current = false
      onEntryCreated?.(created)
      navigate(`/page/${created.id}`)
    } catch (err) {
      if (!mountedRef.current) {
        localDirty.current = false
        isCreatingLaneEntryRef.current = false
        return
      }
      setEntries((prev) => prev.filter((e) => e.id !== tempId))
      localDirty.current = false
      isCreatingLaneEntryRef.current = false
      toast.error(layoutErrorMessage(err, t('shared.createEntryFailed')))
    }
  }

  const goToZoom = (z: TimelineZoom) => {
    if (z === zoom) return
    setZoom(z)
    setAnnouncement(t('timeline.zoomAnnouncement', { zoom: t(`timeline.zoomName.${z}`) }))
  }

  // ArrowKey nav across the zoom radiogroup (A1 fix). Wraps around so
  // ArrowLeft on Day jumps to Quarter, ArrowRight on Quarter jumps to
  // Day. Mirrors the implicit behavior of native radio groups.
  const handleZoomRadiogroupKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return
    e.preventDefault()
    const idx = ZOOM_LEVELS.indexOf(zoom)
    if (idx === -1) return
    const len = ZOOM_LEVELS.length
    const nextIdx = e.key === 'ArrowRight' ? (idx + 1) % len : (idx - 1 + len) % len
    goToZoom(ZOOM_LEVELS[nextIdx])
  }

  // Each shift advances by ~half the visible viewport span so a
  // single click clears most of the prior view while keeping enough
  // overlap for orientation (B7 fix — previously Day shifted by only
  // 7 of 31 ticks, making nav inconsistent with the other zooms).
  const shiftViewport = (direction: -1 | 1) => {
    setViewportAnchor((prev) => {
      switch (zoom) {
        case 'day':
          // viewport ±15 days (31 ticks) → shift 15 days = half-width.
          return utcAddDays(prev, direction * 15)
        case 'week':
          // viewport ±12 weeks → shift 12 weeks = half-width.
          return utcAddDays(prev, direction * 7 * 12)
        case 'month':
          // viewport ±6 months → shift 6 months = half-width.
          return utcAddMonths(prev, direction * 6)
        case 'quarter':
          // viewport ±4 quarters → shift 4 quarters = half-width.
          return utcAddQuarters(prev, direction * 4)
      }
    })
  }

  const goToToday = () => {
    const now = new Date()
    switch (zoom) {
      case 'day':
        setViewportAnchor(
          new Date(
            Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), now.getUTCDate()),
          ),
        )
        break
      case 'week':
        setViewportAnchor(utcStartOfWeekMonday(now))
        break
      case 'month':
        setViewportAnchor(utcStartOfMonth(now))
        break
      case 'quarter':
        setViewportAnchor(utcStartOfQuarter(now))
        break
    }
  }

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
          <TimelineEmptyState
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
          <section
            role="region"
            aria-label={t('timeline.region', {
              count: entries.length,
              from: formatUtcDate(viewportStart, 'd MMM yyyy'),
              to: formatUtcDate(viewportEnd, 'd MMM yyyy'),
            })}
          >
            <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => shiftViewport(-1)}
                  aria-label={t(`timeline.previous.${zoom}`)}
                  className="rounded border border-border bg-background p-1.5 pointer-coarse:min-h-11 pointer-coarse:min-w-11 text-muted-foreground hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
                >
                  <ChevronLeft className="h-4 w-4" aria-hidden />
                </button>
                <button
                  type="button"
                  onClick={goToToday}
                  aria-label={t('common:dates.today')}
                  className="rounded border border-border bg-background px-2 py-1 pointer-coarse:min-h-11 pointer-coarse:min-w-11 text-xs text-foreground hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
                >
                  {t('common:dates.today')}
                </button>
                <button
                  type="button"
                  onClick={() => shiftViewport(1)}
                  aria-label={t(`timeline.next.${zoom}`)}
                  className="rounded border border-border bg-background p-1.5 pointer-coarse:min-h-11 pointer-coarse:min-w-11 text-muted-foreground hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
                >
                  <ChevronRight className="h-4 w-4" aria-hidden />
                </button>
              </div>
              <div
                role="radiogroup"
                aria-label={t('timeline.zoomGroup')}
                onKeyDown={handleZoomRadiogroupKeyDown}
                className="flex items-center gap-1"
              >
                {ZOOM_LEVELS.map((z) => (
                  <button
                    key={z}
                    type="button"
                    role="radio"
                    aria-checked={zoom === z}
                    onClick={() => goToZoom(z)}
                    className={`rounded px-2 py-1 text-xs pointer-coarse:min-h-11 hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring ${
                      zoom === z ? 'bg-muted text-foreground' : 'text-muted-foreground'
                    }`}
                  >
                    {t(`timeline.zoom.${z}`)}
                  </button>
                ))}
              </div>
              <p className="text-xs text-muted-foreground">
                {t('shared.entryCount', { count: entries.length })}
              </p>
            </div>

            {loadingEntries && entries.length === 0 ? (
              <TimelineSkeleton />
            ) : (
              <>
                {isMobile ? (
                  <EntryAgenda
                    entries={entries}
                    dateAxisProperty={dateAxisProperty}
                    schema={schema}
                    rangeStart={viewportStart}
                    rangeEnd={addZoomUnits(viewportEnd, zoom, 1)}
                    bucket={agendaBucket}
                    todayKey={agendaBucket(localToday()).key}
                    onOpen={handleBarClick}
                    onCreate={
                      readOnly ? undefined : () => void handleLaneClick(toIso(localToday()))
                    }
                    createLabel={t('timeline.newEntryToday')}
                    emptyLabel={t('timeline.emptyPeriod')}
                    onReschedule={
                      readOnly
                        ? undefined
                        : (entryId, newIso) => void handleAgendaReschedule(entryId, newIso)
                    }
                    actions={entryActions}
                  />
                ) : (
                <>
                {entries.length === 0 && (
                  <p
                    role="status"
                    className="mb-2 text-sm text-muted-foreground"
                  >
                    {t('timeline.firstEntryHint')}
                  </p>
                )}
                <TimelineGrid
                  entries={entries}
                  dateAxisProperty={dateAxisProperty}
                  zoom={zoom}
                  viewportStart={viewportStart}
                  viewportEnd={viewportEnd}
                  optimisticEntryIds={optimisticEntryIds}
                  onBarClick={handleBarClick}
                  entryActions={entryActions}
                  onBarDrag={handleBarDrag}
                  onBarDragStart={handleBarDragStart}
                  onBarDragCancel={handleBarDragCancel}
                  onLaneClick={handleLaneClick}
                  onViewportShift={shiftViewport}
                />
                </>
                )}
              </>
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

/** Today's calendar day as the user sees it, at UTC midnight (the
 *  storage convention of Date values). */
function localToday(): Date {
  const now = new Date()
  return new Date(Date.UTC(now.getFullYear(), now.getMonth(), now.getDate()))
}

/** Phone agenda: one heading per zoom unit (day, week, month, quarter). */
function timelineBucket(zoom: TimelineZoom): (day: Date) => AgendaBucket {
  return (day) => {
    const start = snapToZoom(day, zoom)
    const key = formatUtcDayKey(start)
    switch (zoom) {
      case 'day':
        return { key, label: formatUtcDate(start, 'EEEE d MMMM yyyy') }
      case 'week':
        return {
          key,
          label: i18n.t('databaseLayouts:timeline.weekOf', {
            date: formatUtcDate(start, 'd MMMM yyyy'),
          }),
        }
      case 'month':
        return { key, label: formatUtcDate(start, 'LLLL yyyy') }
      case 'quarter':
        return {
          key,
          label: i18n.t('databaseLayouts:timeline.quarterLabel', {
            quarter: Math.floor(start.getUTCMonth() / 3) + 1,
            year: start.getUTCFullYear(),
          }),
        }
    }
  }
}

interface TimelineEmptyStateProps {
  collection: Block
  schema: Property[]
  onPropertyAdded: (updated: Block) => void
}

function TimelineEmptyState({
  collection,
  schema,
  onPropertyAdded,
}: TimelineEmptyStateProps) {
  const { t } = useTranslation(['databaseLayouts', 'common'])
  return (
    <div className="mt-4 flex flex-col items-center justify-center gap-3 rounded border border-dashed border-border px-6 py-10 text-center">
      <Clock size={32} aria-hidden className="text-muted-foreground" />
      <div>
        <p className="text-sm font-medium text-foreground">
          {t('timeline.empty.title')}
        </p>
        <p className="mt-1 text-xs text-muted-foreground">
          {t('timeline.empty.hint')}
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

function TimelineSkeleton() {
  const { t } = useTranslation(['databaseLayouts', 'common'])
  return (
    <div
      role="status"
      aria-busy="true"
      aria-label={t('timeline.loading')}
      className="rounded border border-border"
    >
      <div className="flex border-b border-border bg-muted/30">
        {Array.from({ length: 8 }).map((_, i) => (
          <Skeleton key={`hdr-${i}`} className="m-1 h-3 w-16" />
        ))}
      </div>
      <div className="relative h-[180px] p-2">
        {Array.from({ length: 6 }).map((_, i) => (
          <Skeleton
            key={`bar-${i}`}
            className="mb-1 h-7"
            style={{
              width: `${80 + ((i * 17) % 80)}px`,
              marginLeft: `${(i * 53) % 220}px`,
            }}
          />
        ))}
      </div>
    </div>
  )
}
