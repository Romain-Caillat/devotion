import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react'
import { useNavigate, useParams } from 'react-router'
import { toast } from 'sonner'
import {
  ApiError,
  getBlockGql,
  getOrCreateCollectionViewByViewType,
  setActiveViewType as setActiveViewTypeApi,
} from '@/lib/api'
import { parseActiveViewType, type Block, type ViewType } from '@/lib/types'
import { errorMessage } from '@/lib/utils'
import { Skeleton } from '@/components/ui/skeleton'
import { TableView } from './TableView'
import { KanbanView } from './KanbanView'
import { CalendarView } from './CalendarView'
import { GalleryView } from './GalleryView'
import { TimelineView } from './TimelineView'
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription'
import { useDebouncedEffect } from '@/lib/useDebouncedEffect'
import { ShareDialog, useEffectiveRole } from '@/features/permissions'
import { Button } from '@/components/ui/button'
import { effectiveAtLeast } from '@/lib/types'

/**
 * Top-level route for `/database/:id`.
 *
 * Story 2.4 — fetches the collection block and dispatches to the
 * default view's renderer.
 *
 * Story 2.9 — owns the per-(collection × viewType) view block fetch and
 * caches resolved blocks by viewType so flipping back to a previously-
 * loaded tab is instant. Each child view receives its `viewBlock` as a
 * prop rather than re-fetching on its own — closes the dual-fetch
 * regression deferred from Stories 2.4-2.8 (the parent preload + the
 * child re-fetch on mount).
 *
 * Error handling keeps the user on the page with a Retry affordance and
 * a persistent error toast — we DO NOT auto-navigate home on transient
 * failures (network blips, timeouts, 500s). The only branches that
 * nudge the user away are explicit `NOT_FOUND` results and "wrong
 * block type" mismatches.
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
  /**
   * Story 4.4 — read-only guest surface. Suppresses the Share trigger
   * and is threaded into every dispatched view child to disable inline
   * entry creation + cell editing.
   */
  readOnly?: boolean
  /** Story 4.4 — block id override for the guest surface (no `:id`
   *  route param under `/share/:token`). */
  blockId?: string
  /**
   * `databases/nest-in-pages` — renders as an inline surface living
   * inside a page's body instead of the full-page route: no page-level
   * padding/centering, no Share trigger, and the child view strips its
   * own frame (border, bounded height, big title) so the database
   * reads as part of the page rather than an embed.
   */
  embedded?: boolean
  /**
   * `databases/nest-in-pages` — replacement surface for the specific
   * case "this collection does not exist (any more)". Only a NOT_FOUND
   * load failure uses it; a transient network error still shows the
   * standard Retry / Back-to-home panel, because telling the user their
   * database was deleted when the server merely hiccuped is a worse lie
   * than the one this prop exists to fix. Embedded inside a page body,
   * "Back to home" would yank the user out of the page they are
   * editing, hence the substitution.
   */
  notFoundFallback?: ReactNode
  /**
   * `databases/nest-in-pages` — control handed to the active view's
   * title row (the host page's "open as full page" link). It travels
   * down here instead of being absolutely positioned over the view by
   * the host node, which put it on the same corner as the toolbar.
   */
  titleAction?: ReactNode
}

export function DatabaseView({
  onPageCreated,
  readOnly = false,
  blockId,
  embedded = false,
  notFoundFallback,
  titleAction,
}: DatabaseViewProps = {}) {
  const { id: routeId } = useParams<{ id: string }>()
  const id = blockId ?? routeId
  const navigate = useNavigate()
  const [collection, setCollection] = useState<Block | null>(null)
  const [activeViewType, setActiveViewTypeState] = useState<ViewType>('table')
  // Story 2.9 — cache the resolved view block per viewType so flipping
  // back to a previously-loaded tab is instant. Per-mount (not global):
  // a different `DatabaseView` for a different collection has its own
  // cache, and a route navigation drops it (matches the urql
  // network-only request policy at lib/api.ts:227-240).
  const viewBlockCache = useRef<Map<ViewType, Block>>(new Map())
  const [currentViewBlock, setCurrentViewBlock] = useState<Block | null>(null)
  const [viewBlockLoadError, setViewBlockLoadError] = useState<string | null>(null)
  const [loading, setLoading] = useState(true)
  // Story 4.3 — Share dialog mounted at the tabpanel level so the
  // trigger persists across viewType switches.
  const [shareOpen, setShareOpen] = useState(false)
  const effectiveRole = useEffectiveRole(id ?? null)
  const canShare = effectiveAtLeast(effectiveRole, 'admin')
  const [error, setError] = useState<string | null>(null)
  // `databases/nest-in-pages` — set only when the collection itself is
  // gone (NOT_FOUND), never on a transient failure. Gates
  // `notFoundFallback` so an embedded view can show "Database deleted"
  // without swallowing recoverable errors.
  const [notFound, setNotFound] = useState(false)
  // Stable boolean (a ReactNode's identity changes every render, so the
  // node itself must never enter an effect's dep array).
  const hasNotFoundFallback = notFoundFallback !== undefined
  // Bumped on every Retry click to re-trigger the fetch effect.
  const [retryCounter, setRetryCounter] = useState(0)

  // Newest-fetch-wins guard for tab flips (mirror Story 2.4's pattern).
  const viewBlockSeq = useRef(0)
  // In-flight `setActiveViewTypeApi` PATCH gate — blocks the realtime
  // subscription from clobbering the user's intent before the PATCH
  // round-trips. Same dirty-flag pattern as Story 2.5 / 2.6 / 2.7 / 2.8.
  const activeViewDirty = useRef(false)

  // --- Load the collection block ---
  useEffect(() => {
    if (!id) return
    let cancelled = false
    setLoading(true)
    setError(null)
    setNotFound(false)
    // Reset the per-mount cache when the collection id changes; stale
    // view blocks from a previous collection MUST not bleed across.
    viewBlockCache.current.clear()
    setCurrentViewBlock(null)
    getBlockGql(id)
      .then((block) => {
        if (cancelled) return
        if (block.type !== 'collection') {
          const message = 'This block is not a database'
          setError(message)
          toast.error(message)
          return
        }
        setCollection(block)
        setActiveViewTypeState(parseActiveViewType(block.properties))
      })
      .catch((e) => {
        if (cancelled) return
        const message = errorMessage(e, 'Failed to load database')
        setError(message)
        const gone = e instanceof ApiError && e.code === 'NOT_FOUND'
        if (gone) setNotFound(true)
        // An embedded view renders its own "deleted" placeholder in
        // place; a toast on top of it would be redundant noise inside
        // the page the user is reading.
        if (!(gone && hasNotFoundFallback)) toast.error(message)
      })
      .finally(() => {
        if (!cancelled) setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [id, retryCounter, hasNotFoundFallback])

  // --- Fetch the view block for the active viewType (or hit the cache) ---
  useEffect(() => {
    if (!collection) return
    const cached = viewBlockCache.current.get(activeViewType)
    if (cached) {
      setCurrentViewBlock(cached)
      setViewBlockLoadError(null)
      return
    }
    const seq = ++viewBlockSeq.current
    setCurrentViewBlock(null)
    setViewBlockLoadError(null)
    getOrCreateCollectionViewByViewType(collection.id, activeViewType)
      .then((block) => {
        if (seq !== viewBlockSeq.current) return
        viewBlockCache.current.set(activeViewType, block)
        setCurrentViewBlock(block)
      })
      .catch((e) => {
        if (seq !== viewBlockSeq.current) return
        const msg = errorMessage(e, 'Failed to load view')
        setViewBlockLoadError(msg)
        toast.error(msg, { id: 'view-block-error' })
      })
  }, [collection, activeViewType])

  // --- Realtime: scope by collectionId; refresh the cache entry when ours flips ---
  useBlockChangeSubscription(
    useCallback(
      (event) => {
        if (!collection) return
        // Story 2.9 — filter at the source (closes the N×M fan-out).
        // Events from other databases never reach a `refetchEntries` call.
        if (event.collectionId && event.collectionId !== collection.id) return

        if (event.blockType === 'collection-view') {
          // Find which cached viewType this id maps to.
          const matchEntry = Array.from(viewBlockCache.current.entries()).find(
            ([, b]) => b.id === event.id,
          )
          if (!matchEntry) return
          const [vt] = matchEntry
          // Only refresh the active block; cached non-active blocks
          // can wait until the user re-flips to them (re-fetch will
          // happen at that point). This keeps cross-tab updates
          // visible without burning round-trips on idle tabs.
          if (vt !== activeViewType) return
          if (activeViewDirty.current) return
          getOrCreateCollectionViewByViewType(collection.id, vt)
            .then((updated) => {
              viewBlockCache.current.set(vt, updated)
              setCurrentViewBlock(updated)
            })
            .catch(() => {
              /* keep current dispatch */
            })
        } else if (event.id === collection.id && event.blockType === 'collection') {
          // The collection itself changed (schema mutation, activeViewType
          // PATCH from another tab). Re-pull and re-dispatch.
          if (activeViewDirty.current) return
          getBlockGql(collection.id)
            .then((updated) => {
              setCollection(updated)
              setActiveViewTypeState(parseActiveViewType(updated.properties))
            })
            .catch(() => {
              /* keep current state */
            })
        }
      },
      [collection, activeViewType],
    ),
  )

  const handleCollectionUpdated = useCallback((updated: Block) => {
    setCollection(updated)
  }, [])

  // Story 2.9 — replaces the Story 2.5 `handleViewTypeChange` that
  // owned a debounced view-config PATCH. The per-viewType state is now
  // stored in separate `collection-view` blocks (one per viewType),
  // so the parent only persists `activeViewType` on the collection.
  // Each viewType's filters/sorts/groupBy are owned by its own child
  // and persisted independently via the existing `update_view_config`
  // path inside the child's debounced PATCH.
  const handleViewTypeChange = useCallback(
    (next: ViewType) => {
      if (next === activeViewType) return
      activeViewDirty.current = true
      setActiveViewTypeState(next)
    },
    [activeViewType],
  )

  // Debounced PATCH of `activeViewType` on the collection block. Same
  // 400ms cadence as the per-view config PATCH (Story 2.4 precedent).
  useDebouncedEffect(
    () => {
      if (!activeViewDirty.current) return
      if (!collection) return
      setActiveViewTypeApi(collection.id, activeViewType)
        .then((updated) => {
          activeViewDirty.current = false
          // Bubble the updated collection into local state so the next
          // realtime event from our own write doesn't see a phantom diff.
          setCollection(updated)
        })
        .catch((e) => {
          activeViewDirty.current = false
          toast.error(errorMessage(e, 'Failed to save active view'), {
            id: 'active-view-error',
          })
        })
    },
    [activeViewType, collection?.id],
    400,
  )

  // Story 2.9 — child views call this on their PATCH-success path so
  // the parent's per-viewType cache stays coherent. Without it, a tab
  // flip away and back would silently restore the pre-edit config from
  // the cache.
  const handleViewBlockChanged = useCallback(
    (updated: Block) => {
      const raw = updated.properties.viewType
      if (typeof raw !== 'string') return
      // The persisted `viewType` IS the source of truth for cache
      // keying — we trust the wire string here because the child's
      // PATCH path already canonicalised it via `updateViewConfig`.
      const vt = raw as ViewType
      viewBlockCache.current.set(vt, updated)
      if (vt === activeViewType) {
        setCurrentViewBlock(updated)
      }
    },
    [activeViewType],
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
        className={embedded ? 'my-2' : 'flex-1 px-4 py-8 md:px-12 md:py-12'}
      >
        <div className={embedded ? 'w-full' : 'mx-auto w-full max-w-[960px]'}>
          <Skeleton className="mb-3 h-5 w-1/4" />
          <Skeleton className="h-24 w-full" />
        </div>
      </div>
    )
  }

  if (notFound && notFoundFallback) {
    return <>{notFoundFallback}</>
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

  // Wait for the per-viewType view block to load before mounting the
  // child — children now require the prop. Show a tiny inline skeleton
  // for the child surface; the toolbar / chrome is owned by the child
  // so it appears in one shot when the block resolves.
  if (!currentViewBlock) {
    return (
      <div
        role="status"
        aria-busy="true"
        aria-label="Loading view"
        className={embedded ? 'my-2' : 'flex-1 px-4 py-8 md:px-12 md:py-12'}
      >
        <div className={embedded ? 'w-full' : 'mx-auto w-full max-w-[960px]'}>
          {viewBlockLoadError && (
            <div role="alert" className="mb-3 rounded border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-destructive">
              {viewBlockLoadError}
            </div>
          )}
          <Skeleton className="mb-3 h-5 w-1/4" />
          <Skeleton className="h-24 w-full" />
        </div>
      </div>
    )
  }

  // Story 2.9 — tabpanel wrapper around the dispatched child so the
  // tablist owned by the toolbar (`<ViewSwitcher>`) has a labelled
  // panel target. The `aria-label` is intentionally generic ("Database
  // view") because the active viewType is already announced via the
  // tab's `aria-selected` state.
  const commonChildProps = {
    collection,
    viewBlock: currentViewBlock,
    onCollectionUpdated: handleCollectionUpdated,
    onViewTypeChange: handleViewTypeChange,
    onViewBlockChanged: handleViewBlockChanged,
    onEntryCreated: onPageCreated,
    readOnly,
    embedded,
    titleAction,
  } as const

  let dispatched
  if (activeViewType === 'kanban') {
    dispatched = <KanbanView {...commonChildProps} />
  } else if (activeViewType === 'calendar') {
    dispatched = <CalendarView {...commonChildProps} />
  } else if (activeViewType === 'gallery') {
    dispatched = <GalleryView {...commonChildProps} />
  } else if (activeViewType === 'timeline') {
    dispatched = <TimelineView {...commonChildProps} />
  } else {
    dispatched = <TableView {...commonChildProps} />
  }

  return (
    <div role="tabpanel" aria-label="Database view" className="flex flex-1 flex-col">
      {/* `nest-in-pages` — no Share trigger inline; the surface has no page
          chrome at all when embedded. Sharing stays a full-page action. */}
      {!embedded && canShare && id && (
        <div className="flex justify-end px-4 pt-2 md:px-12">
          <Button
            variant="ghost"
            size="sm"
            onClick={() => setShareOpen(true)}
            data-testid="database-share-trigger"
          >
            Share
          </Button>
        </div>
      )}
      {!embedded && id && (
        <ShareDialog
          open={shareOpen}
          onOpenChange={setShareOpen}
          objectId={id}
          objectKindLabel="database"
        />
      )}
      {dispatched}
    </div>
  )
}
