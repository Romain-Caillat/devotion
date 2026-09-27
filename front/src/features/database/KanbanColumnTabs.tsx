import { useEffect, useRef } from 'react'
import { useTranslation } from 'react-i18next'
import type { SelectOption } from '@/lib/types'
import { OPTION_COLOR_CLASSES, ORPHAN_CHIP_CLASSES } from './optionColors'
import { kanbanColumnKey } from './KanbanColumn'
import { scrollIntoStrip } from '@/lib/scrollIntoStrip'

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
 * The tabs are navigation only: they are deliberately NOT drop targets
 * (owner decision). A held card moves by being carried across the board.
 *
 * The strip scrolls sideways with no visible scrollbar (same rule as the
 * view tabs; `py-0.5` keeps the focus ring unclipped). The tab of the
 * column on screen is scrolled into the strip, so the hidden overflow
 * never hides where you are.
 */
export function KanbanColumnTabs({ columns, activeIndex, onPick }: KanbanColumnTabsProps) {
  const { t } = useTranslation(['databaseLayouts', 'common'])
  const stripRef = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const strip = stripRef.current
    const item = strip?.children[activeIndex]
    if (strip && item instanceof HTMLElement) scrollIntoStrip(strip, item)
  }, [activeIndex])

  return (
    <div
      ref={stripRef}
      role="group"
      aria-label={t('kanban.tabs.label')}
      className="-mx-1 mb-2 flex gap-1.5 overflow-x-auto overflow-y-hidden px-1 py-0.5 scrollbar-hide"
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
  const { t } = useTranslation(['databaseLayouts', 'common'])
  const { option, label, count, orphan } = column
  const colorClass = orphan
    ? ORPHAN_CHIP_CLASSES
    : option?.color
      ? OPTION_COLOR_CLASSES[option.color]
      : OPTION_COLOR_CLASSES.gray
  return (
    <button
      type="button"
      onClick={onPick}
      aria-pressed={active}
      aria-label={t('kanban.tabs.tabLabel', { column: label, count })}
      className={`flex min-h-11 shrink-0 items-center gap-1.5 rounded-full border px-3 text-xs focus:outline-none focus-visible:ring-2 focus-visible:ring-ring ${
        active ? 'border-foreground/40 bg-muted' : 'border-border bg-background'
      }`}
    >
      <span className={`inline-flex rounded px-1.5 py-0.5 font-medium ${colorClass}`}>
        {label}
      </span>
      <span className="text-muted-foreground">{count}</span>
    </button>
  )
}
