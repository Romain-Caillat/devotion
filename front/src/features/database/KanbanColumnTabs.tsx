import { useDroppable } from '@dnd-kit/core'
import type { SelectOption } from '@/lib/types'
import { OPTION_COLOR_CLASSES, ORPHAN_CHIP_CLASSES } from './optionColors'
import { kanbanColumnKey } from './KanbanColumn'

export interface KanbanColumnTabItem {
  option: SelectOption | null
  label: string
  count: number
  orphan?: boolean
}

interface KanbanColumnTabsProps {
  columns: KanbanColumnTabItem[]
  /** Index of the column currently snapped into view. */
  activeIndex: number
  onPick: (index: number) => void
}

/**
 * `platform/adapt-mobile-layout` — the phone Kanban shows one column at a
 * time. This strip names every column with its card count, shows which
 * one is on screen, and jumps to a column on tap.
 *
 * While a card is held (long press), each tab is also a drop target:
 * dropping the card on a tab moves it to that column without dragging
 * it across the whole board.
 */
export function KanbanColumnTabs({ columns, activeIndex, onPick }: KanbanColumnTabsProps) {
  return (
    <div
      role="group"
      aria-label="Kanban columns"
      className="-mx-1 mb-2 flex gap-1.5 overflow-x-auto px-1 pb-1"
    >
      {columns.map((column, index) => (
        <KanbanColumnTab
          key={kanbanColumnKey(column.option, column.label, column.orphan)}
          column={column}
          active={index === activeIndex}
          onPick={() => onPick(index)}
        />
      ))}
    </div>
  )
}

function KanbanColumnTab({
  column,
  active,
  onPick,
}: {
  column: KanbanColumnTabItem
  active: boolean
  onPick: () => void
}) {
  const { option, label, count, orphan } = column
  const { setNodeRef, isOver } = useDroppable({
    id: `tab-${kanbanColumnKey(option, label, orphan)}`,
    data: { columnValue: option?.name ?? null, orphan: !!orphan },
    disabled: !!orphan,
  })
  const colorClass = orphan
    ? ORPHAN_CHIP_CLASSES
    : option?.color
      ? OPTION_COLOR_CLASSES[option.color]
      : OPTION_COLOR_CLASSES.gray
  return (
    <button
      ref={setNodeRef}
      type="button"
      onClick={onPick}
      aria-pressed={active}
      aria-label={`${label}, ${count} ${count === 1 ? 'card' : 'cards'}`}
      className={`flex min-h-11 shrink-0 items-center gap-1.5 rounded-full border px-3 text-xs focus:outline-none focus-visible:ring-2 focus-visible:ring-ring ${
        active ? 'border-foreground/40 bg-muted' : 'border-border bg-background'
      } ${isOver ? 'ring-2 ring-ring' : ''}`}
    >
      <span className={`inline-flex rounded px-1.5 py-0.5 font-medium ${colorClass}`}>
        {label}
      </span>
      <span className="text-muted-foreground">{count}</span>
    </button>
  )
}
