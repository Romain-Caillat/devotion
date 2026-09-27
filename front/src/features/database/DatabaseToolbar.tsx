import { useState, type ReactNode } from 'react'
import type { Property, ViewConfig } from '@/lib/types'
import { FilterPopover } from './FilterPopover'
import { SortPopover } from './SortPopover'
import { GroupPopover } from './GroupPopover'
import { ColumnsPopover } from './ColumnsPopover'

interface DatabaseToolbarProps {
  schema: Property[]
  config: ViewConfig
  onConfigChange: (next: ViewConfig) => void
  /** `databases/manage-named-views` — the strip of named views, owned
   *  by `DatabaseView` and rendered at the head of the toolbar. */
  viewTabs?: ReactNode
  /** Show the column-visibility picker (views that display columns). */
  showColumns?: boolean
  /** When the view block failed to load we cannot persist edits —
   *  disable the whole toolbar so users don't type into a void. */
  disabled?: boolean
  disabledReason?: string
}

type OpenPopover = 'filter' | 'sort' | 'group' | 'columns' | null

/**
 * Story 2.4: toolbar hosting the Filter, Sort, and Group popovers.
 * Only one popover is open at a time — opening a second automatically
 * closes the prior one (UX spec §Modal & Overlay Patterns).
 */
export function DatabaseToolbar({
  schema,
  config,
  onConfigChange,
  viewTabs,
  showColumns = false,
  disabled,
  disabledReason,
}: DatabaseToolbarProps) {
  const [openPopover, setOpenPopover] = useState<OpenPopover>(null)

  const toggle = (which: OpenPopover) => (isOpen: boolean) => {
    if (disabled) return
    setOpenPopover(isOpen ? which : null)
  }

  // Story 2.6/2.8: Calendar and Timeline reuse `groupBy` for the date
  // axis, same way Kanban reuses it for the Select column. Keep the
  // GroupPopover disabled in all three views and surface the relevant
  // tooltip.
  const groupDisabled =
    config.viewType === 'kanban' ||
    config.viewType === 'calendar' ||
    config.viewType === 'timeline'
  const groupDisabledReason =
    config.viewType === 'kanban'
      ? 'Kanban groups by its Select column'
      : config.viewType === 'calendar'
        ? 'Calendar groups by its Date column'
        : config.viewType === 'timeline'
          ? 'Timeline groups by its Date column'
          : undefined

  if (disabled) {
    // Filter / Sort / Group remain inert spans — they don't have a
    // first-class disabled affordance.
    return (
      <div className="flex min-w-0 items-center gap-1">
        {viewTabs}
        <div
          role="toolbar"
          aria-label="Database view controls (disabled)"
          aria-disabled="true"
          title={disabledReason}
          className="flex shrink-0 items-center gap-1 opacity-50 pointer-events-none"
        >
          <span className="mx-1 h-4 w-px bg-border" aria-hidden />
          <span className="rounded-md px-2 py-1 text-xs text-muted-foreground">Filter</span>
          <span className="rounded-md px-2 py-1 text-xs text-muted-foreground">Sort</span>
          <span className="rounded-md px-2 py-1 text-xs text-muted-foreground">Group by</span>
        </div>
      </div>
    )
  }

  // Only the view tabs shrink (and scroll sideways); Filter / Sort /
  // Group / Columns stay on screen. `min-w-0` lets the row shrink.
  return (
    <div className="flex min-w-0 items-center gap-1">
      {viewTabs}
      <div
        role="toolbar"
        aria-label="Database view controls"
        className="flex shrink-0 items-center gap-1"
      >
        {viewTabs && <span className="mx-1 h-4 w-px bg-border" aria-hidden />}
        <FilterPopover
          schema={schema}
          filters={config.filters}
          onChange={(filters) => onConfigChange({ ...config, filters })}
          open={openPopover === 'filter'}
          onOpenChange={toggle('filter')}
        />
        <SortPopover
          schema={schema}
          sorts={config.sorts}
          onChange={(sorts) => onConfigChange({ ...config, sorts })}
          open={openPopover === 'sort'}
          onOpenChange={toggle('sort')}
        />
        <GroupPopover
          schema={schema}
          groupBy={config.groupBy}
          onChange={(groupBy) => onConfigChange({ ...config, groupBy })}
          open={openPopover === 'group'}
          onOpenChange={toggle('group')}
          disabled={groupDisabled}
          disabledReason={groupDisabledReason}
        />
        {showColumns && (
          <ColumnsPopover
            schema={schema}
            hiddenProperties={config.hiddenProperties}
            onChange={(hiddenProperties) => onConfigChange({ ...config, hiddenProperties })}
            open={openPopover === 'columns'}
            onOpenChange={toggle('columns')}
          />
        )}
      </div>
    </div>
  )
}
