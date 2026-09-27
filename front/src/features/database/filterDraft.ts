import { useState } from 'react'
import { operatorTakesValue, type Filter } from '@/lib/types'

/**
 * polish-errors-lang — a filter row is sent to the server only once it
 * can be applied. A row whose operator takes a value is unfinished
 * while that value is missing, an empty text, or an empty list (the
 * server accepts `""` and `[]`, but such a filter keeps or drops
 * everything: a UI choice, not a server rule). `is_empty` /
 * `is_not_empty` take no value and are always complete.
 */
export function isFilterComplete(filter: Filter): boolean {
  if (!operatorTakesValue(filter.operator)) return true
  const v = filter.value
  if (v === undefined || v === null) return false
  if (typeof v === 'string') return v.trim() !== ''
  if (Array.isArray(v)) return v.length > 0
  return true
}

function sameFilters(a: Filter[], b: Filter[]): boolean {
  return (
    a.length === b.length &&
    a.every(
      (f, i) =>
        f.property === b[i].property &&
        f.operator === b[i].operator &&
        JSON.stringify(f.value ?? null) === JSON.stringify(b[i].value ?? null),
    )
  )
}

/**
 * The filter rows the popover shows, and how an edit is applied: the
 * complete rows go to the view (`save`), the unfinished ones stay on
 * screen until they get a value or the popover closes (`reset`).
 *
 * The draft is shown only while its complete rows are still the view's
 * filters: a change from elsewhere (another tab, a chip removed, another
 * view) wins over it.
 */
export function useFilterDraft(saved: Filter[], save: (filters: Filter[]) => void) {
  const [draft, setDraft] = useState<Filter[] | null>(null)
  const shown = draft && sameFilters(draft.filter(isFilterComplete), saved) ? draft : saved

  const change = (next: Filter[]) => {
    const complete = next.filter(isFilterComplete)
    setDraft(complete.length === next.length ? null : next)
    if (!sameFilters(complete, saved)) save(complete)
  }

  return { filters: shown, change, reset: () => setDraft(null) }
}
