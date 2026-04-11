import type { Block } from '@/lib/types'

interface PageListProps {
  pages: Block[]
  activePage: string | undefined
  onSelectPage: (id: string) => void
}

export function PageList({ pages, activePage, onSelectPage }: PageListProps) {
  if (pages.length === 0) {
    return (
      <p className="px-2 py-4 text-center text-sm text-muted-foreground">
        No pages
      </p>
    )
  }

  return (
    <ul className="space-y-0.5" role="list">
      {pages.map((page) => {
        const title = (page.properties.title as string) || 'Untitled'
        const isActive = page.id === activePage
        return (
          <li key={page.id}>
            <button
              onClick={() => onSelectPage(page.id)}
              className={`w-full rounded-md px-2 py-1.5 text-left text-sm transition-colors ${
                isActive
                  ? 'bg-sidebar-accent text-sidebar-accent-foreground'
                  : 'text-sidebar-foreground hover:bg-sidebar-accent/50'
              }`}
            >
              {title}
            </button>
          </li>
        )
      })}
    </ul>
  )
}
