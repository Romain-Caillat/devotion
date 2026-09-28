import { Group as GroupIcon } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import type { Property } from '@/lib/types'

interface GroupPopoverProps {
  schema: Property[]
  groupBy: string | null
  onChange: (groupBy: string | null) => void
  open: boolean
  onOpenChange: (open: boolean) => void
  /** Story 2.5: disable the popover when the view is Kanban — Kanban
   *  owns its own column axis via groupBy and exposing a second
   *  picker here would confuse the user. */
  disabled?: boolean
  disabledReason?: string
}

/**
 * Group-by popover — lists only Select-typed properties (per AC4).
 * When no Select column exists, the picker renders a disabled state
 * with a hint.
 */
export function GroupPopover({
  schema,
  groupBy,
  onChange,
  open,
  onOpenChange,
  disabled,
  disabledReason,
}: GroupPopoverProps) {
  const { t } = useTranslation(['database', 'common'])
  const label = groupBy ? t('group.triggerWithValue', { name: groupBy }) : t('group.trigger')
  const selectProperties = schema.filter((p) => p.type === 'select')

  if (disabled) {
    return (
      <span
        className="inline-flex items-center gap-1.5 rounded-md px-2 py-1 text-xs text-muted-foreground pointer-coarse:min-h-11 opacity-50"
        aria-disabled="true"
        title={disabledReason}
      >
        <GroupIcon size={14} aria-hidden />
        <span>{label}</span>
      </span>
    )
  }

  return (
    <Popover open={open} onOpenChange={onOpenChange}>
      <PopoverTrigger
        className="inline-flex items-center gap-1.5 rounded-md px-2 py-1 text-xs text-muted-foreground pointer-coarse:min-h-11 hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring"
        aria-label={t('group.ariaLabel')}
      >
        <GroupIcon size={14} aria-hidden />
        <span>{label}</span>
      </PopoverTrigger>
      <PopoverContent sheet align="start" className="w-64 p-3" aria-label={t('group.ariaLabel')}>
        {selectProperties.length === 0 ? (
          <p className="text-xs text-muted-foreground">
            {t('group.empty')}
          </p>
        ) : (
          <select
            aria-label={t('group.propertyAriaLabel')}
            className="w-full rounded border border-border bg-background px-2 py-1 text-xs pointer-coarse:min-h-11"
            value={groupBy ?? ''}
            onChange={(e) => onChange(e.target.value ? e.target.value : null)}
          >
            <option value="">{t('common:none')}</option>
            {selectProperties.map((p) => (
              <option key={p.name} value={p.name}>
                {p.name}
              </option>
            ))}
          </select>
        )}
      </PopoverContent>
    </Popover>
  )
}
