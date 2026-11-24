import { useCallback, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { ChevronRight, FileText, GripVertical } from 'lucide-react'
import { BlockIcon } from '@/components/BlockIcon'
import {
  DndContext,
  DragOverlay,
  useDraggable,
  useDroppable,
  type DragStartEvent,
  type DragEndEvent,
  type DragMoveEvent,
} from '@dnd-kit/core'
import { blockRoutePath, type Block } from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { activatorClientY, useDragSensors } from '@/hooks/use-drag-sensors'
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuTrigger,
} from '@/components/ui/context-menu'
import {
  buildTree,
  isDescendantOf,
  type DropIntent,
  type TreeNode,
} from './pageTreeUtils'
import { PendingMark } from '@/features/offline/PendingMark'
import { AgentMark } from '@/features/agents/AgentMark'
import { publicOrigin } from '@/lib/serverOrigin'
import { TREE_ROOT_CLASS, treeIndent } from './sidebarIndent'

/**
 * Pick the row styling class based on drop/active state. Hoisted out of
 * the JSX template so the ternary tower stays in one place.
 */
function rowStateClass(isDropInside: boolean, isActive: boolean): string {
  if (isDropInside) return 'bg-primary/15 ring-1 ring-primary/40'
  if (isActive) return 'bg-sidebar-accent text-sidebar-accent-foreground'
  return 'text-sidebar-foreground hover:bg-sidebar-accent/50'
}

interface PageTreeProps {
  pages: Block[]
  activePage: string | undefined
  /**
   * Called with the full `Block` so the parent (App.tsx) can branch on
   * `block.type` to route pages to `/page/:id` and collections to
   * `/database/:id` without a stale lookup.
   */
  onSelectPage: (target: Block) => void
  onMovePage?: (id: string, parentId: string | null, sortOrder: number) => void
  onDeletePage?: (id: string) => void
  onDuplicatePage?: (id: string) => void
  onToggleFavorite?: (id: string) => void
  isFavorite?: (id: string) => boolean
  onRenamePage?: (id: string) => void
}

export function PageTree({
  pages,
  activePage,
  onSelectPage,
  onMovePage,
  onDeletePage,
  onDuplicatePage,
  onToggleFavorite,
  isFavorite,
  onRenamePage,
}: PageTreeProps) {
  const { t } = useTranslation(['sidebar', 'common'])
  const [expanded, setExpanded] = useState<Set<string>>(new Set())
  const [activeId, setActiveId] = useState<string | null>(null)
  const [dropTarget, setDropTarget] = useState<{ id: string; intent: DropIntent } | null>(null)

  // Mouse: drag after 5px. Finger: long-press the grip, so a swipe over
  // the tree scrolls it instead of moving a page.
  const sensors = useDragSensors()

  const toggleExpanded = useCallback((id: string) => {
    setExpanded((prev) => {
      const next = new Set(prev)
      if (next.has(id)) next.delete(id)
      else next.add(id)
      return next
    })
  }, [])

  const handleDragStart = useCallback((event: DragStartEvent) => {
    setActiveId(event.active.id as string)
  }, [])

  const handleDragMove = useCallback(
    (event: DragMoveEvent) => {
      const { over, activatorEvent } = event
      if (!over || over.id === activeId) {
        setDropTarget(null)
        return
      }

      const overId = over.id as string
      const overEl = document.querySelector(`[data-tree-id="${overId}"]`)
      if (!overEl) {
        setDropTarget({ id: overId, intent: 'inside' })
        return
      }

      const rect = overEl.getBoundingClientRect()
      // A touch drag starts from a TouchEvent, which has no `clientY`.
      const currentY = activatorClientY(activatorEvent) + (event.delta?.y ?? 0)
      const ratio = (currentY - rect.top) / rect.height

      const intent: DropIntent =
        ratio < 0.25 ? 'before' : ratio > 0.75 ? 'after' : 'inside'

      setDropTarget({ id: overId, intent })
    },
    [activeId],
  )

  const handleDragEnd = useCallback(
    (event: DragEndEvent) => {
      const { active, over } = event
      const currentDropTarget = dropTarget
      setActiveId(null)
      setDropTarget(null)

      if (!over || active.id === over.id || !onMovePage || !currentDropTarget) return

      const draggedId = active.id as string
      const targetId = over.id as string

      if (isDescendantOf(targetId, draggedId, pages)) return

      const targetPage = pages.find((p) => p.id === targetId)
      if (!targetPage) return

      if (currentDropTarget.intent === 'inside') {
        // Nest under target
        const siblings = pages.filter((p) => p.parentId === targetId)
        const maxSort = siblings.reduce((max, p) => Math.max(max, p.sortOrder), 0)
        onMovePage(draggedId, targetId, maxSort + 1)
        setExpanded((prev) => new Set(prev).add(targetId))
      } else {
        // Place as sibling before/after target
        const offset = currentDropTarget.intent === 'before' ? -0.5 : 0.5
        onMovePage(draggedId, targetPage.parentId, targetPage.sortOrder + offset)
      }
    },
    [onMovePage, pages, dropTarget],
  )

  const handleDragCancel = useCallback(() => {
    setActiveId(null)
    setDropTarget(null)
  }, [])

  if (pages.length === 0) {
    return (
      <p className="px-2 py-4 text-center text-sm text-muted-foreground">
        {t('tree.empty')}
      </p>
    )
  }

  const tree = buildTree(pages)
  const activeDragPage = activeId ? pages.find((p) => p.id === activeId) : null

  return (
    <DndContext
      sensors={sensors}
      onDragStart={handleDragStart}
      onDragMove={handleDragMove}
      onDragEnd={handleDragEnd}
      onDragCancel={handleDragCancel}
    >
      <ul className={`space-y-0.5 ${TREE_ROOT_CLASS}`}>
        {tree.map((node) => (
          <DraggableTreeItem
            key={node.page.id}
            node={node}
            depth={0}
            activePage={activePage}
            activeId={activeId}
            dropTarget={dropTarget}
            expanded={expanded}
            onSelectPage={onSelectPage}
            onToggleExpanded={toggleExpanded}
            onDeletePage={onDeletePage}
            onDuplicatePage={onDuplicatePage}
            onToggleFavorite={onToggleFavorite}
            isFavorite={isFavorite}
            onRenamePage={onRenamePage}
          />
        ))}
      </ul>
      <DragOverlay dropAnimation={null}>
        {activeDragPage && (
          <div className="flex items-center gap-1.5 rounded-md bg-sidebar-accent px-3 py-1.5 text-sm shadow-lg">
            <FileText size={14} className="text-muted-foreground" />
            {blockTitle(activeDragPage)}
          </div>
        )}
      </DragOverlay>
    </DndContext>
  )
}

interface DraggableTreeItemProps {
  node: TreeNode
  depth: number
  activePage: string | undefined
  activeId: string | null
  dropTarget: { id: string; intent: DropIntent } | null
  expanded: Set<string>
  onSelectPage: (target: Block) => void
  onToggleExpanded: (id: string) => void
  onDeletePage?: (id: string) => void
  onDuplicatePage?: (id: string) => void
  onToggleFavorite?: (id: string) => void
  isFavorite?: (id: string) => boolean
  onRenamePage?: (id: string) => void
}

function DraggableTreeItem({
  node,
  depth,
  activePage,
  activeId,
  dropTarget,
  expanded,
  onSelectPage,
  onToggleExpanded,
  onDeletePage,
  onDuplicatePage,
  onToggleFavorite,
  isFavorite,
  onRenamePage,
}: DraggableTreeItemProps) {
  const { t } = useTranslation(['sidebar', 'common'])
  const { page, children } = node
  const hasChildren = children.length > 0
  const isExpanded = expanded.has(page.id)
  const isActive = page.id === activePage
  const isDragging = page.id === activeId
  const title = blockTitle(page)

  const isDropTarget = dropTarget?.id === page.id && !isDragging
  const dropIntent = isDropTarget ? dropTarget.intent : null

  const { attributes, listeners, setNodeRef: setDragRef } = useDraggable({
    id: page.id,
  })

  const { setNodeRef: setDropRef } = useDroppable({
    id: page.id,
    disabled: isDragging,
  })

  return (
    <li
      ref={setDropRef}
      aria-expanded={hasChildren ? isExpanded : undefined}
      className={isDragging ? 'opacity-30' : ''}
    >
      {isDropTarget && dropIntent === 'before' && (
        <div className="mx-2 h-0.5 rounded-full bg-primary" style={{ marginLeft: treeIndent(depth) }} />
      )}
      <ContextMenu>
        <ContextMenuTrigger
          render={
            <div
              data-tree-id={page.id}
              className={`group flex items-center rounded-md py-1 pr-2 text-sm transition-colors pointer-coarse:min-h-11 ${rowStateClass(
                isDropTarget && dropIntent === 'inside',
                isActive,
              )}`}
              style={{ paddingLeft: treeIndent(depth) }}
            />
          }
        >
          {/* Touch screens have no hover: the grip stays visible and grows
              to a finger-sized target. A long press on it lifts the page;
              a long press elsewhere on the row opens the context menu.
              The iOS text-selection callout is suppressed so the hold is
              not hijacked. */}
          <span
            ref={setDragRef}
            className="mr-0.5 shrink-0 cursor-grab touch-manipulation select-none rounded p-0.5 text-muted-foreground opacity-0 transition-opacity [-webkit-touch-callout:none] group-hover:opacity-100 active:cursor-grabbing pointer-coarse:p-2 pointer-coarse:opacity-100"
            {...attributes}
            {...listeners}
            // The row's context menu also opens on a long press. On the
            // grip the long press means "move", so the menu's touch
            // timer (and Android's native long-press `contextmenu`) must
            // not see it.
            onTouchStart={(e) => {
              listeners?.onTouchStart?.(e)
              e.stopPropagation()
            }}
            onContextMenu={(e) => {
              e.preventDefault()
              e.stopPropagation()
            }}
          >
            <GripVertical size={12} />
          </span>
          <button
            type="button"
            className={`mr-0.5 inline-flex h-5 w-5 shrink-0 items-center justify-center rounded text-muted-foreground pointer-coarse:h-10 pointer-coarse:w-8 ${
              hasChildren ? 'hover:bg-muted cursor-pointer' : 'invisible'
            }`}
            onClick={(e) => {
              e.stopPropagation()
              onToggleExpanded(page.id)
            }}
            tabIndex={hasChildren ? 0 : -1}
            aria-label={isExpanded ? t('tree.collapse') : t('tree.expand')}
          >
            <ChevronRight
              size={14}
              className={`transition-transform duration-150 ${isExpanded ? 'rotate-90' : ''}`}
            />
          </button>
          <BlockIcon block={page} className="mr-1.5" />
          <button
            type="button"
            className="min-w-0 flex-1 truncate text-left pointer-coarse:self-stretch"
            onClick={() => onSelectPage(page)}
          >
            {title}
            <PendingMark id={page.id} />
            <AgentMark id={page.id} />
          </button>
        </ContextMenuTrigger>
        <ContextMenuContent>
          {onRenamePage && (
            <ContextMenuItem onClick={() => onRenamePage(page.id)}>
              {t('common:actions.rename')}
            </ContextMenuItem>
          )}
          {onDuplicatePage && (
            <ContextMenuItem onClick={() => onDuplicatePage(page.id)}>
              {t('common:actions.duplicate')}
            </ContextMenuItem>
          )}
          {onToggleFavorite && (
            <ContextMenuItem onClick={() => onToggleFavorite(page.id)}>
              {isFavorite?.(page.id) ? t('item.removeFavorite') : t('item.addFavorite')}
            </ContextMenuItem>
          )}
          <ContextMenuItem
            onClick={() => {
              const url = `${publicOrigin()}${blockRoutePath(page)}`
              navigator.clipboard?.writeText(url)
            }}
          >
            {t('item.copyLink')}
          </ContextMenuItem>
          {onDeletePage && (
            <ContextMenuItem
              onClick={() => onDeletePage(page.id)}
              className="text-destructive focus:text-destructive"
            >
              {t('common:actions.delete')}
            </ContextMenuItem>
          )}
        </ContextMenuContent>
      </ContextMenu>
      {isDropTarget && dropIntent === 'after' && (
        <div className="mx-2 h-0.5 rounded-full bg-primary" style={{ marginLeft: treeIndent(depth) }} />
      )}
      {hasChildren && isExpanded && (
        // VS Code-style indent guide: one thin line per nesting level,
        // under this row's chevron, spanning all of its children.
        <div className="relative">
          <span
            aria-hidden="true"
            data-testid="tree-indent-guide"
            className="pointer-events-none absolute inset-y-0 w-px bg-sidebar-border"
            style={{ left: treeIndent(depth, 'var(--tree-guide)') }}
          />
          <ul className="space-y-0.5">
            {children.map((child) => (
              <DraggableTreeItem
                key={child.page.id}
                node={child}
                depth={depth + 1}
                activePage={activePage}
                activeId={activeId}
                dropTarget={dropTarget}
                expanded={expanded}
                onSelectPage={onSelectPage}
                onToggleExpanded={onToggleExpanded}
                onDeletePage={onDeletePage}
                onDuplicatePage={onDuplicatePage}
                onToggleFavorite={onToggleFavorite}
                isFavorite={isFavorite}
                onRenamePage={onRenamePage}
              />
            ))}
          </ul>
        </div>
      )}
    </li>
  )
}
