import { Columns2 } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import type { Property } from '@/lib/types'

interface ColumnsPopoverProps {
  schema: Property[]
  hiddenProperties: string[]
  onChange: (hiddenProperties: string[]) => void
  open: boolean
  onOpenChange: (open: boolean) => void
}

/**
 * `databases/manage-named-views` — choose which columns this view
 * shows. The first column (the entry title) always stays visible.
 */
export function ColumnsPopover({
  schema,
  hiddenProperties,
  onChange,
  open,
  onOpenChange,
}: ColumnsPopoverProps) {
  const { t } = useTranslation('database')
  const hidden = new Set(hiddenProperties.map((n) => n.toLowerCase()))
  const toggleable = schema.slice(1)
  const hiddenCount = toggleable.filter((p) => hidden.has(p.name.toLowerCase())).length

  const toggle = (property: Property) => {
    const key = property.name.toLowerCase()
    const next = hidden.has(key)
      ? hiddenProperties.filter((n) => n.toLowerCase() !== key)
      : [...hiddenProperties, property.name]
    onChange(next)
  }

  return (
    <Popover open={open} onOpenChange={onOpenChange}>
      <PopoverTrigger
        className="inline-flex items-center gap-1.5 rounded-md px-2 py-1 text-xs text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring"
        aria-label={t('columns.ariaLabel')}
      >
        <Columns2 size={14} aria-hidden />
        <span>
          {hiddenCount > 0
            ? t('columns.triggerHidden', { count: hiddenCount })
            : t('columns.trigger')}
        </span>
      </PopoverTrigger>
      <PopoverContent align="start" className="w-64 p-3" aria-label={t('columns.ariaLabel')}>
        {toggleable.length === 0 ? (
          <p className="text-xs text-muted-foreground">{t('columns.onlyTitle')}</p>
        ) : (
          <ul className="flex flex-col gap-1">
            {toggleable.map((property) => (
              <li key={property.name}>
                <label className="flex cursor-pointer items-center gap-2 text-xs">
                  <input
                    type="checkbox"
                    checked={!hidden.has(property.name.toLowerCase())}
                    onChange={() => toggle(property)}
                  />
                  <span className="truncate">{property.name}</span>
                </label>
              </li>
            ))}
          </ul>
        )}
      </PopoverContent>
    </Popover>
  )
}
