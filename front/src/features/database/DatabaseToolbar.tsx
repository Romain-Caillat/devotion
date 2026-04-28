import { useState } from 'react'
import type { Property, ViewConfig, ViewType } from '@/lib/types'
import { FilterPopover } from './FilterPopover'
import { SortPopover } from './SortPopover'
import { GroupPopover } from './GroupPopover'
import { ViewSwitcher } from './ViewSwitcher'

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

  // Story 2.9 — view-type changes are now driven by the ViewSwitcher
  // component (no-op when the user clicks the already-active tab is
  // handled inside `<Tabs>` — onValueChange only fires on a real change).
  const setViewType = (viewType: ViewType) => {
    if (disabled) return
    if (viewType === config.viewType) return
    onConfigChange({ ...config, viewType })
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
    // Render the ViewSwitcher in disabled mode so a SR user hears the
    // same `tablist` semantics under both states (no layout shift).
    // Filter / Sort / Group remain inert spans — they don't have a
    // first-class disabled affordance.
    return (
      <div
        role="toolbar"
        aria-label="Database view controls (disabled)"
        aria-disabled="true"
        title={disabledReason}
        className="flex items-center gap-1 opacity-50 pointer-events-none"
      >
        <ViewSwitcher
          schema={schema}
          activeViewType={config.viewType}
          onChange={() => {}}
          disabled
        />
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
      {/* Story 2.9: ViewSwitcher tablist replaces the Story 2.5
          radiogroup. Same precondition hints; same ARIA surface for
          users; per-viewType state isolation is enforced one layer up
          (DatabaseView's per-viewType view block model). */}
      <ViewSwitcher
        schema={schema}
        activeViewType={config.viewType}
        onChange={setViewType}
      />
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
