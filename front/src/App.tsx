import { lazy, Suspense, useCallback, useEffect, useRef, useState } from 'react'
import {
  BrowserRouter,
  Navigate,
  Route,
  Routes,
  useLocation,
  useNavigate,
  useParams,
} from 'react-router'
import { AccountMenu, MobileNav, MOBILE_NAV_INSET, Sidebar, SidebarToggle } from '@/features/sidebar'
import { useIsMobile } from '@/hooks/use-is-mobile'
import { EmptyState } from '@/features/editor/EmptyState'
import { AppSignInRoute, LoginRoute, RecoverRoute, RequireAuth, SetupRoute } from '@/features/auth'
import { JoinRoute } from '@/features/household/JoinRoute'
import { OAuthAuthorizeRoute } from '@/features/agents/OAuthAuthorizeRoute'
import { AUTH_REDIRECT_EVENT, useAuth } from '@/lib/auth'
import {
  createDashboard,
  createDatabase,
  createGlobalView,
  duplicatePage,
  getBlocksByIds,
  listPageTree,
  movePage,
} from '@/lib/api'
import { createPageIn, trashBlock } from '@/features/offline/writes'
import { onPageCreatedElsewhere } from '@/features/offline/events'
import { blockRoutePath, findHomeDashboard, type Block } from '@/lib/types'
import { blockKind, blockTitle } from '@/lib/utils'
import { rememberCollections } from '@/lib/offline/policy'
import { setBlockResolver } from '@/lib/offline/kept'
import { emitPendingChanged } from '@/lib/offline/signal'
import { OfflineBanner } from '@/features/offline/OfflineBanner'
import { OfflineStatus } from '@/features/offline/OfflineStatus'
import { apiErrorText } from '@/lib/errorMessages'
import { toast } from 'sonner'
import { useTranslation } from 'react-i18next'
import { i18n } from '@/i18n'
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription'
import { useBatchedCallback } from '@/lib/useBatchedCallback'
import { useSingleFlight } from '@/lib/useSingleFlight'
import { rootedSubset } from '@/features/sidebar/pageTreeUtils'
import { useFavorites } from '@/lib/useFavorites'
import { useRecentPages } from '@/lib/useRecentPages'
import { SearchPalette, usePaletteCommands } from '@/features/search'
import { AnswerPanel } from '@/features/questions/AnswerPanel'
import { useWaitingTasks } from '@/features/tasks/useWaitingTasks'
import { useUnreadMails } from '@/features/mail/useUnreadMails'
import { AskBar } from '@/features/questions/AskBar'
import { useQuestionModel } from '@/features/questions/useQuestionModel'
import { citationPath } from '@/lib/questions'
import { setMentionablePages } from '@/lib/mentionablePages'
import { rememberReadableBlocks } from '@/lib/readableBlocks'
import { RouteFallback } from '@/components/RouteFallback'
import { BackupStatusIndicator } from '@/features/backups/BackupStatusIndicator'
import { DebugButton } from '@/features/debug/DebugButton'
import { DocumentCaptureDialog } from '@/features/documents/DocumentCaptureDialog'
import { openDocumentCapture } from '@/features/documents/captureStore'
import { DebugReporter } from '@/features/debug/DebugReporter'
import { LockIndicator } from '@/features/protection/LockIndicator'
import { setAppNavigator } from '@/lib/appNavigation'
import { DeviceHome, DeviceRequestPrompt, DeviceWall, PairDeviceRoute } from '@/features/devices'
import { getPairedDevice } from '@/lib/pairedDevice'
import { AppLinkNavigation } from '@/lib/appLink'

// Story 3.1 (AC6) — route-level code-splitting. The four heaviest views
// (PageView pulls Plate, DatabaseView pulls @tanstack/react-virtual + 5
// view types, DashboardView is empty today but inflates with widgets in
// 3.2/3.3, TrashView pulls a paginated table) become lazy chunks loaded
// on first navigation. EmptyState, Layout, and Sidebar stay eager so
// the chrome paints before any route resolves.
const PageView = lazy(() =>
  import('@/features/editor/PageView').then((m) => ({ default: m.PageView })),
)
const DatabaseView = lazy(() =>
  import('@/features/database').then((m) => ({ default: m.DatabaseView })),
)
const DashboardView = lazy(() =>
  import('@/features/dashboard').then((m) => ({ default: m.DashboardView })),
)
const TrashView = lazy(() =>
  import('@/features/trash').then((m) => ({ default: m.TrashView })),
)
// global-query/build-global-calendar — every deadline and event.
const GlobalCalendarView = lazy(() =>
  import('@/features/global-calendar').then((m) => ({ default: m.GlobalCalendarView })),
)
// capture/sync-mailboxes — the person's own copied mails.
const MailView = lazy(() =>
  import('@/features/mail').then((m) => ({ default: m.MailView })),
)
// access/build-audit-log — administrators only; rarely opened.
const TasksView = lazy(() =>
  import('@/features/tasks/TasksView').then((m) => ({ default: m.TasksView })),
)
const AuditLogView = lazy(() =>
  import('@/features/audit/AuditLogView').then((m) => ({ default: m.AuditLogView })),
)
// platform/gather-settings — every administration screen on one page.
const SettingsView = lazy(() =>
  import('@/features/settings/SettingsView').then((m) => ({ default: m.SettingsView })),
)
// global-query/save-global-views — a saved cross-database query.
const GlobalViewPage = lazy(() =>
  import('@/features/global-views').then((m) => ({ default: m.GlobalViewPage })),
)
// Story 3.6 — wall display mode. Lazy chunk pulls `<DashboardView>`'s
// already-eager-on-`/dashboard/:id` chunk; visiting `/wall/{x}` cold
// loads the small `<WallView>` wrapper + the dashboard chunk together.
const WallView = lazy(() =>
  import('@/features/dashboard').then((m) => ({ default: m.WallView })),
)
// Story 4.4 — chromeless read-only guest surface. Lazy chunk pulls the
// editor / database / dashboard view chunks it dispatches to.
const GuestView = lazy(() =>
  import('@/features/guest').then((m) => ({ default: m.GuestView })),
)

function Layout() {
  const { t } = useTranslation('shell')
  const [pages, setPages] = useState<Block[]>([])
  const [pagesLoading, setPagesLoading] = useState(true)
  // platform/work-offline — every database's device policy, as the tree says.
  useEffect(() => rememberCollections(pages), [pages])
  const [creating, setCreating] = useState(false)
  // Desktop collapse state only. On a phone the sidebar is a drawer,
  // closed by default (see `drawerOpenedAt` below), so the home
  // dashboard gets the whole screen (`dashboards/set-home-screen`).
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false)
  const [loadError, setLoadError] = useState<string | null>(null)
  const [searchOpen, setSearchOpen] = useState(false)
  // intelligence/answer-questions — the answer panel, and the question
  // it opens with (typed in the search palette), if any.
  const [ask, setAsk] = useState<{ open: boolean; question: string | null }>({ open: false, question: null })
  const questionModel = useQuestionModel()
  const navigate = useNavigate()
  // Toast actions run outside the router: they navigate through it.
  useEffect(() => {
    setAppNavigator((path) => navigate(path))
    return () => setAppNavigator(null)
  }, [navigate])
  const params = useParams()
  const { pathname } = useLocation()
  // The questions model may have changed in Réglages › Assistant: read
  // it again on the way out, and whenever the answer panel opens.
  const lastPathname = useRef(pathname)
  const reloadQuestionModel = questionModel.reload
  useEffect(() => {
    if (lastPathname.current === '/settings' && pathname !== '/settings') reloadQuestionModel()
    lastPathname.current = pathname
  }, [pathname, reloadQuestionModel])
  useEffect(() => {
    if (ask.open) reloadQuestionModel()
  }, [ask.open, reloadQuestionModel])
  // `platform/adapt-mobile-layout` — on a phone the sidebar is a drawer,
  // closed by default and independent from the desktop collapse state.
  // It remembers the path it was opened on: any navigation (a page picked
  // in the tree, the search palette, the bottom bar) closes it without an
  // effect, so it can never stay open over the page the user went to.
  const isMobile = useIsMobile()
  const [drawerOpenedAt, setDrawerOpenedAt] = useState<string | null>(null)
  const drawerOpen = isMobile && drawerOpenedAt === pathname
  const openDrawer = useCallback(() => setDrawerOpenedAt(pathname), [pathname])
  const closeDrawer = useCallback(() => setDrawerOpenedAt(null), [])
  // The catch-all `/*` route exposes the trailing path as `params['*']`.
  // Strip the `page/`, `database/`, `dashboard/` or `view/` prefix only at the
  // START of the string (anchored regex) so a stray segment mid-path
  // can never accidentally be removed.
  const activePageId = params['*']?.replace(/^(page|database|dashboard|view)\//, '')
  const { user } = useAuth()
  // intelligence/work-in-my-space — the badge of tasks waiting for an answer.
  const tasksWaiting = useWaitingTasks(onOwnDevice(user))
  const mailsUnread = useUnreadMails(onOwnDevice(user))
  const { favorites, toggleFavorite, isFavorite, removeFavorite } = useFavorites(user?.id ?? null)
  const { recent, track: trackRecent } = useRecentPages(user?.id ?? null)
  const homeDashboard = findHomeDashboard(pages, user?.id)

  // platform/work-offline — kept versions and the pending list name a
  // page from the tree. Names seen are remembered for the session: a
  // page refused because it went to the trash has left the tree by then.
  const seenBlocks = useRef(new Map<string, { name: string; path: string }>())
  useEffect(() => {
    for (const p of pages) {
      seenBlocks.current.set(p.id, { name: blockTitle(p, ''), path: blockRoutePath(p) })
    }
    emitPendingChanged()
  }, [pages])
  useEffect(() => {
    setBlockResolver((id) => seenBlocks.current.get(id))
    return () => setBlockResolver(null)
  }, [])

  // Track recent on active page change
  useEffect(() => {
    if (activePageId) {
      trackRecent(activePageId)
    }
  }, [activePageId, trackRecent])

  // Track whether we've ever successfully loaded pages. The sidebar skeleton
  // should only appear on the very first load — subsequent refreshes (triggered
  // by realtime events, navigation, etc.) should leave the existing tree
  // visible while we refetch in the background. Otherwise the skeleton swap
  // unmounts PageTree and loses its local expanded state.
  const hasLoadedOnceRef = useRef(false)
  // `platform/adapt-mobile-layout` — the tree arrives one page at a time.
  // Only the very first load draws it as it comes (the part already
  // anchored to the top level, so nothing jumps); a background refresh
  // swaps the list once, at the end, so the sidebar never shrinks back
  // to its first page. One load runs at a time: a refresh asked for
  // meanwhile is queued (once, however many are asked), so a steady
  // stream of changes can never keep cancelling a load before it lands.
  const loadTree = useCallback(() => {
    const firstLoad = !hasLoadedOnceRef.current
    if (firstLoad) setPagesLoading(true)
    const onProgress = firstLoad
      ? (soFar: Block[]) => {
          setPages(rootedSubset(soFar))
          setPagesLoading(false)
        }
      : undefined
    return listPageTree(onProgress)
      .then((p) => {
        setPages(p)
        setLoadError(null)
        hasLoadedOnceRef.current = true
      })
      // `i18n.t`, not the hook's `t`: a language change must not rebuild
      // this callback (and reload the tree).
      .catch((e) => setLoadError(apiErrorText(e, i18n.t('shell:load.failed'))))
      .finally(() => setPagesLoading(false))
  }, [])
  const refreshPages = useSingleFlight(loadTree)
  // A large import inserts pages by the thousand, each one a realtime
  // event: reload the tree once per burst rather than once per page.
  const refreshPagesSoon = useBatchedCallback(refreshPages, 300, 2000)

  useEffect(() => {
    refreshPages()
  }, [refreshPages])

  // Sync mentionable pages cache for Plate mention picker
  useEffect(() => {
    setMentionablePages(pages)
    // Every page in the sidebar is readable: page links and mentions to
    // them render without a round-trip.
    rememberReadableBlocks(pages)
  }, [pages])

  // Cmd+/ or Ctrl+/ to toggle sidebar; Cmd+K or Ctrl+K to open search;
  // Cmd+Shift+K or Ctrl+Shift+K to ask Devotion.
  useEffect(() => {
    const handler = (e: KeyboardEvent) => {
      const mod = e.metaKey || e.ctrlKey
      const k = e.key === 'k' || e.key === 'K'
      if (mod && e.key === '/') {
        e.preventDefault()
        setSidebarCollapsed((prev) => !prev)
      } else if (mod && e.shiftKey && k) {
        e.preventDefault()
        setSearchOpen(false)
        setAsk({ open: true, question: null })
      } else if (mod && k) {
        e.preventDefault()
        setSearchOpen((prev) => !prev)
      }
    }
    window.addEventListener('keydown', handler)
    return () => window.removeEventListener('keydown', handler)
  }, [])

  // Story 4.1 — listen for the auth-redirect-to-login event the
  // <AuthProvider> dispatches when refresh fails or logout fires.
  // **Review patch [P7]** — no-op when already on /login (avoids
  // double-navigate races with <RequireAuth>'s own <Navigate to=
  // "/login"> that fires on the same auth-state transition).
  useEffect(() => {
    const handler = () => {
      if (window.location.pathname === '/login') return
      navigate('/login', { replace: true })
    }
    window.addEventListener(AUTH_REDIRECT_EVENT, handler)
    return () => window.removeEventListener(AUTH_REDIRECT_EVENT, handler)
  }, [navigate])

  const handleCreatePage = useCallback(async () => {
    if (creating) return
    setCreating(true)
    try {
      const page = await createPageIn()
      setPages((prev) => [page, ...prev])
      navigate(`/page/${page.id}`)
      toast.success(t('create.done.page'))
    } catch {
      toast.error(t('create.failed.page'), { duration: Infinity })
    } finally {
      setCreating(false)
    }
  }, [creating, navigate, t])

  const handleCreateDatabase = useCallback(async () => {
    if (creating) return
    setCreating(true)
    try {
      const collection = await createDatabase()
      setPages((prev) => [collection, ...prev])
      navigate(`/database/${collection.id}`)
      toast.success(t('create.done.database'))
    } catch {
      toast.error(t('create.failed.database'), { duration: Infinity })
    } finally {
      setCreating(false)
    }
  }, [creating, navigate, t])

  // Story 3.1: mirrors handleCreateDatabase. The new dashboard ships
  // with an empty `layout: []` seed; widgets land in Story 3.2.
  const handleCreateDashboard = useCallback(async () => {
    if (creating) return
    setCreating(true)
    try {
      const dashboard = await createDashboard()
      setPages((prev) => [dashboard, ...prev])
      navigate(`/dashboard/${dashboard.id}`)
      toast.success(t('create.done.dashboard'))
    } catch {
      toast.error(t('create.failed.dashboard'), { duration: Infinity })
    } finally {
      setCreating(false)
    }
  }, [creating, navigate, t])

  // global-query/save-global-views — a new view starts with the
  // calendar's question (deadlines and events), refined on its page.
  const handleCreateView = useCallback(async () => {
    if (creating) return
    setCreating(true)
    try {
      // A name that says what the default question asks (deadlines and
      // events), in the reader's language, instead of "Untitled view".
      const view = await createGlobalView({ title: i18n.t('globalViews:defaultTitle') })
      setPages((prev) => [view, ...prev])
      navigate(blockRoutePath(view), { state: { focusTitle: true } })
      toast.success(t('create.done.view'))
    } catch {
      toast.error(t('create.failed.view'), { duration: Infinity })
    } finally {
      setCreating(false)
    }
  }, [creating, navigate, t])

  // Branch on block type so collections route to /database/:id and pages
  // route to /page/:id. The sidebar / search palette pass the full block
  // when they have it (so the type is always known at navigation time),
  // and fall back to a string id when the caller only has the id (in
  // which case we look it up in the in-memory `pages` list).
  const handleSelectPage = useCallback(
    (target: string | Block) => {
      if (typeof target !== 'string') {
        navigate(blockRoutePath(target))
        return
      }
      // ID-only callers get a lookup in the in-memory `pages` list;
      // fall back to page routing when the lookup misses (page view
      // handles "not found" more gracefully than database view does).
      const block = pages.find((p) => p.id === target)
      navigate(block ? blockRoutePath(block) : `/page/${target}`)
    },
    [navigate, pages],
  )

  const handlePageUpdated = useCallback((updated: Block) => {
    setPages((prev) => prev.map((p) => (p.id === updated.id ? updated : p)))
  }, [])

  // Optimistically push a freshly-created page into the in-memory tree
  // so consumers that depend on `pages` (Breadcrumbs in PageView, the
  // sidebar tree, the @-mention picker) reflect the new block the
  // instant the user lands on `/page/{id}` — instead of waiting for the
  // realtime subscription round-trip. Used for entries created from a
  // database view (Calendar / Timeline lane click, etc.) AND for
  // sub-pages created from inside the editor.
  //
  // De-duplicated against the existing list so the realtime event that
  // arrives a few ms later does not insert a second copy.
  const handlePageCreated = useCallback((newPage: Block) => {
    setPages((prev) => {
      if (prev.some((p) => p.id === newPage.id)) return prev
      return [...prev, newPage]
    })
  }, [])

  // platform/work-offline — a page re-created from "À récupérer" is
  // listed at once, like the shell's own creates.
  useEffect(() => onPageCreatedElsewhere(handlePageCreated), [handlePageCreated])

  const handleMovePage = useCallback(
    async (id: string, parentId: string | null, sortOrder: number) => {
      // Collections cannot be re-parented / re-ordered via drag today —
      // the backend PATCH /api/blocks/{id} rejects type changes and the
      // move semantics for a database entry belong to Story 2.3+. Bail
      // early with a typed noun so the toast is accurate, and skip the
      // pointless round-trip.
      const block = pages.find((p) => p.id === id)
      if (block?.type === 'collection') {
        toast.error(t('move.databaseNotYet'), { duration: 4000 })
        refreshPages()
        return
      }
      // Story 3.1: dashboards are top-level and have no parent picker
      // UX yet (Story 3.5 owns multi-dashboard navigation). Same
      // typed-noun bail as collections.
      if (block?.type === 'dashboard') {
        toast.error(t('move.dashboardNotYet'), { duration: 4000 })
        refreshPages()
        return
      }
      if (block?.type === 'global-view') {
        toast.error(t('move.viewNever'), { duration: 4000 })
        refreshPages()
        return
      }
      try {
        const updated = await movePage(id, parentId, sortOrder)
        setPages((prev) =>
          prev.map((p) => (p.id === updated.id ? updated : p)),
        )
      } catch (err) {
        toast.error(apiErrorText(err, t('move.failed')), { duration: Infinity })
        refreshPages()
      }
    },
    [pages, refreshPages, t],
  )

  const handleDeletePage = useCallback(
    async (id: string) => {
      const block = pages.find((p) => p.id === id)
      // Story 3.1: typed noun — the backend soft-delete path handles every
      // kind uniformly, so the only difference is the toast copy. Shared
      // with the trash surface, which lists databases too.
      const kind = blockKind(block)
      try {
        await trashBlock(block ?? { id })
        // `databases/nest-in-pages` — the backend trash cascades to every
        // living descendant (a nested database, a sub-page). Dropping
        // only the clicked id would leave those descendants in `pages`
        // with a parent that is no longer there, and `buildTree`
        // promotes a parentless block to the top level: the nested
        // database would visibly jump to the root of the sidebar and
        // open on "Database not found". Drop the whole subtree.
        setPages((prev) => {
          const doomed = new Set<string>([id])
          // Repeat until the set stops growing — `pages` is not ordered
          // parent-before-child, so one pass can miss a grandchild.
          for (;;) {
            const before = doomed.size
            for (const p of prev) {
              if (p.parentId && doomed.has(p.parentId)) doomed.add(p.id)
            }
            if (doomed.size === before) break
          }
          return prev.filter((p) => !doomed.has(p.id))
        })
        removeFavorite(id)
        if (activePageId === id) {
          navigate('/')
        }
        toast.success(t(`delete.done.${kind}`))
      } catch {
        toast.error(t(`delete.failed.${kind}`), { duration: Infinity })
      }
    },
    [activePageId, navigate, pages, removeFavorite, t],
  )

  const handleDuplicatePage = useCallback(
    async (id: string) => {
      // Story 3.1: dashboards cannot be duplicated in this story (the
      // backend duplicate_page endpoint hard-rejects non-page kinds).
      // Defensive bail — the dropdown menu won't expose Duplicate for
      // dashboards, but a stray invocation must not 500.
      const block = pages.find((p) => p.id === id)
      if (block?.type === 'dashboard') {
        toast.error(t('duplicate.dashboardNotYet'), { duration: 4000 })
        return
      }
      if (block?.type === 'global-view') {
        toast.error(t('duplicate.viewNever'), { duration: 4000 })
        return
      }
      try {
        const copy = await duplicatePage(id)
        setPages((prev) => [...prev, copy])
        toast.success(t('duplicate.done'))
      } catch (e) {
        // Surface the server's reason instead of a flat "Failed": the
        // backend refuses a page that owns a nested database (a shallow
        // copy would make both pages share one database), and that
        // explanation is the whole value of the refusal. It comes with
        // its own code (`VALIDATION_ERROR_DUPLICATE_HAS_DATABASE`).
        toast.error(apiErrorText(e, t('duplicate.failed'), 'shell'), { duration: Infinity })
      }
    },
    [pages, t],
  )

  const handleRenamePage = useCallback(
    (id: string) => {
      // Pass `focusTitle` as router state instead of firing a window
      // event after a `setTimeout(100)` race. PageView / DashboardView
      // read `location.state.focusTitle` on the next render — no timing
      // assumption, no chance of the event arriving before the title
      // input is mounted.
      //
      // Story 3.5 — dispatch by block type so dashboards (and
      // collections, which had a latent bug under the legacy hard-coded
      // `/page/{id}`) reach the right route. The legacy fallback covers
      // the not-found edge case (block missing from the in-memory
      // `pages` list), mirroring `handleSelectPage`'s posture.
      const block = pages.find((p) => p.id === id)
      const route = block ? blockRoutePath(block) : `/page/${id}`
      navigate(route, { state: { focusTitle: true } })
    },
    [navigate, pages],
  )

  const handleToggleCollapse = useCallback(() => {
    setSidebarCollapsed((prev) => !prev)
  }, [])

  // `dashboards/set-home-screen` — every home affordance and the index
  // route resolve home through `findHomeDashboard` on the live tree:
  // one source of truth for "where is home". Going straight to the
  // dashboard (rather than via `/` and its redirect) keeps a single
  // history entry per click; `/` covers the no-dashboard case.
  const homePath = homeDashboard ? blockRoutePath(homeDashboard) : '/'
  const handleGoHome = useCallback(() => navigate(homePath), [navigate, homePath])
  const onHome =
    params['*'] === '' ||
    params['*'] === undefined ||
    (homeDashboard !== undefined && activePageId === homeDashboard.id)

  const pagesRef = useRef(pages)
  useEffect(() => {
    pagesRef.current = pages
  }, [pages])
  const toCheck = useRef(new Set<string>())
  const checkTimer = useRef<ReturnType<typeof setTimeout> | null>(null)
  useEffect(
    () => () => {
      if (checkTimer.current) clearTimeout(checkTimer.current)
    },
    [],
  )
  const checkTreePagesSoon = useCallback((id: string) => {
    toCheck.current.add(id)
    if (checkTimer.current) return
    checkTimer.current = setTimeout(() => {
      checkTimer.current = null
      const ids = [...toCheck.current].slice(0, 200)
      toCheck.current.clear()
      void getBlocksByIds(ids)
        .then((found) => {
          const byId = new Map(found.map((b) => [b.id, b]))
          setPages((prev) => {
            const gone = new Set(ids.filter((id) => !byId.has(id)))
            // Descendants follow a trashed page (the trash cascades).
            for (;;) {
              const before = gone.size
              for (const p of prev) if (p.parentId && gone.has(p.parentId)) gone.add(p.id)
              if (gone.size === before) break
            }
            let changed = gone.size > 0
            const next = prev
              .filter((p) => !gone.has(p.id))
              .map((p) => {
                const fresh = byId.get(p.id)
                if (!fresh || fresh.version === p.version) return p
                changed = true
                // What the tree shows only: never a page body.
                return {
                  ...p,
                  parentId: fresh.parentId,
                  version: fresh.version,
                  properties: { ...p.properties, title: fresh.properties.title },
                }
              })
            return changed ? next : prev
          })
        })
        .catch(() => {
          /* the next tree load catches up */
        })
    }, 500)
  }, [])

  // Subscribe to real-time block changes via GraphQL subscription.
  // We only refresh the sidebar on structural changes (INSERT = new page,
  // DELETE = soft-delete to trash). Content UPDATEs fire on every keystroke
  // autosave and don't affect the page tree — refreshing on them would
  // cause constant sidebar re-renders and skeleton flicker.
  //
  // Title updates (the only UPDATE that does affect the sidebar) are handled
  // locally via handlePageUpdated when the current tab is the editor, and
  // by eventual consistency otherwise. A follow-up could add a dedicated
  // "structural change" NOTIFY event to cover that case cleanly.
  const handleBlockChange = useCallback(
    (event: { id: string; eventType: string; blockType: string }) => {
      // The sidebar tree shows pages, collections, AND dashboards
      // (Story 3.1) — all three count as structural changes for the
      // refresh.
      if (
        event.blockType !== 'page' &&
        event.blockType !== 'collection' &&
        event.blockType !== 'dashboard' &&
        event.blockType !== 'global-view'
      )
        return
      if (event.eventType === 'INSERT' || event.eventType === 'DELETE') {
        refreshPagesSoon()
        return
      }
      // A move to the trash is an UPDATE (the row stays, not alive):
      // a page of the tree that changed is checked, and leaves the tree
      // when the server no longer returns it (trashed, or out of reach).
      if (event.eventType === 'UPDATE' && pagesRef.current.some((p) => p.id === event.id)) {
        checkTreePagesSoon(event.id)
      }
    },
    [refreshPagesSoon, checkTreePagesSoon],
  )
  useBlockChangeSubscription(handleBlockChange)

  // Picking the page already open does not change the path, so the
  // drawer is closed explicitly as well.
  const handleSidebarSelect = useCallback(
    (target: Block) => {
      closeDrawer()
      handleSelectPage(target)
    },
    [closeDrawer, handleSelectPage],
  )
  const handleSidebarRename = useCallback(
    (id: string) => {
      closeDrawer()
      handleRenamePage(id)
    },
    [closeDrawer, handleRenamePage],
  )
  // Home while already home does not change the path either.
  const handleAddDocument = useCallback(() => {
    closeDrawer()
    openDocumentCapture()
  }, [closeDrawer])
  const handleSidebarGoHome = useCallback(() => {
    closeDrawer()
    handleGoHome()
  }, [closeDrawer, handleGoHome])

  const here = pages.find((p) => p.id === activePageId)
  const commands = usePaletteCommands({
    here,
    isFavorite,
    onToggleFavorite: toggleFavorite,
    navigate,
    onGoHome: handleGoHome,
    ownDevice: onOwnDevice(user),
    onCreatePage: handleCreatePage,
    onCreateDatabase: handleCreateDatabase,
    onCreateDashboard: handleCreateDashboard,
    onCreateView: handleCreateView,
    onAddDocument: handleAddDocument,
    onToggleSidebar: isMobile ? undefined : handleToggleCollapse,
    sidebarCollapsed,
  })

  return (
    <div className="flex h-screen supports-[height:100dvh]:h-dvh bg-background text-foreground">
      <Sidebar
        pages={pages}
        activePage={activePageId}
        collapsed={isMobile ? !drawerOpen : sidebarCollapsed}
        mobile={isMobile}
        loading={pagesLoading}
        favorites={favorites}
        recent={recent}
        onCreatePage={handleCreatePage}
        onCreateDatabase={handleCreateDatabase}
        onCreateDashboard={handleCreateDashboard}
        onCreateView={handleCreateView}
        onAddDocument={handleAddDocument}
        onSelectPage={handleSidebarSelect}
        onMovePage={handleMovePage}
        onDeletePage={handleDeletePage}
        onDuplicatePage={handleDuplicatePage}
        onToggleFavorite={toggleFavorite}
        isFavorite={isFavorite}
        onRenamePage={handleSidebarRename}
        onOpenTrash={() => {
          closeDrawer()
          navigate('/trash')
        }}
        onOpenCalendar={() => {
          closeDrawer()
          navigate('/calendar')
        }}
        // capture/sync-mailboxes — a person's mails, on their own trusted
        // device only: never on a paired wall (a guest link never mounts
        // this layout at all).
        onOpenMails={
          onOwnDevice(user)
            ? () => {
                closeDrawer()
                navigate('/mails')
              }
            : undefined
        }
        // intelligence/work-in-my-space — the assistant's tasks, on a
        // person's own device (never a paired wall).
        onOpenTasks={
          onOwnDevice(user)
            ? () => {
                closeDrawer()
                navigate('/tasks')
              }
            : undefined
        }
        tasksWaiting={tasksWaiting}
        mailsUnread={mailsUnread}
        onGoHome={handleSidebarGoHome}
        homeId={homeDashboard?.id}
        onToggleCollapse={isMobile ? closeDrawer : handleToggleCollapse}
        footer={
          <>
            {/* platform/gather-settings — the sidebar keeps pages; the
                backup state only shows up here when something is wrong. */}
            {/* platform/work-offline — what waits for the server, and
                what it refused for good ("À récupérer"). */}
            <OfflineStatus onNavigate={closeDrawer} />
            <BackupStatusIndicator onlyProblems />
            <DebugButton onStart={closeDrawer} />
          </>
        }
        ask={
          <AskBar
            model={questionModel.state}
            onOpen={() => {
              closeDrawer()
              setAsk({ open: true, question: null })
            }}
            onOpenSettings={() => {
              closeDrawer()
              navigate('/settings#assistant')
            }}
          />
        }
        account={
          // access/account-menu — Settings, switch account, sign out.
          <AccountMenu
            settingsActive={pathname === '/settings'}
            onOpenSettings={() => {
              closeDrawer()
              navigate('/settings')
            }}
          />
        }
      />
      {/* The floating "open sidebar" button sits over the page title; on a
          phone the bottom bar's "Pages" entry replaces it. */}
      {!isMobile && sidebarCollapsed && (
        <SidebarToggle onClick={handleToggleCollapse} onGoHome={handleGoHome} />
      )}
      {/* One bottom bar on phones, carrying both tickets: home first
          (`dashboards/set-home-screen`), then the touch shell's page
          drawer, search, trash and create sheet
          (`platform/adapt-mobile-layout`). */}
      {isMobile && (
        <MobileNav
          pagesOpen={drawerOpen}
          homeActive={onHome}
          onGoHome={handleSidebarGoHome}
          onOpenPages={drawerOpen ? closeDrawer : openDrawer}
          onOpenSearch={() => {
            closeDrawer()
            setSearchOpen(true)
          }}
          onOpenTrash={() => {
            closeDrawer()
            navigate('/trash')
          }}
          onCreatePage={handleCreatePage}
          onCreateDatabase={handleCreateDatabase}
          onCreateDashboard={handleCreateDashboard}
          onAddDocument={handleAddDocument}
        />
      )}
      {/* platform/report-ui-feedback — picker and report card, here so
          they outlive the phone drawer the Debug button sits in. */}
      <DebugReporter />
      {/* capture/photograph-documents — "Add a document" and files dropped on the app. */}
      <DocumentCaptureDialog />
      {/* access/enforce-encryption-tiers — shown only while protected
          fields are open on this device. */}
      <LockIndicator />
      <OfflineBanner bottom={isMobile ? `calc(${MOBILE_NAV_INSET} + 0.5rem)` : undefined} />
      {/* Every route renders inside this column. It is a row flex, like the
          shell was before it, so each view still stretches to the full
          height and keeps its own scroll area. On a phone it stops above
          the fixed bottom bar, so nothing scrolls underneath it. */}
      <main
        className="flex min-h-0 min-w-0 flex-1"
        // With `viewport-fit=cover` the page runs under the status bar
        // and notch; the top and side insets keep headers readable.
        style={
          isMobile
            ? {
                paddingBottom: MOBILE_NAV_INSET,
                paddingTop: 'env(safe-area-inset-top)',
                paddingLeft: 'env(safe-area-inset-left)',
                paddingRight: 'env(safe-area-inset-right)',
              }
            : undefined
        }
      >
      {loadError && (
        <div className="flex flex-1 items-center justify-center text-muted-foreground">
          <p>{loadError}</p>
        </div>
      )}
      {!loadError && (
        <Suspense fallback={<RouteFallback />}>
          <Routes>
            <Route
              index
              element={
                <RequireAuth>
                  {/* `dashboards/set-home-screen` — the app opens on the
                   *  home dashboard. Nothing is decided before the first
                   *  tree load lands: deciding on the empty initial list
                   *  would flash the first-run screen at every user who
                   *  has content. */}
                  {pagesLoading ? (
                    <RouteFallback />
                  ) : homeDashboard ? (
                    // `replace` so Back does not bounce through `/`.
                    <Navigate to={blockRoutePath(homeDashboard)} replace />
                  ) : pages.length === 0 ? (
                    <EmptyState
                      onCreatePage={handleCreatePage}
                      onCreateDatabase={handleCreateDatabase}
                      onCreateDashboard={handleCreateDashboard}
                    />
                  ) : (
                    // Content exists but no dashboard yet — don't show
                    // first-run copy (audit MEDIUM-3); offer the missing
                    // home screen instead.
                    <div className="flex flex-1 flex-col items-center justify-center gap-3 text-sm text-muted-foreground">
                      <p>
                        {isMobile
                          ? t('home.pickMobile')
                          : t('home.pickDesktop')}
                      </p>
                      <button
                        type="button"
                        onClick={handleCreateDashboard}
                        className="rounded-md border border-border px-3 py-1.5 text-foreground hover:bg-muted pointer-coarse:min-h-11"
                      >
                        {t('home.createDashboard')}
                      </button>
                    </div>
                  )}
                </RequireAuth>
              }
            />
            <Route
              path="page/:id"
              element={
                <RequireAuth>
                  <PageView
                    onPageUpdated={handlePageUpdated}
                    onPageCreated={handlePageCreated}
                    pages={pages}
                    onSelectPage={handleSelectPage}
                  />
                </RequireAuth>
              }
            />
            <Route
              path="database/:id"
              element={
                <RequireAuth>
                  <DatabaseView onPageCreated={handlePageCreated} />
                </RequireAuth>
              }
            />
            <Route
              path="dashboard/:id"
              element={
                <RequireAuth>
                  <DashboardView onPageUpdated={handlePageUpdated} />
                </RequireAuth>
              }
            />
            <Route
              path="view/:id"
              element={
                <RequireAuth>
                  <GlobalViewPage onPageUpdated={handlePageUpdated} />
                </RequireAuth>
              }
            />
            <Route
              path="trash"
              element={
                <RequireAuth>
                  <TrashView
                    onRestored={() => {
                      // A restore brings back the whole cascade subtree
                      // (`cascade_root_id`), and only the server knows
                      // which rows those were — splicing the root alone
                      // would leave a restored nested database missing
                      // from the sidebar until a reload.
                      refreshPages()
                    }}
                  />
                </RequireAuth>
              }
            />
            <Route
              path="calendar"
              element={
                <RequireAuth>
                  <GlobalCalendarView onEntryCreated={handlePageCreated} />
                </RequireAuth>
              }
            />
            <Route
              path="mails/:id?"
              element={
                <RequireAuth>
                  {onOwnDevice(user) ? <MailView /> : <Navigate to="/" replace />}
                </RequireAuth>
              }
            />
            {/* capture/send-mails — writing a mail. */}
            <Route
              path="mails/draft/:draftId"
              element={
                <RequireAuth>
                  {onOwnDevice(user) ? <MailView /> : <Navigate to="/" replace />}
                </RequireAuth>
              }
            />
            <Route
              path="tasks/:id?"
              element={
                <RequireAuth>
                  {onOwnDevice(user) ? <TasksView /> : <Navigate to="/" replace />}
                </RequireAuth>
              }
            />
            <Route
              path="settings"
              element={
                <RequireAuth>
                  <SettingsView pages={pages} />
                </RequireAuth>
              }
            />
            <Route
              path="audit"
              element={
                <RequireAuth>
                  <AuditLogView />
                </RequireAuth>
              }
            />
          </Routes>
        </Suspense>
      )}
      </main>
      <SearchPalette
        open={searchOpen}
        onClose={() => setSearchOpen(false)}
        onSelectPage={handleSelectPage}
        pages={pages}
        commands={commands}
        hereTitle={here && blockTitle(here)}
        recentPages={
          recent
            // Not the open page: Enter would go nowhere.
            .filter((id) => id !== activePageId)
            .map((id) => pages.find((p) => p.id === id))
            .filter((p): p is Block => p !== undefined)
        }
        onAsk={(question) => setAsk({ open: true, question })}
      />
      <AnswerPanel
        open={ask.open}
        onOpenChange={(open) => setAsk((prev) => ({ open, question: open ? prev.question : null }))}
        initialQuestion={ask.question}
        model={questionModel.state}
        dashboards={pages.filter((p) => p.type === 'dashboard')}
        onOpenCitation={(c) => navigate(citationPath(c))}
        onOpenSettings={() => navigate('/settings#assistant')}
      />
      {/* access/sign-in-without-password — a trusted device answers new
       *  devices' sign-in requests. A wall never sees them. */}
      {user && !getPairedDevice() && <DeviceRequestPrompt pages={pages} />}
    </div>
  )
}

/** A signed-in person's own areas (mails, the assistant's tasks), on a
 *  device that is not a paired (restricted) display. */
function onOwnDevice(user: unknown): boolean {
  return Boolean(user) && !getPairedDevice()
}

/** `/wall/:id`: through the device's access on a paired display,
 *  through the signed-in user's everywhere else. */
function WallRoute() {
  const wall = (readOnly: boolean) => (
    <Suspense fallback={<RouteFallback />}>
      <WallView readOnly={readOnly} />
    </Suspense>
  )
  if (getPairedDevice()) return <DeviceWall wall={wall} />
  return <RequireAuth>{wall(false)}</RequireAuth>
}

function App() {
  return (
    <BrowserRouter>
      {/* access/enforce-encryption-tiers — a `devotion://` link opens its
       *  page in the installed app (navigation only). */}
      <AppLinkNavigation />
      <Routes>
        {/* Story 4.1 — chromeless login route, sibling-of-`/*` so the
         *  user can reach it without mounting <Layout> (which would
         *  redirect them right back via <RequireAuth>). */}
        <Route path="/login" element={<LoginRoute />} />
        {/* platform/deploy-self-hosted — first-start owner creation,
         *  chromeless like /login. */}
        <Route path="/setup" element={<SetupRoute />} />
        {/* access/sign-in-without-password — a recovery link from the
         *  server's command line, chromeless like /login. */}
        <Route path="/recover" element={<RecoverRoute />} />
        {/* access/sign-in-from-app — the page the installed app opens in
         *  the system sign-in sheet; chromeless like /login. */}
        <Route path="/app-sign-in" element={<AppSignInRoute />} />
        {/* access/manage-household — an invitation link, opened on the
         *  invited person's own device; chromeless like /login. */}
        <Route path="/join" element={<JoinRoute />} />
        {/* intelligence/connect-claude-everywhere — OAuth consent for an
         *  MCP client (a claude.ai connector); chromeless like /login. */}
        <Route
          path="/oauth/authorize"
          element={
            <RequireAuth>
              <OAuthAuthorizeRoute />
            </RequireAuth>
          }
        />
        {/* Story 3.6 — sibling route bypasses <Layout> entirely so
         *  <Sidebar> / <SearchPalette> / Cmd+/+K key handlers never
         *  mount on the wall surface. Route specificity wins; the
         *  catch-all `/*` below still owns every other path.
         *  A paired wall display opens it with its own device access
         *  (access/register-devices); anyone else signs in. */}
        <Route path="/wall/:id" element={<WallRoute />} />
        {/* access/register-devices — chromeless and public: the new
         *  device opens the owner's pairing link; a paired display's
         *  home picks its dashboard. */}
        <Route path="/pair/:code" element={<PairDeviceRoute />} />
        <Route path="/device" element={<DeviceHome />} />
        {/* Story 4.4 — PUBLIC guest surface (no <RequireAuth>): no
         *  account needed to open a shared link. Sibling-of-`/*` so
         *  <Layout>'s sidebar / search / auth-redirect never mount.
         *  The nested `/block/:blockId` keeps the token context while
         *  navigating to in-scope descendants. */}
        <Route
          path="/share/:token"
          element={
            <Suspense fallback={<RouteFallback />}>
              <GuestView />
            </Suspense>
          }
        />
        <Route
          path="/share/:token/block/:blockId"
          element={
            <Suspense fallback={<RouteFallback />}>
              <GuestView />
            </Suspense>
          }
        />
        <Route path="/*" element={<Layout />} />
      </Routes>
    </BrowserRouter>
  )
}

export default App
