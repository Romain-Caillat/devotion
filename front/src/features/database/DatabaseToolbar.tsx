import { useState, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import type { Property, ViewConfig } from '@/lib/types'
import { FilterPopover } from './FilterPopover'
import { SortPopover } from './SortPopover'
import { GroupPopover } from './GroupPopover'
import { ColumnsPopover } from './ColumnsPopover'
import { useFilterDraft } from './filterDraft'

interface DatabaseToolbarProps {
  schema: Property[]
  config: ViewConfig
  onConfigChange: (next: ViewConfig) => void
  /** `databases/manage-named-views` — the strip of named views, owned
   *  by `DatabaseView` and rendered at the head of the toolbar. */
  viewTabs?: ReactNode
  /** Show the column-visibility picker (views that display columns). */
  showColumns?: boolean
  /** Controls of one presentation, shown after the shared ones (the
   *  Kanban's "Hidden columns"). */
  extraControls?: ReactNode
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
  extraControls,
  disabled,
  disabledReason,
}: DatabaseToolbarProps) {
  const { t } = useTranslation('database')
  const [openPopover, setOpenPopover] = useState<OpenPopover>(null)
  // A filter row reaches the view (and the server) only once it has a
  // value; until then it lives here, shown in the popover.
  const filterDraft = useFilterDraft(config.filters, (filters) => onConfigChange({ ...config, filters }))

  const toggle = (which: OpenPopover) => (isOpen: boolean) => {
    if (disabled) return
    // An unfinished filter is dropped with the popover that holds it.
    if (!isOpen && which === 'filter') filterDraft.reset()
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
      ? t('toolbar.groupDisabled.kanban')
      : config.viewType === 'calendar'
        ? t('toolbar.groupDisabled.calendar')
        : config.viewType === 'timeline'
          ? t('toolbar.groupDisabled.timeline')
          : undefined

  if (disabled) {
    // Filter / Sort / Group remain inert spans — they don't have a
    // first-class disabled affordance.
    return (
      <div className="flex min-w-0 max-w-full flex-wrap items-center gap-1">
        {viewTabs && <div className="flex min-w-24 max-w-full">{viewTabs}</div>}
        {/* The reason sits on a wrapper that still takes hover, so its
            tooltip shows over the inert controls. */}
        <div title={disabledReason} className="flex max-w-full">
          <div
            role="toolbar"
            aria-label={t('toolbar.disabledAriaLabel')}
            aria-disabled="true"
            title={disabledReason}
            className="flex max-w-full flex-wrap items-center gap-1 opacity-50 pointer-events-none"
          >
            <span className="mx-1 h-4 w-px bg-border" aria-hidden />
            <span className="rounded-md px-2 py-1 text-xs text-muted-foreground">{t('filter.trigger')}</span>
            <span className="rounded-md px-2 py-1 text-xs text-muted-foreground">{t('sort.trigger')}</span>
            <span className="rounded-md px-2 py-1 text-xs text-muted-foreground">{t('group.ariaLabel')}</span>
          </div>
        </div>
      </div>
    )
  }

  // Overflow rule: only the view tabs scroll sideways (no scrollbar);
  // Filter / Sort / Group / Columns never scroll or get clipped. When
  // tabs and controls do not fit on one line the controls wrap below,
  // and the tab strip keeps at least `min-w-24` so views stay
  // switchable on a phone. `min-w-0` lets the row shrink.
  return (
    <div className="flex min-w-0 max-w-full flex-wrap items-center gap-1">
      {viewTabs && <div className="flex min-w-24 max-w-full">{viewTabs}</div>}
      <div
        role="toolbar"
        aria-label={t('toolbar.ariaLabel')}
        className="flex max-w-full flex-wrap items-center gap-1"
      >
        {viewTabs && <span className="mx-1 h-4 w-px bg-border" aria-hidden />}
        <FilterPopover
          schema={schema}
          filters={filterDraft.filters}
          onChange={filterDraft.change}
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
        {extraControls}
      </div>
    </div>
  )
}
