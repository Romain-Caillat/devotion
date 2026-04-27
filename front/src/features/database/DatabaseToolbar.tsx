import { useState } from 'react'
import type { Property, ViewConfig, ViewType } from '@/lib/types'
import { FilterPopover } from './FilterPopover'
import { SortPopover } from './SortPopover'
import { GroupPopover } from './GroupPopover'

interface DatabaseToolbarProps {
  schema: Property[]
  config: ViewConfig
  onConfigChange: (next: ViewConfig) => void
  /** When the view block failed to load we cannot persist edits —
   *  disable the whole toolbar so users don't type into a void. */
  disabled?: boolean
  disabledReason?: string
}

type OpenPopover = 'filter' | 'sort' | 'group' | null

/**
 * Story 2.4: toolbar hosting the Filter, Sort, and Group popovers.
 * Only one popover is open at a time — opening a second automatically
 * closes the prior one (UX spec §Modal & Overlay Patterns).
 */
export function DatabaseToolbar({
  schema,
  config,
  onConfigChange,
  disabled,
  disabledReason,
}: DatabaseToolbarProps) {
  const [openPopover, setOpenPopover] = useState<OpenPopover>(null)

  const toggle = (which: OpenPopover) => (isOpen: boolean) => {
    if (disabled) return
    setOpenPopover(isOpen ? which : null)
  }

  const setViewType = (viewType: ViewType) => {
    if (disabled) return
    if (viewType === config.viewType) return
    onConfigChange({ ...config, viewType })
  }

  const hasSelectProperty = schema.some((p) => p.type === 'select')
  const kanbanHint = hasSelectProperty
    ? undefined
    : 'Add a Select column to enable Kanban.'

  const hasDateProperty = schema.some((p) => p.type === 'date')
  const calendarHint = hasDateProperty
    ? undefined
    : 'Add a Date column to enable Calendar.'
  // Story 2.8 — Timeline shares Calendar's Date precondition.
  const timelineHint = hasDateProperty
    ? undefined
    : 'Add a Date column to enable Timeline.'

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
    // Render inert buttons so the layout doesn't shift, but keep the
    // popovers themselves detached so the user can't interact.
    return (
      <div
        role="toolbar"
        aria-label="Database view controls (disabled)"
        aria-disabled="true"
        title={disabledReason}
        className="flex items-center gap-1 opacity-50 pointer-events-none"
      >
        <span className="rounded-md px-2 py-1 text-xs text-muted-foreground">Table</span>
        <span className="rounded-md px-2 py-1 text-xs text-muted-foreground">Kanban</span>
        <span className="rounded-md px-2 py-1 text-xs text-muted-foreground">Calendar</span>
        <span className="rounded-md px-2 py-1 text-xs text-muted-foreground">Gallery</span>
        <span className="rounded-md px-2 py-1 text-xs text-muted-foreground">Timeline</span>
        <span className="mx-1 h-4 w-px bg-border" aria-hidden />
        <span className="rounded-md px-2 py-1 text-xs text-muted-foreground">Filter</span>
        <span className="rounded-md px-2 py-1 text-xs text-muted-foreground">Sort</span>
        <span className="rounded-md px-2 py-1 text-xs text-muted-foreground">Group by</span>
      </div>
    )
  }

  return (
    <div
      role="toolbar"
      aria-label="Database view controls"
      className="flex items-center gap-1"
    >
      {/* Story 2.5/2.6: View Type switch */}
      <div role="radiogroup" aria-label="View type" className="flex items-center gap-1">
        <button
          type="button"
          role="radio"
          aria-checked={config.viewType === 'table'}
          className={`rounded px-2 py-1 text-xs hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring ${
            config.viewType === 'table' ? 'bg-muted text-foreground' : 'text-muted-foreground'
          }`}
          onClick={() => setViewType('table')}
        >
          Table
        </button>
        <button
          type="button"
          role="radio"
          aria-checked={config.viewType === 'kanban'}
          title={kanbanHint}
          className={`rounded px-2 py-1 text-xs hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring ${
            config.viewType === 'kanban' ? 'bg-muted text-foreground' : 'text-muted-foreground'
          }`}
          onClick={() => setViewType('kanban')}
        >
          Kanban
        </button>
        <button
          type="button"
          role="radio"
          aria-checked={config.viewType === 'calendar'}
          title={calendarHint}
          className={`rounded px-2 py-1 text-xs hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring ${
            config.viewType === 'calendar' ? 'bg-muted text-foreground' : 'text-muted-foreground'
          }`}
          onClick={() => setViewType('calendar')}
        >
          Calendar
        </button>
        <button
          type="button"
          role="radio"
          aria-checked={config.viewType === 'gallery'}
          className={`rounded px-2 py-1 text-xs hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring ${
            config.viewType === 'gallery' ? 'bg-muted text-foreground' : 'text-muted-foreground'
          }`}
          onClick={() => setViewType('gallery')}
        >
          Gallery
        </button>
        <button
          type="button"
          role="radio"
          aria-checked={config.viewType === 'timeline'}
          title={timelineHint}
          className={`rounded px-2 py-1 text-xs hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring ${
            config.viewType === 'timeline' ? 'bg-muted text-foreground' : 'text-muted-foreground'
          }`}
          onClick={() => setViewType('timeline')}
        >
          Timeline
        </button>
      </div>
      <span className="mx-1 h-4 w-px bg-border" aria-hidden />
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
    </div>
  )
}
