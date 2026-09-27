import { useTranslation } from 'react-i18next'
import { ChevronRight } from 'lucide-react'
import type { Block } from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { useIsMobile } from '@/hooks/use-is-mobile'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'

interface BreadcrumbsProps {
  pageId: string
  pages: Block[]
  onSelectPage: (id: string) => void
}

/** On a phone, only the last levels are spelled out. */
const MOBILE_VISIBLE_LEVELS = 2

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

/**
 * Long titles truncate with "…" instead of running off the screen:
 * every level may shrink, the current page last (lower shrink factor).
 * On a phone a deep path shows only its last two levels, behind a "…"
 * button that lists the hidden ancestors.
 */
export function Breadcrumbs({ pageId, pages, onSelectPage }: BreadcrumbsProps) {
  const { t } = useTranslation('sidebar')
  const isMobile = useIsMobile()
  const path = getBreadcrumbPath(pageId, pages)

  if (path.length <= 1) return null

  const hidden =
    isMobile && path.length > MOBILE_VISIBLE_LEVELS ? path.slice(0, -MOBILE_VISIBLE_LEVELS) : []
  const shown = path.slice(hidden.length)

  return (
    <nav
      aria-label={t('breadcrumbs.ariaLabel')}
      className="mb-2 flex min-w-0 items-center gap-1 overflow-hidden text-sm text-muted-foreground"
    >
      {hidden.length > 0 && (
        <DropdownMenu>
          <DropdownMenuTrigger
            type="button"
            aria-label={t('breadcrumbs.showParents')}
            className="shrink-0 rounded px-1 hover:text-foreground focus:outline-none focus-visible:ring-1 focus-visible:ring-ring pointer-coarse:min-h-11 pointer-coarse:min-w-11"
          >
            …
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start" className="max-w-[80vw]">
            {hidden.map((page) => (
              <DropdownMenuItem key={page.id} onClick={() => onSelectPage(page.id)}>
                <span className="truncate">{blockTitle(page)}</span>
              </DropdownMenuItem>
            ))}
          </DropdownMenuContent>
        </DropdownMenu>
      )}
      {shown.map((page, i) => {
        const isLast = i === shown.length - 1
        const title = blockTitle(page)

        return (
          <span
            key={page.id}
            className={`flex min-w-0 items-center gap-1 ${isLast ? 'shrink-[0.2]' : ''}`}
          >
            {(i > 0 || hidden.length > 0) && <ChevronRight size={12} className="shrink-0" />}
            {isLast ? (
              <span className="min-w-0 truncate text-foreground" title={title}>
                {title}
              </span>
            ) : (
              <button
                type="button"
                title={title}
                className="min-w-0 truncate hover:text-foreground pointer-coarse:min-h-11"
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
