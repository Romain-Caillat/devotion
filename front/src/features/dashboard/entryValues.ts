import { timedInstant } from '@/features/database/calendarDate'
import { cellClearValue } from '@/lib/crypto/protect'
import { formatDate } from '@/lib/format'
import type { Block } from '@/lib/types'

/** What an entry holds in a column (any casing), as stored. */
export function storedValue(entry: Block, column: string): unknown {
  const values = (entry.properties.values ?? {}) as Record<string, unknown>
  if (column in values) return values[column]
  const lower = column.toLowerCase()
  return Object.entries(values).find(([name]) => name.toLowerCase() === lower)?.[1]
}

/** The same, a protected value giving only its clear hint. */
export function clearValue(entry: Block, column: string): unknown {
  return cellClearValue(storedValue(entry, column))
}

/** `yyyy-MM-dd` on the reader's clock. */
export function localDayKey(d: Date): string {
  const two = (n: number) => String(n).padStart(2, '0')
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`
}

/**
 * The day a date value falls on: the reader's day when it carries a time,
 * the day as written otherwise. null when it is not a date.
 */
export function dayKeyOf(raw: unknown): string | null {
  const timed = timedInstant(raw)
  if (timed) return localDayKey(timed)
  if (typeof raw !== 'string' || !raw || Number.isNaN(Date.parse(raw))) return null
  return new Date(raw).toISOString().slice(0, 10)
}

/** "12 janv.", with the year when it is not this one. */
export function formatDayKey(dayKey: string, options: Intl.DateTimeFormatOptions = {}): string {
  const thisYear = dayKey.startsWith(`${new Date().getFullYear()}-`)
  return formatDate(`${dayKey}T00:00:00Z`, {
    day: 'numeric',
    month: 'short',
    ...(thisYear ? {} : { year: 'numeric' }),
    ...options,
    timeZone: 'UTC',
  })
}
