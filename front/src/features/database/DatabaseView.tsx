import { useCallback, useEffect, useRef, useState } from 'react'
import { useNavigate, useParams } from 'react-router'
import { toast } from 'sonner'
import { getBlockGql, getDefaultCollectionView, updateViewConfig } from '@/lib/api'
import { parseViewConfig, type Block, type ViewType } from '@/lib/types'
import { errorMessage } from '@/lib/utils'
import { Skeleton } from '@/components/ui/skeleton'
import { TableView } from './TableView'
import { KanbanView } from './KanbanView'
import { CalendarView } from './CalendarView'
import { GalleryView } from './GalleryView'
import { TimelineView } from './TimelineView'
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription'

/**
 * Top-level route for `/database/:id`.
 *
 * Fetches the collection block via the existing GraphQL `block(id)` query
 * (works for any block type) and renders the Table view. Loading state
 * uses a skeleton matching the `PageSkeleton` aesthetic.
 *
 * Error handling keeps the user on the page with a Retry affordance and a
 * persistent error toast — we DO NOT auto-navigate home on transient
 * failures (network blips, timeouts, 500s) because that strips the user's
 * context. The only branches that nudge the user away are explicit
 * `NOT_FOUND` results and "wrong block type" mismatches, which are
 * surfaced as a toast and an inline error UI but still let the user
 * navigate manually via the sidebar.
 */
interface DatabaseViewProps {
  /**
   * Bubbles freshly-created entries back up to App.tsx so the global
   * `pages` state (used by Breadcrumbs, the sidebar tree, mentions)
   * reflects the new block immediately — without waiting for the
   * realtime subscription. Optional so existing tests that mount
   * DatabaseView in isolation don't have to wire it up.
   */
  onPageCreated?: (page: Block) => void
}

export function DatabaseView({ onPageCreated }: DatabaseViewProps = {}) {
  const { id } = useParams<{ id: string }>()
  const navigate = useNavigate()
  const [collection, setCollection] = useState<Block | null>(null)
  const [viewType, setViewType] = useState<ViewType | null>(null)
  // Tracked so the realtime subscription only refetches when THIS
  // collection's view block changes (review M10 — the previous code
  // refetched on any collection-view event in any database, an N+1
  // storm at scale).
  const [viewBlockId, setViewBlockId] = useState<string | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)
  // Bumped on every Retry click to re-trigger the fetch effect.
  const [retryCounter, setRetryCounter] = useState(0)

  useEffect(() => {
    if (!id) return
    let cancelled = false
    setLoading(true)
    setError(null)
    getBlockGql(id)
      .then(async (block) => {
        if (cancelled) return
        if (block.type !== 'collection') {
          const message = 'This block is not a database'
          setError(message)
          toast.error(message)
          return
        }
        setCollection(block)
        // Story 2.5: preload the default view so the initial render
        // dispatches to TableView or KanbanView without a visible flip.
        try {
          const view = await getDefaultCollectionView(block.id)
          if (cancelled) return
          const parsed = parseViewConfig(view.properties)
          persistedConfigRef.current = parsed
          setViewType(parsed.viewType)
          setViewBlockId(view.id)
        } catch {
          // Non-fatal: default to Table if the view load fails. The
          // child component will surface its own error banner.
          setViewType('table')
        }
      })
      .catch((e) => {
        if (cancelled) return
        const message = errorMessage(e, 'Failed to load database')
        setError(message)
        toast.error(message)
      })
      .finally(() => {
        if (!cancelled) setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [id, retryCounter])

  // Realtime: when the view block's viewType flips (from another tab),
  // re-dispatch locally. The child view owns the `blockChanged`
  // subscription for its own config; this higher-level hook only
  // watches for the viewType key — and ONLY for our own view block,
  // not every collection-view in the system.
  useBlockChangeSubscription(
    useCallback(
      (event) => {
        if (!collection) return
        if (event.blockType !== 'collection-view') return
        if (!viewBlockId || event.id !== viewBlockId) return
        // Local intent in flight — don't override with stale server state.
        if (viewTypeDirty.current) return
        getDefaultCollectionView(collection.id)
          .then((v) => {
            if (viewTypeDirty.current) return
            setViewType(parseViewConfig(v.properties).viewType)
          })
          .catch(() => {
            /* keep current dispatch */
          })
      },
      [collection, viewBlockId],
    ),
  )

  const handleCollectionUpdated = useCallback((updated: Block) => {
    setCollection(updated)
  }, [])

  // Track the latest persisted view config so a viewType flip can
  // PATCH the FULL config (filters / sorts / groupBy preserved) — the
  // backend's strip-then-merge would otherwise wipe non-viewType keys.
  const persistedConfigRef = useRef<ReturnType<typeof parseViewConfig> | null>(null)
  // Bug — the subscription handler refetches the view block and would
  // call setViewType with the SERVER's value. If the user just flipped
  // the viewType locally and the PATCH is in flight, the server still
  // serves the stale value and the subscription would clobber the user
  // intent. This ref blocks the subscription from overriding while a
  // local mutation is pending; cleared on PATCH success.
  const viewTypeDirty = useRef(false)

  // Persist the viewType immediately. The child TableView/KanbanView
  // unmounts on flip, so a debounced PATCH inside the child never
  // reaches the server. Owning the PATCH here closes that race.
  //
  // Story 2.6 review: `groupBy` semantics differ across view types
  // (Kanban → Select, Calendar → Date, Table → Select). Carrying a
  // Kanban-shaped `groupBy: "Status"` into a Calendar PATCH makes the
  // backend `validate_group_by` reject the whole config. Clear
  // `groupBy` on every flip so the destination view's auto-pick
  // resolves cleanly; the user can re-pick if multiple compatible
  // properties exist.
  const handleViewTypeChange = useCallback(
    (next: ViewType) => {
      viewTypeDirty.current = true
      setViewType(next)
      if (!viewBlockId) {
        viewTypeDirty.current = false
        return
      }
      const baseConfig = persistedConfigRef.current ?? {
        viewType: next,
        filters: [],
        sorts: [],
        groupBy: null,
      }
      const flippingViewType = baseConfig.viewType !== next
      const fullConfig = {
        ...baseConfig,
        viewType: next,
        groupBy: flippingViewType ? null : baseConfig.groupBy,
      }
      persistedConfigRef.current = fullConfig
      updateViewConfig(viewBlockId, fullConfig)
        .then(() => {
          viewTypeDirty.current = false
        })
        .catch((e) => {
          viewTypeDirty.current = false
          toast.error(errorMessage(e, 'Failed to save view type'))
        })
    },
    [viewBlockId],
  )

  const handleRetry = useCallback(() => {
    setRetryCounter((n) => n + 1)
  }, [])

  if (loading) {
    return (
      <div
        role="status"
        aria-busy="true"
        aria-label="Loading database"
        className="flex-1 px-4 py-8 md:px-12 md:py-12"
      >
        <div className="mx-auto w-full max-w-[960px]">
          <Skeleton className="mb-6 h-8 w-1/3" />
          <Skeleton className="h-32 w-full" />
        </div>
      </div>
    )
  }

  if (error || !collection) {
    return (
      <div
        role="alert"
        className="flex flex-1 flex-col items-center justify-center gap-3 text-center text-muted-foreground"
      >
        <p>{error ?? 'Database not found'}</p>
        <div className="flex gap-2">
          <button
            type="button"
            onClick={handleRetry}
            className="rounded-md border border-border bg-background px-3 py-1.5 text-sm text-foreground hover:bg-muted"
          >
            Retry
          </button>
          <button
            type="button"
            onClick={() => navigate('/')}
            className="rounded-md px-3 py-1.5 text-sm text-muted-foreground hover:text-foreground"
          >
            Back to home
          </button>
        </div>
      </div>
    )
  }

  if (viewType === 'kanban') {
    return (
      <KanbanView
        collection={collection}
        onCollectionUpdated={handleCollectionUpdated}
        onViewTypeChange={handleViewTypeChange}
        onEntryCreated={onPageCreated}
      />
    )
  }
  if (viewType === 'calendar') {
    return (
      <CalendarView
        collection={collection}
        onCollectionUpdated={handleCollectionUpdated}
        onViewTypeChange={handleViewTypeChange}
        onEntryCreated={onPageCreated}
      />
    )
  }
  if (viewType === 'gallery') {
    return (
      <GalleryView
        collection={collection}
        onCollectionUpdated={handleCollectionUpdated}
        onViewTypeChange={handleViewTypeChange}
        onEntryCreated={onPageCreated}
      />
    )
  }
  if (viewType === 'timeline') {
    return (
      <TimelineView
        collection={collection}
        onCollectionUpdated={handleCollectionUpdated}
        onViewTypeChange={handleViewTypeChange}
        onEntryCreated={onPageCreated}
      />
    )
  }
  return (
    <TableView
      collection={collection}
      onCollectionUpdated={handleCollectionUpdated}
      onViewTypeChange={handleViewTypeChange}
      onEntryCreated={onPageCreated}
    />
  )
}
