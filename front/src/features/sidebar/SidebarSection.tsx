import {
  Star,
  Clock,
  ChevronDown,
  ChevronRight,
  LayoutDashboard,
  ListFilter,
  Plus,
} from 'lucide-react'
import { useState } from 'react'
import { useNavigate } from 'react-router'
import { blockRoutePath, type Block } from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { BlockIcon } from '@/components/BlockIcon'
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuTrigger,
} from '@/components/ui/context-menu'

interface SidebarSectionProps {
  title: string
  icon: 'star' | 'clock' | 'layout-dashboard' | 'list-filter'
  pages: Block[]
  pageIds: string[]
  activePage: string | undefined
  /** Receives the full Block so the parent can branch on `block.type`. */
  onSelectPage: (target: Block) => void
  /**
   * Story 3.5 — when provided, renders a `+` icon button in the section
   * header. Click invokes this callback. The Dashboards section uses
   * this to expose a section-level "New dashboard" affordance even when
   * the section is empty (so users can discover the feature without
   * drilling into the global `+` dropdown). Favorites / Recent omit
   * `onCreate` and stay strictly read-only.
   */
  onCreate?: () => void
  /** Story 3.5 — per-row context menu callback. Mirror of PageTree. */
  onRenamePage?: (id: string) => void
  /** Story 3.5 — per-row context menu callback. Mirror of PageTree. */
  onToggleFavorite?: (id: string) => void
  /** Story 3.5 — flips the favorite menu label. Mirror of PageTree. */
  isFavorite?: (id: string) => boolean
  /** Story 3.5 — per-row context menu callback. Mirror of PageTree. */
  onDeletePage?: (id: string) => void
}

/**
 * A collapsible sidebar section (Favorites, Recent, or Dashboards) that
 * shows a subset of pages filtered by ID list, preserving the order of
 * the provided IDs.
 *
 * Story 3.5 widens the contract:
 *   - When `onCreate` is provided, the header renders a `+` button next
 *     to the title (mouse-only; no keyboard shortcut binding) AND the
 *     section header stays visible even when `pageIds` is empty (so the
 *     create affordance is reachable on a zero-item section).
 *   - When `onRenamePage` / `onToggleFavorite` / `onDeletePage` are
 *     provided, each row is wrapped in a right-click context menu
 *     mirroring `PageTree`'s per-row pattern.
 */
export function SidebarSection({
  title,
  icon,
  pages,
  pageIds,
  activePage,
  onSelectPage,
  onCreate,
  onRenamePage,
  onToggleFavorite,
  isFavorite,
  onDeletePage,
}: SidebarSectionProps) {
  const [expanded, setExpanded] = useState(true)
  const navigate = useNavigate()

  // Resolve pageIds to Block objects preserving order, skipping missing
  const byId = new Map(pages.map((p) => [p.id, p]))
  const items = pageIds.map((id) => byId.get(id)).filter((p): p is Block => p !== undefined)

  // Story 3.5 — keep the section header visible when an `onCreate`
  // affordance is provided, even with zero items. Sections without
  // `onCreate` (Favorites / Recent) still hide entirely when empty.
  if (items.length === 0 && !onCreate) return null

  const Icon =
    icon === 'star'
      ? Star
      : icon === 'clock'
        ? Clock
        : icon === 'list-filter'
          ? ListFilter
          : LayoutDashboard

  // Story 3.5 — derive a singular noun from the plural section title
  // (e.g. "Dashboards" → "dashboard"). Used as the `+` button's
  // aria-label. Deliberately distinct from the global `+` dropdown's
  // "Create new dashboard" menuitem label so tests can disambiguate
  // by accessible name.
  const createLabel = `New ${title.toLowerCase().replace(/s$/, '')}`

  const hasContextMenu = Boolean(onRenamePage || onToggleFavorite || onDeletePage)

  return (
    <div className="mb-1">
      <div className="flex items-center justify-between gap-1 pr-1">
        <button
          type="button"
          onClick={() => setExpanded((prev) => !prev)}
          className="flex flex-1 items-center gap-1 rounded-md px-2 py-1 text-xs font-semibold uppercase tracking-wide text-muted-foreground hover:bg-sidebar-accent/50 pointer-coarse:min-h-11"
          aria-expanded={expanded}
        >
          {expanded ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
          <Icon size={12} />
          <span>{title}</span>
        </button>
        {onCreate && (
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation()
              onCreate()
            }}
            aria-label={createLabel}
            className="rounded-md p-1 text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus:ring-1 focus:ring-ring pointer-coarse:p-3"
          >
            <Plus size={14} />
          </button>
        )}
      </div>
      {expanded && items.length > 0 && (
        <ul className="mt-0.5 space-y-0.5">
          {items.map((page) => {
            const isActive = page.id === activePage
            const rowClass = `flex w-full items-center gap-1.5 rounded-md px-2 py-1 text-sm pointer-coarse:min-h-11 ${
              isActive
                ? 'bg-sidebar-accent text-sidebar-accent-foreground'
                : 'text-sidebar-foreground hover:bg-sidebar-accent/50'
            }`
            if (!hasContextMenu) {
              return (
                <li key={page.id}>
                  <button
                    type="button"
                    onClick={() => onSelectPage(page)}
                    className={rowClass}
                  >
                    <BlockIcon block={page} />
                    <span className="min-w-0 flex-1 truncate text-left">
                      {blockTitle(page)}
                    </span>
                  </button>
                </li>
              )
            }
            return (
              <li key={page.id}>
                <ContextMenu>
                  <ContextMenuTrigger
                    render={
                      <button
                        type="button"
                        onClick={() => onSelectPage(page)}
                        className={rowClass}
                      />
                    }
                  >
                    <BlockIcon block={page} />
                    <span className="min-w-0 flex-1 truncate text-left">
                      {blockTitle(page)}
                    </span>
                  </ContextMenuTrigger>
                  <ContextMenuContent>
                    {onRenamePage && (
                      <ContextMenuItem onClick={() => onRenamePage(page.id)}>
                        Rename
                      </ContextMenuItem>
                    )}
                    {onToggleFavorite && (
                      <ContextMenuItem onClick={() => onToggleFavorite(page.id)}>
                        {isFavorite?.(page.id)
                          ? 'Remove from favorites'
                          : 'Add to favorites'}
                      </ContextMenuItem>
                    )}
                    <ContextMenuItem
                      onClick={() => {
                        const url = `${window.location.origin}${blockRoutePath(page)}`
                        navigator.clipboard?.writeText(url)
                      }}
                    >
                      Copy link
                    </ContextMenuItem>
                    {/* Story 3.6 — wall-mode entry from the sidebar.
                     *  Only meaningful for dashboards; pages and
                     *  collections are not wall-suitable. The
                     *  Dashboards `<SidebarSection>` is the only
                     *  caller today (PageTree filters dashboards out
                     *  via Sidebar.tsx); the gate is defensive.
                     *  **Review patch P4** — `title=` tooltip per
                     *  AC12 spec so the action's intent is hover-
                     *  discoverable on desktop. */}
                    {page.type === 'dashboard' && (
                      <ContextMenuItem
                        onClick={() => navigate(`/wall/${page.id}`)}
                        title="Open this dashboard chromeless for kiosk display"
                      >
                        Open in wall mode
                      </ContextMenuItem>
                    )}
                    {onDeletePage && (
                      <ContextMenuItem
                        variant="destructive"
                        onClick={() => onDeletePage(page.id)}
                      >
                        Delete
                      </ContextMenuItem>
                    )}
                  </ContextMenuContent>
                </ContextMenu>
              </li>
            )
          })}
        </ul>
      )}
    </div>
  )
}
