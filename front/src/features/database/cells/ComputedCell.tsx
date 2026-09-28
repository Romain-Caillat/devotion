import { Check } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { i18n } from '@/i18n'
import { formatDate, formatDateTime, formatNumber } from '@/lib/format'
import { computedErrorText } from '@/lib/errorMessages'

interface ComputedCellProps {
  value: unknown
  ariaLabel: string
}

const ISO_INSTANT = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?Z$/

/**
 * `databases/compute-columns` — read-only display of a formula or rollup
 * value. The server computes it; there is nothing to edit here, so the
 * cell never takes focus as an editor.
 *
 * A failed computation arrives as `{ error }` and shows as "Error" with
 * the reason on hover and in the accessible name.
 */
export function ComputedCell({ value, ariaLabel }: ComputedCellProps) {
  const { t } = useTranslation('database')
  const error = computedErrorText(value)
  if (error) {
    return (
      <div
        className="w-full truncate px-3 py-1.5 text-sm text-destructive"
        aria-label={t('cells.computed.errorAriaLabel', { label: ariaLabel, error })}
        title={error}
      >
        {t('cells.computed.error')}
      </div>
    )
  }
  const numeric = typeof value === 'number'
  return (
    <div
      className={
        numeric
          ? 'w-full truncate px-3 py-1.5 text-right text-sm tabular-nums'
          : 'w-full truncate px-3 py-1.5 text-sm'
      }
      aria-label={ariaLabel}
      title={t('cells.computed.calculated')}
    >
      {formatComputed(value)}
    </div>
  )
}

/** Human rendering of a computed value (also used by footer totals), in
 *  the language on screen: callers re-render through `useTranslation`. */
export function formatComputed(value: unknown): React.ReactNode {
  if (value == null || value === '') return <span className="text-muted-foreground">—</span>
  if (typeof value === 'number') {
    return formatNumber(value, { maximumFractionDigits: 10 })
  }
  if (typeof value === 'boolean') {
    return value ? (
      <Check size={14} aria-label={i18n.t('database:cells.computed.yes')} className="inline" />
    ) : (
      <span className="text-muted-foreground">{i18n.t('database:cells.computed.no')}</span>
    )
  }
  if (typeof value === 'string') {
    if (ISO_INSTANT.test(value)) {
      const d = new Date(value)
      if (!Number.isNaN(d.getTime())) {
        const midnight =
          d.getUTCHours() === 0 && d.getUTCMinutes() === 0 && d.getUTCSeconds() === 0
        return midnight
          ? formatDate(d, { dateStyle: 'medium', timeZone: 'UTC' })
          : formatDateTime(d)
      }
    }
    return value
  }
  if (Array.isArray(value)) return value.map((v) => String(v)).join(', ')
  return ''
}
