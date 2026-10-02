import { useTranslation } from 'react-i18next'
import { useLocation } from 'react-router'
import { useEffect, useMemo, useRef, type ReactNode, type TouchEvent } from 'react'
import { LONG_PRESS_MS } from '@/hooks/use-drag-sensors'
import { PageTree } from './PageTree'
import { PageTreeSkeleton } from './PageTreeSkeleton'
import { SidebarSection } from './SidebarSection'
import { SECTION_BODY_CLASS, SECTION_HEADER_CLASS } from './sidebarIndent'
import type { Block } from '@/lib/types'
import {
  Database,
  FileText,
  FileUp,
  CalendarDays,
  Home,
  LayoutDashboard,
  ListChecks,
  Mail,
  ListFilter,
  PanelLeftClose,
  PanelLeft,
  Plus,
  Trash2,
} from 'lucide-react'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'

// Re-exported indirectly via Block import — kept here for clarity.
interface SidebarProps {
  pages: Block[]
  activePage: string | undefined
  collapsed: boolean
  loading?: boolean
  favorites?: string[]
  recent?: string[]
  onCreatePage: () => void
  onCreateDatabase: () => void
  /** Story 3.1 — sidebar "+ New dashboard" affordance. */
  onCreateDashboard: () => void
  /** global-query/save-global-views — "+ New view" in the create menu,
   *  shown only when provided. Saved views have no sidebar section
   *  (intelligence/answer-questions): they open from search. */
  onCreateView?: () => void
  /** intelligence/answer-questions — the "Demander à Devotion" bar,
   *  pinned at the top of the sidebar, shown even while the tree loads. */
  ask?: ReactNode
  /** capture/photograph-documents — photo or PDF read into an entry. */
  onAddDocument?: () => void
  /**
   * Called when the user picks a page or collection in the sidebar.
   * Receives the full `Block` so the parent can branch on `block.type`
   * without doing a stale lookup against an in-memory list.
   */
  onSelectPage: (target: Block) => void
  onMovePage?: (id: string, parentId: string | null, sortOrder: number) => void
  onDeletePage?: (id: string) => void
  onDuplicatePage?: (id: string) => void
  onToggleFavorite?: (id: string) => void
  isFavorite?: (id: string) => boolean
  onRenamePage?: (id: string) => void
  onOpenTrash?: () => void
  /** global-query/build-global-calendar — opens the calendar of every
   *  database; the row is shown only when provided. */
  onOpenCalendar?: () => void
  /** capture/mark-mails-read — unread mails, the Mails row's badge. */
  mailsUnread?: number
  /** capture/sync-mailboxes — opens the person's mails; the row is shown
   *  only when provided (never on a restricted device). */
  onOpenMails?: () => void
  /** intelligence/work-in-my-space — opens the assistant's tasks; the
   *  row is shown only when provided, with `tasksWaiting` as its badge. */
  onOpenTasks?: () => void
  tasksWaiting?: number
  /**
   * `dashboards/set-home-screen` — back to the home dashboard. When
   * provided, a Home row is pinned at the top of the sidebar.
   */
  onGoHome?: () => void
  /** Id of the home dashboard, to mark the Home row as current. */
  homeId?: string
  onToggleCollapse: () => void
  /** Status line pinned under the navigation (backup health). */
  footer?: ReactNode
  /** access/account-menu — pinned at the very bottom, outside the
   *  scrolling navigation, shown even while the tree loads. */
  account?: ReactNode
  /**
   * `platform/adapt-mobile-layout` — phone layout: the sidebar becomes a
   * drawer over the content, closed by the backdrop, Escape, or its
   * close button (all routed through `onToggleCollapse`).
   */
  mobile?: boolean
}

export function Sidebar({
  pages,
  activePage,
  collapsed,
  loading,
  favorites = [],
  recent = [],
  onCreatePage,
  onCreateDatabase,
  onCreateDashboard,
  onCreateView,
  onAddDocument,
  onSelectPage,
  onMovePage,
  onDeletePage,
  onDuplicatePage,
  onToggleFavorite,
  isFavorite,
  onRenamePage,
  onOpenTrash,
  onOpenCalendar,
  onOpenMails,
  mailsUnread = 0,
  onOpenTasks,
  tasksWaiting = 0,
  onGoHome,
  homeId,
  onToggleCollapse,
  footer,
  account,
  ask,
  mobile = false,
}: SidebarProps) {
  const { t } = useTranslation(['sidebar', 'common', 'documents'])
  const { t: tasksT } = useTranslation('tasks')
  const location = useLocation()
  const drawerOpen = mobile && !collapsed
  useEffect(() => {
    if (!drawerOpen) return
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !e.defaultPrevented) onToggleCollapse()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [drawerOpen, onToggleCollapse])
  // `platform/adapt-mobile-layout` — swipe the open drawer to the left
  // to close it. A finger that rests before moving is a long press that
  // picks up a page in the tree (see `useDragSensors`), so the swipe
  // only counts when it starts moving before the long-press delay.
  const swipe = useRef<{ x: number; y: number; t: number; decided: boolean } | null>(null)
  const onDrawerTouchStart = (e: TouchEvent) => {
    const touch = e.touches[0]
    swipe.current =
      drawerOpen && e.touches.length === 1 && touch
        ? { x: touch.clientX, y: touch.clientY, t: Date.now(), decided: false }
        : null
  }
  const onDrawerTouchMove = (e: TouchEvent) => {
    const g = swipe.current
    const touch = e.touches[0]
    if (!g || g.decided || !touch) return
    const dx = touch.clientX - g.x
    const dy = touch.clientY - g.y
    if (Math.abs(dx) < 8 && Math.abs(dy) < 8) return
    // Decide once, on the first real movement: a quick leftward swipe
    // stays a candidate; anything else (a scroll, a long press) is not.
    g.decided = true
    if (Date.now() - g.t > LONG_PRESS_MS || -dx <= Math.abs(dy)) swipe.current = null
  }
  const onDrawerTouchEnd = (e: TouchEvent) => {
    const g = swipe.current
    swipe.current = null
    const touch = e.changedTouches[0]
    if (!g || !touch) return
    const dx = touch.clientX - g.x
    const dy = touch.clientY - g.y
    if (-dx >= 60 && -dx > Math.abs(dy)) onToggleCollapse()
  }
  const onTrashRoute = location.pathname.startsWith('/trash')
  const onCalendarRoute = location.pathname === '/calendar'
  const onMailsRoute = location.pathname === '/mails' || location.pathname.startsWith('/mails/')
  const onTasksRoute = location.pathname === '/tasks' || location.pathname.startsWith('/tasks/')
  const onHome =
    location.pathname === '/' || (homeId !== undefined && activePage === homeId)
  // Story 3.1: dashboards live in the unified `pages` payload (because
  // `list_page_tree` returns every navigable kind). They render in a
  // dedicated SidebarSection AND are excluded from the page tree below
  // so they aren't shown twice.
  const dashboardIds = useMemo(
    () => pages.filter((p) => p.type === 'dashboard').map((p) => p.id),
    [pages],
  )
  // Saved views never sit in the page tree: they open from search.
  const treePages = useMemo(
    () => pages.filter((p) => p.type !== 'dashboard' && p.type !== 'global-view'),
    [pages],
  )
  // `platform/adapt-mobile-layout` — on a phone the sidebar is a drawer
  // that slides over the content (with a backdrop) instead of a column
  // that squeezes it. `collapsed` then means "drawer closed", and the
  // closed drawer is `inert` so its links are neither tabbable nor
  // announced while off-screen.
  const asideClass = mobile
    ? `fixed inset-y-0 left-0 z-50 flex h-screen supports-[height:100dvh]:h-dvh w-[85vw] max-w-80 flex-col border-r border-border bg-sidebar text-sidebar-foreground shadow-xl transition-transform duration-200 ${
        collapsed ? '-translate-x-full' : 'translate-x-0'
      }`
    : `flex h-full flex-col border-r border-border bg-sidebar text-sidebar-foreground transition-all duration-200 ${
        collapsed ? 'w-0 overflow-hidden border-r-0' : 'w-60'
      }`
  return (
    <>
    {mobile && !collapsed && (
      <div
        data-testid="sidebar-backdrop"
        className="fixed inset-0 z-50 bg-black/30"
        onClick={onToggleCollapse}
        aria-hidden="true"
      />
    )}
    <aside
      className={asideClass}
      inert={mobile && collapsed ? true : undefined}
      onTouchStart={mobile ? onDrawerTouchStart : undefined}
      onTouchMove={mobile ? onDrawerTouchMove : undefined}
      onTouchEnd={mobile ? onDrawerTouchEnd : undefined}
      // The drawer spans the full screen height: keep its header below
      // the status bar and notch, and its content clear of the side
      // inset in landscape.
      style={
        mobile
          ? {
              paddingTop: 'env(safe-area-inset-top)',
              paddingLeft: 'env(safe-area-inset-left)',
              paddingBottom: 'env(safe-area-inset-bottom)',
            }
          : undefined
      }
    >
      <div className="flex items-center justify-between p-3">
        <span className="text-sm font-semibold">{t('header.title')}</span>
        <div className="flex items-center gap-0.5">
          <DropdownMenu>
            <DropdownMenuTrigger
              className="rounded-md p-1 text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus:ring-1 focus:ring-ring pointer-coarse:p-3"
              aria-label={t('create.menuLabel')}
            >
              <Plus size={16} />
            </DropdownMenuTrigger>
            <DropdownMenuContent sheet align="end" className="min-w-[160px]">
              <DropdownMenuItem onClick={onCreatePage}>
                <FileText size={14} className="mr-2" />
                {t('common:create.page')}
              </DropdownMenuItem>
              <DropdownMenuItem onClick={onCreateDatabase}>
                <Database size={14} className="mr-2" />
                {t('common:create.database')}
              </DropdownMenuItem>
              <DropdownMenuItem
                onClick={onCreateDashboard}
                aria-label={t('create.dashboardAriaLabel')}
              >
                <LayoutDashboard size={14} className="mr-2" />
                {t('common:create.dashboard')}
              </DropdownMenuItem>
              {onAddDocument && (
                <DropdownMenuItem onClick={onAddDocument} aria-label={t('documents:entry.addAriaLabel')}>
                  <FileUp size={14} className="mr-2" />
                  {t('documents:entry.add')}
                </DropdownMenuItem>
              )}
              {onCreateView && (
                <DropdownMenuItem onClick={onCreateView} aria-label={t('create.viewAriaLabel')}>
                  <ListFilter size={14} className="mr-2" />
                  {t('create.view')}
                </DropdownMenuItem>
              )}
            </DropdownMenuContent>
          </DropdownMenu>
          <button
            onClick={onToggleCollapse}
            className="rounded-md p-1 text-muted-foreground hover:bg-muted hover:text-foreground pointer-coarse:p-3"
            aria-label={mobile ? t('toggle.close') : t('toggle.collapse')}
          >
            <PanelLeftClose size={16} />
          </button>
        </div>
      </div>
      {ask}
      <nav className="flex flex-1 flex-col overflow-y-auto px-2 pb-2" aria-label={t('nav.ariaLabel')}>
        {/* `dashboards/set-home-screen` — rendered outside the loading
         *  branch so home is one click away even while the tree loads. */}
        {onGoHome && (
          <button
            type="button"
            onClick={onGoHome}
            aria-current={onHome ? 'page' : undefined}
            className={`mb-1 flex w-full items-center gap-1.5 rounded-md px-2 py-1 text-sm hover:bg-sidebar-accent/50 pointer-coarse:min-h-11 ${
              onHome
                ? 'bg-sidebar-accent text-sidebar-accent-foreground'
                : 'text-sidebar-foreground'
            }`}
          >
            <Home size={14} />
            {t('nav.home')}
          </button>
        )}
        {onOpenCalendar && (
          <button
            type="button"
            onClick={onOpenCalendar}
            aria-current={onCalendarRoute ? 'page' : undefined}
            className={`mb-1 flex w-full items-center gap-1.5 rounded-md px-2 py-1 text-sm hover:bg-sidebar-accent/50 pointer-coarse:min-h-11 ${
              onCalendarRoute
                ? 'bg-sidebar-accent text-sidebar-accent-foreground'
                : 'text-sidebar-foreground'
            }`}
          >
            <CalendarDays size={14} />
            {t('nav.calendar')}
          </button>
        )}
        {onOpenMails && (
          <button
            type="button"
            onClick={onOpenMails}
            aria-current={onMailsRoute ? 'page' : undefined}
            className={`mb-1 flex w-full items-center gap-1.5 rounded-md px-2 py-1 text-sm hover:bg-sidebar-accent/50 pointer-coarse:min-h-11 ${
              onMailsRoute
                ? 'bg-sidebar-accent text-sidebar-accent-foreground'
                : 'text-sidebar-foreground'
            }`}
          >
            <Mail size={14} />
            <span className="flex-1 text-left">{t('nav.mail')}</span>
            {mailsUnread > 0 && (
              <span
                className="rounded-full bg-primary px-1.5 text-[10px] font-medium text-primary-foreground"
                aria-label={t('nav.mailUnread', { count: mailsUnread })}
                title={t('nav.mailUnread', { count: mailsUnread })}
              >
                {mailsUnread > 99 ? '99+' : mailsUnread}
              </span>
            )}
          </button>
        )}
        {onOpenTasks && (
          <button
            type="button"
            onClick={onOpenTasks}
            aria-current={onTasksRoute ? 'page' : undefined}
            className={`mb-1 flex w-full items-center gap-1.5 rounded-md px-2 py-1 text-sm hover:bg-sidebar-accent/50 pointer-coarse:min-h-11 ${
              onTasksRoute
                ? 'bg-sidebar-accent text-sidebar-accent-foreground'
                : 'text-sidebar-foreground'
            }`}
          >
            <ListChecks size={14} />
            <span className="flex-1 text-left">{t('nav.tasks')}</span>
            {tasksWaiting > 0 && (
              <span
                className="rounded-full bg-amber-500 px-1.5 text-[10px] font-medium text-white"
                aria-label={tasksT('nav.waiting', { count: tasksWaiting })}
                title={tasksT('nav.waiting', { count: tasksWaiting })}
              >
                {tasksWaiting}
              </span>
            )}
          </button>
        )}
        {loading ? (
          <PageTreeSkeleton />
        ) : (
          <>
            {favorites.length > 0 && (
              <SidebarSection
                title={t('section.favorites')}
                icon="star"
                pages={pages}
                pageIds={favorites}
                activePage={activePage}
                onSelectPage={onSelectPage}
                onRenamePage={onRenamePage}
                onToggleFavorite={onToggleFavorite}
                isFavorite={isFavorite}
                onDeletePage={onDeletePage}
              />
            )}
            {recent.length > 0 && (
              <SidebarSection
                title={t('section.recent')}
                icon="clock"
                pages={pages}
                pageIds={recent}
                activePage={activePage}
                onSelectPage={onSelectPage}
                onRenamePage={onRenamePage}
                onToggleFavorite={onToggleFavorite}
                isFavorite={isFavorite}
                onDeletePage={onDeletePage}
              />
            )}
            {/* Story 3.5 — Dashboards section header is always rendered
             *  (even with zero dashboards) so the per-section "+" button
             *  stays discoverable. SidebarSection itself handles the
             *  empty-body case internally. The Favorites / Recent
             *  sections still hide when empty (no `onCreate`). */}
            <SidebarSection
              title={t('section.dashboards')}
              createLabel={t('common:create.dashboard')}
              icon="layout-dashboard"
              pages={pages}
              pageIds={dashboardIds}
              activePage={activePage}
              onSelectPage={onSelectPage}
              onCreate={onCreateDashboard}
              onRenamePage={onRenamePage}
              onToggleFavorite={onToggleFavorite}
              isFavorite={isFavorite}
              onDeletePage={onDeletePage}
            />
            {(favorites.length > 0 || recent.length > 0 || dashboardIds.length > 0) && (
              <div className="mx-2 my-2 border-t border-border" aria-hidden="true" />
            )}
            <div className="flex flex-1 flex-col">
              <div className={SECTION_HEADER_CLASS}>
                {/* Stands in for the chevron of the collapsible sections,
                 *  so every section icon and title lines up. */}
                <span className="w-3 shrink-0" aria-hidden="true" />
                <FileText size={12} />
                <span>{t('section.pages')}</span>
              </div>
              <div className={SECTION_BODY_CLASS}>
                <PageTree
                  pages={treePages}
                  activePage={activePage}
                  onSelectPage={onSelectPage}
                  onMovePage={onMovePage}
                  onDeletePage={onDeletePage}
                  onDuplicatePage={onDuplicatePage}
                  onToggleFavorite={onToggleFavorite}
                  isFavorite={isFavorite}
                  onRenamePage={onRenamePage}
                />
              </div>
            </div>
            {onOpenTrash && (
              <button
                type="button"
                onClick={onOpenTrash}
                aria-current={onTrashRoute ? 'page' : undefined}
                className={`mt-2 flex w-full items-center gap-1.5 rounded-md px-2 py-1 text-sm hover:bg-sidebar-accent/50 pointer-coarse:min-h-11 ${
                  onTrashRoute
                    ? 'bg-sidebar-accent text-sidebar-accent-foreground'
                    : 'text-muted-foreground'
                }`}
              >
                <Trash2 size={14} />
                {t('nav.trash')}
              </button>
            )}
            {footer}
          </>
        )}
      </nav>
      {account}
    </aside>
    </>
  )
}

export function SidebarToggle({
  onClick,
  onGoHome,
}: {
  onClick: () => void
  /**
   * `dashboards/set-home-screen` — with the sidebar collapsed its Home
   * row is gone; this keeps home one click away instead of two.
   */
  onGoHome?: () => void
}) {
  const { t } = useTranslation(['sidebar', 'common'])
  return (
    // Desktop only: `<Layout>` does not mount it on a phone, where the
    // bottom bar carries both entries (Home, Pages).
    <div className="fixed left-2 top-3 z-10 flex items-center gap-0.5">
      <button
        onClick={onClick}
        className="rounded-md p-1.5 text-muted-foreground hover:bg-muted hover:text-foreground"
        aria-label={t('toggle.open')}
      >
        <PanelLeft size={18} />
      </button>
      {onGoHome && (
        <button
          type="button"
          onClick={onGoHome}
          className="rounded-md p-1.5 text-muted-foreground hover:bg-muted hover:text-foreground"
          aria-label={t('nav.home')}
        >
          <Home size={18} />
        </button>
      )}
    </div>
  )
}
