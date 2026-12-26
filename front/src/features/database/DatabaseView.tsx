import { useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { useNavigate, useParams } from 'react-router'
import { toast } from 'sonner'
import { useTranslation } from 'react-i18next'
import { i18n } from '@/i18n'
import {
  ApiError,
  createView,
  deleteView,
  duplicateView,
  getBlockGql,
  getCollectionViews,
  getLinkedView,
  renameView,
  reorderViews,
  setActiveView,
  updateLinkedViewConfig,
} from '@/lib/api'
import { blockIcon, parseActiveViewId, parseViewConfig, type Block } from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { useDocumentTitle } from '@/lib/documentTitle'
import { databaseErrorText } from './errorText'
import { Skeleton } from '@/components/ui/skeleton'
import { TableView } from './TableView'
import { KanbanView } from './KanbanView'
import { CalendarView } from './CalendarView'
import { GalleryView } from './GalleryView'
import { TimelineView } from './TimelineView'
import { ViewTabs, type ViewTabsActions } from './ViewTabs'
import { parseSchema } from './schema'
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription'
import { useDebouncedEffect } from '@/lib/useDebouncedEffect'
import { ShareDialog, useEffectiveRole } from '@/features/permissions'
import { ReadOnlyBadge } from '@/components/ReadOnlyBadge'
import { GuestBaseContext } from '@/lib/entryPath'
import { Button } from '@/components/ui/button'
import { effectiveAtLeast, isConfirmedReader } from '@/lib/types'
import { nativeViewSource, readerViewSource, ViewSourceContext, type ViewSource } from './viewSource'
import { DatabaseMenu } from './DatabaseMenu'
import { DROP_DATABASE_ATTR, openDocumentCapture } from '@/features/documents/captureStore'
import { useIsOffline } from '@/features/offline/useOffline'
import { rememberCollections } from '@/lib/offline/policy'

/** The view to open: the remembered one when it still exists, else the
 *  first view of the database. */
/** The id opened is a block of another kind (a page, not a database). */
class NotADatabaseError extends Error {}

function pickActiveView(views: Block[], preferred: string | null): string | null {
  if (preferred && views.some((v) => v.id === preferred)) return preferred
  return views[0]?.id ?? null
}

/**
 * Top-level route for `/database/:id`.
 *
 * `databases/manage-named-views` — loads the collection and all its
 * named views once, renders the view strip, and dispatches the open
 * view to the renderer of its presentation. Each child view receives
 * its `viewBlock` as a prop rather than re-fetching on its own.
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
  /**
   * `databases/embed-linked-views` — render this linked view instead of
   * a database's own views: its single view (no tab strip), its own
   * settings (saved on the linked view, editable by the host page's
   * editors), the source's entries and columns (editable by the
   * source's editors). A linked view the reader may not see answers
   * NOT_FOUND, which takes `notFoundFallback` like a deleted database.
   */
  linkedViewId?: string
}

export function DatabaseView({
  onPageCreated,
  readOnly: readOnlyProp = false,
  blockId,
  embedded = false,
  notFoundFallback,
  titleAction,
  linkedViewId,
}: DatabaseViewProps = {}) {
  const { id: routeId } = useParams<{ id: string }>()
  const id = linkedViewId ?? blockId ?? routeId
  const { t } = useTranslation(['database', 'common', 'documents'])
  const navigate = useNavigate()
  const [collection, setCollection] = useState<Block | null>(null)
  // `databases/manage-named-views` — every view of the database, in tab
  // order, and the one currently open. The list doubles as the cache of
  // view blocks: switching tabs never refetches.
  const [views, setViews] = useState<Block[]>([])
  const [activeViewId, setActiveViewId] = useState<string | null>(null)
  const [loading, setLoading] = useState(true)
  // Story 4.3 — Share dialog mounted at the tabpanel level so the
  // trigger persists across view switches.
  const [shareOpen, setShareOpen] = useState(false)
  // A linked view's entries and columns follow its source; its settings
  // follow its host page (the role on the linked view itself).
  const effectiveRole = useEffectiveRole(linkedViewId ? (collection?.id ?? null) : (id ?? null))
  const pageRole = useEffectiveRole(linkedViewId ?? null)
  // Anything a guest reaches is read-only, a database inside a page too.
  const guest = useContext(GuestBaseContext) !== null
  const reader = isConfirmedReader(effectiveRole)
  const readOnly = readOnlyProp || guest || reader
  const canShare = effectiveAtLeast(effectiveRole, 'admin')
  // Managing views and remembering the open one are writes: offered to
  // editors only, never on the read-only guest surface. A linked view
  // has one view and no tab strip.
  const canEditViews = !linkedViewId && !readOnly && effectiveAtLeast(effectiveRole, 'editor')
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

  // Set when the user switched views and the choice is not saved yet.
  const activeViewDirty = useRef(false)
  // Number of view-list mutations (create, duplicate, reorder, delete)
  // in flight. Realtime refetches of the list wait until they settle so
  // an echo of our own write cannot resurrect a pre-write list.
  const viewOpsInFlight = useRef(0)

  // --- Load the collection block and its views ---
  useEffect(() => {
    if (!id) return
    let cancelled = false
    setLoading(true)
    setError(null)
    setNotFound(false)
    setViews([])
    setActiveViewId(null)
    activeViewDirty.current = false
    const load = async () => {
      if (linkedViewId) {
        const { view, source } = await getLinkedView(linkedViewId)
        return { block: source, list: [view] }
      }
      const block = await getBlockGql(id)
      if (block.type !== 'collection') {
        throw new NotADatabaseError()
      }
      const list = await getCollectionViews(block.id)
      return { block, list }
    }
    load()
      .then(({ block, list }) => {
        if (cancelled) return
        setCollection(block)
        setViews(list)
        setActiveViewId(
          pickActiveView(list, linkedViewId ? null : parseActiveViewId(block.properties)),
        )
      })
      .catch((e) => {
        if (cancelled) return
        const message =
          e instanceof NotADatabaseError
            ? i18n.t('database:view.notDatabase')
            : databaseErrorText(e, i18n.t('database:view.loadFailed'))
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
  }, [id, linkedViewId, retryCounter, hasNotFoundFallback])

  const refetchViews = useCallback(async (collectionId: string) => {
    const list = await getCollectionViews(collectionId)
    setViews(list)
    // The open view may have been deleted elsewhere: fall back to the
    // first one without recording that as the user's choice.
    setActiveViewId((current) => pickActiveView(list, current))
    return list
  }, [])

  // --- Realtime: scoped to this collection ---
  useBlockChangeSubscription(
    useCallback(
      (event) => {
        if (!collection) return
        // The linked view's own settings changed (another tab, another
        // editor of the page): take them unless the view is gone.
        if (linkedViewId && event.id === linkedViewId) {
          getLinkedView(linkedViewId)
            .then(({ view }) => setViews([view]))
            .catch(() => {
              /* keep the current settings */
            })
          return
        }
        // Filter at the source: events from other databases never reach
        // a refetch.
        if (event.collectionId && event.collectionId !== collection.id) return

        if (event.blockType === 'collection-view') {
          if (viewOpsInFlight.current > 0) return
          refetchViews(collection.id).catch(() => {
            /* keep the current tabs */
          })
        } else if (event.id === collection.id && event.blockType === 'collection') {
          // The collection itself changed (schema mutation, ...). The
          // open view is NOT taken from the remote copy: another person
          // switching views must not switch ours.
          getBlockGql(collection.id)
            .then((updated) => setCollection(updated))
            .catch(() => {
              /* keep current state */
            })
        }
      },
      [collection, refetchViews, linkedViewId],
    ),
  )

  const handleCollectionUpdated = useCallback(
    (updated: Block) => {
      // polish-columns — a column was deleted: the server rewrote the
      // views that named it, so take them again (the other tabs would
      // otherwise keep a grouping or a filter on a column that is gone).
      const columns = (b: Block | null) =>
        Array.isArray(b?.properties.schema) ? b.properties.schema.length : 0
      if (collection && columns(updated) < columns(collection)) {
        const retake = linkedViewId
          ? getLinkedView(linkedViewId).then(({ view }) => setViews([view]))
          : refetchViews(updated.id)
        retake.catch(() => {
          /* keep the current tabs */
        })
      }
      setCollection(updated)
    },
    [collection, linkedViewId, refetchViews],
  )

  const selectView = useCallback(
    (viewId: string) => {
      if (viewId === activeViewId) return
      activeViewDirty.current = true
      setActiveViewId(viewId)
    },
    [activeViewId],
  )

  // Debounced save of the open view on the collection, so the next
  // visit reopens it. Flushed on unmount: leaving right after switching
  // still remembers the switch.
  useDebouncedEffect(
    () => {
      if (!activeViewDirty.current) return
      activeViewDirty.current = false
      if (!collection || !activeViewId || !canEditViews) return
      setActiveView(collection.id, activeViewId)
        .then((updated) => setCollection(updated))
        .catch((e) => {
          toast.error(databaseErrorText(e, t('view.rememberViewFailed')), {
            id: 'active-view-error',
          })
        })
    },
    [activeViewId, collection?.id],
    400,
    { flushOnUnmount: true },
  )

  // Child views call this on their PATCH-success path so the list stays
  // coherent: without it, switching away and back would restore the
  // pre-edit settings.
  const handleViewBlockChanged = useCallback((updated: Block) => {
    setViews((prev) => prev.map((v) => (v.id === updated.id ? updated : v)))
  }, [])

  /** Run a mutation of the view list with realtime refetches held back. */
  const runViewOp = useCallback(async (op: () => Promise<void>, failure: string) => {
    viewOpsInFlight.current += 1
    try {
      await op()
    } catch (e) {
      toast.error(databaseErrorText(e, failure), { id: 'view-op-error' })
    } finally {
      viewOpsInFlight.current -= 1
    }
  }, [])

  const viewActions: ViewTabsActions | undefined = useMemo(() => {
    if (!collection || !canEditViews) return undefined
    const collectionId = collection.id
    return {
      onCreate: (viewType) =>
        void runViewOp(async () => {
          // No name: the server stores the English default, which
          // `displayViewName` shows in each viewer's own language.
          const created = await createView(collectionId, viewType)
          setViews((prev) => [...prev, created])
          activeViewDirty.current = true
          setActiveViewId(created.id)
        }, t('view.addViewFailed')),
      onRename: (view, name) =>
        void runViewOp(async () => {
          const renamed = await renameView(view.id, name)
          setViews((prev) => prev.map((v) => (v.id === renamed.id ? renamed : v)))
        }, t('view.renameViewFailed')),
      onDuplicate: (view) =>
        void runViewOp(async () => {
          const copy = await duplicateView(view.id)
          await refetchViews(collectionId)
          activeViewDirty.current = true
          setActiveViewId(copy.id)
        }, t('view.duplicateViewFailed')),
      onMove: (view, direction) =>
        void runViewOp(async () => {
          const ids = views.map((v) => v.id)
          const from = ids.indexOf(view.id)
          const to = from + direction
          if (from < 0 || to < 0 || to >= ids.length) return
          ids.splice(from, 1)
          ids.splice(to, 0, view.id)
          try {
            setViews(await reorderViews(collectionId, ids))
          } catch (e) {
            // The list changed under us (a view added elsewhere):
            // resync so the next move starts from the truth.
            await refetchViews(collectionId).catch(() => undefined)
            throw e
          }
        }, t('view.moveViewFailed')),
      onDelete: (view) =>
        void runViewOp(async () => {
          await deleteView(view.id)
          const index = views.findIndex((v) => v.id === view.id)
          const remaining = views.filter((v) => v.id !== view.id)
          setViews(remaining)
          if (view.id === activeViewId && remaining.length > 0) {
            activeViewDirty.current = true
            setActiveViewId(remaining[Math.max(0, index - 1)].id)
          }
        }, t('view.deleteViewFailed')),
    }
  }, [collection, canEditViews, runViewOp, refetchViews, views, activeViewId, t])

  // `databases/embed-linked-views` — settings saved on the linked view
  // by the page's editors; columns added by the source's editors; the
  // title opens the source.
  const collectionIdForSource = collection?.id
  const linkedSource: ViewSource | null = useMemo(() => {
    if (!linkedViewId) return null
    return {
      saveConfig: (viewBlock, config) => updateLinkedViewConfig(viewBlock.id, config),
      canEditConfig: !readOnlyProp && !guest && effectiveAtLeast(pageRole, 'editor'),
      canEditSchema: !readOnly && effectiveAtLeast(effectiveRole, 'editor'),
      openSource: () => {
        if (!collectionIdForSource) return
        window.dispatchEvent(
          new CustomEvent('devotion:navigate-page', {
            detail: { pageId: collectionIdForSource, kind: 'database' },
          }),
        )
      },
    }
  }, [linkedViewId, readOnly, readOnlyProp, guest, pageRole, effectiveRole, collectionIdForSource])

  // platform/work-offline — changing a database's structure (columns,
  // views, view settings) needs the network: offline, every such
  // control is disabled with one reason, decided here for the five
  // views and the shared header.
  const offline = useIsOffline()
  const baseSource = linkedSource ?? (readOnly ? readerViewSource : nativeViewSource)
  const source: ViewSource = useMemo(
    () =>
      offline
        ? {
            ...baseSource,
            canEditConfig: false,
            canEditSchema: false,
            structureLocked: {
              config: baseSource.canEditConfig,
              schema: baseSource.canEditSchema,
              reason: i18n.t('database:offlinePolicy.structureNeedsNetwork'),
            },
          }
        : baseSource,
    [offline, baseSource],
  )
  // What each device keeps is a write on the database, from its page.
  const canSetOffline = !linkedViewId && !readOnly && effectiveAtLeast(effectiveRole, 'editor')

  // The policy of every opened database, for the local store.
  useEffect(() => {
    if (collection) rememberCollections([collection])
  }, [collection])

  const handleRetry = useCallback(() => {
    setRetryCounter((n) => n + 1)
  }, [])

  const currentView = views.find((v) => v.id === activeViewId) ?? views[0] ?? null

  // The tab names a database opened as its own screen, as its header
  // does; one embedded in a page leaves the tab to that page.
  const shownCollection = loading || error ? null : collection
  useDocumentTitle(
    shownCollection ? blockTitle(shownCollection, t('common:untitledDatabase')) : null,
    { icon: shownCollection ? blockIcon(shownCollection) : null, skip: embedded || !!linkedViewId },
  )

  if (loading) {
    return (
      <div
        role="status"
        aria-busy="true"
        aria-label={t('view.loadingAriaLabel')}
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
        <p>{error ?? t('view.notFound')}</p>
        <div className="flex gap-2">
          <button
            type="button"
            onClick={handleRetry}
            className="rounded-md border border-border bg-background px-3 py-1.5 text-sm text-foreground hover:bg-muted"
          >
            {t('common:actions.retry')}
          </button>
          <button
            type="button"
            onClick={() => navigate('/')}
            className="rounded-md px-3 py-1.5 text-sm text-muted-foreground hover:text-foreground"
          >
            {t('view.backHome')}
          </button>
        </div>
      </div>
    )
  }

  if (!currentView) {
    // Unreachable for a readable collection (the server always returns
    // at least one view); kept so a malformed response cannot crash.
    return (
      <div role="alert" className="flex flex-1 items-center justify-center text-muted-foreground">
        <p>{t('view.noView')}</p>
      </div>
    )
  }

  const schemaResult = parseSchema(collection.properties)
  const viewTabs = linkedViewId ? undefined : (
    <ViewTabs
      views={views}
      activeViewId={currentView.id}
      schema={schemaResult.kind === 'ok' ? schemaResult.value : []}
      onSelect={selectView}
      actions={viewActions}
    />
  )

  // Keyed by view id: two views of the same presentation are distinct
  // component instances, so an edit pending on one can never be saved
  // into the other when switching between them.
  const key = currentView.id
  const childProps = {
    collection,
    viewBlock: currentView,
    onCollectionUpdated: handleCollectionUpdated,
    viewTabs,
    onViewBlockChanged: handleViewBlockChanged,
    onEntryCreated: onPageCreated,
    // A linked view's cells and "New" follow the source's role.
    readOnly: linkedSource ? readOnly || !effectiveAtLeast(effectiveRole, 'editor') : readOnly,
    embedded,
    titleAction,
  } as const
  const viewType = parseViewConfig(currentView.properties).viewType

  let dispatched
  if (viewType === 'kanban') {
    dispatched = <KanbanView key={key} {...childProps} />
  } else if (viewType === 'calendar') {
    dispatched = <CalendarView key={key} {...childProps} />
  } else if (viewType === 'gallery') {
    dispatched = <GalleryView key={key} {...childProps} />
  } else if (viewType === 'timeline') {
    dispatched = <TimelineView key={key} {...childProps} />
  } else {
    dispatched = <TableView key={key} {...childProps} />
  }

  return (
    <div
      role="tabpanel"
      aria-label={t('view.panelAriaLabel')}
      className="flex min-w-0 flex-1 flex-col"
      {...(!embedded && id && canSetOffline ? { [DROP_DATABASE_ATTR]: id } : {})}
    >
      {/* `nest-in-pages` — no Share trigger inline; the surface has no page
          chrome at all when embedded. Sharing stays a full-page action. */}
      {!embedded && id && (canShare || canSetOffline || (reader && !guest)) && (
        <div className="flex items-center justify-end gap-1 px-4 pt-2 md:px-12">
          {reader && !guest && <ReadOnlyBadge />}
          {canShare && (
            <Button
              variant="ghost"
              size="sm"
              onClick={() => setShareOpen(true)}
              data-testid="database-share-trigger"
            >
              {t('view.share')}
            </Button>
          )}
          {canSetOffline && (
            <Button
              variant="ghost"
              size="sm"
              onClick={() => openDocumentCapture({ databaseId: id })}
              aria-label={t('documents:entry.addAriaLabel')}
            >
              {t('documents:entry.add')}
            </Button>
          )}
          {canSetOffline && (
            <DatabaseMenu collection={collection} onCollectionUpdated={handleCollectionUpdated} />
          )}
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
      <ViewSourceContext.Provider value={source}>{dispatched}</ViewSourceContext.Provider>
    </div>
  )
}
