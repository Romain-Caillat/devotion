import { FileText, Star, Clock, ChevronDown, ChevronRight } from 'lucide-react'
import { useState } from 'react'
import type { Block } from '@/lib/types'

interface SidebarSectionProps {
  title: string
  icon: 'star' | 'clock'
  pages: Block[]
  pageIds: string[]
  activePage: string | undefined
  onSelectPage: (id: string) => void
  emptyMessage?: string
}

/**
 * A collapsible sidebar section (Favorites or Recent) that shows a subset of pages
 * filtered by ID list, preserving the order of the provided IDs.
 */
export function SidebarSection({
  title,
  icon,
  pages,
  pageIds,
  activePage,
  onSelectPage,
  emptyMessage,
}: SidebarSectionProps) {
  const [expanded, setExpanded] = useState(true)

  // Resolve pageIds to Block objects preserving order, skipping missing
  const byId = new Map(pages.map((p) => [p.id, p]))
  const items = pageIds.map((id) => byId.get(id)).filter((p): p is Block => p !== undefined)

  if (items.length === 0 && !emptyMessage) return null

  const Icon = icon === 'star' ? Star : Clock

  return (
    <div className="mb-1">
      <button
        type="button"
        onClick={() => setExpanded((prev) => !prev)}
        className="flex w-full items-center gap-1 rounded-md px-2 py-1 text-xs font-semibold uppercase tracking-wide text-muted-foreground hover:bg-sidebar-accent/50"
        aria-expanded={expanded}
      >
        {expanded ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
        <Icon size={12} />
        <span>{title}</span>
      </button>
      {expanded && (
        <ul className="mt-0.5 space-y-0.5">
          {items.length === 0 && emptyMessage && (
            <li className="px-2 py-1 text-xs text-muted-foreground">{emptyMessage}</li>
          )}
          {items.map((page) => {
            const title = (page.properties.title as string) || 'Untitled'
            const pageIcon = (page.properties.icon as string) || null
            const isActive = page.id === activePage
            return (
              <li key={page.id}>
                <button
                  type="button"
                  onClick={() => onSelectPage(page.id)}
                  className={`flex w-full items-center gap-1.5 rounded-md px-2 py-1 text-sm ${
                    isActive
                      ? 'bg-sidebar-accent text-sidebar-accent-foreground'
                      : 'text-sidebar-foreground hover:bg-sidebar-accent/50'
                  }`}
                >
                  {pageIcon ? (
                    <span className="shrink-0 text-base leading-none" aria-hidden="true">{pageIcon}</span>
                  ) : (
                    <FileText size={14} className="shrink-0 text-muted-foreground" />
                  )}
                  <span className="min-w-0 flex-1 truncate text-left">{title}</span>
                </button>
              </li>
            )
          })}
        </ul>
      )}
    </div>
  )
}
