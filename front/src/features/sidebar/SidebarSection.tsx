import { Star, Clock, ChevronDown, ChevronRight } from 'lucide-react'
import { useState } from 'react'
import type { Block } from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { BlockIcon } from '@/components/BlockIcon'

interface SidebarSectionProps {
  title: string
  icon: 'star' | 'clock'
  pages: Block[]
  pageIds: string[]
  activePage: string | undefined
  /** Receives the full Block so the parent can branch on `block.type`. */
  onSelectPage: (target: Block) => void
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
}: SidebarSectionProps) {
  const [expanded, setExpanded] = useState(true)

  // Resolve pageIds to Block objects preserving order, skipping missing
  const byId = new Map(pages.map((p) => [p.id, p]))
  const items = pageIds.map((id) => byId.get(id)).filter((p): p is Block => p !== undefined)

  if (items.length === 0) return null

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
          {items.map((page) => {
            const isActive = page.id === activePage
            return (
              <li key={page.id}>
                <button
                  type="button"
                  onClick={() => onSelectPage(page)}
                  className={`flex w-full items-center gap-1.5 rounded-md px-2 py-1 text-sm ${
                    isActive
                      ? 'bg-sidebar-accent text-sidebar-accent-foreground'
                      : 'text-sidebar-foreground hover:bg-sidebar-accent/50'
                  }`}
                >
                  <BlockIcon block={page} />
                  <span className="min-w-0 flex-1 truncate text-left">{blockTitle(page)}</span>
                </button>
              </li>
            )
          })}
        </ul>
      )}
    </div>
  )
}
