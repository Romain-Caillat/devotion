import { useLocation } from 'react-router'
import { useMemo, type ReactNode } from 'react'
import { PageTree } from './PageTree'
import { PageTreeSkeleton } from './PageTreeSkeleton'
import { SidebarSection } from './SidebarSection'
import type { Block } from '@/lib/types'
import {
  Database,
  FileText,
  LayoutDashboard,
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
  onToggleCollapse: () => void
  /** Status line pinned under the navigation (backup health). */
  footer?: ReactNode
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
  onSelectPage,
  onMovePage,
  onDeletePage,
  onDuplicatePage,
  onToggleFavorite,
  isFavorite,
  onRenamePage,
  onOpenTrash,
  onToggleCollapse,
  footer,
}: SidebarProps) {
  const location = useLocation()
  const onTrashRoute = location.pathname.startsWith('/trash')
  // Story 3.1: dashboards live in the unified `pages` payload (because
  // `list_page_tree` returns every navigable kind). They render in a
  // dedicated SidebarSection AND are excluded from the page tree below
  // so they aren't shown twice.
  const dashboardIds = useMemo(
    () => pages.filter((p) => p.type === 'dashboard').map((p) => p.id),
    [pages],
  )
  const nonDashboardPages = useMemo(
    () => pages.filter((p) => p.type !== 'dashboard'),
    [pages],
  )
  return (
    <aside
      className={`flex h-screen flex-col border-r border-border bg-sidebar text-sidebar-foreground transition-all duration-200 ${
        collapsed ? 'w-0 overflow-hidden border-r-0' : 'w-60'
      }`}
    >
      <div className="flex items-center justify-between p-3">
        <span className="text-sm font-semibold">Pages</span>
        <div className="flex items-center gap-0.5">
          <DropdownMenu>
            <DropdownMenuTrigger
              className="rounded-md p-1 text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus:ring-1 focus:ring-ring"
              aria-label="Create new"
            >
              <Plus size={16} />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="min-w-[160px]">
              <DropdownMenuItem onClick={onCreatePage}>
                <FileText size={14} className="mr-2" />
                New page
              </DropdownMenuItem>
              <DropdownMenuItem onClick={onCreateDatabase}>
                <Database size={14} className="mr-2" />
                New database
              </DropdownMenuItem>
              <DropdownMenuItem
                onClick={onCreateDashboard}
                aria-label="Create new dashboard"
              >
                <LayoutDashboard size={14} className="mr-2" />
                New dashboard
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
          <button
            onClick={onToggleCollapse}
            className="rounded-md p-1 text-muted-foreground hover:bg-muted hover:text-foreground"
            aria-label="Toggle sidebar"
          >
            <PanelLeftClose size={16} />
          </button>
        </div>
      </div>
      <nav className="flex flex-1 flex-col overflow-y-auto px-2 pb-2" aria-label="Page navigation">
        {loading ? (
          <PageTreeSkeleton />
        ) : (
          <>
            {favorites.length > 0 && (
              <SidebarSection
                title="Favorites"
                icon="star"
                pages={pages}
                pageIds={favorites}
                activePage={activePage}
                onSelectPage={onSelectPage}
              />
            )}
            {recent.length > 0 && (
              <SidebarSection
                title="Recent"
                icon="clock"
                pages={pages}
                pageIds={recent}
                activePage={activePage}
                onSelectPage={onSelectPage}
              />
            )}
            {/* Story 3.5 — Dashboards section header is always rendered
             *  (even with zero dashboards) so the per-section "+" button
             *  stays discoverable. SidebarSection itself handles the
             *  empty-body case internally. The Favorites / Recent
             *  sections still hide when empty (no `onCreate`). */}
            <SidebarSection
              title="Dashboards"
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
            {(favorites.length > 0 ||
              recent.length > 0 ||
              dashboardIds.length > 0) && (
              <div className="mx-2 my-2 border-t border-border" aria-hidden="true" />
            )}
            <div className="flex flex-1 flex-col">
              <div className="flex items-center gap-1 px-2 py-1 text-xs font-semibold uppercase tracking-wide text-muted-foreground">
                <FileText size={12} />
                <span>Pages</span>
              </div>
              <PageTree
                pages={nonDashboardPages}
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
            {onOpenTrash && (
              <button
                type="button"
                onClick={onOpenTrash}
                aria-current={onTrashRoute ? 'page' : undefined}
                className={`mt-2 flex w-full items-center gap-1.5 rounded-md px-2 py-1 text-sm hover:bg-sidebar-accent/50 ${
                  onTrashRoute
                    ? 'bg-sidebar-accent text-sidebar-accent-foreground'
                    : 'text-muted-foreground'
                }`}
              >
                <Trash2 size={14} />
                Trash
              </button>
            )}
            {footer}
          </>
        )}
      </nav>
    </aside>
  )
}

export function SidebarToggle({ onClick }: { onClick: () => void }) {
  return (
    <button
      onClick={onClick}
      className="fixed left-2 top-3 z-10 rounded-md p-1.5 text-muted-foreground hover:bg-muted hover:text-foreground"
      aria-label="Open sidebar"
    >
      <PanelLeft size={18} />
    </button>
  )
}
