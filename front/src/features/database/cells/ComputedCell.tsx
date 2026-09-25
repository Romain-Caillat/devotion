import { Check } from 'lucide-react'
import { computedError } from '@/lib/types'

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
  const error = computedError(value)
  if (error) {
    return (
      <div
        className="w-full truncate px-3 py-1.5 text-sm text-destructive"
        aria-label={`${ariaLabel}: error, ${error}`}
        title={error}
      >
        Error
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
      title="Calculated"
    >
      {formatComputed(value)}
    </div>
  )
}

/** Human rendering of a computed value (also used by footer totals). */
export function formatComputed(value: unknown): React.ReactNode {
  if (value == null || value === '') return <span className="text-muted-foreground">—</span>
  if (typeof value === 'number') {
    return value.toLocaleString(undefined, { maximumFractionDigits: 10 })
  }
  if (typeof value === 'boolean') {
    return value ? (
      <Check size={14} aria-label="Yes" className="inline" />
    ) : (
      <span className="text-muted-foreground">No</span>
    )
  }
  if (typeof value === 'string') {
    if (ISO_INSTANT.test(value)) {
      const d = new Date(value)
      if (!Number.isNaN(d.getTime())) {
        const midnight =
          d.getUTCHours() === 0 && d.getUTCMinutes() === 0 && d.getUTCSeconds() === 0
        return midnight
          ? d.toLocaleDateString(undefined, { timeZone: 'UTC' })
          : d.toLocaleString()
      }
    }
    return value
  }
  if (Array.isArray(value)) return value.map((v) => String(v)).join(', ')
  return ''
}
