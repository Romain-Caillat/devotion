import { ChevronRight } from 'lucide-react'
import type { Block } from '@/lib/types'
import { blockTitle } from '@/lib/utils'

interface BreadcrumbsProps {
  pageId: string
  pages: Block[]
  onSelectPage: (id: string) => void
}

function getBreadcrumbPath(pageId: string, pages: Block[]): Block[] {
  const byId = new Map(pages.map((p) => [p.id, p]))
  const path: Block[] = []
  let current = byId.get(pageId)

  while (current) {
    path.unshift(current)
    current = current.parentId ? byId.get(current.parentId) : undefined
  }

  return path
}

export function Breadcrumbs({ pageId, pages, onSelectPage }: BreadcrumbsProps) {
  const path = getBreadcrumbPath(pageId, pages)

  if (path.length <= 1) return null

  return (
    <nav aria-label="Breadcrumbs" className="mb-2 flex items-center gap-1 text-sm text-muted-foreground">
      {path.map((page, i) => {
        const isLast = i === path.length - 1
        const title = blockTitle(page)

        return (
          <span key={page.id} className="flex items-center gap-1">
            {i > 0 && <ChevronRight size={12} className="shrink-0" />}
            {isLast ? (
              <span className="truncate text-foreground">{title}</span>
            ) : (
              <button
                type="button"
                className="truncate hover:text-foreground pointer-coarse:min-h-11"
                onClick={() => onSelectPage(page.id)}
              >
                {title}
              </button>
            )}
          </span>
        )
      })}
    </nav>
  )
}
