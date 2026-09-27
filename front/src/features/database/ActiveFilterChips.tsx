import { X } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { operatorTakesValue, type Filter } from '@/lib/types'
import { filterOperatorLabel } from './labels'

interface ActiveFilterChipsProps {
  filters: Filter[]
  onRemove: (idx: number) => void
}

/**
 * Story 2.4 AC1/AC8: render the active filter list above the table
 * as a row of removable chips. Each chip is a `<button>` with an
 * `aria-label="Remove filter: {property} {operator} {value}"` so
 * screen readers announce it as a single actionable unit.
 */
export function ActiveFilterChips({ filters, onRemove }: ActiveFilterChipsProps) {
  const { t } = useTranslation('database')
  if (filters.length === 0) return null

  return (
    <div
      role="region"
      aria-label={t('filter.activeAriaLabel')}
      className="mb-3 flex flex-wrap gap-1.5"
    >
      {filters.map((filter, idx) => {
        const operator = filterOperatorLabel(filter.operator)
        const valueLabel = operatorTakesValue(filter.operator)
          ? formatFilterValue(filter.value)
          : ''
        const vars = { property: filter.property, operator, value: valueLabel }
        const displayText = valueLabel
          ? t('filter.chipWithValue', vars)
          : t('filter.chip', vars)
        const ariaText = valueLabel
          ? t('filter.removeWithValueAriaLabel', vars)
          : t('filter.removeAriaLabel', vars)
        return (
          <button
            key={idx}
            type="button"
            onClick={() => onRemove(idx)}
            aria-label={ariaText}
            className="inline-flex items-center gap-1.5 rounded-full border border-border bg-muted/40 px-2 py-0.5 text-xs pointer-coarse:min-h-11 pointer-coarse:px-3 text-foreground hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
          >
            <span>{displayText}</span>
            <X size={12} aria-hidden />
          </button>
        )
      })}
    </div>
  )
}

function formatFilterValue(value: unknown): string {
  if (value === null || value === undefined) return ''
  if (typeof value === 'string') return `"${value}"`
  if (typeof value === 'number' || typeof value === 'boolean') return String(value)
  if (Array.isArray(value)) {
    return `[${value.map((v) => (typeof v === 'string' ? v : JSON.stringify(v))).join(', ')}]`
  }
  return JSON.stringify(value)
}
