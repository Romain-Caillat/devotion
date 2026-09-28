import { useEffect, useRef, useState } from 'react'
import { toast } from 'sonner'
import { useTranslation } from 'react-i18next'
import { getCollectionTotals, updatePropertyCalculation } from '@/lib/api'
import {
  ALL_AGGREGATES,
  type Aggregate,
  type Block,
  type Filter,
  type Property,
} from '@/lib/types'
import { computedErrorText } from '@/lib/errorMessages'
import { databaseErrorText } from './errorText'
import { aggregateLabel } from './labels'
import { formatComputed } from './cells/ComputedCell'

interface TableFooterProps {
  collection: Block
  /** The columns the table shows, in header order (hidden ones left out). */
  schema: Property[]
  /** Filters of the view: totals cover exactly the rows it shows. */
  filters: Filter[]
  /** Any change of identity (a refetch, an edit) re-queries the totals. */
  entries: readonly Block[]
  onCollectionUpdated: (block: Block) => void
  readOnly?: boolean
}

/**
 * `databases/compute-columns` — the totals row under a Table view.
 *
 * Each column can show one total (sum, average, count…) chosen from the
 * footer cell itself; the choice is saved on the column, so every table
 * of this database shows it. Values are computed by the server with
 * exact decimals over the rows the current filters keep.
 */
export function TableFooter({
  collection,
  schema,
  filters,
  entries,
  onCollectionUpdated,
  readOnly = false,
}: TableFooterProps) {
  const { t } = useTranslation(['database', 'common'])
  const [totals, setTotals] = useState<Record<string, unknown>>({})
  const seq = useRef(0)
  const hasTotals = schema.some((p) => p.total)
  const filtersKey = JSON.stringify(filters)

  useEffect(() => {
    if (!hasTotals) {
      setTotals({})
      return
    }
    const mine = ++seq.current
    const handle = setTimeout(() => {
      getCollectionTotals(collection.id, JSON.parse(filtersKey) as Filter[])
        .then((t) => {
          if (mine === seq.current) setTotals(t)
        })
        .catch(() => {
          // A stale or invalid filter already surfaces on the entry
          // list; the footer just keeps its last numbers.
        })
    }, 150)
    return () => clearTimeout(handle)
  }, [collection.id, collection.properties, filtersKey, entries, hasTotals])

  const setTotal = async (property: Property, next: Aggregate | null) => {
    try {
      const updated = await updatePropertyCalculation(collection.id, property.name, {
        total: next,
      })
      onCollectionUpdated(updated)
    } catch (err) {
      toast.error(databaseErrorText(err, t('footer.saveFailed')))
    }
  }

  if (readOnly && !hasTotals) return null

  return (
    <tfoot>
      <tr className="border-t border-border">
        {schema.map((property) => {
          const value = totals[property.name]
          const error = computedErrorText(value)
          return (
            <td key={property.name} className="p-0 align-middle">
              <label className="group/total relative flex w-full items-center justify-end gap-1 px-3 py-1.5 text-xs text-muted-foreground">
                {property.total ? (
                  <>
                    <span className="uppercase tracking-wide">
                      {aggregateLabel(property.total)}
                    </span>
                    <span
                      className={
                        error ? 'text-destructive' : 'font-medium tabular-nums text-foreground'
                      }
                      title={error ?? undefined}
                    >
                      {error ? t('cells.computed.error') : formatComputed(value)}
                    </span>
                  </>
                ) : (
                  // Revealed on hover/focus on desktop; always shown on
                  // touch, where the cell would otherwise look empty.
                  !readOnly && (
                    <span className="opacity-0 transition-opacity group-hover/total:opacity-100 group-focus-within/total:opacity-100 pointer-coarse:opacity-100">
                      {t('footer.calculate')}
                    </span>
                  )
                )}
                {!readOnly && (
                  <select
                    className="absolute inset-0 cursor-pointer opacity-0"
                    aria-label={t('footer.totalAriaLabel', { name: property.name })}
                    value={property.total ?? ''}
                    onChange={(e) =>
                      void setTotal(property, (e.target.value || null) as Aggregate | null)
                    }
                  >
                    <option value="">{t('common:none')}</option>
                    {ALL_AGGREGATES.map((a) => (
                      <option key={a} value={a}>
                        {aggregateLabel(a)}
                      </option>
                    ))}
                  </select>
                )}
              </label>
            </td>
          )
        })}
      </tr>
    </tfoot>
  )
}
