import { useCallback, useRef, useState } from 'react'
import { ChevronRight, FileText, GripVertical } from 'lucide-react'
import {
  DndContext,
  DragOverlay,
  PointerSensor,
  useSensor,
  useSensors,
  useDraggable,
  useDroppable,
  type DragStartEvent,
  type DragEndEvent,
  type DragMoveEvent,
} from '@dnd-kit/core'
import type { Block } from '@/lib/types'
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuTrigger,
} from '@/components/ui/context-menu'

interface TreeNode {
  page: Block
  children: TreeNode[]
}

function buildTree(pages: Block[]): TreeNode[] {
  const map = new Map<string, TreeNode>()
  const roots: TreeNode[] = []

  for (const page of pages) {
    map.set(page.id, { page, children: [] })
  }

  for (const page of pages) {
    const node = map.get(page.id)!
    if (page.parentId && map.has(page.parentId)) {
      map.get(page.parentId)!.children.push(node)
    } else {
      roots.push(node)
    }
  }

  return roots
}

function isDescendantOf(pageId: string, potentialAncestorId: string, pages: Block[]): boolean {
  const byId = new Map(pages.map((p) => [p.id, p]))
  let current = byId.get(pageId)
  while (current?.parentId) {
    if (current.parentId === potentialAncestorId) return true
    current = byId.get(current.parentId)
  }
  return false
}

type DropIntent = 'before' | 'inside' | 'after'

interface PageTreeProps {
  pages: Block[]
  activePage: string | undefined
  onSelectPage: (id: string) => void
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
  const [expanded, setExpanded] = useState<Set<string>>(new Set())
  const [activeId, setActiveId] = useState<string | null>(null)
  const [dropTarget, setDropTarget] = useState<{ id: string; intent: DropIntent } | null>(null)
  const itemRectsRef = useRef<Map<string, DOMRect>>(new Map())

  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 5 } }),
  )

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
      const pointerEvent = activatorEvent as PointerEvent
      const currentY = pointerEvent.clientY + (event.delta?.y ?? 0)
      const relativeY = currentY - rect.top
      const ratio = relativeY / rect.height

      let intent: DropIntent
      if (ratio < 0.25) {
        intent = 'before'
      } else if (ratio > 0.75) {
        intent = 'after'
      } else {
        intent = 'inside'
      }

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
        No pages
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
      <ul role="tree" className="space-y-0.5">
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
            {(activeDragPage.properties.title as string) || 'Untitled'}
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
  onSelectPage: (id: string) => void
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
  const { page, children } = node
  const hasChildren = children.length > 0
  const isExpanded = expanded.has(page.id)
  const isActive = page.id === activePage
  const isDragging = page.id === activeId
  const title = (page.properties.title as string) || 'Untitled'
  const icon = (page.properties.icon as string) || null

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
      role="treeitem"
      aria-expanded={hasChildren ? isExpanded : undefined}
      className={isDragging ? 'opacity-30' : ''}
    >
      {isDropTarget && dropIntent === 'before' && (
        <div className="mx-2 h-0.5 rounded-full bg-primary" style={{ marginLeft: `${depth * 16 + 4}px` }} />
      )}
      <ContextMenu>
        <ContextMenuTrigger
          render={
            <div
              data-tree-id={page.id}
              className={`group flex items-center rounded-md py-1 pr-2 text-sm transition-colors ${
                isDropTarget && dropIntent === 'inside'
                  ? 'bg-primary/15 ring-1 ring-primary/40'
                  : isActive
                    ? 'bg-sidebar-accent text-sidebar-accent-foreground'
                    : 'text-sidebar-foreground hover:bg-sidebar-accent/50'
              }`}
              style={{ paddingLeft: `${depth * 16 + 4}px` }}
            />
          }
        >
          <span
            ref={setDragRef}
            className="mr-0.5 shrink-0 cursor-grab rounded p-0.5 text-muted-foreground opacity-0 transition-opacity group-hover:opacity-100 active:cursor-grabbing"
            {...attributes}
            {...listeners}
          >
            <GripVertical size={12} />
          </span>
          <button
            type="button"
            className={`mr-0.5 shrink-0 rounded p-0.5 text-muted-foreground ${
              hasChildren ? 'hover:bg-muted cursor-pointer' : 'invisible'
            }`}
            onClick={(e) => {
              e.stopPropagation()
              onToggleExpanded(page.id)
            }}
            tabIndex={hasChildren ? 0 : -1}
            aria-label={isExpanded ? 'Collapse' : 'Expand'}
          >
            <ChevronRight
              size={14}
              className={`transition-transform duration-150 ${isExpanded ? 'rotate-90' : ''}`}
            />
          </button>
          {icon ? (
            <span className="mr-1.5 shrink-0 text-base leading-none" aria-hidden="true">{icon}</span>
          ) : (
            <FileText size={14} className="mr-1.5 shrink-0 text-muted-foreground" />
          )}
          <button
            type="button"
            className="min-w-0 flex-1 truncate text-left"
            onClick={() => onSelectPage(page.id)}
          >
            {title}
          </button>
        </ContextMenuTrigger>
        <ContextMenuContent>
          {onRenamePage && (
            <ContextMenuItem onClick={() => onRenamePage(page.id)}>
              Rename
            </ContextMenuItem>
          )}
          {onDuplicatePage && (
            <ContextMenuItem onClick={() => onDuplicatePage(page.id)}>
              Duplicate
            </ContextMenuItem>
          )}
          {onToggleFavorite && (
            <ContextMenuItem onClick={() => onToggleFavorite(page.id)}>
              {isFavorite?.(page.id) ? 'Remove from favorites' : 'Add to favorites'}
            </ContextMenuItem>
          )}
          <ContextMenuItem
            onClick={() => {
              const url = `${window.location.origin}/page/${page.id}`
              navigator.clipboard?.writeText(url)
            }}
          >
            Copy link
          </ContextMenuItem>
          {onDeletePage && (
            <ContextMenuItem
              onClick={() => onDeletePage(page.id)}
              className="text-destructive focus:text-destructive"
            >
              Delete
            </ContextMenuItem>
          )}
        </ContextMenuContent>
      </ContextMenu>
      {isDropTarget && dropIntent === 'after' && (
        <div className="mx-2 h-0.5 rounded-full bg-primary" style={{ marginLeft: `${depth * 16 + 4}px` }} />
      )}
      {hasChildren && isExpanded && (
        <ul role="group" className="space-y-0.5">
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
      )}
    </li>
  )
}

export { buildTree }
export type { TreeNode }
