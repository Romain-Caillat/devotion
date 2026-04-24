import { useState } from 'react'
import type { Property, ViewConfig } from '@/lib/types'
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
      />
    </div>
  )
}
