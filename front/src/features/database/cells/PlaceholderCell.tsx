import { useTranslation } from 'react-i18next'
import { i18n } from '@/i18n'
import type { PropertyType } from '@/lib/types'
import { propertyTypeLabel } from '../labels'

interface PlaceholderCellProps {
  propertyType: PropertyType
  value: unknown
  ariaLabel: string
}

/**
 * Read-only cell for property types without an editor yet
 * (multi-select, file, API / Embed, or a relation whose schema entry
 * lacks its target). Shows the raw value as plain text, with a tooltip
 * saying the type cannot be edited here yet.
 */
export function PlaceholderCell({
  propertyType,
  value,
  ariaLabel,
}: PlaceholderCellProps) {
  useTranslation()
  const display = formatValue(value)
  return (
    <div
      className="w-full truncate px-2 py-1 text-sm text-muted-foreground"
      aria-label={ariaLabel}
      title={i18n.t('database:cells.placeholder.notEditable', {
        type: propertyTypeLabel(propertyType),
      })}
    >
      {display}
    </div>
  )
}

function formatValue(value: unknown): React.ReactNode {
  if (value == null) return <span>—</span>
  if (typeof value === 'string') return value
  if (Array.isArray(value)) return value.join(', ')
  if (typeof value === 'object') return JSON.stringify(value)
  return String(value)
}
