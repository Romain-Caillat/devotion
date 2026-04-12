import { PageTree } from './PageTree'
import { PageTreeSkeleton } from './PageTreeSkeleton'
import type { Block } from '@/lib/types'
import { PanelLeftClose, PanelLeft, Plus } from 'lucide-react'

interface SidebarProps {
  pages: Block[]
  activePage: string | undefined
  collapsed: boolean
  loading?: boolean
  onCreatePage: () => void
  onSelectPage: (id: string) => void
  onMovePage?: (id: string, parentId: string | null, sortOrder: number) => void
  onDeletePage?: (id: string) => void
  onDuplicatePage?: (id: string) => void
  onToggleCollapse: () => void
}

export function Sidebar({
  pages,
  activePage,
  collapsed,
  loading,
  onCreatePage,
  onSelectPage,
  onMovePage,
  onDeletePage,
  onDuplicatePage,
  onToggleCollapse,
}: SidebarProps) {
  return (
    <aside
      className={`flex h-screen flex-col border-r border-border bg-sidebar text-sidebar-foreground transition-all duration-200 ${
        collapsed ? 'w-0 overflow-hidden border-r-0' : 'w-60'
      }`}
    >
      <div className="flex items-center justify-between p-3">
        <span className="text-sm font-semibold">Pages</span>
        <div className="flex items-center gap-0.5">
          <button
            onClick={onCreatePage}
            className="rounded-md p-1 text-muted-foreground hover:bg-muted hover:text-foreground"
            aria-label="New Page"
          >
            <Plus size={16} />
          </button>
          <button
            onClick={onToggleCollapse}
            className="rounded-md p-1 text-muted-foreground hover:bg-muted hover:text-foreground"
            aria-label="Toggle sidebar"
          >
            <PanelLeftClose size={16} />
          </button>
        </div>
      </div>
      <nav className="flex-1 overflow-y-auto px-2 pb-2" aria-label="Page navigation">
        {loading ? (
          <PageTreeSkeleton />
        ) : (
          <PageTree
            pages={pages}
            activePage={activePage}
            onSelectPage={onSelectPage}
            onMovePage={onMovePage}
            onDeletePage={onDeletePage}
            onDuplicatePage={onDuplicatePage}
          />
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
