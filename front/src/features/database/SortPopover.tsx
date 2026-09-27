import { ArrowDownUp, ArrowDown, ArrowUp, X } from 'lucide-react'
import { useMemo } from 'react'
import { useTranslation } from 'react-i18next'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import type { Property, Sort, SortDirection } from '@/lib/types'

interface SortPopoverProps {
  schema: Property[]
  sorts: Sort[]
  onChange: (sorts: Sort[]) => void
  open: boolean
  onOpenChange: (open: boolean) => void
}

/** Property types excluded from the sort-property picker — resource
 *  links have no total ordering. Computed columns (formula, rollup)
 *  are sorted by the server in memory.
 */
const UNSORTABLE_TYPES = new Set(['api-embed'])

/** Whether a column can be sorted on (the sort picker and the column
 *  header menu share the rule). */
export function isSortable(property: Property): boolean {
  return !UNSORTABLE_TYPES.has(property.type)
}

/**
 * Sort popover — multi-sort list with direction toggle and up/down
 * reorder controls. The ↑/↓ arrows satisfy AC3's "drag-to-reorder
 * (pointer + keyboard)" via keyboard-friendly buttons; a full DnD
 * library is deliberately deferred (see Story 2.4 Scope Boundaries).
 */
export function SortPopover({
  schema,
  sorts,
  onChange,
  open,
  onOpenChange,
}: SortPopoverProps) {
  const { t } = useTranslation('database')
  const direction = (d: SortDirection) =>
    d === 'asc' ? t('sort.direction.asc') : t('sort.direction.desc')
  const count = sorts.length
  const sortable = useMemo(
    () => schema.filter(isSortable),
    [schema],
  )

  const addSort = () => {
    const firstProp = sortable[0]
    if (!firstProp) return
    onChange([...sorts, { property: firstProp.name, direction: 'asc' }])
  }

  const removeSort = (idx: number) => {
    onChange(sorts.filter((_, i) => i !== idx))
  }

  const updateSort = (idx: number, patch: Partial<Sort>) => {
    onChange(sorts.map((s, i) => (i === idx ? { ...s, ...patch } : s)))
  }

  const moveSort = (idx: number, direction: -1 | 1) => {
    const target = idx + direction
    if (target < 0 || target >= sorts.length) return
    const next = [...sorts]
    const tmp = next[idx]
    next[idx] = next[target]
    next[target] = tmp
    onChange(next)
  }

  return (
    <Popover open={open} onOpenChange={onOpenChange}>
      <PopoverTrigger
        className="inline-flex items-center gap-1.5 rounded-md px-2 py-1 text-xs text-muted-foreground pointer-coarse:min-h-11 hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring"
        aria-label={t('sort.trigger')}
      >
        <ArrowDownUp size={14} aria-hidden />
        <span>{count > 0 ? t('sort.triggerCount', { count }) : t('sort.trigger')}</span>
      </PopoverTrigger>
      <PopoverContent sheet align="start" className="w-[24rem] p-3" aria-label={t('sort.popoverAriaLabel')}>
        <div className="flex flex-col gap-2">
          {sorts.length === 0 && (
            <p className="text-xs text-muted-foreground">{t('sort.empty')}</p>
          )}
          {sorts.map((sort, idx) => (
            <fieldset
              key={idx}
              className="flex items-center gap-1.5 border-b border-border pb-2"
            >
              <legend className="sr-only">
                {t('sort.rowLegend', {
                  index: idx + 1,
                  property: sort.property,
                  direction: direction(sort.direction),
                })}
              </legend>
              <select
                aria-label={t('sort.propertyAriaLabel')}
                className="rounded border border-border bg-background px-1.5 py-1 text-xs pointer-coarse:min-h-11"
                value={sort.property}
                onChange={(e) => updateSort(idx, { property: e.target.value })}
              >
                {sortable.map((p) => (
                  <option key={p.name} value={p.name}>
                    {p.name}
                  </option>
                ))}
              </select>
              <button
                type="button"
                className="inline-flex h-6 w-6 items-center justify-center rounded pointer-coarse:h-11 pointer-coarse:w-11 text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring"
                aria-label={t('sort.directionAriaLabel', {
                  property: sort.property,
                  direction: direction(sort.direction),
                })}
                onClick={() =>
                  updateSort(idx, {
                    direction:
                      (sort.direction === 'asc' ? 'desc' : 'asc') as SortDirection,
                  })
                }
              >
                {sort.direction === 'asc' ? (
                  <ArrowUp size={14} aria-hidden />
                ) : (
                  <ArrowDown size={14} aria-hidden />
                )}
              </button>
              <div className="ml-auto flex items-center gap-0.5">
                <button
                  type="button"
                  className="inline-flex h-6 w-6 items-center justify-center rounded pointer-coarse:h-11 pointer-coarse:w-11 text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring disabled:opacity-40"
                  aria-label={t('sort.moveUpAriaLabel', { index: idx + 1 })}
                  onClick={() => moveSort(idx, -1)}
                  disabled={idx === 0}
                >
                  <ArrowUp size={12} aria-hidden />
                </button>
                <button
                  type="button"
                  className="inline-flex h-6 w-6 items-center justify-center rounded pointer-coarse:h-11 pointer-coarse:w-11 text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring disabled:opacity-40"
                  aria-label={t('sort.moveDownAriaLabel', { index: idx + 1 })}
                  onClick={() => moveSort(idx, 1)}
                  disabled={idx === sorts.length - 1}
                >
                  <ArrowDown size={12} aria-hidden />
                </button>
                <button
                  type="button"
                  className="inline-flex h-6 w-6 items-center justify-center rounded pointer-coarse:h-11 pointer-coarse:w-11 text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring"
                  aria-label={t('sort.removeAriaLabel', {
                    property: sort.property,
                    direction: direction(sort.direction),
                  })}
                  onClick={() => removeSort(idx)}
                >
                  <X size={14} aria-hidden />
                </button>
              </div>
            </fieldset>
          ))}
          <button
            type="button"
            className="self-start rounded px-2 py-1 text-xs pointer-coarse:min-h-11 text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring"
            onClick={addSort}
            disabled={sortable.length === 0}
          >
            {t('sort.add')}
          </button>
        </div>
      </PopoverContent>
    </Popover>
  )
}
