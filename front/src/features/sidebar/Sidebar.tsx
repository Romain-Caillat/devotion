import { PageList } from './PageList'
import type { Block } from '@/lib/types'

interface SidebarProps {
  pages: Block[]
  activePage: string | undefined
  onCreatePage: () => void
  onSelectPage: (id: string) => void
}

export function Sidebar({ pages, activePage, onCreatePage, onSelectPage }: SidebarProps) {
  return (
    <aside className="flex h-screen w-60 flex-col border-r border-border bg-sidebar text-sidebar-foreground">
      <div className="flex items-center justify-between p-3">
        <span className="text-sm font-semibold">Pages</span>
        <button
          onClick={onCreatePage}
          className="rounded-md p-1 text-muted-foreground hover:bg-muted hover:text-foreground"
          aria-label="New Page"
        >
          <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="2">
            <path d="M8 3v10M3 8h10" />
          </svg>
        </button>
      </div>
      <nav className="flex-1 overflow-y-auto px-2">
        <PageList pages={pages} activePage={activePage} onSelectPage={onSelectPage} />
      </nav>
    </aside>
  )
}
