import { format, isValid, parseISO } from 'date-fns'
import { dateFnsLocale } from '@/lib/format'

/**
 * UTC helpers shared by `<CalendarView>` and `<CalendarGrid>`.
 *
 * Entries are stored as canonical UTC midnight ISO strings (see
 * `DateCell.tsx`). The grid bucketing, the today highlight, and the
 * month navigation must all agree on UTC semantics — locales east of
 * UTC would otherwise shift "today" / month-start by a day. These
 * helpers do the math; `formatUtcDate` synthesises a local-time Date
 * with the same Y/M/D so `date-fns` (local-time) prints the right
 * calendar day in any timezone.
 */

export function utcStartOfMonth(d: Date): Date {
  return new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), 1, 0, 0, 0))
}

export function utcStartOfCurrentMonth(): Date {
  const now = new Date()
  return new Date(
    Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), 1, 0, 0, 0),
  )
}

export function utcAddDays(d: Date, days: number): Date {
  return new Date(
    Date.UTC(
      d.getUTCFullYear(),
      d.getUTCMonth(),
      d.getUTCDate() + days,
      0,
      0,
      0,
    ),
  )
}

export function utcAddMonths(d: Date, months: number): Date {
  return new Date(
    Date.UTC(d.getUTCFullYear(), d.getUTCMonth() + months, 1, 0, 0, 0),
  )
}

/**
 * Story 2.8 — Quarter-aligned UTC helpers used by the Timeline view's
 * Quarter zoom level. A quarter is a 3-month block starting at month
 * 0 (Jan), 3 (Apr), 6 (Jul), or 9 (Oct).
 */
export function utcStartOfQuarter(d: Date): Date {
  const m = d.getUTCMonth()
  const quarterStartMonth = Math.floor(m / 3) * 3
  return new Date(
    Date.UTC(d.getUTCFullYear(), quarterStartMonth, 1, 0, 0, 0),
  )
}

/**
 * Add `quarters` quarters to `d`. NOTE: the input is **snapped to its
 * quarter-start before** the offset is applied — `utcAddQuarters('2026-02-15', 1)`
 * returns `2026-04-01` (Q2 start), not `2026-05-15`. This matches the
 * Timeline viewport-anchor semantics where every navigation lands on a
 * quarter boundary; mid-quarter callers should snap explicitly first if
 * they need pure +N-month addition.
 */
export function utcAddQuarters(d: Date, quarters: number): Date {
  const start = utcStartOfQuarter(d)
  return new Date(
    Date.UTC(start.getUTCFullYear(), start.getUTCMonth() + quarters * 3, 1, 0, 0, 0),
  )
}

/**
 * Return the Monday at or before `d` (Monday-first week).
 * `getUTCDay()` returns 0=Sunday, 1=Monday, ..., 6=Saturday.
 */
export function utcStartOfWeekMonday(d: Date): Date {
  const day = d.getUTCDay()
  const offset = day === 0 ? 6 : day - 1
  return utcAddDays(d, -offset)
}

/**
 * Format a Date as `yyyy-MM-dd` using its UTC components.
 */
export function formatUtcDayKey(d: Date): string {
  const y = d.getUTCFullYear()
  const m = String(d.getUTCMonth() + 1).padStart(2, '0')
  const day = String(d.getUTCDate()).padStart(2, '0')
  return `${y}-${m}-${day}`
}

export function isSameUtcMonth(a: Date, b: Date): boolean {
  return (
    a.getUTCFullYear() === b.getUTCFullYear() &&
    a.getUTCMonth() === b.getUTCMonth()
  )
}

/**
 * Format a UTC-anchored Date with `date-fns` (which is local-time).
 * Synthesises a local-time Date with the same Y/M/D so the formatted
 * string reflects the UTC calendar day, not the local interpretation.
 */
export function formatUtcDate(d: Date, pattern: string): string {
  const local = new Date(
    d.getUTCFullYear(),
    d.getUTCMonth(),
    d.getUTCDate(),
    12,
    0,
    0,
  )
  return format(local, pattern, { locale: dateFnsLocale() })
}

/** Whole-second UTC instant, the storage convention of Date values. */
export function toWireDate(d: Date): string {
  return d.toISOString().replace(/\.\d{3}Z$/, 'Z')
}

/**
 * The instant of a date value that carries a time, `null` for a plain day
 * (stored as exactly UTC midnight, see `docs/caldav.md`) or no date.
 */
export function timedInstant(raw: unknown): Date | null {
  if (typeof raw !== 'string' || !raw.includes('T')) return null
  const d = parseISO(raw)
  return isValid(d) && d.getTime() % 86_400_000 !== 0 ? d : null
}

/**
 * The value to store when `current` moves to the day `dayIso` (UTC
 * midnight): a timed value keeps its time on the reader's clock, across a
 * daylight-saving change too.
 */
export function moveToDay(current: unknown, dayIso: string): string {
  const from = timedInstant(current)
  if (!from) return dayIso
  const days = Math.round((parseISO(dayIso).getTime() - utcAddDays(from, 0).getTime()) / 86_400_000)
  const moved = new Date(from)
  moved.setDate(moved.getDate() + days)
  return toWireDate(moved)
}
